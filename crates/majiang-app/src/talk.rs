//! 牌搭子说话：看局势写一句，念出来。
//!
//! 这个模块只做"接线"：值不值得说、说什么、怎么念，都在 `majiang-talk`
//! 那个 crate 里（它不依赖 Bevy，能不起窗口就跑测试）。这里负责三件事：
//!
//! 1. **不等**。主线程每帧只 `try_recv` 一次；判断、写词、合成都在后台线程里。
//!    解说的音频**不进 `AudioClock`** —— 那是"下一家什么时候能动手"的唯一依据，
//!    进去就是三秒一等，正好违反用户的要求（有测试守着，见 `牌局不等解说`）。
//! 2. **让路**。念牌音是玩法（"八万"听不清就没法打），解说只是气氛：
//!    解说说话时念牌音压到 45%，念牌音开口时解说压到 35%。
//! 3. **会说也会闭嘴**。判断器说"不值得"就不说；一句 3 秒天花板；过期就不说；
//!    `T` 键一键闭嘴。
//!
//! 2026-11-25：**"事件触发 + 预录池抽一句"那套删了**。池子里的句子必须对任何
//! 局势都成立，所以只能是空话；现在一句话要么是看局势现场写的，要么不说。
//! 念牌音（碰/杠/胡/报听）不归这里管 —— 它们是规则驱动的，见 `audio.rs`。
//!
//! 两路声音，一条通道：
//!
//! | 路 | 谁产生 | 什么时候 |
//! |---|---|---|
//! | 念牌音 | `audio.rs`（规则 + 预烘音频） | 摸/打/碰/杠/胡/报听，立刻 |
//! | 牌搭子 | 判断器 → LLM → TTS（全程后台） | 看局势，觉得值得才说 |

use std::collections::VecDeque;

use bevy::audio::{AudioSink, PlaybackSettings, Volume};
use bevy::prelude::*;

use majiang_core::engine::EventKind;
use majiang_core::meld::MeldKind;
use majiang_talk::beat::{Beat, BeatKind};
use majiang_talk::persona::Persona;
use majiang_talk::prompt::{Facts, SeatFact};
use majiang_talk::worker::{Job, Talk};
use majiang_talk::{Density, Mode, STALE_SECONDS};

use crate::audio::{Mix, VoiceLine};
use crate::play::{SEAT_NAMES, Table};
use crate::settings::Settings;

#[cfg(test)]
impl Judge {
    /// 测试用：只挂一条没人读的队列，不建线程、不碰网络。
    fn stub() -> Self {
        let (tx, _jobs) = std::sync::mpsc::sync_channel(1);
        let (_back, rx) = std::sync::mpsc::channel();
        Judge {
            tx,
            rx: std::sync::Mutex::new(rx),
        }
    }
}

/// 攒在缓冲里、还没送去判断的一件事。
#[derive(Clone, Debug)]
struct Pending {
    /// 已经写好的那一句（`event_line` 的输出）
    line: String,
    /// 事情发生的时刻
    at: f64,
    /// 大事件（胡 / 荒庄 / 报听）：不等窗口，立刻冲
    big: bool,
    /// 当事人（判断的人不能是他）
    actor: Option<usize>,
}

/// 判断器回来的结果：谁、什么事、什么时候发生的、说的话（None = 不说）、花了多久。
struct Verdict {
    seat: usize,
    event: String,
    /// 这一批每件事发生的时刻（用来算"它说的那件事过去多久了"）
    times: Vec<f64>,
    /// 这一批是什么时候问出去的（判断本身的耗时从这里算）
    asked_at: f64,
    /// 它说的是批里第几件（从 1 开始；`None` = 没说 / 模型没给）
    on: Option<usize>,
    /// 事件发生的时刻（秒）。回答回来得太晚，这件事就不值得说了。
    at: f64,
    say: Option<String>,
    /// 它给的理由（≤8 字），只进日志
    why: String,
    secs: f64,
}

/// "此刻值不值得说一句"的判断器。
///
/// 一条线程，一次一问：把事件 + 桌面态势丢给模型，拿回一句（或者空）。
/// 它**不碰音频**，也不决定什么时候播 —— 那些在主线程和 `Talk` 里。
pub struct Judge {
    tx: std::sync::mpsc::SyncSender<(usize, String, Vec<f64>, f64, bool, majiang_talk::Messages)>,
    /// `mpsc::Receiver` 不是 `Sync`，装在 `Mutex` 里才能放进 Bevy 资源
    rx: std::sync::Mutex<std::sync::mpsc::Receiver<Verdict>>,
}

/// 同时允许几句判定在合成队列里。
///
/// TTS 一条通道、一句约 1.5 秒；排到第三句的时候，第一句已经晚了 3 秒，
/// 播出来对不上牌桌。2 是"还来得及"的上限，不是产品口味。
const SYNTH_QUEUE_MAX: usize = 2;

/// 一批最多几件事件。
///
/// 4 是"还能看懂"的上限：再多，模型会开始挑最显眼的一件，其余等于白给。
const BATCH_MAX: usize = 4;

/// 攒够多久就冲出去（秒）。
///
/// 1.2 秒是拿延迟换来的：批里**最后一件**的反应时间不变（判断 1 + 合成 1.5），
/// 只是第一件多等 1.2 秒 —— 而它现在本来就因为"在途"被扔掉，等着比扔掉好。
const BATCH_WINDOW: f64 = 1.2;

/// 缓冲最多攒几件。满了丢最老的 —— 台上连发十几件事的时候，
/// 最老那件早就没人记得了，留着只会让整批更晚。
const PENDING_MAX: usize = 12;

/// 判断器排队深度。
///
/// **1**：一次只排一个问题。2 的时候实测出现过「判断答应了、但前一句刚说完
/// 1.1 秒，在门口被留白期作废」—— 那正是要消灭的"判断被扔掉"。
/// 排队深度 1 等于"问完这件再问下一件"，顺序清楚，也不会积压过期问题。
const JUDGE_DEPTH: usize = 1;

impl Judge {
    fn spawn(key: String) -> Self {
        // `MJ3D_TALK_DUMP=1`：把真正发出去的提示词原样打到 stderr（调试用）。
        // 提示词是这套东西唯一的产品接口 —— 它写什么，模型就只能看什么。
        let dump = crate::tuning::env_string("MJ3D_TALK_DUMP") == "1";
        // 有界队列：牌桌比模型快的时候，宁可少问几个，也不能积一堆过期的问题
        let (tx, jobs) = std::sync::mpsc::sync_channel::<(
            usize,
            String,
            Vec<f64>,
            f64,
            bool,
            majiang_talk::Messages,
        )>(JUDGE_DEPTH);
        let (back, rx) = std::sync::mpsc::channel();
        std::thread::Builder::new()
            .name("talk-judge".into())
            .spawn(move || {
                use majiang_talk::Transport as _;
                let http = majiang_talk::Http::new(key);
                while let Ok((seat, event, times, asked_at, _big, msgs)) = jobs.recv() {
                    if dump {
                        use std::io::Write as _;
                        let mut err = std::io::stderr().lock();
                        let _ = writeln!(
                            err,
                            "\n===== 发给 LLM 的提示词（事件：{event}）=====\n-- system --\n{}\n-- user --\n{}\n===== 结束 =====",
                            msgs.system, msgs.user
                        );
                    }
                    let t = std::time::Instant::now();
                    let judged = match http.chat(&msgs) {
                        Ok(raw) => majiang_talk::judge::parse(&raw),
                        Err(e) => {
                            info!("判断失败：{e}");
                            majiang_talk::judge::Judged::default()
                        }
                    };
                    let at = times.last().copied().unwrap_or(0.0);
                    let verdict = Verdict {
                        seat,
                        event,
                        times,
                        asked_at,
                        on: judged.on,
                        at,
                        say: judged.say,
                        why: judged.why,
                        secs: t.elapsed().as_secs_f64(),
                    };
                    if back.send(verdict).is_err() {
                        break;
                    }
                }
            })
            .expect("判断线程起不来");
        Judge {
            tx,
            rx: std::sync::Mutex::new(rx),
        }
    }
}

/// 正在播的那一句。
struct Playing {
    entity: Entity,
    /// 这一句是什么时候开口的（"刚开口就让一让"用）
    since: f64,
    /// 到点就掐（3 秒硬上限）
    until: f64,
    prio: u8,
}

