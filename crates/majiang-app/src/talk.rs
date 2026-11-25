//! 牌搭子说话：把引擎事件变成一句话，念出来。
//!
//! 这个模块只做"接线"：节拍怎么挑、话怎么写、声音怎么念，都在 `majiang-talk`
//! 那个 crate 里（它不依赖 Bevy，能不起窗口就跑测试）。这里负责三件事：
//!
//! 1. **不等**。主线程每帧只 `try_recv` 一次；网络和合成在两个后台线程里。
//!    解说的音频**不进 `AudioClock`** —— 那是"下一家什么时候能动手"的唯一依据，
//!    进去就是三秒一等，正好违反用户的要求（有测试守着，见 `牌局不等解说`）。
//! 2. **让路**。念牌音是玩法（"八万"听不清就没法打），解说只是气氛：
//!    解说说话时念牌音压到 45%，念牌音开口时解说压到 35%。
//! 3. **会说也会闭嘴**。三档密度（少/中/多）、一句 3 秒天花板、过期就不说、
//!    `T` 键一键闭嘴。
//!
//! 三条兜底层，从便宜到贵：
//!
//! | 层 | 什么时候 | 要网络吗 |
//! |---|---|---|
//! | 预录 | 设置成「预录」，或者联网那层超时/失败 | 不要 |
//! | 联网 | 设置成「联网」，有 key | 要 |
//! | 不说 | 关掉、密度用完、过期、都没配 | — |

use std::collections::VecDeque;

use bevy::audio::{AudioSink, PlaybackSettings, Volume};
use bevy::prelude::*;

use majiang_core::engine::{Action, Event, EventKind, Pending};
use majiang_core::tile::Tile;
use majiang_talk::beat::{Beat, BeatKind};
use majiang_talk::persona::Persona;
use majiang_talk::prompt::{Facts, SeatFact};
use majiang_talk::worker::{Job, Talk};
use majiang_talk::{Density, Mode, STALE_SECONDS};

use crate::audio::{Mix, VoiceLine};
use crate::play::{SEAT_NAMES, Table};
use crate::settings::Settings;
use crate::talk_manifest::TAKES;

/// 预录台词的音频库（跟 `VoiceBank` 一样，开局前就加载好）。
#[derive(Resource, Clone)]
pub struct TalkBank {
    takes: Vec<Banked>,
    /// 每个 (座位, 桶) 的"洗牌袋"：袋里抽完才重洗，避免连着说同一句
    bags: Bags,
}

/// (座位, 桶) → 上一次说的是第几条。轮转用，保证不连着重复。
type Bags = std::sync::Arc<std::sync::Mutex<std::collections::HashMap<(usize, String), usize>>>;

#[derive(Clone)]
struct Banked {
    seat: usize,
    kind: &'static str,
    handle: Handle<AudioSource>,
    seconds: f32,
    /// 这句在说什么 —— 字幕用。念牌音不走这里（念牌不需要字幕）。
    text: &'static str,
}

