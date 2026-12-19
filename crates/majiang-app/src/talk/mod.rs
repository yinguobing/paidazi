//! 牌搭子说话：看局势写一句，念出来。
//!
//! 这个模块只做"接线"：值不值得说、说什么、怎么念，都在 `majiang-talk`
//! 那个 crate 里（它不依赖 Bevy，能不起窗口就跑测试）。这里负责三件事：
//!
//! 1. **不等**。主线程每帧只 `try_recv` 一次；判断、写词、合成都在后台线程里。
//!    解说的音频**不进 `AudioClock`** —— 那是"下一家什么时候能动手"的唯一依据。
//! 2. **让路**。念牌音是玩法，解说只是气氛：解说说话时念牌音压到 45%。
//! 3. **会说也会闭嘴**。判断器说"不值得"就不说；`T` 键闭嘴。
//!    2026-11-25 调试期去掉了"3 秒天花板"和变速变调：长句就慢慢念完。
//!
//! 2026-11-25 的结构（用户定的）：
//!
//! - **每个 AI 玩家一份对话**，各自有自己的 system（人设 + 这一桌的规矩）
//! - 牌桌现状用 `user + name="牌桌"` 提供：牌墙、报听、副露、牌河、
//!   **自己的手牌**、触发事件
//! - 它自己的每一轮回答（含 `{"say":""}` 的沉默）都原样进历史 ——
//!   换一次请求就是真多轮，而不是把"最近说过"拼成文字
//! - `MJ3D_TALK_SEAT` 决定谁说话：`1`/`2`/`3` 一个座位，`all` 三家都开。
//!   每家一份对话、一条判断线程（并排，不排队），
//!   说出口的话会作为 `user` 消息进另外两家的历史 —— 他们听得见，才能接话
//!
//! 念牌音（碰/杠/胡/报听）不归这里管 —— 它们是规则驱动的，见 `audio.rs`。

use std::collections::VecDeque;

use bevy::audio::{AudioSink, PlaybackSettings, Volume};
mod keys;
mod playback;
mod prompt;
mod queue;

pub(crate) use keys::*;
pub(crate) use playback::*;
pub(crate) use prompt::*;
pub(crate) use queue::*;

use bevy::prelude::*;

use majiang_core::meld::MeldKind;
use majiang_core::tile::Tile;
use majiang_talk::beat::{Beat, BeatKind};
use majiang_talk::judge::Stage;
use majiang_talk::persona::Persona;
use majiang_talk::prompt::{Facts, SeatFact, Turn};
use majiang_talk::worker::{Job, Talk};
use majiang_talk::{Density, Mode, STALE_SECONDS};

use crate::audio::{Mix, VoiceLine};
use crate::play::{SEAT_NAMES, Table};
use crate::settings::Settings;

/// 判断器回来的结果。
struct Verdict {
    /// 这一问的编号（问 = 答 = 播，同一个号，日志里能对上）
    id: u32,
    /// 这是第几"局"的问。换局时 `Speech.epoch + 1`，回来的旧答案直接丢。
    ///
    /// 2026-11-26 检视 P0-2：换局只清了本地队列，**判定线程里正在飞的请求
    /// 取消不了**。上一局【结算】的回答若在换局后回来，会写进新局历史、
    /// 占合成位、甚至把新局开场白挤过期 —— 用户听到的是上局的复盘，
    /// 而新局第一句没了。设计上"接着上一局说"是靠【开局】里的【上一局】字段，
    /// 不是让旧请求漏进来。
    epoch: u32,
    seat: usize,
    /// 这一问属于哪个阶段（【结算】那一问允许三家都说，见 `settle_queue`）
    stage: Stage,
    /// 这一问看到的牌桌快照（跟 assistant 那条配对进历史）
    user_text: String,
    /// 事件发生的时刻
    at: f64,
    /// 问出去的时该
    asked_at: f64,
    /// 模型原始回答（原样喂回历史）
    raw: String,
    say: Option<String>,
    why: String,
    /// 模型这一轮写了多少字（裁剪之前；提示词里不写字数上限了，量倾向用）
    chars: usize,
    secs: f64,
}

/// 交给判断线程的一问：（编号、代次、座位、阶段、事件、给模型看的牌桌、时刻、对话）。
type JudgeJob = (
    u32,
    u32,
    usize,
    Stage,
    String,
    String,
    f64,
    majiang_talk::Messages,
);

/// 判断器：一条线程，一次一问。
pub struct Judge {
    tx: std::sync::mpsc::SyncSender<JudgeJob>,
    /// `mpsc::Receiver` 不是 `Sync`，装在 `Mutex` 里才能放进 Bevy 资源
    rx: std::sync::Mutex<std::sync::mpsc::Receiver<Verdict>>,
}

/// 判断器排队深度：一次只排一个。
const JUDGE_DEPTH: usize = 1;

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