/// 已经发出去、还在路上的一句（等它回来，或者等它超时）。
struct Fired {
    beat: Beat,
    /// 事件 / 开口请求的时刻（秒）。过期判定从这里算。
    event_at: f64,
    /// 交给后台合成的时刻。`sent_at - event_at` 是判断花了多久，
    /// 回来时的 `now - sent_at` 是合成花了多久 —— 晚到要能拆开看是谁慢。
    sent_at: f64,
    /// 这句是判定器现场写的（不是"回玩家的话"）。
    judged: bool,
}

/// 说话的整套状态。装进世界的是 `session::install_game`（三条来路共用）。
#[derive(Resource)]
pub struct Speech {
    pub mode: Mode,
    pub density: Density,
    /// 联网那一层；`None` = 没 key / 关掉了
    worker: Option<Talk>,
    /// 判断器；`None` = 关掉了（说话=关 / 没 key）
    judge: Option<Judge>,
    /// 最近说过的（防复读，也写进提示词）
    recent: VecDeque<String>,
    next_id: u32,
    fired: Vec<Fired>,
    playing: Option<Playing>,
    /// 场景代次：换了局就清台（`Table::scene`）
    scene: u32,
    /// 第一次看到世界了吗。
    ///
    /// **开局那一帧不许把历史事件当新闻**：菜单里 `Table` 还留着上一局的
    /// 日志（或者从存档接着打），而新建的 `Speech` 游标是 0 —— 于是整局
    /// 29 条旧事件在第一帧一起涌进判断器，日志刷成一片「跳问：…（判断器在忙）」。
    /// 2026-11-25 用户："一打开游戏就出一堆日志"。
    primed: bool,
    log_cursor: usize,
    /// `MJ3D_TALK_LOG=1`：每件事打一行（验收用）
    log: bool,
    /// 这一局的荒庄已经问过了吗（`End` 事件只会来一次，这里防重）
    deadwall_seen: bool,
    /// 上一句真正播完的时刻（算"反应间隔"用）
    last_line_end: f64,
    /// 联网的句子提前回来了，但上一句刚说完、还没到反应时间 —— 先压在这儿
    held: Option<(majiang_talk::Ready, f64)>,
    /// 上一次问判断器的时刻（别把判断器当复读机问）
    judge_ask_at: f64,
    /// 旁观轮换的计数器（谁来判断这件事）
    judge_seq: u32,
    /// 这一局已经说了几句（上限见 `judge_cap`）
    judge_lines: u32,
    /// 上一句开口的时刻（"话不能一句接一句"靠它）
    judge_at: f64,
    /// 攒着还没送去判断的事件（**排队，不是丢**）
    pending: Vec<Pending>,
    /// 有一个问题已经在判断器那里了（严格一次一件，不让它排两个）
    judging: bool,
    /// 屏幕下方的字幕：`(谁：台词, 到什么时候)`
    ///
    /// 用户 2026-11-24："能不能给语音加字幕？念牌不需要。但是太原话其实很少有人
    /// 能听懂。" —— 只给台词加，念牌音（本来字正腔圆）不加。
    pub subtitle: Option<(String, f64)>,
}

impl Speech {
    /// 往缓冲里塞一件事。
    ///
    /// **塞进去不会丢**：冲不出去就先躺着，等判断器/合成空出来（用户
    /// 2026-11-25："变化连续无丢失"）。只有缓冲真的堆到上限才丢最老的 ——
    /// 那种情况说明台上连发了十几件事，最老的那件早就没人记得了。
    fn push_pending(&mut self, line: String, actor: Option<usize>, big: bool, at: f64) {
        // 说话关着：不攒。攒了也没人问，只是白占内存
        if self.mode == Mode::Off {
            return;
        }
        if self.pending.len() >= PENDING_MAX {
            let old = self.pending.remove(0);
            info!("缓冲满（{} 件），丢掉最老的一件：{}", PENDING_MAX, old.line);
        }
        self.pending.push(Pending {
            line,
            at,
            big,
            actor,
        });
    }

    /// 现在该冲一批出去吗（到窗口 / 到件数 / 有大事件）。
    fn batch_due(&self, now: f64) -> bool {
        let Some(first) = self.pending.first() else {
            return false;
        };
        self.pending.iter().any(|p| p.big)
            || self.pending.len() >= BATCH_MAX
            || now - first.at >= BATCH_WINDOW
    }

    /// 从缓冲里取一批（最多 `BATCH_MAX` 件），拼成编号列表。
    fn take_batch(&mut self) -> (String, Vec<f64>, bool, Vec<usize>) {
        let n = self.pending.len().min(BATCH_MAX);
        let batch: Vec<Pending> = self.pending.drain(..n).collect();
        let text = batch_text(&batch);
        let times: Vec<f64> = batch.iter().map(|p| p.at).collect();
        let big = batch.iter().any(|p| p.big);
        let actors: Vec<usize> = batch.iter().filter_map(|p| p.actor).collect();
        (text, times, big, actors)
    }

    /// 到点了就把缓冲冲出去问一句。
    fn flush_judge(&mut self, table: &Table, now: f64) {
        if !self.batch_due(now) {
            return;
        }
        if let Some(why) = self.judge_holdoff(now) {
            // 冲不出去：**留在缓冲里等**，不是丢
            if crate::tuning::tuning().trace {
                info!("批等（{} 件）：{why}", self.pending.len());
            }
            return;
        }
        let (text, times, big, actors) = self.take_batch();
        self.ask_judge(table, &actors, &text, times, big, now);
    }
}

/// 一批事件拼成提示词里的【刚发生】。一件就是一句话，多件带编号。
fn batch_text(batch: &[Pending]) -> String {
    if batch.len() == 1 {
        return batch[0].line.clone();
    }
    const MARKS: [&str; 8] = ["①", "②", "③", "④", "⑤", "⑥", "⑦", "⑧"];
    batch
        .iter()
        .enumerate()
        .map(|(i, p)| format!("{} {}", MARKS.get(i).copied().unwrap_or("·"), p.line))
        .collect::<Vec<_>>()
        .join("\n")
}

impl Speech {
    pub fn new(prefs: &Settings) -> Self {
        let mut mode = prefs
            .talk
            .or_else(|| Mode::parse(&crate::tuning::env_string("MJ3D_TALK")))
            .unwrap_or_default();
        let density = prefs
            .talk_density
            .or_else(|| Density::parse(&crate::tuning::env_string("MJ3D_TALK_DENSITY")))
            .unwrap_or_default();
        // 判定驱动是"现场写、现场合成"：两把 key 缺一把就一句话都出不来。
        // 与其安静地烧 token，不如直接当"关"，并且吼一声。
        let llm_key = key();
        let tts_key = dashscope_key();
        if mode == Mode::Live && (llm_key.is_none() || tts_key.is_none()) {
            let missing = [
                (
                    llm_key.is_none(),
                    "DeepSeek → ~/.config/majiang-3d/deepseek.key",
                ),
                (
                    tts_key.is_none(),
                    "阿里云 → ~/.config/majiang-3d/dashscope.key",
                ),
            ]
            .into_iter()
            .filter(|(m, _)| *m)
            .map(|(_, s)| s)
            .collect::<Vec<_>>()
            .join("；");
            warn!("牌搭子：缺 key（{missing}），这一局不说话");
            mode = Mode::Off;
        }
        // 单元测试里不建网络线程：`key()` 读的是真人机器上的 key 文件，
        // 测试不该因此连出去（需要网络的用例自己塞 `Fake`）。
        let live = mode == Mode::Live && !cfg!(test);
        let worker = match (mode, llm_key.clone(), tts_key) {
            _ if !live => None,
            (Mode::Live, Some(llm), Some(tts)) => {
                let transport = std::sync::Arc::new(majiang_talk::Cloud {
                    llm: majiang_talk::Http::new(llm.clone()),
                    tts: majiang_talk::Dashscope::new(tts),
                });
                Some(Talk::spawn(
                    transport,
                    majiang_talk::cache::Cache::new(cache_dir()),
                ))
            }
            _ => None,
        };
        let judge = if live {
            llm_key.map(Judge::spawn)
        } else {
            None
        };
        info!(
            "牌搭子：{} · 密度 {} · 判定驱动（沉默是默认） · {}",
            mode.name(),
            density.name(),
            if worker.is_some() {
                "联网（LLM 写词 + TTS 念）"
            } else {
                "不说话"
            }
        );
        Speech {
            mode,
            density,
            worker,
            judge,
            recent: VecDeque::new(),
            next_id: 1,
            fired: Vec::new(),
            playing: None,
            scene: 0,
            primed: false,
            log_cursor: 0,
            log: crate::tuning::env_string("MJ3D_TALK_LOG") == "1",
            deadwall_seen: false,
            last_line_end: 0.0,
            held: None,
            judge_ask_at: 0.0,
            judge_seq: 0,
            judge_lines: 0,
            judge_at: 0.0,
            pending: Vec::new(),
            judging: false,
            // `MJ3D_SUB_TEST=1`：开局就挂一条字幕，用来截图/验收排版
            subtitle: std::env::var("MJ3D_SUB_TEST")
                .ok()
                .map(|_| ("老炮：三缺一，来啦".to_string(), f64::MAX)),
        }
    }