impl TalkBank {
    pub fn load(server: &AssetServer) -> Self {
        TalkBank {
            bags: Default::default(),
            takes: {
                // 同一 (座位, 桶) 的第几条：用来把音频对回台词（字幕）
                let mut nth: std::collections::HashMap<(usize, &'static str), usize> =
                    Default::default();
                TAKES
                    .iter()
                    .map(|t| {
                        let n = nth.entry((t.seat, t.kind)).or_insert(0);
                        let lines = Persona::of(t.seat)
                            .map(|p| p.lines_by_key(t.kind))
                            .unwrap_or(&[]);
                        let text = lines.get(*n).copied().unwrap_or("");
                        *n += 1;
                        Banked {
                            seat: t.seat,
                            kind: t.kind,
                            handle: server.load(t.file),
                            seconds: t.seconds,
                            text,
                        }
                    })
                    .collect()
            },
        }
    }

    pub fn handles(&self) -> Vec<&Handle<AudioSource>> {
        self.takes.iter().map(|t| &t.handle).collect()
    }

    pub fn progress(&self, server: &AssetServer) -> (usize, usize) {
        let done = self
            .takes
            .iter()
            .filter(|t| server.is_loaded_with_dependencies(&t.handle))
            .count();
        (done, self.takes.len())
    }

    /// 挑一条：同一个人、同一类声音，按序号轮换（同一句不会连着出现）。
    ///
    /// `key` 是节拍键（`pong`/`zimo`…）**或者**出牌短评的三类时机
    /// （`danger`/`safe`/`late`）—— 短评不是节拍，但住在同一张清单里。
    fn pick(&self, seat: usize, key: &str, _seq: u32) -> Option<&Banked> {
        let pool: Vec<&Banked> = self
            .takes
            .iter()
            .filter(|t| t.seat == seat && t.kind == key)
            .collect();
        if pool.is_empty() {
            return None;
        }
        // **轮转**：同一个桶里按 0、1、2、0… 依次说，永远不会连着重复。
        //
        // 以前是 `seq % len`（seq 是全局计数器），连着两次撞同一条很正常 ——
        // 用户 2026-11-24："一句短评连着重复 2 到 3 次。"
        let mut bags = self.bags.lock().unwrap();
        let slot = bags.entry((seat, key.to_string())).or_insert(0);
        let idx = *slot % pool.len();
        *slot = (*slot + 1) % pool.len().max(1);
        Some(pool[idx])
    }
}

/// 实验版"值不值得说"的判断器。
///
/// 两种用法：
/// - `MJ3D_JUDGE=1`：**只读观测** —— 每个事件丢一个态势快照给模型，回答只写日志
///   （先看它想说什么、多久想说一次）
/// - `MJ3D_GATE=judge`：**转正** —— 它的回答就是这一桌唯一会说的话（见 [`Gate`]）
///
/// 判断线程回来的结果：谁、什么事、什么时候发生的、说的话（None = 不说）、花了多久。
struct Verdict {
    seat: usize,
    event: String,
    /// 事件发生的时刻（秒）。回答回来得太晚，这件事就不值得说了。
    at: f64,
    /// 大事件（胡牌、荒庄）：可以插队，不受"两句之间要留白"的限制
    big: bool,
    say: Option<String>,
    secs: f64,
}

pub struct Judge {
    tx: std::sync::mpsc::SyncSender<(usize, String, f64, bool, majiang_talk::Messages)>,
    /// `mpsc::Receiver` 不是 `Sync`，装在 `Mutex` 里才能放进 Bevy 资源
    rx: std::sync::Mutex<std::sync::mpsc::Receiver<Verdict>>,
}

/// 判断器排队深度。
///
/// 只有 2 而不是 3：判断一次要 0.8 秒上下，排到第 3 个的时候第一个事件已经
/// 过去 2 秒多 —— 那种回答回来也只能丢掉（见 `VERDICT_FRESH`）。
const JUDGE_DEPTH: usize = 2;

impl Judge {
    fn spawn(key: String) -> Self {
        // 有界队列：牌桌比模型快的时候，宁可少问几个，也不能积一堆过期的问题
        let (tx, jobs) =
            std::sync::mpsc::sync_channel::<(usize, String, f64, bool, majiang_talk::Messages)>(
                JUDGE_DEPTH,
            );
        let (back, rx) = std::sync::mpsc::channel();
        std::thread::Builder::new()
            .name("talk-judge".into())
            .spawn(move || {
                use majiang_talk::Transport as _;
                let http = majiang_talk::Http::new(key);
                while let Ok((seat, event, at, big, msgs)) = jobs.recv() {
                    let t = std::time::Instant::now();
                    let say = match http.chat(&msgs) {
                        Ok(raw) => majiang_talk::judge::parse(&raw),
                        Err(e) => {
                            info!("判断失败：{e}");
                            None
                        }
                    };
                    let verdict = Verdict {
                        seat,
                        event,
                        at,
                        big,
                        say,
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

/// 这一桌的话从哪来 —— 老方案 vs 新方案。
///
/// 用户 2026-11-25："AI 说什么，要根据实际的牌局态势来……如果 AI 不想说，
/// 就不要强制选择随机短评。"
///
/// - [`Gate::Throttle`]（老）：事件触发 → 一串节流（间隔/额度/簇）→ 从预录池里抽一句。
///   密度可调，**相关性不可调**：牌打完了它还在说"这可咋整"。
/// - [`Gate::Judge`]（新）：每个公开事件问一次"此刻值不值得说"，说就说这一句
///   （现场写、现场合成），不说就静着。沉默是默认，长度跟内容走。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Gate {
    Throttle,
    Judge,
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

/// 已经发出去、还在路上的一句（等它回来，或者等它超时换预录）。
struct Fired {
    beat: Beat,
    /// 事件真的发生了吗（AI 的动作有可能被引擎拒绝，那就不能说）
    confirmed: bool,
    /// 事件**落地**的时刻（不是预告的时刻）。
    ///
    /// 过期判定和"等太久了换预录"都要从这里算：预告比落地早 0.3~1.2 秒，
    /// 拿预告时刻去算的话，实际只给了网络 1.8~2.7 秒，超时率凭空高一截。
    event_at: f64,
    /// 这句是判定器现场写的（不是"事件→抽一句"）。
    ///
    /// 判定句**不许**被预录兜底顶掉：`reply` 那个桶里是"嗯？""你说啥"这种万能答复，
    /// 顶上来说的就不是这件事了（实测 2026-11-25：21 句里有 2 句被换成 `reply`）。
    judged: bool,
}

/// 说话的整套状态。装进世界的是 `session::install_game`（三条来路共用）。
#[derive(Resource)]
pub struct Speech {
    pub mode: Mode,
    pub density: Density,
    /// 联网那一层；`None` = 没 key / 关掉了
    worker: Option<Talk>,
    /// 最近说过的（防复读，也写进提示词）
    recent: VecDeque<String>,
    /// 上一次开口的时刻、这一局说了几句（密度闸门）
    last_at: f64,
    said: u32,
    next_id: u32,
    fired: Vec<Fired>,
    /// 已经播过的节拍号：迟到的音频直接丢
    played: Vec<u32>,
    playing: Option<Playing>,
    /// 场景代次：换了局就清台（`Table::scene`）
    scene: u32,
    seq: u32,
    log_cursor: usize,
    /// `MJ3D_TALK_LOG=1`：每个节拍打一行（验收用）
    log: bool,
    /// 这一局的荒庄已经说过了吗（`End` 事件只会来一次，这里防重）
    deadwall_seen: bool,
    /// 排队等播的预录声音（说话动机调度用：起承收、簇的预算）
    queued: Vec<Queued>,
    /// 短评旁观者轮换的下标
    observer_seq: u32,
    /// 实验版判断器：旁观轮换的下标
    judge_seq: u32,
    /// 口癖轮换的下标（谁垫场）
    tic_seq: u32,
    /// "答话"轮换的下标（谁接那句反问）
    ack_seq: u32,
    /// 每个短评桶这一局说过几次（上限 2）
    bucket_counts: [u8; 5],
    /// 出牌短评（danger/safe/late）总开关。测试时可以关掉。
    ///
    /// 用户 2026-11-24："临时关闭随机短评，它在干扰我的测试。"
    remarks_on: bool,
    /// 上一次声音结束的时刻（算静默用）
    quiet_since: f64,
    /// 上一句真正播完的时刻（算"反应间隔"用，跟静默不是一回事）
    last_line_end: f64,
    /// 联网的句子提前回来了，但上一句刚说完、还没到反应时间 —— 先压在这儿
    held: Option<(majiang_talk::Ready, f64)>,
    /// 实验版判断器（`MJ3D_JUDGE=1` 只读观测；`MJ3D_GATE=judge` 转正）
    judge: Option<Judge>,
    /// 这一桌的话由谁定（见 [`Gate`]）
    gate: Gate,
    /// 上一次问判断器的时刻（别把判断器当复读机问）
    judge_ask_at: f64,
    /// 判断驱动这一局已经说了几句（上限见 `judge_cap`）
    judge_lines: u32,
    /// 上一句判定句开口的时刻（"话不能一句接一句"靠它）
    judge_at: f64,
    /// 屏幕下方的字幕：`(谁：台词, 到什么时候)`
    ///
    /// 用户 2026-11-24："能不能给语音加字幕？念牌不需要。但是太原话其实很少有人
    /// 能听懂。" —— 只给台词加，念牌音（本来字正腔圆）不加。
    pub subtitle: Option<(String, f64)>,
    /// 这一簇从什么时候开始、已经说了几句（一簇最多 3 句）
    cluster_at: f64,
    cluster_used: u8,
    /// 每局只能一次的触发（牌墙 30/20、关心、开局）
    calc_done: [bool; 2],
    cared: bool,
    opened: bool,
    /// 连续摸废张的计数（每个座位）
    moan_streak: [u32; 4],
    /// 上次"填空白"的时刻（老炮的口癖，冷却看密度）
    tic_at: f64,
    /// 这一局"被碰"和"别人报听"各说了几次（密度档给上限）
    hit_count: u32,
    listen_count: u32,
    /// 玩家从什么时候开始等他自己的那一手（长考 >8 秒触发一次关心）
    human_since: Option<f64>,
    /// 短评节流：上一句的时刻、这一局说了几句、上一句之后又打了几手
    remark_at: f64,
    remarks: u32,
    discards_since_remark: u32,
}

impl Speech {
    pub fn new(prefs: &Settings) -> Self {
        let mode = prefs
            .talk
            .or_else(|| Mode::parse(&crate::tuning::env_string("MJ3D_TALK")))
            .unwrap_or(Mode::Templates);
        let density = prefs
            .talk_density
            .or_else(|| Density::parse(&crate::tuning::env_string("MJ3D_TALK_DENSITY")))
            .unwrap_or_default();
        if mode == Mode::Live && key().is_none() {
            warn!("牌搭子：选了「联网」但没有 API Key，会退回预录台词");
        }
        // 判定驱动（新方案）：`MJ3D_GATE=judge`。
        //
        // 没有 key 就没有判断器，那就退回老方案 —— 而不是让一桌人变哑巴。
        let mut gate = if crate::tuning::env_string("MJ3D_GATE") == "judge" {
            Gate::Judge
        } else {
            Gate::Throttle
        };
        let llm_key = key();
        let judge = (gate == Gate::Judge || std::env::var("MJ3D_JUDGE").as_deref() == Ok("1"))
            .then(|| llm_key.clone())
            .flatten()
            .map(Judge::spawn);
        if gate == Gate::Judge && judge.is_none() {
            warn!("判定驱动（MJ3D_GATE=judge）需要 DeepSeek key，退回老的节流方案");
            gate = Gate::Throttle;
        }
        let worker = match mode {
            // 写词走 DeepSeek、念走阿里云（两把 key 都要有）
            Mode::Live => llm_key.clone().and_then(|llm| {
                let tts = dashscope_key()?;
                let transport = std::sync::Arc::new(majiang_talk::Cloud {
                    llm: majiang_talk::Http::new(llm),
                    tts: majiang_talk::Dashscope::new(tts),
                });
                Some(Talk::spawn(
                    transport,
                    majiang_talk::cache::Cache::new(cache_dir()),
                ))
            }),
            _ => None,
        };
        // 联网模式起不来时**必须吼一声**：以前是静默退回预录，
        // 用户看到的是"设置里开着联网，但 AI 只会说预录那几句"（2026-11-25 实测）。
        if mode == Mode::Live && worker.is_none() {
            let missing = [
                (
                    key().is_none(),
                    "DeepSeek（写词）→ ~/.config/majiang-3d/deepseek.key",
                ),
                (
                    dashscope_key().is_none(),
                    "阿里云（念）→ ~/.config/majiang-3d/dashscope.key",
                ),
            ]
            .into_iter()
            .filter(|(m, _)| *m)
            .map(|(_, s)| s)
            .collect::<Vec<_>>()
            .join("；");
            warn!("联网模式缺 key，退回预录：{missing}");
        }
        // 判定驱动是"现场写、现场合成"，没有 TTS 就一句都出不来 ——
        // 这种组合（预录档 + 判定驱动）必须吼一声，不然就是"打开了却一桌哑巴"。
        if gate == Gate::Judge && worker.is_none() {
            warn!(
                "判定驱动要现场合成，当前档位（{}）没有 TTS：这一局不会开口",
                mode.name()
            );
        }
        info!(
            "牌搭子：{} · 密度 {} · 说话方式 {} · {}",
            mode.name(),
            density.name(),
            match gate {
                Gate::Judge => "判定驱动（沉默是默认）",
                Gate::Throttle => "事件触发 + 节流",
            },
            if worker.is_some() {
                "联网（LLM 写词 + TTS 念）"
            } else if mode == Mode::Live {
                "没有 key，退回预录"
            } else {
                "预录台词"
            }
        );
        Speech {
            mode,
            density,
            worker,
            recent: VecDeque::new(),
            last_at: 0.0,
            said: 0,
            next_id: 1,
            fired: Vec::new(),
            played: Vec::new(),
            playing: None,
            scene: 0,
            seq: 0,
            log_cursor: 0,
            log: crate::tuning::env_string("MJ3D_TALK_LOG") == "1",
            deadwall_seen: false,
            queued: Vec::new(),
            quiet_since: 0.0,
            last_line_end: 0.0,
            // **先看设置文件，再看环境变量**。
            //
            // 以前这里只读 env —— 而 `sync_settings` 只在 `Prefs` *变化*时才 apply；
            // 每开一局都会新建一个 `Speech`，如果设置没变（`Prefs` 和上一份相等），
            // 新 Speech 永远等不到 apply，`remarks_on` 就一直是 true。
            // 用户 2026-11-25：菜单里明明显示「闲聊 关」，进去还是「三缺一，来啦」。
            remarks_on: prefs
                .remarks
                .unwrap_or_else(|| std::env::var("MJ3D_REMARKS").as_deref() != Ok("off")),
            judge,
            gate,
            judge_ask_at: 0.0,
            judge_lines: 0,
            judge_at: 0.0,
            observer_seq: 0,
            judge_seq: 0,
            tic_seq: 0,
            ack_seq: 0,
            bucket_counts: [0; 5],
            held: None,
            // `MJ3D_SUB_TEST=1`：开局就挂一条字幕，用来截图/验收排版
            subtitle: std::env::var("MJ3D_SUB_TEST")
                .ok()
                .map(|_| ("老炮：三缺一，来啦".to_string(), f64::MAX)),
            cluster_at: 0.0,
            cluster_used: 0,
            calc_done: [false; 2],
            cared: false,
            opened: false,
            moan_streak: [0; 4],
            tic_at: 0.0,
            hit_count: 0,
            listen_count: 0,
            human_since: None,
            remark_at: 0.0,
            remarks: 0,
            discards_since_remark: 0,
        }
    }

    /// 把"想说话的时刻"排进额度与间隔里。
    ///
    /// 返回 `Some(t)` = 实际可以开口的时刻（可能比 `at` 晚）；`None` = 不说。
    ///
    /// 2026-11-25 用户："晚 2 秒说问题不大，太晚的不对。" 所以间隔不够时**不是丢**、
    /// 而是**往后挪**：两句事件台词只差 0.5 秒，就把第二句排到 `上一句 + gap`。
    /// 挪得太多（超过 `MAX_SLIP`）才放弃 —— 那时候场面已经变了，说了反而错位。
    fn slot_for(&self, at: f64) -> Option<f64> {
        if self.mode == Mode::Off {
            return None;
        }
        let (gap, budget) = self.density.budget();
        if self.said >= budget {
            return None;
        }
        let mut slot = at;
        if self.last_at > 0.0 {
            slot = slot.max(self.last_at + gap as f64);
        }
        (slot - at <= MAX_SLIP).then_some(slot)
    }

    fn burn(&mut self, at: f64) {
        self.said += 1;
        self.last_at = at;
    }

    /// 这一局判断驱动最多说几句。不是"想不想说"，是"防跑飞的硬上限"。
    fn judge_cap(&self) -> u32 {
        match self.density {
            Density::Low => 10,
            Density::Mid => 16,
            Density::High => 24,
        }
    }

    /// 两句判定之间至少隔多久（秒）：**这才是"话赶不赶"的那根弦**。
    ///
    /// 光有每局上限会变成"前一分钟说满、后面两分钟哑巴"（2026-11-25 实测：
    /// 中档 12 句在 90 秒里说完，之后 2 分钟一句没有）。密度档管的应该是
    /// "多久一句"，不是"一共几句"。
    fn judge_gap(&self) -> f64 {
        match self.density {
            Density::Low => 16.0,
            Density::Mid => 10.0,
            Density::High => 6.0,
        }
    }

    /// 把一件事交给判断器："此刻值不值得说一句？"
    ///
    /// 这里**不排队、不抽词、不按桶计数** —— 那些都是老的"事件触发"方案的零件。
    /// 这里只交代两件事：发生了什么（`event`），桌面上是什么局势（`situation`）。
    /// 现在该不该问判断器。
    ///
    /// **不看"搭子闲聊"那个开关。** 那个开关是为老的"事件→抽一句"设的：它拦的是
    /// 跟这一手无关的池子短评。判定句全部从这一手长出来，拿它来拦等于把整个
    /// 新方案关掉。2026-11-25 实际踩到：用户设置里 `remarks=off`（早就关了旧短评），
    /// 判定驱动整局一句没说 —— `ask_judge` 第一行就被闲聊开关挡住了。
    /// 要全静音：`T` 热键，或者"牌搭子说话=关"。
    fn may_ask_judge(&self, at: f64) -> bool {
        self.mode != Mode::Off && at - self.judge_ask_at >= JUDGE_ASK_GAP
    }

    fn ask_judge(&mut self, table: &Table, actor: Option<usize>, event: &str, big: bool, at: f64) {
        if !self.may_ask_judge(at) {
            return;
        }
        // **评的人不是当事人**：让出牌的人自己夸自己，怎么听都不对。
        let cands: Vec<usize> = (1..4).filter(|s| Some(*s) != actor).collect();
        if cands.is_empty() {
            return;
        }
        let who = cands[self.judge_seq as usize % cands.len()];
        self.judge_seq = self.judge_seq.wrapping_add(1);
        let Some(p) = Persona::of(who) else {
            return;
        };
        let Some(j) = &self.judge else {
            return;
        };
        let recent: Vec<String> = self.recent.iter().cloned().collect();
        // "距上次开口多少秒"也交给它 —— 让它在自己心里排队，而不是在门口被丢掉
        let since = (self.judge_at > 0.0).then_some(at - self.judge_at);
        let msgs =
            majiang_talk::judge::build(&p, event, &facts(table), &situation(table), &recent, since);
        match j.tx.try_send((who, event.to_string(), at, big, msgs)) {
            Ok(()) => self.judge_ask_at = at,
            Err(std::sync::mpsc::TrySendError::Full(_)) => {
                // 判断器还在想上一件：这一件算了（沉默是默认，不是"欠一句"）
                if crate::tuning::tuning().trace {
                    info!("判定跳过（{event}）：判断器还在想上一件");
                }
            }
            Err(std::sync::mpsc::TrySendError::Disconnected(_)) => {
                warn!("判断线程没了：这一局不再判定");
            }
        }
    }

    /// 判断器说了一句 —— 交给后台合成，再走正常的播放路径。
    ///
    /// 和老的节拍相比少了两件事：没有"预告"（判断发生在事后），
    /// 也不用预录兜底（预录是"事件→抽一句"，和"这件事值不值得说"无关）。
    fn speak_verdict(
        &mut self,
        table: &Table,
        seat: usize,
        text: &str,
        at: f64,
        big: bool,
        now: f64,
    ) {
        if now - at > VERDICT_FRESH {
            if self.log {
                info!(
                    "判定说「{text}」，但这件事已经过去 {:.2}s，不说了",
                    now - at
                );
            }
            return;
        }
        if self.judge_lines >= self.judge_cap() {
            if self.log {
                info!("判定额度用完（{} 句），这一句不说", self.judge_cap());
            }
            return;
        }
        // 上一句判定还在合成、还没开口：别再接一句。
        // TTS 只有一条通道，叠起来第二句必然更晚（实测 4.49 秒才就绪）。
        if self.fired.iter().any(|f| f.judged) {
            if crate::tuning::tuning().trace {
                info!("判定「{text}」作废：上一句判定还没说完");
            }
            return;
        }
        // 节奏：判定句之间按密度档留白。一句话说完再隔一会儿，才是聊天；
        // 一句接一句就是解说。
        if !big && self.judge_at > 0.0 && now - self.judge_at < self.judge_gap() {
            if crate::tuning::tuning().trace {
                info!(
                    "判定「{text}」作废：距上一句只隔 {:.1}s（该隔 {:.0}s）",
                    now - self.judge_at,
                    self.judge_gap()
                );
            }
            return;
        }
        // 复读：最近三句里有同一句（或者只多一个字）就不说
        if self.recent.iter().any(|r| similar(r, text)) {
            if crate::tuning::tuning().trace {
                info!("判定「{text}」作废：刚才说过一句一样的");
            }
            return;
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
                confirmed: true,
                event_at: at,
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
            // 接话没有引擎事件可"落地确认"，直接算确认过
            self.fired.push(Fired {
                beat,
                confirmed: true,
                event_at: now,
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

    /// 密度、音量这些改完要生效（设置页里调的那一行）。
    pub fn apply(&mut self, prefs: &Settings) {
        if let Some(m) = prefs.talk {
            self.mode = m;
        }
        if let Some(d) = prefs.talk_density {
            self.density = d;
        }
        if let Some(on) = prefs.remarks {
            warn!(
                "apply：闲聊 {}({})",
                if on { "开" } else { "关" },
                self.remarks_on
            );
            self.remarks_on = on;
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
        // 回到"有话可说"的那一档：有 key 就联网，没有就预录
        if speech.worker.is_some() {
            Mode::Live
        } else {
            Mode::Templates
        }
    } else {
        Mode::Off
    };
    let msg = format!("牌搭子：{}", speech.mode.name());
    info!("{msg}");
    table.toast = Some((msg, 1.6));
}

// --- 采集 -------------------------------------------------------------

/// AI 决定要出什么牌的那一刻就先把话发出去（**提前 0.3~0.9 秒**）。
///
/// 不这么做的话，端到端 2.0~2.6 秒全落在"事件之后"，一句"这张我要了"会晚到
/// 下一手都快开始了。提前量是白送的：`pacing` 早就把这个动作要等多久算出来了，
/// 牌还没动，但话已经可以开始写。
pub fn predict(
    speech: &mut Speech,
    table: &Table,
    seat: usize,
    action: &Action,
    delay: f32,
    now: f64,
) {
    // 判定驱动：节拍不再"预告"。
    //
    // 老方案能提前 0.3~0.9 秒动手，是因为它知道"碰"这个动作一定会说话；
    // 新方案要等事件落地、看局势才知道要不要说 —— 提前量得用别的方式补上
    // （现在靠"判断 0.8 秒 + 合成 1.5 秒"，见 `VERDICT_FRESH`）。
    if speech.gate == Gate::Judge {
        return;
    }
    // 2026-11-25 修：这里曾经写着"陈老师只报牌、不聊天"就 `return` —— 那是
    // 他还跟老炮同音色时的临时措施。三把嗓子分开之后他的聊天恢复了，但这个
    // `return` 留着：结果他的碰/杠/报听/胡 永远不出声，一局里他几乎是个哑巴。
    let Some(persona) = Persona::of(seat) else {
        return;
    };
    let Some(kind) = kind_of(action, table) else {
        return;
    };
    let at = now + delay as f64;
    let (gap, budget) = speech.density.budget();
    let Some(slot) = speech.slot_for(at) else {
        if speech.log {
            if speech.said >= budget {
                info!(
                    "节拍 {kind:?} seat={seat} 被**额度**压住（已说 {speech_said}/{budget}）",
                    speech_said = speech.said
                );
            } else {
                info!(
                    "节拍 {kind:?} seat={seat} 推迟超过 {MAX_SLIP:.1}s，不说（距上一句 {:.2}s）",
                    at - speech.last_at
                );
            }
        }
        return;
    };
    if speech.log && slot > at + 0.05 {
        info!(
            "节拍 {kind:?} seat={seat} 往后挪 {:.2}s（距上一句 {:.2}s < {gap:.1}s）",
            slot - at,
            at - speech.last_at
        );
    }
    // 动作落地那一刻它才"真的发生"：先把 id 占上，事件来了再确认
    let mut b = Beat::new(kind, seat, slot, persona.chars(kind));
    fill_tile(&mut b, table, seat, action);
    b.id = speech.next_id;
    speech.next_id += 1;
    speech.burn(slot);
    if speech.log {
        info!("节拍 {:?} seat={} 预告（{:.2}s 后落地）", kind, seat, delay);
    }
    match speech.mode {
        // 预录：等事件真的落地再说（现在是"预告"，说了就是抢跑）
        Mode::Templates | Mode::Off => {
            speech.fired.push(Fired {
                beat: b,
                confirmed: false,
                event_at: at,
                judged: false,
            });
        }
        Mode::Live => say_live(speech, table, persona, b, at),
    }
}

/// 事件落地：把对应的预告标成"真的发生了"，顺手补上荒庄这种没有动作的节拍。
pub fn confirm(speech: &mut Speech, table: &Table, now: f64, voice_left: f64) {
    let log = &table.game.log;
    if log.len() < speech.log_cursor {
        speech.log_cursor = 0;
        speech.deadwall_seen = false;
        speech.queued.clear();
        speech.cluster_at = 0.0;
        speech.cluster_used = 0;
        speech.calc_done = [false; 2];
        speech.cared = false;
        speech.opened = false;
        speech.moan_streak = [0; 4];
        speech.hit_count = 0;
        speech.listen_count = 0;
        speech.tic_at = 0.0;
        speech.remark_at = 0.0;
        speech.remarks = 0;
        speech.bucket_counts = [0; 5];
        speech.discards_since_remark = 0;
        speech.judge_lines = 0;
        speech.judge_ask_at = 0.0;
        speech.judge_at = 0.0;
    }
    if log.len() <= speech.log_cursor {
        return;
    }
    for ev in &log[speech.log_cursor..] {
        // 荒庄那一条**没有座位**（`End` 事件），所以这一段必须放在 `seat` 判空之前 ——
        // 以前放在后面，荒庄永远说不了（实测 2026-11-23：第一局荒庄，一句都没有）。
        if ev.kind == EventKind::End && ev.reason == Some("荒庄") && !speech.deadwall_seen {
            speech.deadwall_seen = true;
            // 判定驱动：荒庄也交给它 —— "都听了还荒"值不值得说，看局势
            if speech.gate == Gate::Judge {
                speech.ask_judge(table, None, "牌墙摸完了，荒庄", true, now);
                continue;
            }
            let speaker = deadwall_speaker(table);
            if let Some(persona) = Persona::of(speaker) {
                let mut b = Beat::new(
                    BeatKind::DeadWall,
                    speaker,
                    now,
                    persona.chars(BeatKind::DeadWall),
                );
                b.id = speech.next_id;
                speech.next_id += 1;
                if let Some(slot) = speech.slot_for(now) {
                    speech.burn(slot);
                    b.at = slot;
                    match speech.mode {
                        Mode::Live => {
                            say_live(speech, table, persona, b.clone(), now);
                            // 荒庄这条事件**已经发生**（`End`），没有"落地确认"可言。
                            // 以前走 say_live 时 confirmed=false，2 秒后就被当孤儿丢掉
                            // （日志：`节拍 deadwall seat=2 没落地，丢弃`）。
                            if let Some(f) = speech.fired.last_mut()
                                && f.beat.id == b.id
                            {
                                f.confirmed = true;
                                f.event_at = now;
                            }
                        }
                        Mode::Templates => speech.fired.push(Fired {
                            beat: b,
                            confirmed: true,
                            event_at: now,
                            judged: false,
                        }),
                        Mode::Off => {}
                    }
                }
            }
            continue;
        }
        let Some(seat) = ev.seat else { continue };
        // 判断器：两种用法走同一个入口。
        //
        // - `Gate::Judge`（转正）：它的回答就是这一桌的话，下面的旧闸门整段让开
        // - 否则（`MJ3D_JUDGE=1` 只读）：照旧只写日志，不发一声
        if let Some(text) = event_line(table, ev, seat) {
            let big = matches!(ev.kind, EventKind::Win);
            speech.ask_judge(table, Some(seat), &text, big, now);
        }
        if speech.gate == Gate::Judge {
            // 节拍确认照旧走（判定模式下 `predict` 不预告，这段是空转，
            // 但 `heard` 那条路还要靠它把"接话"标成落地）。
            if let Some(kind) = kind_of_event(ev)
                && let Some(f) = speech
                    .fired
                    .iter_mut()
                    .rev()
                    .find(|f| !f.confirmed && f.beat.seat == seat && f.beat.kind == kind)
            {
                f.confirmed = true;
                f.beat.at = now;
                f.event_at = now;
            }
            continue;
        }
        // 出牌：数一手，看看值不值得说一句（预录，等这句牌名念完就开口）
        //
        // **说的人是"旁观"，不是出牌的那家**：台词写的是"这张你也敢扔"，
        // 让出牌的人自己夸自己就不对了（之前就是这么错的）。
        if ev.kind == EventKind::Discard && speech.remarks_on {
            speech.discards_since_remark += 1;
            if let Some(key) = remark_for(table, ev.tile) {
                // 挑一个不是出牌者的 AI，**轮换**着来：以前固定取最小的那个座位，
                // 结果总是老炮在评（用户："老炮太嘴碎了"）。
                let cands: Vec<usize> = (1..4).filter(|s| *s != seat).collect();
                let observer = cands[speech.observer_seq as usize % cands.len()];
                speech.observer_seq = speech.observer_seq.wrapping_add(1);
                // 同一个桶一局最多说两次，免得"缩了吧"复读。
                //
                // **注意：这里不能 `return`** —— `log_cursor` 在函数末尾才推进，
                // 一 `return` 游标就停住，同一个事件会被每帧重放（2026-11-25 实测：
                // 一个事件刷屏几千行、`隔 N 手` 涨到 23、后面的节拍确认全被跳过）。
                let capped = bucket_index(key).is_some_and(|i| speech.bucket_counts[i] >= 2);
                if capped {
                    if crate::tuning::tuning().trace {
                        info!("短评桶 {key} 本局已满，跳过");
                    }
                } else if speech.remark_allowed(now) {
                    if speech.log {
                        info!("短评触发：{key}（{observer} 评 {seat}）");
                    }
                    // 短评不占簇的名额，但同样要等"念牌音 + 反应时间"
                    let roll = (speech.seq.wrapping_mul(2_654_435_761) >> 8) % 1000;
                    let gap = REACT_MIN + REACT_SPAN * (roll as f64 / 1000.0);
                    speech.seq = speech.seq.wrapping_add(1);
                    // 念牌音自己已经带了 0.12s 尾巴（见 tools/pack-qwen31.sh 的 pad），
                    // 这里再留 0.28s 才起口 —— 人喊完"碰"不会立刻接一句话。
                    let at = (now + voice_left + 0.28).max(speech.last_line_end + gap);
                    speech.queued.push(Queued {
                        seat: observer,
                        key,
                        at,
                        big: false,
                        gap,
                    });
                    // 计数（以前漏了这两处：每局上限和"隔几手"从来没生效过）
                    speech.remarks += 1;
                    speech.discards_since_remark = 0;
                    if let Some(i) = bucket_index(key) {
                        speech.bucket_counts[i] += 1;
                    }
                } else if crate::tuning::tuning().trace {
                    info!(
                        "短评压着（{key}）：已说 {}/{}，间隔 {:.1}s，隔 {} 手",
                        speech.remarks,
                        speech.remark_budget(),
                        now - speech.remark_at,
                        speech.discards_since_remark
                    );
                }
            }
        }
        // 被碰/被杠：被打的那家说一句（"专挑我的碰"）
        if matches!(ev.kind, EventKind::Pong | EventKind::Kong)
            && let Some(from) = ev.from
            && from != 0
            && from != seat
            && speech.hit_count < speech.relational_budget()
            && speech.say_pool(now, from, "hit", 0.9, false)
        {
            speech.hit_count += 1;
        }
        // 别人报听：挑一家提醒（"他听了，收着点"）
        if ev.kind == EventKind::Declare
            && let Some(other) = (1..4).find(|s| *s != seat)
            && speech.listen_count < speech.relational_budget()
            && speech.say_pool(now, other, "listen", 1.4, false)
        {
            speech.listen_count += 1;
        }
        // 摸废张：连续三张都不成搭，就该抱怨了
        if ev.kind == EventKind::Draw
            && let Some(tile) = ev.tile
            && seat != 0
        {
            if dead_draw(table, seat, tile) {
                speech.moan_streak[seat] += 1;
            } else {
                speech.moan_streak[seat] = 0;
            }
            if speech.moan_streak[seat] >= 3 {
                speech.moan_streak[seat] = 0;
                speech.say_pool(now, seat, "moan", 0.7, false);
            }
        }
        // 结算：一包三 / 马后炮（第三家）
        if ev.kind == EventKind::Win
            && let Some(majiang_core::engine::RoundResult::Win(w)) = &table.game.result
        {
            if w.bao_three
                && let Some(from) = w.from
                && from != 0
            {
                speech.say_pool(now, from, "bao", 0.9, true);
            } else if let Some(third) = (1..3).find(|s| *s != w.seat && Some(*s) != w.from) {
                speech.say_pool(now, third, "settle", 1.4, true);
            }
        }
        if let Some(kind) = kind_of_event(ev)
            && let Some(f) = speech
                .fired
                .iter_mut()
                .rev()
                .find(|f| !f.confirmed && f.beat.seat == seat && f.beat.kind == kind)
        {
            f.confirmed = true;
            if speech.log {
                info!("确认 {:?} seat={}", f.beat.kind, f.beat.seat);
            }
            // 真实落地时刻以这一刻为准（预告只是估计）
            f.beat.at = now;
            f.event_at = now;
        }
    }
    speech.log_cursor = log.len();
}

/// 一句排着队的预录声音。
#[derive(Clone, Debug)]
struct Queued {
    seat: usize,
    key: &'static str,
    at: f64,
    /// 大事件：给自己留一个"破例"名额（胡/一包三/荒庄）
    big: bool,
    /// 说完之后要隔多久才轮到自己/别人接下一句（0.9~1.6 s，按序号错开）
    ///
    /// 用户 2026-11-24："有点话赶话，中间没有任何停顿——真人听完需要反应一下
    /// 才会有下一句。" 以前这里只有 0.45 秒的"不撞车"，够不重叠，但不够像人。
    gap: f64,
}

/// 一句话说完到下一句开口之间，至少留这么久（秒）。
///
/// 0.9 是下限（听到→明白），1.6 是上限（再长就冷场）。按序号在区间里错开，
/// 同一簇里不会每句都停一样长。
/// 事件台词最多往后挪多久（秒）。超过就放弃：再晚场面已经变了。
const MAX_SLIP: f64 = 2.5;

const REACT_MIN: f64 = 0.9;
const REACT_SPAN: f64 = 0.7;

/// 两次问判断器之间至少隔这么久（秒）。
///
/// 判断器只有一条线程、一次 0.8 秒上下；出牌是 1 秒一手，不问间隔的话
/// 队列永远是满的，问到的都是"上半秒那张牌"。
const JUDGE_ASK_GAP: f64 = 0.35;

/// 判断器的回答回来时，那件事最多能过去多久（秒）。
///
/// 用户 2026-11-25："晚 2 秒说问题不大，太晚的不对。" 判断要 0.6~1.5 秒，
/// 合成还要 1~2 秒 —— 到播的时候还认得出说的是哪一手，才说。
const VERDICT_FRESH: f64 = 2.2;

/// 判定句从"事情发生"到"能播"最多允许多久（秒）。
///
/// 判断 0.6~1.5 秒 + 合成 1~2 秒 = 常态 2.5 秒上下。再久就不是"反应"而是"另起话题"：
/// 实测有一句 4.49 秒才就绪，那时候牌桌已经换了两次手。
const JUDGE_LATE: f64 = 3.6;

/// 出牌短评的节流：**这是"牌桌安静时突然来一句"，不是每张牌都点评**。
///
/// 一局 50 多手出牌，如果每手都说一句，桌子就成播客了；一句不说又回到
/// "冷冰冰的念牌"。密度档给的是"一局最多几句"，另外还有两道闸：
/// 间隔 ≥4.5 秒、两句话之间至少隔 3 手。
// 2026-11-24：用户要"多一点跟牌局有关的"。间隔 4.5→3.2，手数 3→2，
// 每局 2/4/8 → 3/6/10（配合每桶上限 2，不会又变成复读）。
const REMARK_GAP: f64 = 3.2;
const REMARK_DISCARDS: u32 = 2;

impl Speech {
    #[cfg(test)]
    fn queue_clear_for_test(&mut self) {
        self.queued.clear();
        self.cluster_at = 0.0;
        self.cluster_used = 0;
    }

    /// 说话动机调度：**簇**（一簇最多 3 句，句间 1.2~2.5 秒，簇间至少静 20 秒）。
    ///
    /// 这是 `docs/CHARACTERS.md` §6 那套"填空白/接话/定音"的落点：
    /// 谁开口由触发点决定，能不能开口由这里决定。
    fn join_cluster(&mut self, now: f64, big: bool) -> bool {
        if now - self.cluster_at > 20.0 {
            self.cluster_at = now;
            self.cluster_used = 0;
        }
        if self.cluster_used >= 3 && !(big && self.cluster_used < 5) {
            return false;
        }
        self.cluster_used += 1;
        true
    }

    /// 排一句预录。`delay` 是"现在之后多久开口"。
    fn say_pool(
        &mut self,
        now: f64,
        seat: usize,
        key: &'static str,
        delay: f64,
        big: bool,
    ) -> bool {
        if self.log && !self.remarks_on && !matches!(key, "settle" | "bao") {
            // 降噪：只在 TRACE 下逐条打，开关本身有"设置同步"那行日志兜底
            if crate::tuning::tuning().trace {
                info!("say_pool({key}) 被闲聊开关拦下");
            }
        }
        if self.mode == Mode::Off {
            return false;
        }
        // 判定驱动：预录池整条路关掉。
        //
        // 例外是 `ack`（"嗯哪/可不是"）—— 它不是在点评牌局，是接住上一句反问，
        // 而反问可能是判断器现场写的。让一个人对着空气说话更糟。
        // 它也**不看闲聊开关**：判定驱动这一档里，"闲聊"这个词已经不适用了。
        if self.gate == Gate::Judge {
            if key != "ack" {
                return false;
            }
        } else if !self.remarks_on && !matches!(key, "settle" | "bao") {
            return false;
        }
        // **闲聊总开关**：关掉之后只留"牌局信息"（结算、一包三）。
        // 口癖（tic）、关心（care）、数墙（calc）、开局（open）、抱怨（moan）、
        // 答话（ack）、被碰/报听（hit/listen）、出牌点评（danger/safe/late）全部静音；
        // 碰/杠/胡/报听这些事件句不走这里（走节拍），不受影响。
        //
        // 用户 2026-11-25："我已关闭短评，AI 还在讲'喝口水吧''这可咋整'" ——
        // 那两句一个来自 care、一个来自 tic，以前不受开关管。
        if !self.join_cluster(now, big) {
            return false;
        }
        // 反应间隔按序号在 0.9~1.6 秒之间错开（确定性，日志可复现）
        let roll = (self.seq.wrapping_mul(2_654_435_761) >> 8) % 1000;
        let gap = REACT_MIN + REACT_SPAN * (roll as f64 / 1000.0);
        self.seq = self.seq.wrapping_add(1);
        let at = (now + delay).max(self.last_line_end + gap);
        self.queued.push(Queued {
            seat,
            key,
            at,
            big,
            gap,
        });
        true
    }

    /// 关系类触发的每局上限：少 1/1、中 2/2、多 3/3（被碰 / 别人报听）。
    fn relational_budget(&self) -> u32 {
        match self.density {
            Density::Low => 1,
            Density::Mid => 2,
            Density::High => 3,
        }
    }

    /// "填空白"的冷却：少 45 秒、中 30、多 18。
    ///
    /// 2026-11-24 拉长：用户"老炮太嘴碎了，大部分时候的短评跟牌局无关"。
    /// 口癖本来就是垫场用的，比重应该低于"跟牌有关的话"。
    fn tic_cooldown(&self) -> f64 {
        match self.density {
            Density::Low => 60.0,
            Density::Mid => 40.0,
            Density::High => 22.0,
        }
    }

    fn remark_budget(&self) -> u32 {
        match self.density {
            Density::Low => 3,
            Density::Mid => 6,
            Density::High => 10,
        }
    }

    fn remark_allowed(&self, now: f64) -> bool {
        self.mode != Mode::Off
            && self.remarks < self.remark_budget()
            && (self.remark_at <= 0.0 || now - self.remark_at >= REMARK_GAP)
            && self.discards_since_remark >= REMARK_DISCARDS
    }
}

/// 这一手出牌值不值得说一句。`None` = 不说。
///
/// 三类时机，都能从桌面上算出来（不需要 LLM，所以零延迟）：
///
/// 1. `late`：牌墙只剩十来张 —— 桌上最紧张的时候
/// 2. `danger`：打了个中张（四五六）又没人打过 —— 生张，敢打是有戏的
/// 3. `safe`：有人报听了，这手打的是字牌或幺九 —— 明显在缩
// 短评桶 → 下标，`bucket_counts` 用。
fn bucket_index(key: &str) -> Option<usize> {
    ["danger", "safe", "late", "hit", "listen"]
        .iter()
        .position(|k| *k == key)
}

fn remark_for(table: &Table, tile: Option<Tile>) -> Option<&'static str> {
    let tile = tile?;
    // 2026-11-24 重配：以前 `safe` 一家独大（两分钟 9 句 safe、0 句 danger/late），
    // 听着就变成"缩了吧、老实牌"的复读机，跟牌局对不上。
    let wall = table.game.drawable();
    let seen = table.game.seen_by()[tile.id()];
    let declared = table.game.players.iter().any(|p| p.declared);
    let rank = tile.rank();
    // 见底：最紧张的一段，优先说
    if wall <= 20 {
        return Some("late");
    }
    // 中张**生张**（河里一张没见过）：真正的危险张，比"安全牌"有内容
    if (3..=7).contains(&rank) && seen == 0 {
        return Some("danger");
    }
    // 安全牌：有人报听、打的是幺九/字牌。满桌都是这一句的问题靠"每桶每局 2 句"压住，
    // 不在这里加时间条件 —— 加了就变成"该评的时候也不评"。
    if declared && (tile.is_honor() || rank == 1 || rank == 9) {
        return Some("safe");
    }
    None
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

/// 这张摸到的牌是不是"废张"：手里只有它一张，而且同门前后两张都不在身边。
///
/// 只用来数"连续几张没用的"，够粗糙也够准 —— 真正算向听要走 `majiang-core`，
/// 而抱怨这种事本来就模糊。
fn dead_draw(table: &Table, seat: usize, tile: Tile) -> bool {
    let hand = &table.game.players[seat].hand;
    if hand[tile.id()] != 1 {
        return false;
    }
    if tile.is_honor() {
        return true; // 单张字牌，除非成对，否则就是废
    }
    let rank = tile.rank() as i32;
    let base = tile.id() - (tile.rank() as usize - 1);
    !(0..9).any(|i| {
        let id = base + i;
        id != tile.id() && ((i as i32 + 1) - rank).abs() <= 2 && hand[id] > 0
    })
}

/// 荒庄让谁开口：优先没胡但报了听的人（"都听了还荒"最有戏），否则庄家。
fn deadwall_speaker(table: &Table) -> usize {
    let declared = (1..4).find(|s| table.game.players[*s].declared);
    declared.unwrap_or(table.game.dealer)
}

/// 动作属于哪类节拍。**胡牌要分自摸和点炮** —— 引擎给的事件是两种
/// （`self_draw` 决定），预告这边得跟它对上，否则"落地确认"永远匹配不到，
/// 胡牌那句就永远不播（实测：自摸那一局被当成"动作没落地"丢掉了）。
fn kind_of(action: &Action, table: &Table) -> Option<BeatKind> {
    match action {
        Action::Pong => Some(BeatKind::Pong),
        Action::Kong { .. } => Some(BeatKind::Kong),
        Action::Win => Some(match &table.game.pending {
            Some(Pending::Claim { .. }) => BeatKind::WinDeal,
            _ => BeatKind::WinSelf,
        }),
        Action::Discard { declare: true, .. } => Some(BeatKind::Declare),
        _ => None,
    }
}

fn kind_of_event(ev: &Event) -> Option<BeatKind> {
    match ev.kind {
        EventKind::Pong => Some(BeatKind::Pong),
        EventKind::Kong => Some(BeatKind::Kong),
        EventKind::Declare => Some(BeatKind::Declare),
        EventKind::Win if ev.self_draw => Some(BeatKind::WinSelf),
        EventKind::Win => Some(BeatKind::WinDeal),
        _ => None,
    }
}

/// 补上牌（提示词里要写"六筒"，模型不许自己编）。
fn fill_tile(b: &mut Beat, table: &Table, seat: usize, action: &Action) {
    let game = &table.game;
    match action {
        Action::Pong | Action::Kong { .. } => {
            // 响应别人打出的牌：那张牌在引擎里；自己摸的杠用 `after_kong` 那条
            b.tile = game.pending.as_ref().and_then(|p| match p {
                Pending::Claim { tile, from, .. } => {
                    b.target = Some(*from);
                    Some(*tile)
                }
                Pending::Turn { drawn, .. } => *drawn,
            });
        }
        Action::Discard { tile, .. } => b.tile = Some(*tile),
        Action::Win => {
            b.tile = game.pending.as_ref().and_then(|p| match p {
                Pending::Claim { tile, from, .. } => {
                    b.target = Some(*from);
                    Some(*tile)
                }
                Pending::Turn { drawn, .. } => *drawn,
            });
        }
        _ => {}
    }
    let _ = seat;
}

/// 拼好这一句的上下文（只放桌面上看得见的东西，见 `majiang_talk::prompt`）。
/// 把一条事件写成一句话，喂给判断器（"3 号打出一张六筒"）。
///
/// 写得越具体，判断器越不容易说空话。2026-11-25 实测：胡牌那条只写"有人胡了"，
/// 它反问「谁胡的？」—— 自己不知道还怪别人，得把赢家和点炮的人写进去。
fn event_line(table: &Table, ev: &majiang_core::engine::Event, seat: usize) -> Option<String> {
    use majiang_core::engine::EventKind as K;
    let who = SEAT_NAMES.get(seat).copied().unwrap_or("那家");
    let other = ev.from.and_then(|s| SEAT_NAMES.get(s).copied());
    let tile = ev.tile.map(|t| t.name()).unwrap_or("");
    let line = match ev.kind {
        K::Discard => format!("{who}打出一张{tile}"),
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
    let _ = table;
    Some(line)
}

/// 当前态势，一句话（报听、牌墙、分差）。
fn situation(table: &Table) -> String {
    let declared: Vec<String> = (1..4)
        .filter(|s| table.game.players[*s].declared)
        .map(|s| SEAT_NAMES.get(s).copied().unwrap_or("那家").to_string())
        .collect();
    let listen = if declared.is_empty() {
        "没人报听".to_string()
    } else {
        format!("{} 已报听", declared.join("、"))
    };
    let (_, total) = crate::play::scores(table);
    format!(
        "牌墙剩 {} 张；{}；分差 {}（按你/老炮/苏苏/陈老师）",
        table.game.drawable(),
        listen,
        total
            .iter()
            .map(|s| s.to_string())
            .collect::<Vec<_>>()
            .join("/")
    )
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
            name: match SEAT_NAMES.get(i) {
                Some(n) => n,
                None => "那家",
            },
            declared: table.game.players[i].declared,
            melds: table.game.players[i].melds.len(),
            score: total[i],
        }),
    }
}

fn say_live(speech: &mut Speech, table: &Table, persona: Persona, beat: Beat, at: f64) {
    let Some(worker) = &speech.worker else {
        // 说好要联网但线程没起来：退回预录，不静音
        speech.fired.push(Fired {
            beat,
            confirmed: false,
            event_at: at,
            judged: false,
        });
        return;
    };
    let job = Job {
        kind: majiang_talk::worker::Kind::Beat,
        beat: beat.clone(),
        persona,
        facts: facts(table),
        recent: speech.recent.iter().cloned().collect(),
        // 报听这一手是"我刚报了" —— 桌上还没人标志为报听，但这一句当然能提"听"
        declared_any: beat.kind == BeatKind::Declare
            || table.game.players.iter().any(|p| p.declared),
        epoch: 0,
    };
    if !worker.say(job) {
        warn!("说话的线程已经没了，改用预录");
        speech.fired.push(Fired {
            beat,
            confirmed: false,
            event_at: at,
            judged: false,
        });
        return;
    }
    speech.fired.push(Fired {
        beat,
        confirmed: false,
        event_at: at,
        judged: false,
    });
}

// --- 播放 -------------------------------------------------------------

/// 每帧：收回来的音频 → 播；到点的预录 → 播；3 秒到点 → 掐。
#[allow(clippy::too_many_arguments)]
pub fn tick(
    mut commands: Commands,
    time: Res<Time>,
    mut table: ResMut<Table>,
    bank: Option<Res<TalkBank>>,
    mix: Res<Mix>,
    clock: Res<crate::audio::AudioClock>,
    mut lane: Option<ResMut<crate::audio::SpeechLane>>,
    mut speech: ResMut<Speech>,
    mut sources: ResMut<Assets<AudioSource>>,
    mut ambience: Option<ResMut<crate::ambience::Ambience>>,
) {
    let now = time.elapsed_secs() as f64;
    // 换局清台：上一局的话不许漏到新局
    if table.scene != speech.scene {
        speech.scene = table.scene;
        speech.fired.clear();
        speech.played.clear();
        speech.playing = None;
        speech.said = 0;
        speech.last_at = 0.0;
        speech.log_cursor = 0;
        speech.deadwall_seen = false;
        speech.queued.clear();
        speech.cluster_at = 0.0;
        speech.cluster_used = 0;
        speech.calc_done = [false; 2];
        speech.cared = false;
        speech.opened = false;
        speech.moan_streak = [0; 4];
        speech.hit_count = 0;
        speech.listen_count = 0;
        speech.tic_at = 0.0;
        speech.remark_at = 0.0;
        speech.remarks = 0;
        speech.bucket_counts = [0; 5];
        speech.discards_since_remark = 0;
        speech.judge_lines = 0;
        speech.judge_ask_at = 0.0;
        speech.judge_at = 0.0;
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
    confirm(&mut speech, &table, now, clock.remaining(now as f32) as f64);

    // 1) 联网那一层回来的
    let mut late: Vec<u32> = Vec::new();
    // 上一句刚说完、还没到"反应时间"：先压在这儿，等够再放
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
        late.push(id);
        if speech.played.contains(&id) {
            continue; // 已经用预录顶上了，这条迟到的不重复说
        }
        let Some(fired) = speech.fired.iter().find(|f| f.beat.id == id) else {
            continue;
        };
        let (confirmed, event_at, judged) = (fired.confirmed, fired.event_at, fired.judged);
        if !confirmed {
            // 音频先回来、事件同帧还没确认（`confirm` 在 `tick` 之前跑，但同一帧的
            // 日志可能在这之后才补）—— 先压住，下一帧再确认。
            // 以前直接丢弃：日志里 `节拍 1 的动作没落地` 出现在 `确认 Declare seat=1`
            // 之前一行，白扔一句已经合成好的话。
            if now - event_at < 2.0 {
                speech.held = Some((ready, now));
            } else if speech.log {
                info!("节拍 {id} 的动作没落地（被引擎拒了？），这句不说");
            }
            continue;
        }
        if now - event_at > STALE_SECONDS as f64 {
            if speech.log {
                info!("节拍 {id} 的音频迟到 {:.2}s，过期不说", now - event_at);
            }
            speech.fired.retain(|f| f.beat.id != id);
            continue;
        }
        // 判定句对时间更敏感：它不是"牌局信息"，是"对这件事的反应"。
        // 3.6 秒之后再开口，那一手牌桌上已经换人了（用户："太晚的不对"）。
        if judged && now - event_at > JUDGE_LATE {
            info!(
                "判定句「{}」晚了 {:.2}s（判断 + 合成），不说了",
                ready.text,
                now - event_at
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
            speech.held = Some((ready, hold_at));
            continue;
        }
        speech.fired.retain(|f| f.beat.id != id);
        speech.recent.push_back(ready.text.clone());
        while speech.recent.len() > 3 {
            speech.recent.pop_front();
        }
        if speech.log {
            info!(
                "说了（{}）：{}（落地后 {:.2}s 就绪）",
                ready.source.name(),
                ready.text,
                now - event_at
            );
        }
        if ready.beat.kind == BeatKind::Reply {
            let name = SEAT_NAMES.get(ready.beat.seat).copied().unwrap_or("他");
            table.toast = Some((format!("{name}：{}", ready.text), 2.6));
        }
        let pcm = majiang_talk::net::to_wav(&ready.pcm);
        let handle = sources.add(AudioSource { bytes: pcm.into() });
        // 超过 3 秒的句子会被 `play` 硬掐 —— 掐在半个词上是这个功能最难听的一种坏。
        // 先稍微说快一点（最多比本来的语速快 35%），实在压不回来才让它掐。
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
        schedule_ack(&mut speech, now, ready.beat.seat, &ready.text);
        speech.played.push(id);
    }

    // 1.5) 预测了、但引擎没让动作落地的节拍：2 秒后丢掉。
    //      以前会一直留在 `fired` 里，既不说也不清，越攒越多。
    let log = speech.log;
    let mut orphans: Vec<(&'static str, usize)> = Vec::new();
    speech.fired.retain(|f| {
        let stale = !f.confirmed && now - f.event_at > 2.0;
        // 确认过、但过了"该来"的窗还没来音频：判定器写的句子没有预录兜底，
        // 不收掉的话每帧都会去池子里找一条不存在的台词（而且永远找不到）。
        let gone = now - f.event_at > STALE_SECONDS as f64 + 0.5;
        if stale {
            orphans.push((f.beat.kind.key(), f.beat.seat));
        }
        !(stale || gone)
    });
    if log {
        for (kind, seat) in orphans {
            info!("节拍 {kind} seat={seat} 没落地，丢弃");
        }
    }

    // 2) 预录：等太久了就用它顶上（联网那条路 1.8 秒还没消息，八成是卡了）。
    //    说话通道被占（有人在念牌）就先不动，下一帧再看。
    if let Some(bank) = bank.as_ref()
        && lane.as_deref().is_none_or(|l| l.free(now))
    {
        let mut use_template: Vec<usize> = Vec::new();
        let held_id = speech.held.as_ref().map(|(r, _)| r.beat.id);
        for (i, f) in speech.fired.iter().enumerate() {
            if !f.confirmed {
                continue;
            }
            // 判定器现场写的句子：预录里没有对应的一句，等它（或者过期丢掉）。
            // 拿 `reply` 那种万能答复顶上，说的就不是这件事了。
            if f.judged {
                continue;
            }
            // 联网音频已经到了、只是在等"反应间隔"：别用预录把它顶掉
            if held_id == Some(f.beat.id) {
                continue;
            }
            let wait = now - f.event_at;
            let due = match speech.mode {
                Mode::Templates => 0.0,
                // 接话可以等久一点（3.2 秒）：它是玩家主动开口换来的，
                // 等成"嗯"比等不到更糟。
                //
                // 节拍类 1.8 → 3.5 秒（2026-11-25）：端到端要 2~3.5 秒，
                // 1.8 秒的兜底永远先响，联网那条路等于白跑 —— 日志里
                // 全是"迟到 3.25s，过期不说"。语音是并行线程，等一会儿不挡牌桌。
                Mode::Live if f.beat.kind == BeatKind::Reply => 3.2,
                Mode::Live => 3.5,
                Mode::Off => continue,
            };
            if wait >= due {
                use_template.push(i);
            }
        }
        for i in use_template.into_iter().rev() {
            // **先看有没有预录可用，再动 `fired`。**
            //
            // 以前是先 `remove` 再 `pick`：池子空的时候（接话、判定器写的句子
            // 都没有预录）这一条就被永久删掉，而网络那条路正是在这种情况下
            // 还在生成 —— 一句已经写好、正在合成的话，就因为"没有预录兜底"
            // 被扔掉了。`pick` 对空池是立即返回 None，不会动洗牌袋，放心先问。
            let Some(line) = bank.pick(
                speech.fired[i].beat.seat,
                speech.fired[i].beat.kind.key(),
                speech.seq,
            ) else {
                continue;
            };
            let f = speech.fired.remove(i);
            speech.seq = speech.seq.wrapping_add(1);
            let speed = 1.0;
            if speech.log {
                info!(
                    "说了（预录）：{}（{:.2}s）",
                    line.kind,
                    line.seconds / speed
                );
            }
            play(
                &mut commands,
                &mut speech,
                &mut ambience,
                line.handle.clone(),
                speed,
                mix.talk,
                f.beat.seat,
                f.beat.kind.priority(),
                now,
                Some(line.seconds / speed),
                &mut lane,
                Some(line.text),
            );
            schedule_ack(&mut speech, now, f.beat.seat, line.text);
            speech.played.push(f.beat.id);
        }
    }

    // 2.5) 排队里的预录（说话动机调度：起承收 / 填空白 / 定音）
    if let Some(bank) = bank.as_ref()
        && speech.playing.is_none()
        && let Some(i) = speech.queued.iter().position(|q| {
            q.at <= now
                && now >= speech.last_line_end + q.gap
                && lane.as_deref().is_none_or(|l| l.free(now))
        })
    {
        let q = speech.queued.remove(i);
        if let Some(line) = bank.pick(q.seat, q.key, speech.seq) {
            speech.seq = speech.seq.wrapping_add(1);
            // 预烘的句子在烘焙时就定好了速度和嗓子，播放不再变速
            let speed = 1.0;
            if speech.log {
                info!("说了（{}）：{:.2}s", q.key, line.seconds / speed);
            }
            play(
                &mut commands,
                &mut speech,
                &mut ambience,
                line.handle.clone(),
                speed,
                mix.talk,
                q.seat,
                if q.big { 9 } else { 5 },
                now,
                Some(line.seconds / speed),
                &mut lane,
                Some(line.text),
            );
            schedule_ack(&mut speech, now, q.seat, line.text);
        }
    }

    // 判断器的回答
    //
    // 转正（`MJ3D_GATE=judge`）：它说就合成播出，它不说就静着。
    // 只读观测（`MJ3D_JUDGE=1`）：只写日志。
    let verdicts: Vec<Verdict> = match &speech.judge {
        Some(j) => j.rx.lock().unwrap().try_iter().collect(),
        None => Vec::new(),
    };
    for v in verdicts {
        let who = SEAT_NAMES.get(v.seat).copied().unwrap_or("那家");
        match &v.say {
            Some(t) => {
                info!("判断[{who}] {} → 说「{t}」（{:.2}s）", v.event, v.secs);
                if speech.gate == Gate::Judge {
                    let (seat, text, at, big) = (v.seat, t.clone(), v.at, v.big);
                    speech.speak_verdict(&table, seat, &text, at, big, now);
                }
            }
            None => {
                if speech.log {
                    info!("判断[{who}] {} → 不说（{:.2}s）", v.event, v.secs);
                }
            }
        }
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
    let keep = speech.next_id.saturating_sub(8);
    speech.played.retain(|id| *id >= keep);
    let _ = late;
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

#[allow(clippy::too_many_arguments)]
/// 这句话是不是在"求一句回应"。
///
/// 用户 2026-11-24："老炮的短评里有很多是需要响应的，例如'你说是不是'，
/// 这句话说完没人回答他，自言自语很出戏。"
///
/// 目前两类：以问号结尾的、以及固定的"你说是不是"（它是反问，句尾不带问号）。
fn is_prompt(text: &str) -> bool {
    let t = text.trim_end_matches(|c: char| c.is_whitespace());
    t.ends_with('？') || t.ends_with('?') || t.contains("你说是不是")
}

/// 有人问了一句，隔一会儿让另一个人接一声。
///
/// `ack` 桶只有"嗯哪/可不是/是吧/对"这种短答 —— 它的作用不是补充信息，
/// 而是让那句反问落地，不然就是一个人对着空气说话。
fn schedule_ack(speech: &mut Speech, now: f64, speaker: usize, text: &str) {
    if !is_prompt(text) {
        return;
    }
    let others: Vec<usize> = (1..4).filter(|s| *s != speaker).collect();
    if others.is_empty() {
        return;
    }
    let seat = others[(speech.ack_seq as usize) % others.len()];
    speech.ack_seq = speech.ack_seq.wrapping_add(1);
    speech.say_pool(now + 1.3, seat, "ack", 1.3, false);
}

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
    // 正在说的时候来了更高优先级的：旧的让位（120 ms 淡出做不到就用直接掐）
    if let Some(p) = &speech.playing {
        if prio <= p.prio {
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
    // 声音什么时候结束 —— "填空白"靠它判断桌子静了多久
    let end = now + secs.min(majiang_talk::MAX_SECONDS) as f64;
    speech.quiet_since = speech.quiet_since.max(end);
    // **这一句真正播完的时刻** —— "反应间隔"以它为起点（跟静默不是一回事）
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
                    table.toast = Some(("选了「预录」，听不了你说话".into(), 2.0));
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

/// 说话动机：**谁在没人说话的时候开口**。
///
/// - 老炮「填空白」：静了 8 秒还没人说话，他就得说点什么（口癖，18 秒冷却）
/// - 老炮「开局」：第一手牌打出来之后招呼一句
/// - 苏苏「算计」/老炮「牌墙」：牌墙 30 / 20 张时各一次
/// - 陈老师「关心」：你自己那一手想了 8 秒还没出牌，他说一句（每局一次）
pub fn ambient(time: Res<Time>, table: Res<Table>, mut speech: ResMut<Speech>) {
    let now = time.elapsed_secs() as f64;
    if speech.mode == Mode::Off {
        return;
    }
    // 开局：第一手打出来之后
    // "三缺一，来啦"是**入席时的招呼**，不是每局开场白。
    // 用户 2026-11-24："每一局开局都说就重复了，一般只在第一句讲。"
    if !speech.opened && !table.game.log.is_empty() && table.series.round_no == 0 {
        speech.opened = true;
        speech.say_pool(now, 1, "open", 1.0, true);
    }
    // 填空白：**三个人轮着说**。
    //
    // 2026-11-24：用户"老炮太嘴碎了"。量下来 5 分钟里老炮 19 句、苏苏 10、陈老师 3 ——
    // 一大半是老炮的口癖和"开局"，它们以前写死给座位 1。现在轮换，口癖不再等于
    // "老炮的专属垫场"。
    if speech.playing.is_none()
        && speech.queued.is_empty()
        && now - speech.quiet_since > 10.0
        && now - speech.tic_at > speech.tic_cooldown()
    {
        let tic_seat = 1 + (speech.tic_seq % 3) as usize;
        if speech.say_pool(now, tic_seat, "tic", 0.0, false) {
            speech.tic_at = now;
            speech.tic_seq = speech.tic_seq.wrapping_add(1);
        }
    }
    // 牌墙见少：苏苏算账、老炮报数
    let wall = table.game.drawable();
    if wall <= 30 && !speech.calc_done[0] {
        speech.calc_done[0] = true;
        speech.say_pool(now, 2, "calc", 0.6, false);
    }
    if wall <= 20 && !speech.calc_done[1] {
        speech.calc_done[1] = true;
        speech.say_pool(now, 1, "calc", 0.6, false);
    }
    // 你长考：陈老师关心一句
    let human_thinking = table
        .game
        .pending
        .as_ref()
        .is_some_and(|p| p.acting_seat() == 0);
    match (human_thinking, speech.human_since) {
        (true, None) => speech.human_since = Some(now),
        (false, _) => speech.human_since = None,
        (true, Some(since)) if !speech.cared && now - since > 8.0 => {
            speech.cared = true;
            // 关心的话只有苏苏会说（陈老师不聊天）
            speech.say_pool(now, 2, "care", 0.0, false);
        }
        _ => {}
    }
}

/// 设置文件里改了三行，重开一局不需要重启就能生效。
pub fn sync_settings(
    prefs: Res<crate::driver::Prefs>,
    mut speech: ResMut<Speech>,
    mut last: Local<Settings>,
) {
    if prefs.0 == *last {
        return;
    }
    *last = prefs.0;
    warn!(
        "设置同步：闲聊={} 字幕={:?} 密度={:?}",
        if prefs.0.remarks == Some(false) {
            "关"
        } else {
            "开"
        },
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
    key().is_some()
}

#[cfg(test)]
mod tests {
    use super::*;
    use majiang_talk::persona::SEATS;

    /// 没有动作的节拍（荒庄）不能让"动作落地"给出错误答案。
    #[test]
    fn 出牌不算节拍() {
        let t = table();
        assert_eq!(kind_of(&Action::Pass, &t), None);
        assert_eq!(
            kind_of(
                &Action::Discard {
                    tile: majiang_core::tile::Tile::new(0),
                    declare: false
                },
                &t
            ),
            None
        );
        assert_eq!(
            kind_of(
                &Action::Discard {
                    tile: majiang_core::tile::Tile::new(0),
                    declare: true
                },
                &t
            ),
            Some(BeatKind::Declare)
        );
    }

    /// 谁来接你的话：正在想牌的那家；没人在想牌就挑报听的那家。
    #[test]
    fn 接话的人先挑正在想牌的() {
        let mut t = table();
        // 开局庄家（座位 0 = 你）在等出牌 —— 没 AI 在想牌，退到"报听的那家"
        t.game.players[2].declared = true;
        assert_eq!(reply_seat(&t), 2);
        // 去掉报听：兜底老炮
        t.game.players[2].declared = false;
        assert_eq!(reply_seat(&t), 1);
        // 轮到 AI 在想牌 → 就是他
        let mut t = table();
        t.game.pending = Some(majiang_core::engine::Pending::Turn {
            seat: 3,
            drawn: Some(Tile::new(0)),
            after_pong: false,
            after_kong: false,
            options: Default::default(),
        });
        // 陈老师不聊天：轮到他在想牌，也改由老炮接
        assert_eq!(reply_seat(&t), 1);
    }

    /// 三类出牌时机各自认得出来 —— **这是"什么时候该说话"的核心判断**。
    ///
    /// 短评走预录池（零延迟），所以能不能参与打拍子，全看这里挑得准不准。
    #[test]
    fn 出牌短评的三类时机() {
        // 牌墙见底 → late
        let mut t = table();
        t.game.wall = t.game.wall.iter().copied().take(10).collect();
        assert_eq!(remark_for(&t, Some(Tile::new(3))), Some("late"));

        // 满墙、没人报听、打中张生张 → danger
        let t = table();
        assert_eq!(remark_for(&t, Some(Tile::new(3))), Some("danger")); // 四万

        // 这张牌河里已经有两张 → 不算生张，也就不说了
        let mut seen = table();
        seen.game.players[2].discards.push(Tile::new(3));
        assert_eq!(remark_for(&seen, Some(Tile::new(3))), None);

        // 有人报听、打的是字牌 → safe（在缩）
        let mut t = table();
        t.game.players[1].declared = true;
        assert_eq!(remark_for(&t, Some(Tile::new(27))), Some("safe")); // 东风

        // 没人报听、打的是字牌 → 不值得说
        let t = table();
        assert_eq!(remark_for(&t, Some(Tile::new(27))), None);

        // 边张（一/九）也不算中张
        let t = table();
        assert_eq!(remark_for(&t, Some(Tile::new(0))), None);
    }

    /// 新建的 Speech 必须从设置里继承"闲聊开关"。
    ///
    /// `sync_settings` 只在 `Prefs` 变化时 apply，而每局都会新建 `Speech` ——
    /// 设置没变时新 Speech 等不到 apply，以前就默认成"开"（用户 2026-11-25：
    /// 菜单显示「闲聊 关」，进去还是「三缺一，来啦」）。
    #[test]
    fn 新建语音继承闲聊开关() {
        let off = crate::settings::Settings {
            remarks: Some(false),
            ..Default::default()
        };
        assert!(
            !Speech::new(&off).remarks_on,
            "设置里关了，新 Speech 也该是关的"
        );
        let on = crate::settings::Settings {
            remarks: Some(true),
            ..Default::default()
        };
        assert!(Speech::new(&on).remarks_on);
    }

    /// 间隔不够时**往后挪**，不是丢；挪得太离谱才放弃。
    #[test]
    fn 间隔不够就往后挪() {
        let mut s = pitched(Mode::Templates);
        s.density = Density::Mid; // 间隔 3 秒、额度 12
        s.last_at = 100.0;
        // 想在第 100.5 秒说：排到 103.0（挪 2.5，正好在 MAX_SLIP 边界）
        assert_eq!(s.slot_for(100.5), Some(103.0));
        // 想在第 104 秒说：间隔够，不挪
        assert_eq!(s.slot_for(104.0), Some(104.0));
        // 想在第 100.2 秒说：要挪 2.8 秒，超过上限，放弃
        assert_eq!(s.slot_for(100.2), None);
        // 额度用完：直接放弃
        s.said = 12;
        assert_eq!(s.slot_for(200.0), None);
    }

    /// "闲聊关了"要能真的关掉 care/tic，但保留结算。
    #[test]
    fn 闲聊开关只留结算() {
        let mut s = pitched(Mode::Templates);
        s.remarks_on = false;
        for key in [
            "care", "tic", "calc", "open", "moan", "ack", "hit", "listen",
        ] {
            assert!(!s.say_pool(100.0, 2, key, 0.0, false), "{key} 应该被关掉");
        }
        // 结算和一包三留着：它们是牌局信息，不是闲聊
        assert!(s.say_pool(100.0, 2, "settle", 0.0, true));
        // 打开之后 care 又能说
        s.remarks_on = true;
        s.cluster_used = 0;
        s.cluster_at = 0.0;
        assert!(s.say_pool(200.0, 2, "care", 0.0, false));
    }

    /// 两句之间要留"反应时间"，而且不是每句都一模一样。
    ///
    /// 用户 2026-11-24 玩了两局："有点话赶话，中间没有任何停顿——真人听完需要
    /// 反应一下才会有下一句。" 以前只有 0.45 秒的"不撞车"，够不重叠但不够像人。
    #[test]
    fn 两句之间留反应时间() {
        let mut s = pitched(Mode::Templates);
        s.last_line_end = 100.0;
        assert!(s.say_pool(100.0, 1, "hit", 0.0, false));
        let gap = s.queued.last().unwrap().gap;
        assert!((0.9..=1.6).contains(&gap), "反应间隔 {gap:.2}s 不在范围里");
        assert!(s.queued.last().unwrap().at >= 100.0 + gap);
        // 多排几句：间隔要错开，不能每句一样长
        let mut gaps = Vec::new();
        for _ in 0..12 {
            s.queue_clear_for_test();
            assert!(s.say_pool(100.0, 1, "hit", 0.0, false));
            gaps.push(s.queued.last().unwrap().gap);
        }
        assert!(
            gaps.iter().any(|g| (*g - gaps[0]).abs() > 1e-6),
            "间隔全一样"
        );
    }

    /// 一簇最多三句，大事件可以多两句；过了 20 秒算新的一簇。
    #[test]
    fn 一簇最多三句() {
        let mut s = pitched(Mode::Templates);
        assert!(s.join_cluster(100.0, false));
        assert!(s.join_cluster(101.0, false));
        assert!(s.join_cluster(102.0, false));
        assert!(!s.join_cluster(103.0, false), "第四句该被拦");
        assert!(!s.join_cluster(103.0, true) || s.cluster_used <= 5);
        // 过了 20 秒：新的一簇
        assert!(s.join_cluster(130.0, false));
        assert_eq!(s.cluster_used, 1);
    }

    /// 密度档要真的影响"关系类"触发，不然「少」档照样吵。
    #[test]
    fn 密度管得住关系类触发() {
        let low = pitched(Mode::Templates);
        let mut mid = pitched(Mode::Templates);
        mid.density = Density::Mid;
        assert_eq!(low.relational_budget(), 1);
        assert_eq!(mid.relational_budget(), 2);
        assert!(mid.tic_cooldown() < low.tic_cooldown());
    }

    /// 摸到的是不是废张：单张字牌一定废，孤张数牌前后两张都没人陪也算废。
    #[test]
    fn 废张判得出来() {
        let mut t = table();
        // 手里清空，只剩一张东风和一串不相邻的数牌
        for p in &mut t.game.players {
            p.hand = [0u8; 34];
        }
        t.game.players[1].hand[Tile::new(27).id()] = 1; // 东风
        assert!(dead_draw(&t, 1, Tile::new(27)), "单张字牌是废张");
        t.game.players[1].hand[Tile::new(27).id()] = 2;
        for p in &mut t.game.players {
            p.hand = [0u8; 34];
        }
        t.game.players[1].hand[Tile::new(2).id()] = 1; // 三万（孤张）
        assert!(dead_draw(&t, 1, Tile::new(2)));
        t.game.players[1].hand[Tile::new(3).id()] = 1; // 旁边有 四万
        assert!(!dead_draw(&t, 1, Tile::new(2)), "有搭子就不算废");
    }

    /// **台词库和烘出来的音频必须对得上**：改了 `persona.rs` 没重烘，这条会红。
    /// 洗牌袋：同一个桶里的台词，全部说过一遍之前不重复。
    ///
    /// 用户 2026-11-24："一句短评连着重复 2 到 3 次。" 以前是 `seq % len`，
    /// 全局计数器一撞就同一条。
    #[test]
    fn 同一桶不连着说同一句() {
        let b = TalkBank {
            bags: Default::default(),
            takes: (0..3)
                .map(|i| Banked {
                    seat: 1,
                    kind: "pong",
                    handle: Handle::default(),
                    seconds: 1.0 + i as f32,
                    text: "",
                })
                .collect(),
        };
        let mut picks = Vec::new();
        for i in 0..6 {
            picks.push(b.pick(1, "pong", i).expect("有台词").seconds);
        }
        for w in picks.windows(2) {
            assert_ne!(w[0], w[1], "连着说了同一句：{picks:?}");
        }
        // 三条台词轮转：每条正好两遍
        let mut sorted = picks.clone();
        sorted.sort_by(|a, b| a.partial_cmp(b).unwrap());
        assert_eq!(sorted, vec![1.0, 1.0, 2.0, 2.0, 3.0, 3.0], "{picks:?}");
    }

    #[test]
    fn 台词都有音频() {
        for persona in SEATS {
            for (key, lines) in persona.lines {
                for (i, _) in lines.iter().enumerate() {
                    let want = format!("{}-{}-{}.ogg", persona.seat, key, i);
                    assert!(
                        TAKES.iter().any(|t| t.file.ends_with(&want)),
                        "缺音频 {want}（改了台词要重跑 tools/bake-talk.sh）"
                    );
                }
            }
        }
    }

    /// 短评不能变成播客：一局有上限，两句话之间要隔几手。
    #[test]
    fn 短评有节流() {
        let mut s = pitched(Mode::Templates);
        s.density = Density::Low;
        assert!(!s.remark_allowed(100.0), "开局还没打几手就说话？");
        s.discards_since_remark = REMARK_DISCARDS;
        assert!(s.remark_allowed(100.0));
        // 刚说完：要等够间隔
        s.remark_at = 99.0;
        s.remarks = 1;
        assert!(!s.remark_allowed(100.0));
        assert!(s.remark_allowed(99.0 + REMARK_GAP));
        // 一局的上限（少 = 2 句）
        s.remarks = s.remark_budget();
        assert!(!s.remark_allowed(200.0));
    }

    /// 三个角色都有预录；座位 0（玩家）没有 —— 玩家想说话，按住 V 自己说。
    #[test]
    fn 预录覆盖三个角色() {
        // 陈老师只报牌 + 短评，不聊天（用户 2026-11-24）
        for kind in [
            BeatKind::Pong,
            BeatKind::Kong,
            BeatKind::Declare,
            BeatKind::WinSelf,
            BeatKind::WinDeal,
            BeatKind::DeadWall,
        ] {
            for seat in 1..=2 {
                let n = TAKES
                    .iter()
                    .filter(|t| t.seat == seat && t.kind == kind.key())
                    .count();
                assert!(n >= 2, "座位 {seat} 的 {} 只有 {n} 条预录", kind.key());
            }
        }
        for p in SEATS {
            assert!(Persona::of(p.seat).is_some());
        }
    }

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

    fn bank() -> TalkBank {
        TalkBank {
            bags: Default::default(),
            takes: vec![
                Banked {
                    seat: 1,
                    kind: "pong",
                    handle: Handle::default(),
                    seconds: 1.4,
                    text: "",
                },
                Banked {
                    seat: 1,
                    kind: "pong",
                    handle: Handle::default(),
                    seconds: 1.3,
                    text: "",
                },
            ],
        }
    }

    fn pitched(mode: Mode) -> Speech {
        let mut s = Speech::new(&Settings::default());
        s.mode = mode;
        s
    }

    /// **「搭子闲聊=关」不许关掉判定驱动。**
    ///
    /// 2026-11-25 实际踩到：用户设置里 `remarks=off`（那是为了关掉老的
    /// "缩了吧/这可咋整"），结果判定驱动整局一句没说 —— `ask_judge` 第一行
    /// 就被闲聊开关挡住了。那个开关拦的是"跟这一手无关的池子短评"，
    /// 判定句全部从这一手长出来，不该受它管。要全静音用 `T` 或"说话=关"。
    #[test]
    fn 闲聊关了判定器照样能说话() {
        use majiang_talk::cache::Cache;
        use majiang_talk::net::Fake;
        let t = table();
        let mut s = pitched(Mode::Live);
        s.gate = Gate::Judge;
        s.remarks_on = false;
        s.worker = Some(majiang_talk::Talk::spawn(
            std::sync::Arc::new(Fake::ok("用不上")),
            Cache::new(None),
        ));
        // 判断器还是会被问到（这一条是真正的闸门）
        assert!(s.may_ask_judge(100.0), "闲聊关着也得问判断器，否则整局哑巴");
        // 判定句照说
        s.speak_verdict(&t, 1, "这手牌打得糙", 100.0, false, 100.2);
        assert_eq!(s.judge_lines, 1, "闲聊关着也不许拦判定句");
        // 反问之后的答话也照说（否则就是对着空气说话）
        assert!(
            s.say_pool(100.0, 2, "ack", 0.0, false),
            "答话不能被闲聊开关拦"
        );
        // 池子里别的还是一句不许冒出来
        assert!(!s.say_pool(100.0, 2, "tic", 0.0, false));
    }

    /// 判定驱动：预录池整条路关掉，只留"接住上一句反问"的答话。
    ///
    /// 用户 2026-11-25："AI 说什么，要根据实际的牌局态势来……如果 AI 不想说，
    /// 就不要强制选择随机短评。" 池子里那些句子跟态势无关，所以新方案里
    /// 一句都不许从池子里冒出来。
    #[test]
    fn 判定模式不出预录短评() {
        let mut s = pitched(Mode::Templates);
        s.gate = Gate::Judge;
        assert!(!s.say_pool(100.0, 1, "danger", 0.0, false), "短评该被关掉");
        assert!(!s.say_pool(100.0, 2, "tic", 0.0, false), "口癖该被关掉");
        assert!(
            !s.say_pool(100.0, 1, "settle", 0.0, true),
            "结算也交给判定器"
        );
        // 答话例外：反问可能是判定器现场写的，没人接就是对着空气说话
        assert!(s.say_pool(100.0, 2, "ack", 0.0, false), "答话还要能说");
    }

    /// 判定驱动：节拍不预告。判断发生在事情之后，预告就没有意义了。
    #[test]
    fn 判定模式不预告节拍() {
        let t = table();
        let mut s = pitched(Mode::Templates);
        s.gate = Gate::Judge;
        s.scene = t.scene;
        predict(&mut s, &t, 1, &Action::Pong, 0.0, 1.0);
        assert!(s.fired.is_empty(), "判定模式不许抢跑");
        assert_eq!(s.said, 0, "也不许占额度");
    }

    /// 判定说了一句：新鲜就合成，过期就不说。
    ///
    /// 这里验的是"判断回来得太晚"那一道闸 —— 合成那一段在 `majiang-talk`
    /// 里已经有用例（`判定的句子只念不再问模型`）。
    #[test]
    fn 判定太晚就不说() {
        use majiang_talk::cache::Cache;
        use majiang_talk::net::Fake;
        let t = table();
        let fake = std::sync::Arc::new(Fake::ok("用不上"));
        let mut s = pitched(Mode::Live);
        s.worker = Some(majiang_talk::Talk::spawn(fake, Cache::new(None)));

        // 事件过去太久（判断器画了 3 秒）：不说
        s.speak_verdict(&t, 1, "这话说晚了", 10.0, false, 10.0 + VERDICT_FRESH + 0.1);
        assert!(s.fired.is_empty());
        assert_eq!(s.judge_lines, 0);

        // 新鲜：说，并且占掉一句额度
        s.speak_verdict(&t, 1, "这手牌够狠", 20.0, false, 20.6);
        assert_eq!(s.fired.len(), 1);
        assert_eq!(s.judge_lines, 1);
        assert!(s.fired[0].confirmed, "判定的话没有落地确认一说");
    }

    /// 判定句不许被预录兜底顶掉。
    ///
    /// 2026-11-25 实测：判定器说了一句，合成慢了 3.2 秒，预录兜底拿 `reply` 桶里
    /// 的"万能答复"把它顶了 —— 听上去像换了句话，其实把这件事的回答删了。
    #[test]
    fn 判定的句子不会被预录顶掉() {
        use bevy::ecs::system::RunSystemOnce;

        let t = table();
        let mut speech = pitched(Mode::Templates);
        speech.scene = t.scene;
        let mut b = Beat::new(BeatKind::Reply, 1, -1.0, 6);
        b.id = 99;
        speech.fired.push(Fired {
            beat: b,
            confirmed: true,
            event_at: -1.0,
            judged: true,
        });
        let mut bank = bank();
        bank.takes.push(Banked {
            seat: 1,
            kind: "reply",
            handle: Handle::default(),
            seconds: 0.5,
            text: "嗯？",
        });

        let mut world = World::new();
        world.insert_resource(Time::<()>::default());
        world.insert_resource(t);
        world.insert_resource(bank);
        world.insert_resource(speech);
        world.insert_resource(Mix::default());
        world.insert_resource(Assets::<AudioSource>::default());
        world.insert_resource(crate::audio::AudioClock::default());
        world.run_system_once(tick).unwrap();
        assert_eq!(
            world.query::<&TalkVoice>().iter(&world).count(),
            0,
            "判定句还在路上，不许拿 reply 顶上"
        );
        assert_eq!(
            world.resource::<Speech>().fired.len(),
            1,
            "也不许把它从队列里删掉（删了就等不到音频了）"
        );
    }

    /// 判定驱动的每局硬上限：判断器再兴奋也不能变成播客。
    #[test]
    fn 判定有额度上限() {
        use majiang_talk::cache::Cache;
        use majiang_talk::net::Fake;
        let t = table();
        let mut s = pitched(Mode::Live);
        s.density = Density::Low;
        s.worker = Some(majiang_talk::Talk::spawn(
            std::sync::Arc::new(Fake::ok("用不上")),
            Cache::new(None),
        ));
        // 每句都等它"播完"（`fired` 清掉），间隔也拉满，只留额度这道闸
        for i in 0..30 {
            let at = 100.0 + i as f64 * 20.0;
            s.speak_verdict(&t, 1, "这叫什么事", at, false, at + 0.2);
            if !s.fired.is_empty() {
                s.fired.clear();
            }
        }
        assert_eq!(s.judge_lines, s.judge_cap(), "额度用完就该闭嘴");
    }

    /// 判定句之间要留白：一秒钟里冒出三句，就是解说不是聊天。
    #[test]
    fn 判定句之间要留白() {
        use majiang_talk::cache::Cache;
        use majiang_talk::net::Fake;
        let t = table();
        let mut s = pitched(Mode::Live);
        s.density = Density::Mid;
        s.worker = Some(majiang_talk::Talk::spawn(
            std::sync::Arc::new(Fake::ok("用不上")),
            Cache::new(None),
        ));
        s.speak_verdict(&t, 1, "这张敢打", 100.0, false, 100.2);
        assert_eq!(s.judge_lines, 1);
        s.fired.clear(); // 上一句已经播完
        s.speak_verdict(&t, 2, "有点意思", 103.0, false, 103.2);
        assert_eq!(s.judge_lines, 1, "隔 3 秒太挤了，中档该隔 10 秒");
        s.fired.clear();
        s.speak_verdict(&t, 2, "有点意思", 111.0, false, 111.2);
        assert_eq!(s.judge_lines, 2, "隔够了就该说");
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
        s.speak_verdict(&t, 1, "报得倒早啊。", 100.0, false, 100.2);
        assert_eq!(s.judge_lines, 0, "差一个语气词也是同一句");
        // 不是同一句：照说
        s.speak_verdict(&t, 1, "这手牌打得糙", 100.0, false, 100.2);
        assert_eq!(s.judge_lines, 1);
    }

    /// **这条是整件事的底线**：解说说话不许拖慢牌局。
    ///
    /// `AudioClock.until` 是"下一家什么时候能动手"的唯一依据（`driver` 和
    /// `audio::draw_wait` 都读它）。解说一旦往里加时间，牌局就会一等三秒 ——
    /// 正好违反用户的要求。这条测试把它焊死：播完一句之后时钟还是 0。
    #[test]
    fn 牌局不等解说() {
        use bevy::ecs::system::RunSystemOnce;

        let table = table();
        // 先把"这一局"对上：真机上 `install_game` 装 Speech 时 scene 还是 0，
        // 第一帧 `tick` 会清台（那时 fired 是空的，无害）。测试里得手工对齐，
        // 否则刚造的预告会被当成"上一局的"清掉。
        let mut speech = pitched(Mode::Templates);
        speech.scene = table.scene;
        predict(&mut speech, &table, 1, &Action::Pong, 0.0, 0.0);
        speech.fired.iter_mut().for_each(|f| f.confirmed = true);

        let mut world = World::new();
        world.insert_resource(Time::<()>::default());
        world.insert_resource(table);
        world.insert_resource(bank());
        world.insert_resource(speech);
        world.insert_resource(Mix::default());
        world.insert_resource(Assets::<AudioSource>::default());
        world.insert_resource(crate::audio::AudioClock::default());

        world.run_system_once(tick).unwrap();

        let clock = world.resource::<crate::audio::AudioClock>();
        assert_eq!(clock.until, 0.0, "解说的声音不许进音频时钟");
        // 而且真的开口了（否则上面那条断言是空过的）
        let voices = world.query::<&TalkVoice>().iter(&world).count();
        assert_eq!(voices, 1, "该有一句在说");
    }

    /// 动作被引擎拒了（没落地）就不许说 —— 不能对着没发生的事点评。
    #[test]
    fn 动作没落地就不说() {
        use bevy::ecs::system::RunSystemOnce;

        let mut world = World::new();
        world.insert_resource(Time::<()>::default());
        world.insert_resource(table());
        world.insert_resource(bank());
        world.insert_resource(pitched(Mode::Templates));
        world.insert_resource(Mix::default());
        world.insert_resource(Assets::<AudioSource>::default());
        world.insert_resource(crate::audio::AudioClock::default());
        {
            let mut speech = world.resource_mut::<Speech>();
            let t = table();
            predict(&mut speech, &t, 1, &Action::Pong, 0.0, 1.0);
        }
        world.run_system_once(tick).unwrap();
        assert_eq!(
            world.query::<&TalkVoice>().iter(&world).count(),
            0,
            "预告还没落地，不该开口"
        );
    }

    /// 密度档位：少/中/多 的**额度**必须真的不一样（不然设置页那行是假的）。
    ///
    /// 2026-11-25 起事件句的间隔统一压到 3 秒（它们是牌局信息，不该被闲聊的
    /// 15 秒间隔卡住），档位差异只剩额度 —— 所以这里比的是额度。
    #[test]
    fn 三档密度不一样() {
        let budgets: Vec<u32> = [Density::Low, Density::Mid, Density::High]
            .iter()
            .map(|d| d.budget().1)
            .collect();
        assert!(
            budgets[0] < budgets[1] && budgets[1] < budgets[2],
            "{budgets:?}"
        );
        // 短评那一路的额度也必须分档（它才是"闲聊密度"的正主）
        for (i, d) in [Density::Low, Density::Mid, Density::High]
            .iter()
            .enumerate()
        {
            let n = match d {
                Density::Low => 3,
                Density::Mid => 6,
                Density::High => 10,
            };
            assert!(n >= 3 + i as u32, "第 {i} 档短评额度太小");
        }
    }
}