impl Judge {
    /// `health`：这条线程把"最近一次请求成没成"写进去（`true` = 成）。
    /// 判定器不进 `TalkStats`，右上角那枚气泡只能靠这个。
    fn spawn(key: String, health: std::sync::Arc<std::sync::atomic::AtomicBool>) -> Self {
        // `MJ3D_TALK_DUMP=1`：把真正发出去的对话原样打到 stderr（调试用）。
        let dump = crate::tuning::env_string("MJ3D_TALK_DUMP") == "1";
        let (tx, jobs) = std::sync::mpsc::sync_channel::<JudgeJob>(JUDGE_DEPTH);
        let (back, rx) = std::sync::mpsc::channel();
        std::thread::Builder::new()
            .name("talk-judge".into())
            .spawn(move || {
                use majiang_talk::Transport as _;
                let http = majiang_talk::Http::new(key);
                while let Ok((id, epoch, seat, stage, event, user_text, at, msgs)) = jobs.recv() {
                    if dump {
                        use std::io::Write as _;
                        let mut err = std::io::stderr().lock();
                        let _ = writeln!(
                            err,
                            "\n===== 问 #{id}（{event}）=====\n-- system --\n{}\n\
                             -- turns（{} 条）--\n{}\n===== 结束 =====",
                            msgs.system,
                            msgs.turns.len(),
                            msgs.turns
                                .iter()
                                .map(|t| format!(
                                    "[{}{}] {}",
                                    t.role.key(),
                                    t.name.as_ref().map(|n| format!(":{n}")).unwrap_or_default(),
                                    t.content
                                ))
                                .collect::<Vec<_>>()
                                .join("\n")
                        );
                    }
                    let sent = std::time::Instant::now();
                    let (raw, judged) = match http.chat(&msgs) {
                        Ok(raw) => {
                            health.store(true, std::sync::atomic::Ordering::Relaxed);
                            let judged = majiang_talk::judge::parse(&raw);
                            (raw, judged)
                        }
                        Err(e) => {
                            info!("答 #{id}  出错了：{e}");
                            health.store(false, std::sync::atomic::Ordering::Relaxed);
                            (String::new(), majiang_talk::judge::Judged::default())
                        }
                    };
                    // 解析失败/空回答：把原文留下来。不然"答得飞快、理由还是空的"
                    // 这种行只能猜 —— 是它真没说，还是 JSON 被 max_tokens 切断了。
                    if judged.say.is_none() && judged.why.is_empty() && !raw.trim().is_empty() {
                        let peek: String =
                            raw.trim().replace('\n', " ").chars().take(120).collect();
                        info!("原文 #{id}  {peek}");
                    }
                    let verdict = Verdict {
                        id,
                        epoch,
                        seat,
                        stage,
                        user_text,
                        at,
                        asked_at: at,
                        raw,
                        say: judged.say,
                        why: judged.why,
                        chars: judged.chars,
                        secs: sent.elapsed().as_secs_f64(),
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

/// 说话的整套状态。
#[derive(Resource)]
pub struct Speech {
    pub mode: Mode,
    pub density: Density,
    /// 联网那一层
    worker: Option<Talk>,
    /// 判断器：一个座位一条线程。三家同时问，谁也不排在谁后面（排队就全过期了）
    judges: [Option<Judge>; 4],
    /// 最近播出去的几句（只用来记"本来会拦下重复句"）
    recent: VecDeque<String>,
    next_id: u32,
    fired: Vec<Fired>,
    playing: Option<Playing>,
    /// 局的代次：换局 +1。判定请求带着它出去，回来时对不上就丢。
    epoch: u32,
    /// DeepSeek 那一路最近一次成没成（判定线程写、主线程读）。
    ///
    /// 判定器走的是自己那几条线程（`judges`），结果不进 `TalkStats`，
    /// 所以右上角气泡的亮暗得在这里单独记。
    llm_ok: std::sync::Arc<std::sync::atomic::AtomicBool>,
    /// 场景代次：换了局就清台
    scene: u32,
    /// 第一次看到世界了吗（开局不许把历史事件当新闻）
    primed: bool,
    log_cursor: usize,
    /// `MJ3D_TALK_LOG=1`
    log: bool,
    /// 这一局的开局消息发过没有（一局一条，就是历史的第一条）—— 按座位记
    opening_pending: [bool; 4],
    /// 这一局的结算消息问过没有（一局一条，在最后）—— 按座位记
    settled: [bool; 4],
    /// 上一局怎么收的场（下一局【开局】要说给它们听）
    last_round: String,
    /// 上一次发给这个座位的副露数（变了才在下一步消息里补一句）
    ///
    /// 每个座位各算各的：A 看见 B 碰牌该知道，但 A 自己的历史里"说过没有"是独立的。
    seen_melds: [[usize; 4]; 4],
    /// 上一次发给这个座位的报听状态（同上）
    seen_declared: [[bool; 4]; 4],
    /// 上一句真正播完的时刻
    last_line_end: f64,
    /// 音频回来了、但要等反应间隔：先压着
    held: Option<(majiang_talk::Ready, f64)>,
    /// 上一次问这个座位的判断器的时刻
    judge_ask_at: [f64; 4],
    /// 这一局已经说了几句
    judge_lines: u32,
    /// 每个座位自己的对话历史
    histories: [Vec<Turn>; 4],
    /// 这一局哪几个座位会说话。
    ///
    /// `MJ3D_TALK_SEAT`：`1`/`2`/`3` 只开一个（调试某个角色用）、`all` 或不设 = 三家。
    /// 2026-11-26 用户："我打了一局，只有苏苏在说话。" —— 默认只开了 2，三家才是常态。
    talking: Vec<usize>,
    /// 这个座位有一个问题已经在判断器那里了
    judging: [bool; 4],
    /// 结算时排队等着播的句子：一句还没说完，下一句先放着
    pending: VecDeque<Pending>,
    /// 屏幕下方的字幕：`(谁：台词, 到什么时候)`
    pub subtitle: Option<(String, f64)>,
    /// 字幕开着吗（设置页可关）。开着时不再往左上角的状态牌上打同一句。
    ///
    /// 用户 2026-11-27："有时候字幕会同时在画面左上角出现。"
    /// 原因是台词除了字幕条，还顺手写进了 `table.toast`（左上角那块临时状态牌）。
    pub subtitles: bool,
}

impl Speech {
    /// 右上角两枚图标的状态：`(台词, 语音)`，true = 亮（正常工作）。
    ///
    /// 依据 worker 里那四个序号（谁大谁更新）：失败过、后来又成功，就算好的。
    /// 没有 worker（没配 key / 静音模式）两枚都暗。
    ///
    /// 用户 2026-11-26："用话语气泡代表 DeepSeek API，声波条代表百炼 API"，
    /// "不要加斜杠，直接用亮暗和悬停文字来表示功能是否正常"。
    pub fn health(&self) -> (bool, bool) {
        let Some(worker) = &self.worker else {
            return (false, false);
        };
        let stats = worker.stats();
        let tts = stats.tts_state.load(std::sync::atomic::Ordering::Relaxed) != 2;
        (self.llm_ok.load(std::sync::atomic::Ordering::Relaxed), tts)
    }
    pub fn new(prefs: &Settings) -> Self {
        let mut mode = prefs
            .talk
            .or_else(|| Mode::parse(&crate::tuning::env_string("MJ3D_TALK")))
            .unwrap_or_default();
        let density = prefs
            .talk_density
            .or_else(|| Density::parse(&crate::tuning::env_string("MJ3D_TALK_DENSITY")))
            .unwrap_or_default();
        let llm_key = key();
        let tts_key = dashscope_key();
        // HarmonyOS first cut: keep the AI talk channel off.
        if cfg!(target_env = "ohos") {
            mode = Mode::Off;
        }
        if mode == Mode::Live && (llm_key.is_none() || tts_key.is_none()) {
            let missing = [
                (
                    llm_key.is_none(),
                    "DeepSeek → ~/.config/paidazi/deepseek.key",
                ),
                (
                    tts_key.is_none(),
                    "阿里云 → ~/.config/paidazi/dashscope.key",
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
        // 单元测试里不建网络线程（`key()` 读的是真人机器上的 key 文件）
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
        // `MJ3D_TALK_SEAT`：`1`/`2`/`3` 只开一个（调试单个角色），其余一律三家
        let seat_env = crate::tuning::env_string("MJ3D_TALK_SEAT");
        let single = seat_env
            .parse::<usize>()
            .ok()
            .filter(|s| (1..4).contains(s));
        let talking: Vec<usize> = match single {
            Some(s) => vec![s],
            None => vec![1, 2, 3],
        };
        // 每个座位一条判断线程：三家同时问，谁也不排谁的队
        let llm_ok = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
        let judges: [Option<Judge>; 4] = std::array::from_fn(|seat| {
            if live && talking.contains(&seat) {
                let health = llm_ok.clone();
                llm_key.clone().map(|key| Judge::spawn(key, health))
            } else {
                None
            }
        });
        let how = if worker.is_some() {
            "联网（判定器写词 + TTS 念）"
        } else {
            "不说话"
        };
        let who = talking
            .iter()
            .filter_map(|s| SEAT_NAMES.get(*s).copied())
            .collect::<Vec<_>>()
            .join("、");
        info!(
            "牌搭子    说话：{} · {how} · 密度 {}",
            if who.is_empty() { "谁都不说" } else { &who },
            density.name(),
        );
        Speech {
            mode,
            density,
            worker,
            judges,
            epoch: 0,
            llm_ok,
            recent: VecDeque::new(),
            next_id: 1,
            fired: Vec::new(),
            playing: None,
            scene: 0,
            primed: false,
            log_cursor: 0,
            log: crate::tuning::env_string("MJ3D_TALK_LOG") == "1",
            opening_pending: [false; 4],
            settled: [false; 4],
            last_round: "无，本将第一局".to_string(),
            seen_melds: [[0; 4]; 4],
            seen_declared: [[false; 4]; 4],
            last_line_end: 0.0,
            held: None,
            judge_ask_at: [0.0; 4],
            judge_lines: 0,
            histories: std::array::from_fn(|_| Vec::new()),
            talking,
            judging: [false; 4],
            pending: VecDeque::new(),
            // `MJ3D_SUB_TEST` 的值就是字幕原文（不设 = 不显示）：验排版用
            subtitles: true,
            subtitle: std::env::var("MJ3D_SUB_TEST")
                .ok()
                .filter(|t| !t.is_empty())
                .map(|t| (t, f64::MAX)),
        }
    }

    /// 换了一局：把这一局的账全清了。
    ///
    /// 2026-11-25 用户："每一局结束后，上一局的 message 要清空。所以给 LLM 的请求
    /// 有上限，不会无限膨胀。" 所以历史一局一清，新的一局从【开局】重新起步 ——
    /// 一整局的 60~70 条就是天花板，打得再久也不会撞上下文。
    fn restart(&mut self) {
        self.epoch += 1;
        self.fired.clear();
        self.playing = None;
        self.log_cursor = 0;
        self.opening_pending = [true; 4];
        self.settled = [false; 4];
        self.seen_melds = [[0; 4]; 4];
        self.seen_declared = [[false; 4]; 4];
        self.judge_lines = 0;
        self.judge_ask_at = [0.0; 4];
        self.histories = std::array::from_fn(|_| Vec::new());
        self.judging = [false; 4];
        self.pending.clear();
        // 上一局压着的、播完的记账也清掉：否则新局开头沿用旧局的留白与"刚说过"
        self.held = None;
        self.recent.clear();
        self.last_line_end = 0.0;
    }

    /// 这条回答还算不算这一局的。
    ///
    /// 换局时 `epoch + 1`；判定线程里正在飞的那一问带的是旧代次，
    /// 回来必须丢掉（2026-11-26 检视 P0-2）。
    fn accepts(&self, v: &Verdict) -> bool {
        v.epoch == self.epoch
    }

    /// 现在不能问判断器的原因（`None` = 可以问）。
    ///
    /// 只有物理原因：说话=关 / 没有说话渠道 / 上一个问题还在飞。
    fn judge_holdoff(&self, seat: usize, at: f64) -> Option<&'static str> {
        if self.mode == Mode::Off {
            return Some("说话=关");
        }
        if self.judges[seat].is_none() {
            return Some("没有说话渠道");
        }
        // 这个座位一次只问一件；判断线程卡死超过 8 秒就放行，别把整局堵死
        if self.judging[seat] && at - self.judge_ask_at[seat] < 8.0 {
            return Some("判断器在忙");
        }
        None
    }

    /// 有几句判定还在合成 / 还没播（TTS 一条通道，排队不超过 2 句）。
    fn synthesizing(&self) -> usize {
        self.fired.iter().filter(|f| f.judged).count()
    }

    /// 把一件事交给**一个座位**的判断器。
    ///
    /// `stage` 决定这一问给什么消息：一局一条的【开局】/【结算】，或者行牌中的一步。
    fn ask_one(&mut self, table: &Table, seat: usize, stage: Stage, event: &str, at: f64) -> bool {
        let line = event.replace('\n', " / ");
        // 有人正在说：桌上只有一张嘴，行牌事件先不问了（结算那一下除外）。
        // 用户 2026-11-26："LLM 现在倾向每牌必评，需要限制。"
        if matches!(stage, Stage::Step) && self.playing.as_ref().is_some_and(|p| at < p.until) {
            return false;
        }
        if let Some(why) = self.judge_holdoff(seat, at) {
            // 【开局】和【结算】问不出去就下一帧再来，它们不会丢；只有行牌中的事件
            // 是真的"这一句没了"，才值得记一行。否则结算那一秒能刷六十行"跳"。
            if self.mode != Mode::Off && matches!(stage, Stage::Step) {
                info!("跳      {}  {line} · {why}", judge_name(seat));
            }
            return false;
        }
        let Some(persona) = Persona::of(seat) else {
            return false;
        };
        let Some(j) = &self.judges[seat] else {
            return false;
        };
        if matches!(stage, Stage::Settle) {
            self.last_round = last_round_text(table);
        }
        // 增量：这一步之前没发出去的变化（被跳过的碰/杠/报听）在这里补上，
        // 免得模型对不上账。问不成之前不许记账 —— 否则变化就丢了。
        let (also, melds, declared) = match stage {
            Stage::Step => {
                let (text, m, d) = self.catch_up(table, seat);
                (text, m, d)
            }
            Stage::Opening | Stage::Settle => (
                String::new(),
                self.seen_melds[seat],
                self.seen_declared[seat],
            ),
        };
        let rules = format!(
            "{}\n{}",
            majiang_talk::judge::rules_text(&table.game.rules),
            majiang_talk::judge::density_text(self.density)
        );
        let user = match stage {
            Stage::Opening => opening(table, seat, &self.last_round),
            Stage::Step => step(table, seat, event, &also),
            Stage::Settle => settle(table, seat),
        };
        let who = majiang_talk::judge::Who::new(
            crate::player::name(),
            crate::player::surname(),
            crate::player::given(),
        );
        let msgs =
            majiang_talk::judge::build(&persona, &who, user.clone(), &rules, &self.histories[seat]);
        // 编号：问 = 答 = 播，同一个号。日志里靠它对起来。
        let id = self.next_id;
        // 先把结果算出来：`j` 是从 `self.judges` 借的，处理 Disconnected 时要
        // 改 `self.judges[seat]`（2026-11-26 检视 P1-5）
        let sent = j.tx.try_send((
            id,
            self.epoch,
            seat,
            stage,
            event.to_string(),
            user,
            at,
            msgs,
        ));
        match sent {
            Ok(()) => {
                self.next_id += 1;
                self.judge_ask_at[seat] = at;
                self.judging[seat] = true;
                self.seen_melds[seat] = melds;
                self.seen_declared[seat] = declared;
                info!("问 #{id}  {line}  → {}", judge_name(seat));
                true
            }
            Err(std::sync::mpsc::TrySendError::Full(_)) => {
                if crate::tuning::tuning().trace {
                    info!("跳      {}  {line} · 判断器在忙", judge_name(seat));
                }
                false
            }
            Err(std::sync::mpsc::TrySendError::Disconnected(_)) => {
                // 线程死了就**彻底降级**：把这条渠道摘掉，`judge_holdoff` 之后
                // 会按"没渠道"直接短路，不再每帧 warn 一遍；气泡也变暗。
                // 以前只 warn，`judging` 不清、渠道还在，结果是整局每帧刷日志、
                // 这个座位的行牌句永久问不出去（2026-11-26 检视 P1-5）。
                self.judges[seat] = None;
                self.judging[seat] = false;
                self.llm_ok
                    .store(false, std::sync::atomic::Ordering::Relaxed);
                warn!("判断线程没了：{} 这一局不再说话", judge_name(seat));
                false
            }
        }
    }

    /// 把一件事交给**桌上所有会说话的人**。
    ///
    /// 三家各问各的：每家有自己的一份对话（system 是人设，历史是自己的），
    /// 所以同一件事在他们眼里不一样 —— 苏苏看的是自己的手牌，老炮看的是他自己的。
    fn ask_all(&mut self, table: &Table, stage: Stage, event: &str, at: f64) {
        for seat in self.talking.clone() {
            match stage {
                Stage::Opening if !self.opening_pending[seat] => continue,
                Stage::Settle if self.settled[seat] => continue,
                _ => {}
            }
            if !self.ask_one(table, seat, stage, event, at) {
                continue;
            }
            match stage {
                Stage::Opening => self.opening_pending[seat] = false,
                Stage::Settle => self.settled[seat] = true,
                Stage::Step => {}
            }
        }
    }

    /// 上次发出去之后，桌上多了哪些副露、谁报了听。
    ///
    /// 返回 `(要说的话, 新的副露数, 新的报听状态)`。纯函数：不记账，
    /// 由 `ask_judge` 在真的问出去以后才记。
    fn catch_up(&self, table: &Table, seat: usize) -> (String, [usize; 4], [bool; 4]) {
        let mut items: Vec<String> = Vec::new();
        for s in 0..4 {
            let p = &table.game.players[s];
            if p.declared && !self.seen_declared[seat][s] {
                items.push(format!("{}报听", judge_name(s)));
            }
            if p.melds.len() > self.seen_melds[seat][s] {
                for m in &p.melds[self.seen_melds[seat][s].min(p.melds.len())..] {
                    let what = match m.kind {
                        MeldKind::Pong => format!("碰{}", m.tile.name()),
                        MeldKind::Kong => format!("杠{}", m.tile.name()),
                        MeldKind::Added => format!("补杠{}", m.tile.name()),
                        MeldKind::Ankong => format!("暗杠{}", m.tile.name()),
                    };
                    items.push(format!("{}{what}", judge_name(s)));
                }
            }
        }
        let melds: [usize; 4] = std::array::from_fn(|i| table.game.players[i].melds.len());
        let declared: [bool; 4] = std::array::from_fn(|i| table.game.players[i].declared);
        (items.join("、"), melds, declared)
    }

    /// 判断器说了一句 —— 交给后台合成。
    fn speak_verdict(&mut self, table: &Table, v: &Verdict, now: f64) {
        let Some(text) = v.say.as_deref() else {
            return;
        };
        if self.mode == Mode::Off {
            return;
        }
        // 判"判断器花了多久"（网络），语义过期由播之前的 `JUDGE_LATE` 管
        // 结算那一问不是"抢话"：等 5 秒也值得（用户 2026-11-26：结尾允许都输出）
        // 开局和结算都是"整桌一起说"，判断器可能排在上一问后面：
        // 只给 2.2 秒会把开场白误杀（2026-11-26 检视 P1-4）
        let fresh = fresh_window(v.stage);
        if now - v.asked_at > fresh {
            info!(
                "弃 #{id}  「{text}」判断花了 {:.2}s（红线 {fresh:.1}s）",
                now - v.asked_at,
                id = v.id
            );
            return;
        }
        // 结算那一下三家都要开口：队列上限放宽到三家全进（用户 2026-11-26）
        let cap = synth_cap(v.stage);
        if self.synthesizing() >= cap {
            info!("弃 #{id}  「{text}」合成已经排了 {cap} 句", id = v.id);
            return;
        }
        if self.recent.iter().any(|r| similar(r, text)) {
            info!(
                "重 #{id}  「{text}」跟最近一句撞了（只记账，不拦）",
                id = v.id
            );
        }
        let Some(worker) = &self.worker else {
            return;
        };
        let Some(persona) = Persona::of(v.seat) else {
            return;
        };
        let chars = text.chars().count().max(1);
        let mut beat = Beat::new(BeatKind::Reply, v.seat, v.at, chars);
        beat.id = v.id;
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
            self.fired.push(Fired {
                beat,
                event_at: v.at,
                sent_at: now,
                judged: true,
                queue: matches!(v.stage, Stage::Settle | Stage::Opening),
            });
            self.judge_lines += 1;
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
                queue: false,
            });
        }
    }

    /// 现在有人正在说吗？说了多久了（秒）。
    pub fn started_ago(&self, now: f64) -> Option<f64> {
        self.playing.as_ref().map(|p| (now - p.since).max(0.0))
    }

    /// 设置改了要生效。
    pub fn apply(&mut self, prefs: &Settings) {
        if let Some(m) = prefs.talk {
            if m == Mode::Live && self.worker.is_none() {
                warn!("牌搭子：这一局开局时是关着的，联网要下一局才生效");
                return;
            }
            self.mode = m;
        }
        if let Some(d) = prefs.talk_density {
            self.density = d;
        }
        // `None` = 没调过 = 默认开
        self.subtitles = prefs.subtitles != Some(false);
    }
}

/// `T`：一键闭嘴 / 开口。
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

/// 事件落地：每一件事都问一次判断器。
///
/// 一局打完以后就不问事件了 —— 那一下由【结算】一次说完（见 `tick`）。
pub fn confirm(speech: &mut Speech, table: &Table, now: f64) {
    let log = &table.game.log;
    if log.len() < speech.log_cursor {
        // 换局：游标倒退 = 日志从头开始了
        speech.restart();
    }
    if table.game.result.is_some() {
        // 结算已经落地：剩下的事件（胡牌 / 荒庄）由【结算】一条说完
        speech.log_cursor = log.len();
        return;
    }
    if log.len() <= speech.log_cursor {
        return;
    }
    if speech.talking.iter().any(|s| speech.opening_pending[*s]) {
        // 【开局】还没发出去：这一刻桌上的东西都会写进【开局】（起手牌、牌河），
        // 不能再一件件重发一遍。游标跟着走，别攒着。
        speech.log_cursor = log.len();
        return;
    }
    for ev in &log[speech.log_cursor..] {
        let Some(seat) = ev.seat else { continue };
        if let Some(text) = event_line(table, ev, seat) {
            speech.ask_all(table, Stage::Step, &text, now);
        }
    }
    speech.log_cursor = log.len();
}

// --- 播放 -------------------------------------------------------------

/// 每帧：判断器的回答 → 合成 → 播；收回来的音频 → 播；3 秒到点 → 掐。
#[allow(clippy::too_many_arguments)]
pub fn tick(
    state: Res<State<crate::AppState>>,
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
    // 第一次睁眼：把桌上已经发生的事记成"看过了"，不问。
    if !speech.primed {
        speech.primed = true;
        speech.scene = table.scene;
        speech.log_cursor = table.game.log.len();
        // 第一次睁眼时这局已经开始了吗？
        //
        // 新开一局：什么都没有 → 开场白要问。
        // **接着打存档**：牌河里已经有牌、或者有人副露/报听 → 这局的"开始"
        // 早就过去了，再补一句"本局开始"就是错的
        // （用户 2026-11-27："恢复中断牌局时，会播放开局 AI 台词"）。
        speech.opening_pending = [!mid_hand(&table); 4];
    }
    if table.scene != speech.scene {
        speech.scene = table.scene;
        // 上一局最后一句还在响就先掐掉，不然它和新局的开场白叠在一起
        if let Some(p) = &speech.playing {
            kill(&mut commands, p.entity);
        }
        speech.restart();
        // 换到的那一局可能已经在半路（读档恢复）：那就别再补"本局开始"了
        if mid_hand(&table) {
            speech.opening_pending = [false; 4];
        }
        if let Some(w) = &speech.worker {
            w.bump();
        }
    }
    // 只在牌桌上说话：主菜单后面也挂着一张桌子（还有自动开的一局），
    // 以前一启动就在菜单里自报"本局开始"，人还没坐下来。
    let at_table = *state.get() == crate::AppState::Play;
    // 一局两条：开始问一次【开局】，打完问一次【结算】。
    // 开局这一问等桌子安静了再问：上一局的话还没说完就插进来，两边的音频会打架
    if at_table && quiet(&speech) {
        speech.ask_all(&table, Stage::Opening, "本局开始", now);
    }
    if crate::tuning::tuning().trace && table.game.log.len() != speech.log_cursor {
        info!(
            "桌        {} 条新事件（游标 {}）",
            table.game.log.len() - speech.log_cursor,
            speech.log_cursor
        );
    }
    if at_table {
        confirm(&mut speech, &table, now);
    }
    // 结算：问出去才算数 —— 判断器忙（上一手还在飞）就下一帧再来，别把这一条吞了。
    if at_table && table.game.result.is_some() && quiet(&speech) {
        speech.ask_all(&table, Stage::Settle, "本局结束", now);
    }

    // 0) 被丢掉的问：收口拦下 / 写字失败 / 念不出来 —— 立刻从 `fired` 里清掉。
    //
    // 以前这里不清，`synthesizing()` 会把已经死掉的句子算到寿命（整桌一起说的
    // 句子是 60 秒），于是合成队列被占满、新句子全被 `弃` 掉 —— 一句被拦能
    // 堵住一局的开头（2026-11-26 检视 P1-6）。
    if let Some(worker) = &speech.worker {
        for id in worker.poll_dropped() {
            if let Some(i) = speech.fired.iter().position(|f| f.beat.id == id) {
                let f = speech.fired.remove(i);
                info!("弃 #{id}  「{}」收口/合成没成", f.beat.id);
            }
        }
    }

    // 1) 判断器的回答：进历史 + 选要不要说
    let mut verdicts: Vec<Verdict> = Vec::new();
    for j in speech.judges.iter().flatten() {
        verdicts.extend(j.rx.lock().unwrap().try_iter());
    }
    for v in verdicts {
        speech.judging[v.seat] = false;
        // 上一局的回答：整条丢掉（2026-11-26 检视 P0-2）。
        //
        // 换局清得掉本地队列，清不掉判定线程里正在飞的请求：上一局【结算】
        // 的回答若在新局开始后回来，会写进新局历史（顺序还排在本局开局之后）、
        // 占合成位，甚至把新局的开场白挤过期。"接着上一局说"靠的是【开局】
        // 消息里的【上一局】字段，不是让旧回答漏进来。
        if !speech.accepts(&v) {
            info!(
                "跳 #{id}  「{say}」上局的回答（代次 {from} ≠ {to}）",
                id = v.id,
                say = v.say.as_deref().unwrap_or(""),
                from = v.epoch,
                to = speech.epoch
            );
            continue;
        }
        // 历史成对进：这一问看到的牌桌 + 它当时的回答（含沉默和理由）
        if !v.user_text.is_empty() && !v.raw.is_empty() {
            let h = &mut speech.histories[v.seat];
            h.push(Turn::named("牌桌", v.user_text.clone()));
            h.push(Turn::assistant(v.raw.clone()));
            // 一局到完（用户定的）；这里只是防跑飞的上限
            if h.len() > 400 {
                let cut = h.len() - 400;
                h.drain(0..cut);
            }
        }
        let who = SEAT_NAMES.get(v.seat).copied().unwrap_or("那家");
        match &v.say {
            Some(t) => {
                info!(
                    "答 #{id}  {who} 说「{t}」{} 字 {:.2}s · {why}",
                    v.chars,
                    v.secs,
                    id = v.id,
                    why = v.why
                );
                speech.speak_verdict(&table, &v, now);
            }
            None if v.chars > 0 => info!(
                "答 #{id}  {who} 写了 {} 字但没成句 {:.2}s · {why}",
                v.chars,
                v.secs,
                id = v.id,
                why = v.why
            ),
            None => info!(
                "答 #{id}  {who} 不说 {:.2}s · {why}",
                v.secs,
                id = v.id,
                why = v.why
            ),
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
        let (event_at, sent_at, judged, queue) =
            (fired.event_at, fired.sent_at, fired.judged, fired.queue);
        if expired(event_at, now, queue) {
            info!(
                "丢 #{id}  「{}」{:.2}s 还没回来",
                ready.text,
                now - event_at
            );
            speech.fired.retain(|f| f.beat.id != id);
            continue;
        }
        // 结算那句不看 JUDGE_LATE：它本来就是等整桌说完才轮到的
        if too_late(judged, queue, event_at, now) {
            info!(
                "迟 #{id}  「{}」{:.2}s（判断 {:.2} + 合成 {:.2}）超过 {JUDGE_LATE:.1}s",
                ready.text,
                now - event_at,
                sent_at - event_at,
                now - sent_at
            );
            speech.fired.retain(|f| f.beat.id != id);
            continue;
        }
        // 音频先转成资产（结算排队也要用）
        let pcm = majiang_talk::net::to_wav(&ready.pcm);
        let handle = sources.add(AudioSource { bytes: pcm.into() });
        let secs = ready.seconds();
        // 结算的句子直接进排队：**不占 `held` 那一个位置**。
        // `held` 只有一个格子，三句结算撞上去就会互相顶掉（用户 2026-11-26 实测：
        // 老炮一句 9 秒，苏苏和陈老师那两句在 5.5 秒被"等不到音频"丢掉）。
        if queue {
            info!("排 #{id}  「{}」进队列", ready.text);
            speech.fired.retain(|f| f.beat.id != id);
            speech.pending.push_back(Pending {
                id: ready.beat.id,
                handle,
                secs,
                seat: ready.beat.seat,
                prio: ready.beat.kind.priority(),
                text: ready.text.clone(),
                queued_at: now,
            });
            continue;
        }
        // 上一句刚说完、还没到反应时间 → 压住
        let mut hold_at = speech.last_line_end + REACT_MIN;
        if let Some(l) = lane.as_deref() {
            hold_at = hold_at.max(l.free_at + 0.05);
        }
        if now < hold_at {
            if let Some((old, _)) = speech.held.take() {
                info!("替 #{}  「{}」压着的那句被顶掉", old.beat.id, old.text);
            }
            if speech.log {
                info!("压 #{id}  等 {:.2}s（上一句刚说完）", hold_at - now);
            }
            speech.held = Some((ready, hold_at));
            continue;
        }
        speech.fired.retain(|f| f.beat.id != id);
        // 记账（recent + 另外两家的历史）在 `play` 里做，正常路径和排队路径共用
        info!(
            "播 #{id}  「{}」{} 字 {:.1}s 音频 · 判断 {:.2} + 合成 {:.2}",
            ready.text,
            ready.text.chars().count(),
            ready.seconds(),
            sent_at - event_at,
            now - sent_at
        );
        // 字幕开着就别再往左上角打同一句了（那是"没字幕时的替代品"）
        if !speech.subtitles && ready.beat.kind == BeatKind::Reply {
            let name = SEAT_NAMES.get(ready.beat.seat).copied().unwrap_or("他");
            table.toast = Some((format!("{name}：{}", ready.text), 2.6));
        }
        // 结算：三家都想说。一句还没说完，后面的先排队 —— 用户 2026-11-26：
        // "牌局结尾三家的评论因为队列为2后续的被抛弃了。结尾时允许都输出。"
        play(
            &mut commands,
            &mut speech,
            &mut ambience,
            handle,
            mix.talk,
            ready.beat.seat,
            ready.beat.id,
            ready.beat.kind.priority(),
            now,
            Some(secs),
            &mut lane,
            Some(&ready.text),
        );
    }

    // 3) 确认过、但过了"该来"的窗还没来音频：收掉并记账
    let mut expired: Vec<String> = Vec::new();
    speech.fired.retain(|f| {
        let keep = now - f.event_at <= stale_limit(f.queue) + 0.5;
        if !keep && f.judged {
            expired.push(format!("#{}（{:.1}s）", f.beat.id, now - f.event_at));
        }
        keep
    });
    if !expired.is_empty() {
        info!("丢        等不到音频：{}", expired.join("、"));
    }

    // 字幕到点自己消失
    if let Some((_, until)) = &speech.subtitle
        && now > *until
    {
        speech.subtitle = None;
    }

    // 4) 一句话说完就收（长度不再截，见 `play` 里的说明）
    if let Some(p) = &speech.playing
        && now >= p.until
    {
        kill(&mut commands, p.entity);
        speech.playing = None;
    }

    // 5) 排队的下场（结算时三家都要说完）
    while speech.playing.is_none() {
        let Some(next) = speech.pending.pop_front() else {
            break;
        };
        // 排队太久的那句就不说了（牌已经翻过去了）
        if pending_expired(next.queued_at, now) {
            info!("丢 #{}  「{}」排太久了", next.id, next.text);
            continue;
        }
        info!("播 #{}  「{}」排队轮到", next.id, next.text);
        play(
            &mut commands,
            &mut speech,
            &mut ambience,
            next.handle,
            mix.talk,
            next.seat,
            next.id,
            next.prio,
            now,
            Some(next.secs),
            &mut lane,
            Some(&next.text),
        );
    }
}

/// 这一局是不是已经打到一半了（读档恢复时用来判断"还要不要开场白"）。
fn mid_hand(table: &Table) -> bool {
    // `turn > 0` 是主要判据：读档恢复的牌局已经走了几十手；新开一局是 0。
    // 牌河/副露/报听作为补充（`turn` 在极早期可能还是 0）。
    table.game.turn > 0
        || table
            .game
            .players
            .iter()
            .any(|p| !p.discards.is_empty() || !p.melds.is_empty() || p.declared)
}

/// 桌子安静吗：没有正在播的、没有压着的、没有排队等播的。
///
/// 【开局】和【结算】都要等它 —— 这两句是"整桌的话"，插在别人半句后面会打架。
fn quiet(speech: &Speech) -> bool {
    speech.playing.is_none() && speech.held.is_none() && speech.pending.is_empty()
}

/// 两句话是不是"同一句"（判重复读用，现在只记账不拦）。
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
    x.chars().count().min(y.chars().count()) >= 4 && (x.contains(&y) || y.contains(&x))
}

/// 按住 `V` 说话，松手听成文字。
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

/// 识别结果回来了。
pub fn poll_heard(mut speech: ResMut<Speech>, mut table: ResMut<Table>, time: Res<Time>) {
    let Some(text) = speech.worker().and_then(|w| w.poll_heard()) else {
        return;
    };
    info!("听        玩家：{text}");
    table.toast = Some((format!("你说：{text}"), 2.4));
    speech.heard(text, &table, time.elapsed_secs() as f64);
}

/// 验收钩子：`MJ3D_SAY=…` / `MJ3D_ASR_FILE=…`。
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

#[cfg(test)]
mod tests;