    /// 现在该不该问判断器。
    ///
    /// **问的前提是"它说值得，这一句真的能播"**。2026-11-25 用户实测：日志里
    /// 连着八句「判断…→ 说」，耳朵里只听到一两句 —— 因为判断发生在门口，
    /// 而门槛（间隔 / 在途）在门里又筛了一遍。那就成了"事件触发 + 节流"的老毛病：
    /// 它明明判断了，我们却把判断扔掉。
    ///
    /// 现在把门槛挪到**问之前**：说不了的时候就不问。于是日志里
    /// 「判断 → 说」基本等于「说了」。
    /// 现在为什么不能问（`None` = 可以问）。
    ///
    /// 分三种：说话关了、判断器自己在忙、上一句还在合成 / 还在留白期。
    /// 每种都要能在日志里说清楚 —— 用户 2026-11-25："请在日志中打印 AI 的判断"。
    fn judge_holdoff(&self, at: f64) -> Option<String> {
        if self.mode == Mode::Off {
            return Some("说话=关".to_string());
        }
        // 没有说话渠道（没 key / 开局时关着）：别把缓冲冲空，留在那儿
        if self.judge.is_none() {
            return Some("没有说话渠道".to_string());
        }
        // 判断器一条线程，问得太密只会积压过期的问题
        if at - self.judge_ask_at < JUDGE_ASK_GAP {
            return Some("判断器在忙".to_string());
        }
        // 有一个问题还在判断器那里：等它回来再问下一批
        // （严格一次一件 —— 以前放两个进通道，回来时第二条会被留白作废）
        if self.judging && at - self.judge_ask_at < 8.0 {
            return Some("判断器在忙".to_string());
        }
        None
    }

    /// 有几句判定还在合成 / 还没播（TTS 一条通道，排队不超过 2 句）。
    fn synthesizing(&self) -> usize {
        self.fired.iter().filter(|f| f.judged).count()
    }

    /// 把一批事交给判断器："这里面有没有一句非说不可的话？"
    ///
    /// `times` 是每件事发生的时刻，判断器可以用 `on` 指出它说的是第几件；
    /// 回来时按那件的时间算"过去多久"，不是按这一批的时间。
    fn ask_judge(
        &mut self,
        table: &Table,
        actors: &[usize],
        event: &str,
        times: Vec<f64>,
        big: bool,
        now: f64,
    ) {
        let Some(j) = &self.judge else {
            return;
        };
        // **评的人不是当事人**：让出牌的人自己夸自己，怎么听都不对。
        let cands: Vec<usize> = (1..4).filter(|s| !actors.contains(s)).collect();
        let cands = if cands.is_empty() {
            vec![1, 2, 3]
        } else {
            cands
        };
        let who = cands[self.judge_seq as usize % cands.len()];
        self.judge_seq = self.judge_seq.wrapping_add(1);
        let Some(p) = Persona::of(who) else {
            return;
        };
        let recent: Vec<String> = self.recent.iter().cloned().collect();
        // "距上次开口多少秒"也交给它 —— 让它在自己心里排队，而不是在门口被丢掉
        let since = (self.judge_at > 0.0).then_some(now - self.judge_at);
        // 把**这一桌真实的规矩**给它，让它按牌理自己判断（用户 2026-11-25）
        let rules = majiang_talk::judge::rules_text(&table.game.rules);
        let msgs = majiang_talk::judge::build(
            &p,
            event,
            &facts(table),
            &situation(table),
            &recent,
            since,
            &rules,
        );
        match j
            .tx
            .try_send((who, event.to_string(), times, now, big, msgs))
        {
            Ok(()) => self.judge_ask_at = now,
            Err(std::sync::mpsc::TrySendError::Full(_)) => {
                // 判断器还在想上一批：这一批留到下一帧再冲（`flush_judge` 会重试）
                if crate::tuning::tuning().trace {
                    info!("批冲不出去（判断器还在忙）：{event}");
                }
            }
            Err(std::sync::mpsc::TrySendError::Disconnected(_)) => {
                warn!("判断线程没了：这一局不再判定");
            }
        }
    }

    /// 判断器说了一句 —— 交给后台合成，再走正常的播放路径。
    fn speak_verdict(&mut self, table: &Table, v: &Verdict, now: f64) {
        let (seat, asked_at, at) = (v.seat, v.asked_at, v.at);
        let Some(text) = v.say.as_deref() else {
            return;
        };
        if self.mode == Mode::Off {
            return;
        }
        // 判"判断器花了多久"，不是"事件多久以前" —— 批窗口那 1.2 秒是我们自己等的。
        // 语义上的"这件事还成不成立"由播之前的 `JUDGE_LATE` 管。
        if now - asked_at > VERDICT_FRESH {
            if self.log {
                info!(
                    "判定说「{text}」，但判断花了 {:.2}s（超过 {VERDICT_FRESH:.1}s），不说了",
                    now - asked_at
                );
            }
            return;
        }
        // 物理闸：TTS 只有一条通道，同时在飞的判定句最多 2 句
        if self.synthesizing() >= SYNTH_QUEUE_MAX {
            info!("判定「{text}」作废：合成排到 {SYNTH_QUEUE_MAX} 句了，说也来不及");
            return;
        }
        // 复读：**不再拦，只记账**。实验要验证提示词自己能不能管住重复；
        // 拦住就看不见它本来会说什么了。
        if self.recent.iter().any(|r| similar(r, text)) {
            info!("（本来会拦下重复句）「{text}」");
        }
        let Some(worker) = &self.worker else {
            return;
        };
        let Some(persona) = Persona::of(seat) else {
            return;
        };
        let chars = text.chars().count().max(1);
        let mut beat = Beat::new(BeatKind::Reply, seat, at, chars);
        beat.id = self.next_id;
        self.next_id += 1;
        let job = Job {
            kind: majiang_talk::worker::Kind::Verdict {
                text: text.to_string(),
            },
            beat: beat.clone(),
            persona,
            facts: facts(table),
            recent: self.recent.iter().cloned().collect(),
            declared_any: table.game.players.iter().any(|p| p.declared),
            epoch: 0,
        };
        if worker.say(job) {
            // 判定出来的话没有"落地确认"可言 —— 事件在问之前就已经发生了
            self.fired.push(Fired {
                beat,
                event_at: at,
                sent_at: now,
                judged: true,
            });
            self.judge_lines += 1;
            self.judge_at = now;
        }
    }

    pub fn worker(&self) -> Option<&Talk> {
        self.worker.as_ref()
    }

    /// 玩家说了句话：挑一家接。
    pub fn heard(&mut self, heard: String, table: &Table, now: f64) {
        let Some(worker) = &self.worker else {
            return;
        };
        let seat = reply_seat(table);
        let Some(persona) = Persona::of(seat) else {
            return;
        };
        let mut beat = Beat::new(BeatKind::Reply, seat, now, persona.chars(BeatKind::Reply));
        beat.id = self.next_id;
        self.next_id += 1;
        let job = Job {
            kind: majiang_talk::worker::Kind::Reply { heard },
            beat: beat.clone(),
            persona,
            facts: facts(table),
            recent: self.recent.iter().cloned().collect(),
            declared_any: table.game.players.iter().any(|p| p.declared),
            epoch: 0,
        };
        if worker.say(job) {
            self.fired.push(Fired {
                beat,
                event_at: now,
                sent_at: now,
                judged: false,
            });
        }
    }

