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

/// 正在播的那一句。
struct Playing {
    entity: Entity,
    since: f64,
    until: f64,
    prio: u8,
}

/// 已经发出去、还在路上的一句。
struct Fired {
    beat: Beat,
    /// 事件 / 开口请求的时刻（过期判定从这里算）
    event_at: f64,
    /// 交给后台合成的时刻（判断 + 合成 两段耗时拆开看）
    sent_at: f64,
    /// 判定器现场写的（不是"回玩家的话"）
    judged: bool,
    /// 这是"整桌一起说"的一句（开局 / 结算）：三家都要轮到，播不下就排队。
    ///
    /// 2026-11-26 用户："开头也会丢语音。" 开局和结算是一个性质：三句话同时回来，
    /// TTS 一次只念一句，后面的必须排队而不是判死。
    queue: bool,
}

/// 排队等着播的一句（结算专用）。
struct Pending {
    id: u32,
    handle: Handle<AudioSource>,
    secs: f32,
    seat: usize,
    prio: u8,
    text: String,
    /// 进队列的时刻（等太久就作废）
    queued_at: f64,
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
            "牌搭子    说话：{} · {how} · 密度 {}（现在不起作用）",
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
        let rules = majiang_talk::judge::rules_text(&table.game.rules);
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
        match j.tx.try_send((
            id,
            self.epoch,
            seat,
            stage,
            event.to_string(),
            user,
            at,
            msgs,
        )) {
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
                warn!("判断线程没了：{} 这一局不再判定", judge_name(seat));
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
        let fresh = if matches!(v.stage, Stage::Settle | Stage::Opening) {
            VERDICT_FRESH_SETTLE
        } else {
            VERDICT_FRESH
        };
        if now - v.asked_at > fresh {
            info!(
                "弃 #{id}  「{text}」判断花了 {:.2}s（红线 {fresh:.1}s）",
                now - v.asked_at,
                id = v.id
            );
            return;
        }
        // 结算那一下三家都要开口：队列上限放宽到三家全进（用户 2026-11-26）
        let cap = if matches!(v.stage, Stage::Settle | Stage::Opening) {
            // 三家一人一句：结算那一下物理上等得起
            3
        } else {
            SYNTH_QUEUE_MAX
        };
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

/// 把一条事件写成一句话，喂给判断器。
fn event_line(table: &Table, ev: &majiang_core::engine::Event, seat: usize) -> Option<String> {
    use majiang_core::engine::EventKind as K;
    let who = judge_name(seat);
    let other = ev.from.map(judge_name);
    let tile = ev.tile.map(|t| t.name()).unwrap_or("");
    // 出牌要交代"这张生不生"：生张敢打才叫冒险。明面 = 河里 + 副露。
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

/// 紧凑写法：`万 1559 · 筒 2357 · 条 1279 · 字 西西`，空的花色不写。
///
/// 2026-11-25 用户："牌河、手牌我们需要一个精简的表达方式，现在一条一条列出字符冗余。"
/// 一个字一张牌，同一个数字出现几次就是几张 —— 信息一点不丢，字符少一半以上。
fn compact(counts: &[u8; 34]) -> String {
    const HONORS: [char; 7] = ['东', '南', '西', '北', '中', '发', '白'];
    let mut groups: Vec<String> = Vec::new();
    for (base, suit) in [(0usize, '万'), (9, '筒'), (18, '条')] {
        let mut digits = String::new();
        for (rank, n) in counts[base..base + 9].iter().enumerate() {
            for _ in 0..*n {
                digits.push(char::from(b'1' + rank as u8));
            }
        }
        if !digits.is_empty() {
            groups.push(format!("{suit} {digits}"));
        }
    }
    let mut honors = String::new();
    for (i, ch) in HONORS.iter().enumerate() {
        for _ in 0..counts[27 + i] {
            honors.push(*ch);
        }
    }
    if !honors.is_empty() {
        groups.push(format!("字 {honors}"));
    }
    if groups.is_empty() {
        "（空）".to_string()
    } else {
        groups.join(" · ")
    }
}

/// 一张牌的紧凑写法（听口用）：`4条` / `东`。
fn compact_tile(t: Tile) -> String {
    const HONORS: [char; 7] = ['东', '南', '西', '北', '中', '发', '白'];
    match t.suit() {
        majiang_core::tile::Suit::Honor => HONORS[t.id() - 27].to_string(),
        _ => {
            let suit = ['万', '筒', '条'][t.id() / 9];
            format!("{}{suit}", t.rank())
        }
    }
}

/// 一堆牌按 34 种数一数。
fn counts_of(tiles: &[Tile]) -> [u8; 34] {
    let mut c = [0u8; 34];
    for t in tiles {
        c[t.id()] += 1;
    }
    c
}

/// 这一手的牌河：`玩家 万 9 筒 1 条 347 字 东南 · 老炮 …`。
fn river_compact(table: &Table) -> String {
    let total: usize = table.game.players.iter().map(|p| p.discards.len()).sum();
    if total == 0 {
        return "还没人打过".to_string();
    }
    (0..4)
        .map(|s| {
            let p = &table.game.players[s];
            if p.discards.is_empty() {
                format!("{} 还没打过", judge_name(s))
            } else {
                format!("{} {}", judge_name(s), compact(&counts_of(&p.discards)))
            }
        })
        .collect::<Vec<_>>()
        .join(" · ")
}

/// 第几巡：本局已经打出去多少张 ÷ 4 + 1。
fn turns(table: &Table) -> usize {
    let thrown: usize = table.game.players.iter().map(|p| p.discards.len()).sum();
    thrown / 4 + 1
}

/// 积分写法：`玩家 +8 · 老炮 -4 · 苏苏 0`。
fn score_pairs(round: impl Fn(usize) -> i32) -> String {
    (0..4)
        .map(|i| {
            let n = round(i);
            if n == 0 {
                format!("{} 0", judge_name(i))
            } else {
                format!("{} {:+}", judge_name(i), n)
            }
        })
        .collect::<Vec<_>>()
        .join(" · ")
}

/// 阶段 1：一局开始。
///
/// 2026-11-25 用户："第一阶段：牌局刚刚开始，可以携带上一局的信息，本局的固定不变
/// 信息，例如局数，谁坐庄，各玩家手头积分 —— 这些信息不需要每条 message 都带。"
fn opening(table: &Table, seat: usize, last_round: &str) -> String {
    let f = facts(table);
    let right: Vec<&'static str> = (1..4).map(|k| judge_name((seat + k) % 4)).collect();
    let (_, total) = crate::play::scores(table);
    let mut out = format!(
        "【开局】{} · 第 {} 局 · 庄家 {} · 牌墙 {} 张\n\
         【座次】你（{}）往右：{}\n\
         【积分】{}\n\
         【上一局】{}\n\
         【起手】{}",
        f.circle,
        f.round,
        judge_name(f.dealer),
        f.wall,
        judge_name(seat),
        right.join(" · "),
        score_pairs(|i| total[i]),
        last_round,
        compact(&table.game.players[seat].hand),
    );
    // 万一【开局】来晚了（判断器还在写上一局的结算），河里已经有的牌也得给出来，
    // 否则这几张牌在对话里就凭空消失了。
    if table.game.players.iter().any(|p| !p.discards.is_empty()) {
        out.push_str(&format!("\n【河】{}", river_compact(table)));
    }
    out
}

/// 阶段 2：行牌中的一步 —— 墙/巡、事件（加上此前漏发的变化）、我的牌、牌河。
fn step(table: &Table, seat: usize, event: &str, also: &str) -> String {
    let head = if also.is_empty() {
        event.to_string()
    } else {
        format!("{event}（另 {also}）")
    };
    format!(
        "【墙 {} · 第 {} 巡】{head}\n【我】{}\n【河】{}",
        table.game.drawable(),
        turns(table),
        compact(&table.game.players[seat].hand),
        river_compact(table),
    )
}

/// 一局怎么收的场：`老炮 自摸五万 · 七对 · 24 点`。
fn last_round_text(table: &Table) -> String {
    use majiang_core::engine::RoundResult;
    match &table.game.result {
        Some(RoundResult::Win(w)) => {
            let how = if w.self_draw {
                "自摸".to_string()
            } else {
                match w.from {
                    Some(f) => format!("胡了{}的{}", judge_name(f), w.tile.name()),
                    None => "胡了".to_string(),
                }
            };
            let fan = if w.fan.is_empty() {
                "平胡".to_string()
            } else {
                w.fan.iter().map(|f| f.name).collect::<Vec<_>>().join("、")
            };
            let bao = if w.bao_three { " · 一包三" } else { "" };
            format!(
                "{} {} {} · {} · {} 点{}",
                judge_name(w.seat),
                how,
                w.tile.name(),
                fan,
                w.base,
                bao
            )
        }
        Some(RoundResult::Draw) => "荒庄，牌墙摸完没人胡".to_string(),
        None => "无，本将第一局".to_string(),
    }
}

/// 阶段 3：一局打完 —— 摊牌 + 结算。
///
/// 2026-11-25 用户："第三阶段：牌局结束。各家摊牌，手牌透明，积分结算，各玩家可以
/// 自由发表评论。" 手牌全开是有意的：这时提示词里的听口禁令也解除了，
/// 说"你等的那张早没了"是复盘。
fn settle(table: &Table, seat: usize) -> String {
    use majiang_core::engine::RoundResult;
    let head = match &table.game.result {
        Some(RoundResult::Win(w)) => {
            let how = if w.self_draw {
                format!("自摸{}", w.tile.name())
            } else {
                match w.from {
                    Some(f) => format!("胡了{}的{}", judge_name(f), w.tile.name()),
                    None => "胡了".to_string(),
                }
            };
            let fan = if w.fan.is_empty() {
                "平胡".to_string()
            } else {
                w.fan.iter().map(|f| f.name).collect::<Vec<_>>().join("、")
            };
            let bao = if w.bao_three { " · 一包三" } else { "" };
            format!(
                "【本局结束】{} {} · {} · {} 点{}",
                judge_name(w.seat),
                how,
                fan,
                w.base,
                bao
            )
        }
        Some(RoundResult::Draw) => "【本局结束】荒庄，牌墙摸完了，没人胡".to_string(),
        None => "【本局结束】这一局没打完".to_string(),
    };
    let winner = match &table.game.result {
        Some(RoundResult::Win(w)) => Some(w.seat),
        _ => None,
    };
    let mut cards: Vec<String> = Vec::new();
    for s in 0..4 {
        let p = &table.game.players[s];
        let me = if s == seat { "（你）" } else { "" };
        let mut line = format!("{}{me} {}", judge_name(s), compact(&p.hand));
        if !p.melds.is_empty() {
            let melds: Vec<String> = p
                .melds
                .iter()
                .map(|m| match m.kind {
                    MeldKind::Pong => format!("碰{}", m.tile.name()),
                    MeldKind::Kong => format!("杠{}", m.tile.name()),
                    MeldKind::Added => format!("补杠{}", m.tile.name()),
                    MeldKind::Ankong => "暗杠".to_string(),
                })
                .collect();
            line.push_str(&format!("（{}）", melds.join("、")));
        }
        if winner == Some(s) {
            line.push_str("——胡");
        } else if p.declared {
            let waits = crate::hint::waits_of(&table.game, s);
            if waits.is_empty() {
                line.push_str("——报听了，等的牌没了");
            } else {
                let left: usize = waits.iter().map(|(_, n)| *n).sum();
                let names: Vec<String> = waits.iter().map(|(t, _)| compact_tile(*t)).collect();
                line.push_str(&format!("——听 {}（余 {left} 张）", names.join(" ")));
            }
        } else {
            line.push_str("——没报听");
        }
        cards.push(line);
    }
    let (now, total) = crate::play::scores(table);
    format!(
        "{head}\n【摊牌】{}\n【结算】本局 {} · 累计 {}",
        cards.join("\n　　　　"),
        score_pairs(|i| now[i]),
        score_pairs(|i| total[i]),
    )
}

/// 对 LLM 说话时怎么称呼某个座位（"你"在提示词里指的是说话人自己）。
fn judge_name(seat: usize) -> &'static str {
    if seat == 0 {
        // 2026-11-26 起座位 0 叫真名（开局输入，存在 settings.conf）。
        // 之前一律叫"玩家" —— 提示词里"玩家打出一张六筒"读起来像个占位符。
        crate::player::name()
    } else {
        SEAT_NAMES.get(seat).copied().unwrap_or("那家")
    }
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

/// 谁来回你这句话：正在想牌的那家。
pub fn reply_seat(table: &Table) -> usize {
    if let Some(p) = &table.game.pending {
        let s = p.acting_seat();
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
        speech.opening_pending = [true; 4];
    }
    if table.scene != speech.scene {
        speech.scene = table.scene;
        // 上一局最后一句还在响就先掐掉，不然它和新局的开场白叠在一起
        if let Some(p) = &speech.playing {
            kill(&mut commands, p.entity);
        }
        speech.restart();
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
        if now - event_at > stale_limit(queue) {
            info!(
                "丢 #{id}  「{}」{:.2}s 还没回来",
                ready.text,
                now - event_at
            );
            speech.fired.retain(|f| f.beat.id != id);
            continue;
        }
        // 结算那句不看 JUDGE_LATE：它本来就是等整桌说完才轮到的
        if judged && !queue && now - event_at > JUDGE_LATE {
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
        if ready.beat.kind == BeatKind::Reply {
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
        if now - next.queued_at > SETTLE_STALE {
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

/// 两句台词之间的最小反应时间（秒）。
const REACT_MIN: f64 = 0.9;

/// 每批最多让几句判定排队合成（TTS 一条通道）。
const SYNTH_QUEUE_MAX: usize = 2;

/// 判断器想多久还没回来就作废（秒）：这是网络，不是语义。
const VERDICT_FRESH: f64 = 2.2;

/// 结算那一问的宽限：三家都要说一句，慢一点没关系。
const VERDICT_FRESH_SETTLE: f64 = 5.0;

/// 开局 / 结算那几句的寿命：三家排队，前一句可能就有 9 秒，不能按 5 秒判死。
const SETTLE_STALE: f64 = 60.0;

/// 这一句允许等多久（秒）。行牌 5 秒；开局 / 结算 60 秒（三家排队说话）。
fn stale_limit(queue: bool) -> f64 {
    if queue {
        SETTLE_STALE
    } else {
        STALE_SECONDS as f64
    }
}

/// 判定句从"事情发生"到"能播"最多允许多久（秒）。
const JUDGE_LATE: f64 = 4.5;

#[allow(clippy::too_many_arguments)]
fn play(
    commands: &mut Commands,
    speech: &mut Speech,
    ambience: &mut Option<ResMut<crate::ambience::Ambience>>,
    handle: Handle<AudioSource>,
    volume: f32,
    seat: usize,
    id: u32,
    prio: u8,
    now: f64,
    seconds: Option<f32>,
    lane: &mut Option<ResMut<crate::audio::SpeechLane>>,
    subtitle: Option<&str>,
) {
    if let Some(p) = &speech.playing {
        if prio <= p.prio {
            info!("让 #{id}  「{}」上一句还在说", subtitle.unwrap_or(""));
            return;
        }
        kill(commands, p.entity);
        speech.playing = None;
    }
    let secs = seconds.unwrap_or(2.0);
    let entity = commands
        .spawn((
            AudioPlayer::new(handle),
            PlaybackSettings::DESPAWN.with_volume(Volume::Linear(volume)),
            TalkVoice,
        ))
        .id();
    speech.playing = Some(Playing {
        entity,
        since: now,
        until: now + secs as f64,
        prio,
    });
    let end = now + secs as f64;
    speech.last_line_end = speech.last_line_end.max(end);
    if let Some(l) = lane.as_deref_mut() {
        l.claim(end);
    }
    if let Some(t) = subtitle
        && !t.is_empty()
    {
        let who = crate::play::SEAT_NAMES.get(seat).copied().unwrap_or("他");
        // 记账放在**这里**：正常路径和排队路径（开局/结算）都要写
        // （2026-11-26 检视 P1-3：以前排队播的那几句，另外两家"没听见"）
        speech.recent.push_back(t.to_string());
        while speech.recent.len() > 5 {
            speech.recent.pop_front();
        }
        let heard = format!("{who}：{t}");
        for other in speech.talking.clone() {
            if other == seat {
                continue;
            }
            let h = &mut speech.histories[other];
            h.push(Turn::named(who, heard.clone()));
            if h.len() > 400 {
                let cut = h.len() - 400;
                h.drain(0..cut);
            }
        }
        speech.subtitle = Some((format!("{who}：{t}"), end + 0.3));
    }
    if let Some(amb) = ambience.as_deref_mut() {
        amb.note_voice((now as f32) + secs);
    }
}

/// 收掉一句声音，**允许它已经不在了**。
fn kill(commands: &mut Commands, entity: Entity) {
    if let Ok(mut cmd) = commands.get_entity(entity) {
        cmd.despawn();
    }
}

/// 正在播的一句。
#[derive(Component)]
pub struct TalkVoice;

/// 解说说话的时候，念牌音让一让（45%）。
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

/// API key：`DEEPSEEK_API_KEY` 优先，其次 `~/.config/majiang-3d/deepseek.key`。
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

/// 阿里云的 key。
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

/// 有 key 吗。
pub fn has_key() -> bool {
    key().is_some() && dashscope_key().is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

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

    fn pitched(mode: Mode) -> Speech {
        let mut s = Speech::new(&Settings::default());
        s.mode = mode;
        s
    }

    /// 换局之后，上一局的回答必须丢掉（2026-11-26 检视 P0-2）。
    #[test]
    fn 换局丢掉上局的回答() {
        let mut s = pitched(Mode::Live);
        let stale = Verdict {
            id: 1,
            epoch: s.epoch,
            seat: 2,
            stage: Stage::Settle,
            user_text: "【本局结束】".into(),
            at: 0.0,
            asked_at: 0.0,
            raw: r#"{"say":"上局我手气差"}"#.into(),
            say: Some("上局我手气差".into()),
            why: String::new(),
            chars: 9,
            secs: 0.5,
        };
        assert!(s.accepts(&stale), "同一局：认");
        s.restart();
        assert_eq!(s.epoch, 1, "换局代次 +1");
        assert!(!s.accepts(&stale), "上一局的回答：丢");
    }

    /// 说话=关：不问判断器，也不播。
    #[test]
    fn 关了就一句不说() {
        let s = pitched(Mode::Off);
        assert!(s.judge_holdoff(2, 100.0).is_some(), "关着就不该问");
    }

    /// 没有判断器（没 key）：不问，但也不崩。
    #[test]
    fn 没有渠道就不问() {
        let s = pitched(Mode::Live);
        assert!(s.judge_holdoff(2, 100.0).is_some());
    }

    /// 一个在飞的问题：等它回来再问下一件；卡死 8 秒就放行。
    #[test]
    fn 一次只问一件() {
        let mut s = pitched(Mode::Live);
        s.judges[2] = Some(Judge::stub());
        assert!(s.judge_holdoff(2, 100.0).is_none(), "有渠道、没在忙就该问");
        assert!(s.judge_holdoff(1, 100.0).is_some(), "没开的座位不问");
        s.judging[2] = true;
        s.judge_ask_at[2] = 100.0;
        assert!(s.judge_holdoff(2, 100.5).is_some(), "一次只问一件");
        assert!(s.judge_holdoff(2, 109.0).is_none(), "卡太久要放行");
    }

    /// 紧凑写法：一个字一张牌，重复几次就几张。
    ///
    /// 2026-11-25 用户："牌河、手牌我们需要一个精简的表达方式，现在一条一条列出
    /// 字符冗余。" 原来的十四张牌是「一万 五万 五万 九万 …（14 张）」44 个字，
    /// 现在是 24 个，一张不多一张不少。
    #[test]
    fn 手牌压成数字串() {
        use majiang_core::tile::Tile;
        let ids = [0u8, 4, 4, 8, 10, 11, 13, 15, 18, 19, 24, 26, 29, 29];
        let counts = counts_of(&ids.iter().map(|i| Tile::new(*i)).collect::<Vec<_>>());
        assert_eq!(compact(&counts), "万 1559 · 筒 2357 · 条 1279 · 字 西西");
        // 字牌按 东南西北中发白 各一个字
        let z = counts_of(&[Tile::new(27), Tile::new(31), Tile::new(33)]);
        assert_eq!(compact(&z), "字 东中白");
        // 空花色不写
        let w = counts_of(&[Tile::new(3)]);
        assert_eq!(compact(&w), "万 4");
        assert_eq!(compact(&counts_of(&[])), "（空）");
        assert_eq!(compact_tile(Tile::new(21)), "4条");
        assert_eq!(compact_tile(Tile::new(29)), "西");
    }

    /// 阶段 1：一局的不变量都在，且**只在这一条里**。
    ///
    /// 2026-11-25 用户："第一阶段：牌局刚刚开始……局数，谁坐庄，各玩家手头积分 ——
    /// 这些信息不需要每条 message 都带。"
    #[test]
    fn 开局带局数庄家积分和上一局() {
        let t = table();
        let s = opening(&t, 1, "无，本将第一局");
        for want in [
            "【开局】",
            "东圈",
            "第 1 局",
            "庄家",
            &format!("牌墙 {} 张", t.game.drawable()),
            // 座位 0 的称呼是玩家自己输入的名字（2026-11-26 起不再叫"玩家"）
            &format!(
                "【座次】你（老炮）往右：苏苏 · 陈老师 · {}",
                crate::player::name()
            ),
            "【积分】",
            "【上一局】无，本将第一局",
            "【起手】",
        ] {
            assert!(s.contains(want), "开局缺 {want}：{s}");
        }
        // 起手牌是 13 张，压成数字串以后不再是"一张一个词"
        let hand = compact(&t.game.players[1].hand);
        assert!(s.contains(&hand), "起手要和自己的手牌一致");
        assert!(!s.contains("一万"), "别把一张牌写成两个字：{s}");
    }

    /// 阶段 2：只给变化的东西 —— 墙/巡、事件、我的牌、牌河。
    ///
    /// 局数、庄家、积分、副露明细、报听状态都不该再出现：它们要么在【开局】里，
    /// 要么"变了才说"。
    #[test]
    fn 行牌只发变化() {
        let t = table();
        let s = step(&t, 1, "玩家打出一张一筒（明面上头一回见，生张）", "");
        assert!(
            s.starts_with(&format!("【墙 {} · 第 1 巡】", t.game.drawable())),
            "{s}"
        );
        assert!(s.contains("【我】"), "{s}");
        assert!(s.contains("【河】还没人打过"), "{s}");
        for banned in [
            "【这一局】",
            "【桌上】",
            "【态势】",
            "【副露】",
            "【我的牌】",
        ] {
            assert!(!s.contains(banned), "行牌消息里还有 {banned}：{s}");
        }
        // 被跳过的变化要在下一条里补上
        let s = step(&t, 1, "苏苏打出一张一筒", "老炮碰一筒、玩家报听");
        assert!(
            s.contains("苏苏打出一张一筒（另 老炮碰一筒、玩家报听）"),
            "{s}"
        );
    }

    /// 上次发出去之后多了哪些副露、谁报了听 —— 问不成之前不许记账。
    #[test]
    fn 补上漏发的副露和报听() {
        let mut t = table();
        let mut s = pitched(Mode::Live);
        t.game.players[1].melds.push(majiang_core::meld::Meld::new(
            MeldKind::Pong,
            Tile::new(1),
            2,
        ));
        t.game.players[3].declared = true;
        let (text, melds, declared) = s.catch_up(&t, 2);
        assert_eq!(text, "老炮碰二万、陈老师报听");
        assert_eq!(melds[1], 1);
        assert!(declared[3]);
        // 记上账以后就不该再说一遍（记账按座位：只对问过的那个座位生效）
        s.seen_melds[2] = melds;
        s.seen_declared[2] = declared;
        assert_eq!(s.catch_up(&t, 2).0, "");
        assert_eq!(
            s.catch_up(&t, 1).0,
            "老炮碰二万、陈老师报听",
            "另一个座位还没被告知过，得再说一次"
        );
    }

    /// 阶段 3：摊牌 + 结算，四家手牌全开，报听的人听的牌直接写出来。
    ///
    /// 2026-11-25 用户："第三阶段：牌局结束。各家摊牌，手牌透明，积分结算。"
    /// 这是提示词里听口禁令解除的那一刻，摊牌上就得有听口可看。
    #[test]
    fn 结算摊牌四家全开() {
        use majiang_core::engine::{RoundResult, WinResult};
        use majiang_core::tile::Tile;
        let mut t = table();
        // 老炮（座位 1）听五条：123456789万 + 123筒 + 5条
        t.game.players[1].hand = [0u8; 34];
        for id in [0usize, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 22] {
            t.game.players[1].hand[id] += 1;
        }
        t.game.players[1].declared = true;
        t.game.result = Some(RoundResult::Win(WinResult {
            seat: 0,
            self_draw: false,
            from: Some(3),
            tile: Tile::new(29),
            hand: Vec::new(),
            melds: Vec::new(),
            after_kong: false,
            base: 24,
            fan: Vec::new(),
            bao_three: true,
        }));
        let s = settle(&t, 1);
        assert!(
            s.contains(&format!(
                "【本局结束】{} 胡了陈老师的西风 · 平胡 · 24 点 · 一包三",
                crate::player::name()
            )),
            "{s}"
        );
        assert!(s.contains("【摊牌】"), "{s}");
        assert!(s.contains("老炮（你） 万 123456789 · 筒 123 · 条 5"), "{s}");
        assert!(s.contains("——胡"), "胡牌那家要标出来：{s}");
        assert!(s.contains("——听 5条"), "报听那家的听口要直接写：{s}");
        assert!(s.contains("【结算】本局"), "{s}");
        assert!(s.contains("累计"), "{s}");
    }

    /// 接话的人先挑正在想牌的那家。
    #[test]
    fn 接话的人先挑正在想牌的() {
        let mut t = table();
        t.game.pending = Some(majiang_core::engine::Pending::Turn {
            seat: 2,
            drawn: Some(Tile::new(0)),
            after_pong: false,
            after_kong: false,
            options: Default::default(),
        });
        assert_eq!(reply_seat(&t), 2);
        t.game.pending = Some(majiang_core::engine::Pending::Turn {
            seat: 3,
            drawn: Some(Tile::new(0)),
            after_pong: false,
            after_kong: false,
            options: Default::default(),
        });
        assert_eq!(reply_seat(&t), 1);
    }

    /// **底线**：解说说话不许拖慢牌局（`AudioClock` 不被它加时间）。
    #[test]
    fn 牌局不等解说() {
        use bevy::ecs::system::RunSystemOnce;
        use majiang_talk::cache::Cache;
        use majiang_talk::net::Fake;

        let mut world = World::new();
        world.insert_resource(Time::<()>::default());
        world.insert_resource(State::new(crate::AppState::Play));
        world.insert_resource(table());
        world.insert_resource(Mix::default());
        world.insert_resource(Assets::<AudioSource>::default());
        world.insert_resource(crate::audio::AudioClock::default());
        {
            let mut speech = pitched(Mode::Live);
            speech.scene = world.resource::<Table>().scene;
            speech.talking = vec![2];
            speech.worker = Some(majiang_talk::Talk::spawn(
                std::sync::Arc::new(Fake::ok("要")),
                Cache::new(None),
            ));
            speech.last_line_end = -5.0;
            let t = table();
            let v = Verdict {
                id: 7,
                epoch: speech.epoch,
                seat: 2,
                stage: Stage::Step,
                user_text: String::new(),
                at: 0.0,
                asked_at: 0.0,
                raw: String::new(),
                say: Some("这张我要了".to_string()),
                why: String::new(),
                chars: 5,
                secs: 0.0,
            };
            speech.speak_verdict(&t, &v, 0.0);
            world.insert_resource(speech);
        }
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
}