    /// 现在有人正在说吗？说了多久了（秒）。
    ///
    /// 两条动量模型里，这是牌局唯一的"礼貌让步"依据：**刚开口**才让，
    /// 说久了就不等 —— 以前是"念完才动手"，等于让语音当拍子。
    pub fn started_ago(&self, now: f64) -> Option<f64> {
        self.playing.as_ref().map(|p| (now - p.since).max(0.0))
    }

    /// 密度、说话开关改完要生效（设置页里调的那几行）。
    pub fn apply(&mut self, prefs: &Settings) {
        if let Some(m) = prefs.talk {
            // 中途从"关"打开：判断器/线程是开局时建的，这一局开不起来 —— 说清楚。
            if m == Mode::Live && self.worker.is_none() {
                warn!("牌搭子：这一局开局时是关着的，联网要下一局才生效");
                return;
            }
            self.mode = m;
        }
        if let Some(d) = prefs.talk_density {
            self.density = d;
        }
    }
}

/// `T`：一键闭嘴 / 开口（本局有效，不进存档）。
///
/// 为什么要热键：一家人打牌，谁也不想为了关一句唠叨去翻设置页。
pub fn toggle_mute(
    keys: Res<ButtonInput<KeyCode>>,
    mut speech: ResMut<Speech>,
    mut table: ResMut<Table>,
) {
    if !keys.just_pressed(KeyCode::KeyT) {
        return;
    }
    speech.mode = if speech.mode == Mode::Off {
        Mode::Live
    } else {
        Mode::Off
    };
    if speech.mode == Mode::Live && speech.worker.is_none() {
        speech.mode = Mode::Off;
        table.toast = Some(("没有 key，开不了口".into(), 2.0));
        return;
    }
    let msg = format!("牌搭子：{}", speech.mode.name());
    info!("{msg}");
    table.toast = Some((msg, 1.6));
}

// --- 采集 -------------------------------------------------------------

/// 事件落地：每一件事都问一次判断器，其余什么都不做。
pub fn confirm(speech: &mut Speech, table: &Table, now: f64) {
    let log = &table.game.log;
    if log.len() < speech.log_cursor {
        // 换局：游标倒退 = 日志从头开始了
        speech.log_cursor = 0;
        speech.deadwall_seen = false;
        speech.judge_lines = 0;
        speech.judge_ask_at = 0.0;
        speech.judge_at = 0.0;
        speech.pending.clear();
        speech.judging = false;
    }
    if log.len() <= speech.log_cursor {
        return;
    }
    for ev in &log[speech.log_cursor..] {
        // 荒庄那一条**没有座位**（`End` 事件），所以这一段必须放在 `seat` 判空之前。
        if ev.kind == EventKind::End && ev.reason == Some("荒庄") && !speech.deadwall_seen {
            speech.deadwall_seen = true;
            speech.push_pending("牌墙摸完了，荒庄".to_string(), None, true, now);
            continue;
        }
        let Some(seat) = ev.seat else { continue };
        if let Some(text) = event_line(table, ev, seat) {
            // 报听、胡：局面变了，不等窗口
            let big = matches!(ev.kind, EventKind::Win | EventKind::Declare);
            speech.push_pending(text, Some(seat), big, now);
        }
    }
    speech.log_cursor = log.len();
}

/// 把一条事件写成一句话，喂给判断器（"3 号打出一张六筒"）。
///
/// 写得越具体，判断器越不容易说空话。2026-11-25 实测：胡牌那条只写"有人胡了"，
/// 它反问「谁胡的？」—— 自己不知道还怪别人，得把赢家和点炮的人写进去。
fn event_line(table: &Table, ev: &majiang_core::engine::Event, seat: usize) -> Option<String> {
    use majiang_core::engine::EventKind as K;
    let who = judge_name(seat);
    let other = ev.from.map(judge_name);
    let tile = ev.tile.map(|t| t.name()).unwrap_or("");
    // 出牌要交代"这张生不生"：生张敢打才叫冒险，熟张打出去毫无信息量。
    // 判断器看不见手牌（故意的），但**河里是公开的** —— 不给它，它只能瞎猜。
    let seen = ev
        .tile
        .map(|t| table.game.seen_by()[t.id()].saturating_sub(1))
        .unwrap_or(0);
    let line = match ev.kind {
        K::Discard => {
            if seen == 0 {
                format!("{who}打出一张{tile}（明面上头一回见，生张）")
            } else {
                format!("{who}打出一张{tile}（明面上此前见过 {seen} 张）")
            }
        }
        K::Pong => match other {
            Some(from) => format!("{who}碰了{from}的{tile}"),
            None => format!("{who}碰了{tile}"),
        },
        K::Kong => match other {
            Some(from) => format!("{who}杠了{from}的{tile}"),
            None => format!("{who}杠了{tile}"),
        },
        K::Declare => format!("{who}报听了"),
        K::Win if ev.self_draw => format!("{who}自摸胡了"),
        K::Win => match other {
            Some(from) => format!("{who}胡了{from}打出的{tile}"),
            None => format!("{who}胡了"),
        },
        K::Draw => return None,
        _ => return None,
    };
    Some(line)
}

/// 当前态势，一句话（报听、牌墙、分差）。
fn situation(table: &Table) -> String {
    // 报听是公开信息，**四家都要看**（以前只数 1..4，玩家报了听这里还说"没人报听"）
    let declared: Vec<String> = (0..4)
        .filter(|s| table.game.players[*s].declared)
        .map(|s| judge_name(s).to_string())
        .collect();
    let listen = if declared.is_empty() {
        "没人报听".to_string()
    } else {
        format!("{} 已报听", declared.join("、"))
    };
    let (_, total) = crate::play::scores(table);

    // 副露：**具体牌面**，不是数量。谁在收什么花色、碰的是不是我等的牌，
    // 全在这几个字里；只给"碰1"等于什么都没说。
    let melds: Vec<String> = (0..4)
        .filter_map(|s| {
            let p = &table.game.players[s];
            if p.melds.is_empty() {
                return None;
            }
            let name = judge_name(s);
            let items: Vec<String> = p
                .melds
                .iter()
                .map(|m| match m.kind {
                    MeldKind::Pong => format!("碰{}", m.tile.name()),
                    MeldKind::Kong => format!("杠{}", m.tile.name()),
                    MeldKind::Added => format!("补杠{}", m.tile.name()),
                    // 暗杠牌面不公开：只说"暗杠"，不给牌名
                    MeldKind::Ankong => "暗杠".to_string(),
                })
                .collect();
            Some(format!("{name} {}", items.join("、")))
        })
        .collect();
    let melds_line = if melds.is_empty() {
        "四家都没副露".to_string()
    } else {
        melds.join(" · ")
    };

    // 河里：总数 + 每家"打了哪些花色几张 + 最近三张"。
    // 给全部牌名太长（一局能到 50 张），而"花色分布 + 最近三张"已经能看出
    // 谁在做哪门、谁在收牌 —— 那才是判断"值不值得说"要用的东西。
    let river_total: usize = table.game.players.iter().map(|p| p.discards.len()).sum();
    let river: Vec<String> = (0..4)
        .map(|s| {
            let p = &table.game.players[s];
            let name = judge_name(s);
            if p.discards.is_empty() {
                return format!("{name} 还没打过");
            }
            let (w, t, s_, z) = suit_counts(&p.discards);
            let mut suits = String::new();
            for (n, ch) in [(w, "万"), (t, "筒"), (s_, "条"), (z, "字")] {
                if n > 0 {
                    suits.push_str(&format!("{ch}{n}"));
                }
            }
            let last: Vec<&str> = p
                .discards
                .iter()
                .rev()
                .take(3)
                .rev()
                .map(|x| x.name())
                .collect();
            format!("{name} {suits}｜末 {}", last.join(" "))
        })
        .collect();

    format!(
        "{}；分差 {}（按玩家/老炮/苏苏/陈老师）\n\
         【副露】{melds_line}\n\
         【河里】共 {river_total} 张 · {}",
        listen,
        total
            .iter()
            .map(|s| s.to_string())
            .collect::<Vec<_>>()
            .join("/"),
        river.join(" · ")
    )
}

/// 对 LLM 说话时怎么称呼某个座位。
///
/// 座位 0 在界面上叫"你"（对玩家说的），但在提示词里"你"是**说话的那个人**
/// （【你】苏苏）—— 沿用界面名会让它把"你打出一张南风"读成自己打的。
fn judge_name(seat: usize) -> &'static str {
    if seat == 0 {
        "玩家"
    } else {
        SEAT_NAMES.get(seat).copied().unwrap_or("那家")
    }
}

/// 一组弃牌按花色数一数（万 / 筒 / 条 / 字）。
fn suit_counts(tiles: &[majiang_core::tile::Tile]) -> (usize, usize, usize, usize) {
    let mut c = (0, 0, 0, 0);
    for t in tiles {
        match t.id() / 9 {
            0 => c.0 += 1,
            1 => c.1 += 1,
            2 => c.2 += 1,
            _ => c.3 += 1,
        }
    }
    c
}

fn facts(table: &Table) -> Facts {
    let (_, total) = crate::play::scores(table);
    let circle = ["东圈", "南圈", "西圈", "北圈"][table.game.circle.min(3)];
    Facts {
        round: table.series.round_no + 1,
        circle,
        dealer: table.game.dealer,
        wall: table.game.drawable(),
        seats: std::array::from_fn(|i| SeatFact {
            name: judge_name(i),
            declared: table.game.players[i].declared,
            melds: table.game.players[i].melds.len(),
            score: total[i],
        }),
    }
}

/// 谁来回你这句话：**正在想牌的那家**（用户 2026-11-23 选的）。
///
/// 这是 JS 版的老规矩（`pickReplySeat`）：他正在想牌，被你打断，顺口回一句最自然。
/// 没人在想牌（比如刚结算）就挑报听的那家，再不行老炮。
pub fn reply_seat(table: &Table) -> usize {
    if let Some(p) = &table.game.pending {
        let s = p.acting_seat();
        // 只有老炮/苏苏会接话（陈老师不聊天）
        if s != 0 && s != 3 {
            return s;
        }
    }
    if let Some(s) = (1..3).find(|s| table.game.players[*s].declared) {
        return s;
    }
    1
}

// --- 播放 -------------------------------------------------------------

/// 每帧：判断器的回答 → 合成 → 播；收回来的音频 → 播；3 秒到点 → 掐。
#[allow(clippy::too_many_arguments)]
pub fn tick(
    mut commands: Commands,
    time: Res<Time>,
    mut table: ResMut<Table>,
    mix: Res<Mix>,
    mut lane: Option<ResMut<crate::audio::SpeechLane>>,
    mut speech: ResMut<Speech>,
    mut sources: ResMut<Assets<AudioSource>>,
    mut ambience: Option<ResMut<crate::ambience::Ambience>>,
) {
    let now = time.elapsed_secs() as f64;
    // 第一次睁眼：把桌上**已经发生**的事记成"看过了"，不问。
    if !speech.primed {
        speech.primed = true;
        speech.scene = table.scene;
        speech.log_cursor = table.game.log.len();
    }
    // 换局清台：上一局的话不许漏到新局
    if table.scene != speech.scene {
        speech.scene = table.scene;
        speech.fired.clear();
        speech.playing = None;
        speech.log_cursor = 0;
        speech.deadwall_seen = false;
        speech.judge_lines = 0;
        speech.judge_ask_at = 0.0;
        speech.judge_at = 0.0;
        speech.pending.clear();
        speech.judging = false;
        if let Some(w) = &speech.worker {
            w.bump();
        }
    }
    if crate::tuning::tuning().trace && table.game.log.len() != speech.log_cursor {
        info!(
            "看到 {} 条新事件（游标 {}）",
            table.game.log.len() - speech.log_cursor,
            speech.log_cursor
        );
    }
    confirm(&mut speech, &table, now);
    // 攒够了就送一批给判断器（到窗口 / 到件数 / 有大事件）
    speech.flush_judge(&table, now);

    // 1) 判断器的回答：说要，就交给后台合成
    let verdicts: Vec<Verdict> = match &speech.judge {
        Some(j) => j.rx.lock().unwrap().try_iter().collect(),
        None => Vec::new(),
    };
    for v in verdicts {
        let who = SEAT_NAMES.get(v.seat).copied().unwrap_or("那家");
        // 一批事件在提示词里是编号列表（带换行），日志里压成一行，一行一条
        let event_line = v.event.replace('\n', " / ");
        let on = match (v.on, v.times.len()) {
            (Some(i), n) if n > 1 && i <= n => format!("〔第{i}件〕"),
            _ => String::new(),
        };
        match &v.say {
            Some(t) => {
                info!(
                    "判断[{who}] {on}{} → 说「{t}」（理由：{}）（{:.2}s）",
                    event_line, v.why, v.secs
                );
                let _ = t;
                speech.speak_verdict(&table, &v, now);
            }
            None => {
                // **不说也要打**：用户 2026-11-25 "请在日志中打印 AI 的判断"。
                // 只打"说了"的话，看不到的那一半就成了黑箱。
                info!(
                    "判断[{who}] {on}{} → 不说（理由：{}）（{:.2}s）",
                    event_line, v.why, v.secs
                );
            }
        }
    }

    // 2) 合成好的音频：能播就播
    let mut ready_now: Vec<majiang_talk::Ready> = Vec::new();
    if let Some((ready, at)) = speech.held.take() {
        if now >= at {
            ready_now.push(ready);
        } else {
            speech.held = Some((ready, at));
        }
    }
    while let Some(ready) = speech.worker.as_ref().and_then(|w| w.poll()) {
        ready_now.push(ready);
    }
    for ready in ready_now {
        let id = ready.beat.id;
        let Some(fired) = speech.fired.iter().find(|f| f.beat.id == id) else {
            continue;
        };
        let (event_at, sent_at, judged) = (fired.event_at, fired.sent_at, fired.judged);
        if now - event_at > STALE_SECONDS as f64 {
            if speech.log {
                info!("节拍 {id} 的音频迟到 {:.2}s，过期不说", now - event_at);
            }
            speech.fired.retain(|f| f.beat.id != id);
            continue;
        }
        // 判定句对时间更敏感：它不是"牌局信息"，是"对这一手的反应"。
        if judged && now - event_at > JUDGE_LATE {
            info!(
                "判定句「{}」晚了 {:.2}s（判断 {:.2}s + 合成 {:.2}s），不说了",
                ready.text,
                now - event_at,
                sent_at - event_at,
                now - sent_at
            );
            speech.fired.retain(|f| f.beat.id != id);
            continue;
        }
        // 上一句刚说完、还没到反应时间（或说话通道被念牌音占着）→ 压住
        let mut hold_at = speech.last_line_end + REACT_MIN;
        if let Some(l) = lane.as_deref() {
            hold_at = hold_at.max(l.free_at + 0.05);
        }
        if now < hold_at {
            if speech.log {
                info!(
                    "节拍 {id} 到了，但上一句刚落，压到 {:.2}s 再说",
                    hold_at - now
                );
            }
            if let Some((old, _)) = speech.held.take() {
                info!("（没播）压着的那句被顶掉：{}", old.text);
            }
            speech.held = Some((ready, hold_at));
            continue;
        }
        speech.fired.retain(|f| f.beat.id != id);
        speech.recent.push_back(ready.text.clone());
        while speech.recent.len() > 3 {
            speech.recent.pop_front();
        }
        // **不再挂在 `MJ3D_TALK_LOG` 后面**：判断打了、说没打，日志就断了一半。
        // 用户 2026-11-25："请在日志中打印 AI 的判断"——那"说出来没有"也是判断的一部分。
        info!(
            "说了（{}）：{}（判断 {:.2}s + 合成 {:.2}s = {:.2}s）",
            ready.source.name(),
            ready.text,
            sent_at - event_at,
            now - sent_at,
            now - event_at
        );
        if ready.beat.kind == BeatKind::Reply {
            let name = SEAT_NAMES.get(ready.beat.seat).copied().unwrap_or("他");
            table.toast = Some((format!("{name}：{}", ready.text), 2.6));
        }
        let pcm = majiang_talk::net::to_wav(&ready.pcm);
        let handle = sources.add(AudioSource { bytes: pcm.into() });
        // 超过 3 秒的句子会被 `play` 硬掐 —— 先稍微说快一点（最多快 35%）。
        let base_speed = Persona::of(ready.beat.seat).map(|p| p.speed).unwrap_or(1.0);
        let raw = ready.seconds();
        let need = raw / (majiang_talk::MAX_SECONDS * 0.97);
        let speed = base_speed.max(need.min(base_speed * 1.35));
        let secs = raw / speed.max(0.1);
        play(
            &mut commands,
            &mut speech,
            &mut ambience,
            handle,
            speed,
            mix.talk,
            ready.beat.seat,
            ready.beat.kind.priority(),
            now,
            Some(secs),
            &mut lane,
            Some(&ready.text),
        );
    }

    // 3) 确认过、但过了"该来"的窗还没来音频：收掉，免得越攒越多
    let mut expired: Vec<String> = Vec::new();
    speech.fired.retain(|f| {
        let keep = now - f.event_at <= STALE_SECONDS as f64 + 0.5;
        if !keep && f.judged {
            expired.push(format!("#{}（{:.1}s）", f.beat.id, now - f.event_at));
        }
        keep
    });
    if !expired.is_empty() {
        info!("（没播）等不到音频的判定句：{}", expired.join("、"));
    }

    // 字幕到点自己消失
    if let Some((_, until)) = &speech.subtitle
        && now > *until
    {
        speech.subtitle = None;
    }

    // 4) 3 秒天花板：到点就掐（宁可断，也不能压着下一手）
    if let Some(p) = &speech.playing
        && now >= p.until
    {
        kill(&mut commands, p.entity);
        speech.playing = None;
    }
}

/// 两句话是不是"同一句"（判重复读用）。
///
/// 现场写的句子不会一模一样，但会差一个语气词：`报得倒早` / `报得倒早啊`、
/// `苏苏听牌了` / `苏苏听牌了？`。所以先去掉标点空格，再看是不是互相包含。
fn similar(a: &str, b: &str) -> bool {
    let clean = |s: &str| -> String {
        s.chars()
            .filter(|c| {
                !matches!(
                    c,
                    '，' | '。'
                        | '！'
                        | '？'
                        | '、'
                        | '；'
                        | '：'
                        | ','
                        | '.'
                        | '!'
                        | '?'
                        | ';'
                        | ':'
                        | ' '
                )
            })
            .collect()
    };
    let (x, y) = (clean(a), clean(b));
    if x.is_empty() || y.is_empty() {
        return false;
    }
    if x == y {
        return true;
    }
    // 只对够长的句子做包含判断，否则"听了"会吃掉一切
    x.chars().count().min(y.chars().count()) >= 4 && (x.contains(&y) || y.contains(&x))
}

/// 两句台词之间的最小反应时间（秒）。0.9 是下限（听到→明白）。
const REACT_MIN: f64 = 0.9;

/// 两次问判断器之间至少隔这么久（秒）。
///
/// 判断器只有一条线程、一次 0.8 秒上下；出牌是 1 秒一手，不问间隔的话
/// 队列永远是满的，问到的都是"上半秒那张牌"。
const JUDGE_ASK_GAP: f64 = 0.35;

/// 判断器的回答回来时，那件事最多能过去多久（秒）。
///
/// 用户 2026-11-25："晚 2 秒说问题不大，太晚的不对。"
const VERDICT_FRESH: f64 = 2.2;

/// 判定句从"事情发生"到"能播"最多允许多久（秒）。
///
/// 2026-11-25 调过一次：用户看到「晚了 3.74s」觉得不对，拆开看是
/// **判断 0.82 s + 合成 2.92 s** —— 合成那段是阿里云的抖动，不是判断慢。
/// 3.6 秒会把这种"只是合成慢了一点"的句子丢掉，而它说的还是桌上的事
/// （"老陈你这报得也太早了"，人还报着听），所以放到 4.5。
/// 绝对红线仍是 `STALE_SECONDS`（5 秒）。
const JUDGE_LATE: f64 = 4.5;

// 参数确实多（一句声音要碰音量、座位、优先级、字幕、说话通道……），
// 拆结构体只是把复杂度换个地方，先留着。
#[allow(clippy::too_many_arguments)]
fn play(
    commands: &mut Commands,
    speech: &mut Speech,
    ambience: &mut Option<ResMut<crate::ambience::Ambience>>,
    handle: Handle<AudioSource>,
    speed: f32,
    // 音量：`Mix.talk`（跟牌声/念牌/环境声并列，只有一个源）
    volume: f32,
    seat: usize,
    prio: u8,
    now: f64,
    seconds: Option<f32>,
    lane: &mut Option<ResMut<crate::audio::SpeechLane>>,
    subtitle: Option<&str>,
) {
    // 正在说的时候来了更高优先级的：旧的让位
    if let Some(p) = &speech.playing {
        if prio <= p.prio {
            info!(
                "（没播）上一句还在说，这一句让了：{}",
                subtitle.unwrap_or("")
            );
            return; // 同级或更低：这次不说
        }
        kill(commands, p.entity);
        speech.playing = None;
    }
    let secs = seconds.unwrap_or(2.0);
    let entity = commands
        .spawn((
            AudioPlayer::new(handle),
            PlaybackSettings::DESPAWN
                .with_volume(Volume::Linear(volume))
                .with_speed(speed),
            TalkVoice,
        ))
        .id();
    speech.playing = Some(Playing {
        entity,
        since: now,
        until: now + secs.min(majiang_talk::MAX_SECONDS) as f64,
        prio,
    });
    // 声音什么时候结束 —— "反应间隔"和静默都从它算
    let end = now + secs.min(majiang_talk::MAX_SECONDS) as f64;
    // **这一句真正播完的时刻**
    speech.last_line_end = speech.last_line_end.max(end);
    // 说话通道也占住：念牌音不许跟台词叠在一起（反过来由 `audio` 那边排队）
    if let Some(l) = lane.as_deref_mut() {
        l.claim(end);
    }
    // 字幕：跟声音同起同落（留 0.3 秒余韵，别话说完了字幕立刻消失）
    if let Some(t) = subtitle
        && !t.is_empty()
    {
        let name = crate::play::SEAT_NAMES.get(seat).copied().unwrap_or("他");
        if speech.log {
            info!("字幕：{name}：{t}");
        }
        speech.subtitle = Some((format!("{name}：{t}"), end + 0.3));
    }
    // 环境声让路（跟念牌音同一套接口）
    if let Some(amb) = ambience.as_deref_mut() {
        amb.note_voice((now as f32) + secs.min(3.0));
    }
}

/// 收掉一句声音，**允许它已经不在了**。
///
/// `PlaybackSettings::DESPAWN` 会在播完时把实体收走，我们手里的 `Entity` 就成了悬空引用；
/// 之后再 `despawn` 会报 "Entity despawned"，而且实体号会被回收复用 —— 一不小心
/// 就把别人的实体删了（实测 2026-11-23：掐掉上一句时撞的就是这个）。
fn kill(commands: &mut Commands, entity: Entity) {
    if let Ok(mut cmd) = commands.get_entity(entity) {
        cmd.despawn();
    }
}

/// 正在播的一句。到点由 [`tick`] 掐掉。
#[derive(Component)]
pub struct TalkVoice;

/// 解说说话的时候，念牌音让一让（45%）。反过来念牌音开口时，解说不用管 ——
/// 它是刚起的话，让一半就够了，掐了反而像卡带。
pub fn duck(
    time: Res<Time>,
    speech: Res<Speech>,
    mix: Res<Mix>,
    mut lines: Query<&mut AudioSink, With<VoiceLine>>,
) {
    let now = time.elapsed_secs() as f64;
    let busy = speech.playing.as_ref().is_some_and(|p| now < p.until);
    let target = if busy { 0.45 } else { 1.0 };
    for mut sink in &mut lines {
        let want = Volume::Linear(mix.voice * target);
        if (sink.volume().to_linear() - want.to_linear()).abs() > 0.01 {
            sink.set_volume(want);
        }
    }
}

/// 按住 `V` 说话，松手听成文字。
///
/// 只在按住期间录音（隐私），松手立刻交给后台 ASR —— 主线程不等。
pub fn push_to_talk(
    keys: Res<ButtonInput<KeyCode>>,
    rec: Option<Res<crate::voice_in::Recorder>>,
    speech: ResMut<Speech>,
    mut table: ResMut<Table>,
) {
    if speech.mode == Mode::Off {
        return;
    }
    let Some(rec) = rec else { return };
    let key = KeyCode::KeyV;
    if keys.just_pressed(key) {
        if !rec.ready {
            table.toast = Some(("没有麦克风，按 V 说不了话".into(), 2.0));
            return;
        }
        rec.start();
        table.toast = Some(("听着…".into(), 30.0));
    }
    if keys.just_released(key) {
        match rec.stop() {
            Some(wav) => {
                if let Some(worker) = speech.worker() {
                    worker.listen(wav);
                    table.toast = Some(("听着…".into(), 2.0));
                } else {
                    table.toast = Some(("这一局没有连上网，听不了你说话".into(), 2.0));
                }
            }
            None => table.toast = Some(("太短了，再说一次".into(), 1.5)),
        }
    }
}

/// 识别结果回来了：先把"听到了什么"亮出来（识别错了才看得出来），再让 AI 接。
pub fn poll_heard(mut speech: ResMut<Speech>, mut table: ResMut<Table>, time: Res<Time>) {
    let Some(text) = speech.worker().and_then(|w| w.poll_heard()) else {
        return;
    };
    info!("听到：{text}");
    table.toast = Some((format!("你说：{text}"), 2.4));
    speech.heard(text, &table, time.elapsed_secs() as f64);
}

/// 验收钩子：没有麦克风也要能验这条链。
///
/// - `MJ3D_SAY=老炮你别碰`：直接当"你说的话"灌进去（跳过录音和 ASR）
/// - `MJ3D_ASR_FILE=/tmp/x.wav`：走真的 ASR（验上传格式和识别）
pub fn scripted_say(
    mut done: Local<bool>,
    time: Res<Time>,
    mut speech: ResMut<Speech>,
    mut table: ResMut<Table>,
) {
    if *done || time.elapsed_secs() < 3.0 {
        return;
    }
    if let Ok(text) = std::env::var("MJ3D_SAY") {
        if !text.trim().is_empty() {
            *done = true;
            info!("注入玩家发言：{text}");
            table.toast = Some((format!("你说：{text}"), 2.4));
            speech.heard(text.trim().to_string(), &table, time.elapsed_secs() as f64);
        }
    } else if let Ok(path) = std::env::var("MJ3D_ASR_FILE") {
        *done = true;
        match std::fs::read(&path) {
            Ok(wav) => {
                info!("用文件验 ASR：{path}（{} 字节）", wav.len());
                if let Some(worker) = speech.worker() {
                    worker.listen(wav);
                }
            }
            Err(err) => warn!("读不了 {path}：{err}"),
        }
    }
}

/// 设置文件里改了几行，重开一局不需要重启就能生效。
pub fn sync_settings(
    prefs: Res<crate::driver::Prefs>,
    mut speech: ResMut<Speech>,
    mut last: Local<Settings>,
) {
    if prefs.0 == *last {
        return;
    }
    *last = prefs.0;
    info!(
        "设置同步：说话={} 字幕={:?} 密度={:?}",
        prefs.0.talk.map(|m| m.name()).unwrap_or("默认"),
        prefs.0.subtitles,
        prefs.0.talk_density
    );
    speech.apply(&prefs.0);
}

/// API key：`DEEPSEEK_API_KEY` 优先，其次 `~/.config/majiang-3d/deepseek.key`。
///
/// 不写进 `settings.conf`：那个文件是明文的、还会被"恢复默认设置"重写。
pub fn key() -> Option<String> {
    if let Ok(k) = std::env::var("DEEPSEEK_API_KEY") {
        let k = k.trim().to_string();
        if !k.is_empty() {
            return Some(k);
        }
    }
    let path = crate::settings::path()?.parent()?.join("deepseek.key");
    let raw = std::fs::read_to_string(path).ok()?;
    let k = raw.trim().to_string();
    (!k.is_empty()).then_some(k)
}

/// 阿里云的 key：环境变量优先，其次 `~/.config/majiang-3d/dashscope.key`。
pub fn dashscope_key() -> Option<String> {
    if let Ok(k) = std::env::var("DASHSCOPE_API_KEY") {
        let k = k.trim().to_string();
        if !k.is_empty() {
            return Some(k);
        }
    }
    let path = crate::settings::path()?.parent()?.join("dashscope.key");
    let raw = std::fs::read_to_string(path).ok()?;
    let k = raw.trim().to_string();
    (!k.is_empty()).then_some(k)
}

fn cache_dir() -> Option<std::path::PathBuf> {
    crate::paths::data().map(|d| d.join("talk"))
}

/// 有 key 吗（设置页那行「联网」要用它决定能不能选）。
pub fn has_key() -> bool {
    key().is_some() && dashscope_key().is_some()
}

#[cfg(test)]
mod tests {
    use super::*;
    use majiang_talk::persona::SEATS;

    fn table() -> Table {
        use majiang_core::engine::{Game, SeatSpec};
        use majiang_core::rules::Rules;
        let seats: Vec<SeatSpec> = ["你", "老炮", "苏苏", "老陈"]
            .iter()
            .map(|n| SeatSpec::new(*n))
            .collect();
        let mut game = Game::new(Rules::koudian(), 7, seats, 0);
        game.start();
        Table::new(game, false, false)
    }

    /// 造一条"判断器说的"结果（测试用）。
    fn verdict(seat: usize, text: &str, at: f64, asked_at: f64, _big: bool) -> Verdict {
        Verdict {
            seat,
            event: text.to_string(),
            times: vec![at],
            asked_at,
            on: Some(1),
            at,
            say: Some(text.to_string()),
            why: String::new(),
            secs: 0.0,
        }
    }

    fn pitched(mode: Mode) -> Speech {
        let mut s = Speech::new(&Settings::default());
        s.mode = mode;
        s
    }

    /// 接话的人先挑正在想牌的那家（JS 版的老规矩）。
    #[test]
    fn 接话的人先挑正在想牌的() {
        let mut t = table();
        t.game.pending = Some(majiang_core::engine::Pending::Turn {
            seat: 2,
            drawn: Some(majiang_core::tile::Tile::new(0)),
            after_pong: false,
            after_kong: false,
            options: Default::default(),
        });
        assert_eq!(reply_seat(&t), 2);
        // 陈老师不聊天：正在想牌也不接
        t.game.pending = Some(majiang_core::engine::Pending::Turn {
            seat: 3,
            drawn: Some(majiang_core::tile::Tile::new(0)),
            after_pong: false,
            after_kong: false,
            options: Default::default(),
        });
        assert_eq!(reply_seat(&t), 1);
    }

    /// 判定说了一句：新鲜就合成，过期就不说。
    #[test]
    fn 判定太晚就不说() {
        use majiang_talk::cache::Cache;
        use majiang_talk::net::Fake;
        let t = table();
        let mut s = pitched(Mode::Live);
        s.worker = Some(majiang_talk::Talk::spawn(
            std::sync::Arc::new(Fake::ok("用不上")),
            Cache::new(None),
        ));

        // 判断器想了太久（超过 VERDICT_FRESH）：不说
        s.speak_verdict(
            &t,
            &verdict(1, "这话说晚了", 10.0, 10.0, false),
            10.0 + VERDICT_FRESH + 0.1,
        );
        assert!(s.fired.is_empty());
        assert_eq!(s.judge_lines, 0);

        // 新鲜：说，并且占掉一句额度
        s.speak_verdict(&t, &verdict(1, "这手牌够狠", 20.0, 20.0, false), 20.5);
        assert_eq!(s.fired.len(), 1);
        assert_eq!(s.judge_lines, 1);
    }

    /// 判定句不许复读：现场写出来的句子也会撞（"报得倒早"说两遍）。
    #[test]
    fn 判定句不复读() {
        use majiang_talk::cache::Cache;
        use majiang_talk::net::Fake;
        let t = table();
        let mut s = pitched(Mode::Live);
        s.density = Density::High;
        s.worker = Some(majiang_talk::Talk::spawn(
            std::sync::Arc::new(Fake::ok("用不上")),
            Cache::new(None),
        ));
        s.recent.push_back("报得倒早".to_string());
        s.speak_verdict(&t, &verdict(1, "报得倒早啊。", 100.0, 100.0, false), 100.2);
        assert_eq!(s.judge_lines, 1, "实验期不拦复读，只记账");
        // 同一句再来一次也照说（只多打一行"本来会拦下"）—— 这一版就是要看
        // 提示词自己管不管得住重复
        s.fired.clear();
        s.speak_verdict(&t, &verdict(1, "报得倒早啊。", 105.0, 105.0, false), 105.2);
        assert_eq!(s.judge_lines, 2);
    }

    /// 说话=关：不问判断器，也不播任何一句。
    #[test]
    fn 关了就一句不说() {
        let mut s = pitched(Mode::Off);
        assert!(s.judge_holdoff(100.0).is_some(), "关着就不该问");
        let t = table();
        s.speak_verdict(
            &t,
            &verdict(1, "这手牌打得糙", 100.0, 100.0, false),
            100.0 + 0.2,
        );
        assert_eq!(s.judge_lines, 0);
        assert!(s.fired.is_empty());
    }

    /// 攒够了才冲：到窗口 / 到件数 / 有大事件。冲出去的事件从缓冲里出队。
    #[test]
    fn 批到窗口或到件数或大事件就冲() {
        let mut s = pitched(Mode::Live);
        s.push_pending("一件事".into(), None, false, 10.0);
        assert!(!s.batch_due(10.0), "刚进来，窗口没到");
        assert!(!s.batch_due(11.0), "才 1.0 秒，窗口 1.2 秒");
        assert!(s.batch_due(11.3), "过了窗口就该冲");

        // 大事件不等窗口
        let mut s = pitched(Mode::Live);
        s.push_pending("有人胡了".into(), None, true, 10.0);
        assert!(s.batch_due(10.0), "胡牌不等窗口");

        // 攒满 BATCH_MAX 件也冲
        let mut s = pitched(Mode::Live);
        for i in 0..BATCH_MAX {
            s.push_pending(format!("第{i}件"), None, false, 10.0);
        }
        assert!(s.batch_due(10.1), "攒满了就该冲");
    }

    /// 多件事件带编号，单件不带 —— 提示词里就靠编号让它 `on`。
    #[test]
    fn 批文本带编号() {
        let mut s = pitched(Mode::Live);
        s.push_pending("你碰了老炮的三万".into(), None, false, 10.0);
        s.push_pending("你打出一张六筒".into(), None, false, 10.5);
        let (text, times, big, _) = s.take_batch();
        assert!(text.contains("① 你碰了老炮的三万"), "{text}");
        assert!(text.contains("② 你打出一张六筒"), "{text}");
        assert_eq!(times, vec![10.0, 10.5]);
        assert!(!big);
        assert!(s.pending.is_empty(), "冲完就清空");

        let mut s = pitched(Mode::Live);
        s.push_pending("苏苏打出一张四万".into(), None, false, 10.0);
        let (text, ..) = s.take_batch();
        assert_eq!(text, "苏苏打出一张四万", "一件不加编号");
    }

    /// **冲不出去的事件要留在缓冲里**，不是丢。用户："变化连续无丢失"。
    #[test]
    fn 冲不出去就留着() {
        let t = table();
        let mut s = pitched(Mode::Live);
        s.push_pending("苏苏打出一张四万".into(), None, false, 10.0);
        s.flush_judge(&t, 12.0);
        assert_eq!(s.pending.len(), 1, "没有判断器，事件该留在缓冲里");
        assert_eq!(s.log_cursor, 0);
    }

    /// **开局那一帧不许把历史事件当新闻**。
    ///
    /// 2026-11-25 用户："一打开游戏就出一堆日志" —— 菜单里 `Table` 还留着上一局
    /// 的日志，新建的 `Speech` 游标是 0，第一帧 29 条旧事件一起涌进判断器。
    #[test]
    fn 开局不重放历史事件() {
        use bevy::ecs::system::RunSystemOnce;

        let mut t = table();
        // 桌上已有的历史（上一局打过的牌）
        for seat in 0..4 {
            t.game.log.push(majiang_core::engine::Event {
                kind: majiang_core::engine::EventKind::Discard,
                seat: Some(seat),
                tile: Some(majiang_core::tile::Tile::new(seat as u8)),
                self_draw: false,
                replacement: false,
                kong_kind: None,
                from: None,
                reason: None,
            });
        }
        let n = t.game.log.len();

        let mut world = World::new();
        world.insert_resource(Time::<()>::default());
        world.insert_resource(t);
        world.insert_resource(Mix::default());
        world.insert_resource(Assets::<AudioSource>::default());
        world.insert_resource(pitched(Mode::Live));
        world.run_system_once(tick).unwrap();

        let speech = world.resource::<Speech>();
        assert_eq!(speech.log_cursor, n, "历史事件要当场记成\"看过了\"");
        assert_eq!(speech.judge_ask_at, 0.0, "一条都不许问");
        assert!(speech.fired.is_empty());
    }

    /// **说不了的时候不问** —— 日志里「判断 → 说」必须等于「说了」。
    ///
    /// 2026-11-25 用户实测：连着八句「判断…→ 说」，只听到一两句。
    /// 根因是门槛在"判断之后"：它判断了，我们在门口把判断扔掉。
    ///
    /// 现在只留两条：没有说话渠道、问题还在判断器那里。
    #[test]
    fn 说不了的时候不问了() {
        let mut s = pitched(Mode::Live);
        // 没有判断器：不问，事件留在缓冲里
        assert!(s.judge_holdoff(100.0).is_some(), "没渠道不问");
        s.judge = Some(Judge::stub());
        assert!(s.judge_holdoff(100.0).is_none(), "有渠道、没在忙就该问");

        // 问题还在判断器那里：等它回来
        s.judging = true;
        s.judge_ask_at = 100.0;
        assert!(s.judge_holdoff(100.5).is_some(), "一次只问一件");
        // 判断线程卡死超过 8 秒：放行，别把整局堵死
        assert!(s.judge_holdoff(109.0).is_none(), "卡太久要放行");

        // 说话=关：不问
        let s = pitched(Mode::Off);
        assert!(s.judge_holdoff(100.0).is_some());
    }

    /// **这条是整件事的底线**：解说说话不许拖慢牌局。
    ///
    /// `AudioClock.until` 是"下一家什么时候能动手"的唯一依据（`driver` 和
    /// `audio::draw_wait` 都读它）。解说一旦往里加时间，牌局就会一等三秒。
    #[test]
    fn 牌局不等解说() {
        use bevy::ecs::system::RunSystemOnce;
        use majiang_talk::cache::Cache;
        use majiang_talk::net::Fake;

        let mut world = World::new();
        world.insert_resource(Time::<()>::default());
        world.insert_resource(table());
        world.insert_resource(Mix::default());
        world.insert_resource(Assets::<AudioSource>::default());
        world.insert_resource(crate::audio::AudioClock::default());
        // 先造好一句"判定器说要说"的话，让后台真合成出音频
        {
            let mut speech = pitched(Mode::Live);
            speech.scene = world.resource::<Table>().scene;
            speech.worker = Some(majiang_talk::Talk::spawn(
                std::sync::Arc::new(Fake::ok("要")),
                Cache::new(None),
            ));
            let t = table();
            // 把"上一句刚说完"推到很久以前：测试里的 `Time` 不走，反应间隔会一直压着
            speech.last_line_end = -5.0;
            speech.speak_verdict(&t, &verdict(1, "这张我要了", 0.0, 0.0, false), 0.0);
            world.insert_resource(speech);
        }
        // 等合成（Fake 是立即返回的）
        for _ in 0..200 {
            world.run_system_once(tick).unwrap();
            if world.query::<&TalkVoice>().iter(&world).count() > 0 {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let clock = world.resource::<crate::audio::AudioClock>();
        assert_eq!(clock.until, 0.0, "解说的声音不许进音频时钟");
        assert_eq!(
            world.query::<&TalkVoice>().iter(&world).count(),
            1,
            "该有一句在说"
        );
    }

    /// **台词库和音频必须对得上**：删了台词没删文件，这条会红。
    #[test]
    fn 台词都有音频() {
        use crate::talk_manifest::TAKES;
        for persona in SEATS {
            for (key, lines) in persona.lines {
                for (i, _) in lines.iter().enumerate() {
                    let want = format!("{}-{}-{}.ogg", persona.seat, key, i);
                    assert!(
                        TAKES.iter().any(|t| t.file.ends_with(&want)),
                        "缺音频 {want}"
                    );
                }
            }
        }
    }
}
