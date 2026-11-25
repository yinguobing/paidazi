//! 牌搭子说话：看局势写一句，念出来。
//!
//! 这个模块只做"接线"：值不值得说、说什么、怎么念，都在 `majiang-talk`
//! 那个 crate 里（它不依赖 Bevy，能不起窗口就跑测试）。这里负责三件事：
//!
//! 1. **不等**。主线程每帧只 `try_recv` 一次；判断、写词、合成都在后台线程里。
//!    解说的音频**不进 `AudioClock`** —— 那是"下一家什么时候能动手"的唯一依据。
//! 2. **让路**。念牌音是玩法，解说只是气氛：解说说话时念牌音压到 45%。
//! 3. **会说也会闭嘴**。判断器说"不值得"就不说；一句 3 秒天花板；`T` 键闭嘴。
//!
//! 2026-11-25 的结构（用户定的）：
//!
//! - **每个 AI 玩家一份对话**，各自有自己的 system（人设 + 这一桌的规矩）
//! - 牌桌现状用 `user + name="牌桌"` 提供：牌墙、报听、副露、牌河、
//!   **自己的手牌**、触发事件
//! - 它自己的每一轮回答（含 `{"say":""}` 的沉默）都原样进历史 ——
//!   换一次请求就是真多轮，而不是把"最近说过"拼成文字
//! - 调试期只开一个座位（`MJ3D_TALK_SEAT`，默认 2 = 苏苏），
//!   另外两家完全不出声，念牌/报牌音照常
//!
//! 念牌音（碰/杠/胡/报听）不归这里管 —— 它们是规则驱动的，见 `audio.rs`。

use std::collections::VecDeque;

use bevy::audio::{AudioSink, PlaybackSettings, Volume};
use bevy::prelude::*;

use majiang_core::engine::EventKind;
use majiang_core::meld::MeldKind;
use majiang_core::tile::Tile;
use majiang_talk::beat::{Beat, BeatKind};
use majiang_talk::persona::Persona;
use majiang_talk::prompt::{Facts, SeatFact, Turn};
use majiang_talk::worker::{Job, Talk};
use majiang_talk::{Density, Mode, STALE_SECONDS};

use crate::audio::{Mix, VoiceLine};
use crate::play::{SEAT_NAMES, Table};
use crate::settings::Settings;

/// 判断器回来的结果。
struct Verdict {
    seat: usize,
    /// 触发这一问的事件（日志用）
    event: String,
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
    secs: f64,
}

/// 判断器：一条线程，一次一问。
pub struct Judge {
    tx: std::sync::mpsc::SyncSender<(usize, String, String, f64, majiang_talk::Messages)>,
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
    fn spawn(key: String) -> Self {
        // `MJ3D_TALK_DUMP=1`：把真正发出去的对话原样打到 stderr（调试用）。
        let dump = crate::tuning::env_string("MJ3D_TALK_DUMP") == "1";
        let (tx, jobs) =
            std::sync::mpsc::sync_channel::<(usize, String, String, f64, majiang_talk::Messages)>(
                JUDGE_DEPTH,
            );
        let (back, rx) = std::sync::mpsc::channel();
        std::thread::Builder::new()
            .name("talk-judge".into())
            .spawn(move || {
                use majiang_talk::Transport as _;
                let http = majiang_talk::Http::new(key);
                while let Ok((seat, event, user_text, at, msgs)) = jobs.recv() {
                    if dump {
                        use std::io::Write as _;
                        let mut err = std::io::stderr().lock();
                        let _ = writeln!(
                            err,
                            "\n===== 发给 LLM 的对话（事件：{event}）=====\n-- system --\n{}\n\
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
                    let t = std::time::Instant::now();
                    let (raw, judged) = match http.chat(&msgs) {
                        Ok(raw) => {
                            let judged = majiang_talk::judge::parse(&raw);
                            (raw, judged)
                        }
                        Err(e) => {
                            info!("判断失败：{e}");
                            (String::new(), majiang_talk::judge::Judged::default())
                        }
                    };
                    let verdict = Verdict {
                        seat,
                        event,
                        user_text,
                        at,
                        asked_at: at,
                        raw,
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
}

/// 说话的整套状态。
#[derive(Resource)]
pub struct Speech {
    pub mode: Mode,
    pub density: Density,
    /// 联网那一层
    worker: Option<Talk>,
    /// 判断器
    judge: Option<Judge>,
    /// 最近播出去的几句（只用来记"本来会拦下重复句"）
    recent: VecDeque<String>,
    next_id: u32,
    fired: Vec<Fired>,
    playing: Option<Playing>,
    /// 场景代次：换了局就清台
    scene: u32,
    /// 第一次看到世界了吗（开局不许把历史事件当新闻）
    primed: bool,
    log_cursor: usize,
    /// `MJ3D_TALK_LOG=1`
    log: bool,
    /// 这一局的荒庄问过了吗
    deadwall_seen: bool,
    /// 上一句真正播完的时刻
    last_line_end: f64,
    /// 音频回来了、但要等反应间隔：先压着
    held: Option<(majiang_talk::Ready, f64)>,
    /// 上一次问判断器的时刻
    judge_ask_at: f64,
    /// 这一局已经说了几句
    judge_lines: u32,
    /// 每个座位自己的对话历史
    histories: [Vec<Turn>; 4],
    /// 这一局只有这个座位会说话（`MJ3D_TALK_SEAT`，默认 2 = 苏苏）
    talking: Option<usize>,
    /// 有一个问题已经在判断器那里了
    judging: bool,
    /// 屏幕下方的字幕：`(谁：台词, 到什么时候)`
    pub subtitle: Option<(String, f64)>,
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
        let judge = if live {
            llm_key.map(Judge::spawn)
        } else {
            None
        };
        let talking = crate::tuning::env_string("MJ3D_TALK_SEAT")
            .parse::<usize>()
            .ok()
            .filter(|s| (1..4).contains(s))
            .or(Some(2));
        info!(
            "牌搭子：{} · 密度 {} · 说话的是 {} · {}",
            mode.name(),
            density.name(),
            talking
                .and_then(|s| SEAT_NAMES.get(s).copied())
                .unwrap_or("谁都不说"),
            if worker.is_some() {
                "联网（判定器写词 + TTS 念）"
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
            judge_lines: 0,
            histories: std::array::from_fn(|_| Vec::new()),
            talking,
            judging: false,
            subtitle: std::env::var("MJ3D_SUB_TEST")
                .ok()
                .map(|_| ("老炮：三缺一，来啦".to_string(), f64::MAX)),
        }
    }

    /// 现在不能问判断器的原因（`None` = 可以问）。
    ///
    /// 只有物理原因：说话=关 / 没有说话渠道 / 上一个问题还在飞。
    fn judge_holdoff(&self, at: f64) -> Option<String> {
        if self.mode == Mode::Off {
            return Some("说话=关".to_string());
        }
        if self.judge.is_none() {
            return Some("没有说话渠道".to_string());
        }
        // 一次只问一件；判断线程卡死超过 8 秒就放行，别把整局堵死
        if self.judging && at - self.judge_ask_at < 8.0 {
            return Some("判断器在忙".to_string());
        }
        None
    }

    /// 有几句判定还在合成 / 还没播（TTS 一条通道，排队不超过 2 句）。
    fn synthesizing(&self) -> usize {
        self.fired.iter().filter(|f| f.judged).count()
    }

    /// 把一件事交给判断器。
    fn ask_judge(&mut self, table: &Table, event: &str, at: f64) {
        if let Some(why) = self.judge_holdoff(at) {
            if self.mode != Mode::Off {
                info!("跳问：{event}（{why}）");
            }
            return;
        }
        let Some(seat) = self.talking else {
            return;
        };
        let Some(persona) = Persona::of(seat) else {
            return;
        };
        let Some(j) = &self.judge else {
            return;
        };
        let rules = majiang_talk::judge::rules_text(&table.game.rules);
        let snapshot = snapshot(table, seat, event);
        let msgs =
            majiang_talk::judge::build(&persona, snapshot.clone(), &rules, &self.histories[seat]);
        match j.tx.try_send((seat, event.to_string(), snapshot, at, msgs)) {
            Ok(()) => {
                self.judge_ask_at = at;
                self.judging = true;
            }
            Err(std::sync::mpsc::TrySendError::Full(_)) => {
                if crate::tuning::tuning().trace {
                    info!("判断器在忙，跳问：{event}");
                }
            }
            Err(std::sync::mpsc::TrySendError::Disconnected(_)) => {
                warn!("判断线程没了：这一局不再判定");
            }
        }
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
        if now - v.asked_at > VERDICT_FRESH {
            info!(
                "判定说「{text}」，但判断花了 {:.2}s（超过 {VERDICT_FRESH:.1}s），不说了",
                now - v.asked_at
            );
            return;
        }
        if self.synthesizing() >= SYNTH_QUEUE_MAX {
            info!("判定「{text}」作废：合成排到 {SYNTH_QUEUE_MAX} 句了，说也来不及");
            return;
        }
        if self.recent.iter().any(|r| similar(r, text)) {
            info!("（本来会拦下重复句）「{text}」");
        }
        let Some(worker) = &self.worker else {
            return;
        };
        let Some(persona) = Persona::of(v.seat) else {
            return;
        };
        let chars = text.chars().count().max(1);
        let mut beat = Beat::new(BeatKind::Reply, v.seat, v.at, chars);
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
            self.fired.push(Fired {
                beat,
                event_at: v.at,
                sent_at: now,
                judged: true,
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
pub fn confirm(speech: &mut Speech, table: &Table, now: f64) {
    let log = &table.game.log;
    if log.len() < speech.log_cursor {
        // 换局：游标倒退 = 日志从头开始了
        speech.log_cursor = 0;
        speech.deadwall_seen = false;
        speech.judge_lines = 0;
        speech.judge_ask_at = 0.0;
        speech.histories = std::array::from_fn(|_| Vec::new());
        speech.judging = false;
    }
    if log.len() <= speech.log_cursor {
        return;
    }
    for ev in &log[speech.log_cursor..] {
        // 荒庄那一条**没有座位**，所以放在 `seat` 判空之前。
        if ev.kind == EventKind::End && ev.reason == Some("荒庄") && !speech.deadwall_seen {
            speech.deadwall_seen = true;
            speech.ask_judge(table, "牌墙摸完了，荒庄", now);
            continue;
        }
        let Some(seat) = ev.seat else { continue };
        if let Some(text) = event_line(table, ev, seat) {
            speech.ask_judge(table, &text, now);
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

/// 这一手发给 LLM 的牌桌快照（`user` 消息，`name="牌桌"`）。
fn snapshot(table: &Table, seat: usize, event: &str) -> String {
    let f = facts(table);
    format!(
        "【这一局】第 {} 局 · {} · 庄家 {} · 牌墙剩 {} 张\n\
         【桌上】{}\n\
         【态势】{}\n\
         【副露】{}\n\
         【河里】{}\n\
         【我的牌】{}\n\
         【刚发生】{}",
        f.round,
        f.circle,
        f.seats.get(f.dealer).map(|s| s.name).unwrap_or("?"),
        f.wall,
        f.table_line(),
        listen_line(table),
        melds_line(table),
        river_line(table),
        hand_text(table, seat),
        event,
    )
}

/// 自己的手牌（听口不许说出来，见 prompt 里的落笔要求）。
fn hand_text(table: &Table, seat: usize) -> String {
    let hand = &table.game.players[seat].hand;
    let mut names = Vec::new();
    for id in 0..34u8 {
        for _ in 0..hand[id as usize] {
            names.push(Tile::new(id).name());
        }
    }
    format!("{}（{} 张）", names.join(" "), names.len())
}

fn listen_line(table: &Table) -> String {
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
    format!(
        "{}；分差 {}（按玩家/老炮/苏苏/陈老师）",
        listen,
        total
            .iter()
            .map(|s| s.to_string())
            .collect::<Vec<_>>()
            .join("/")
    )
}

fn melds_line(table: &Table) -> String {
    let melds: Vec<String> = (0..4)
        .filter_map(|s| {
            let p = &table.game.players[s];
            if p.melds.is_empty() {
                return None;
            }
            let items: Vec<String> = p
                .melds
                .iter()
                .map(|m| match m.kind {
                    MeldKind::Pong => format!("碰{}", m.tile.name()),
                    MeldKind::Kong => format!("杠{}", m.tile.name()),
                    MeldKind::Added => format!("补杠{}", m.tile.name()),
                    MeldKind::Ankong => "暗杠".to_string(),
                })
                .collect();
            Some(format!("{} {}", judge_name(s), items.join("、")))
        })
        .collect();
    if melds.is_empty() {
        "四家都没副露".to_string()
    } else {
        melds.join(" · ")
    }
}

fn river_line(table: &Table) -> String {
    let total: usize = table.game.players.iter().map(|p| p.discards.len()).sum();
    if total == 0 {
        return "还没人打过牌".to_string();
    }
    let river: Vec<String> = (0..4)
        .map(|s| {
            let p = &table.game.players[s];
            if p.discards.is_empty() {
                return format!("{} 还没打过", judge_name(s));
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
            format!("{} {suits}｜末 {}", judge_name(s), last.join(" "))
        })
        .collect();
    format!("共 {total} 张 · {}", river.join(" · "))
}

/// 对 LLM 说话时怎么称呼某个座位（"你"在提示词里指的是说话人自己）。
fn judge_name(seat: usize) -> &'static str {
    if seat == 0 {
        "玩家"
    } else {
        SEAT_NAMES.get(seat).copied().unwrap_or("那家")
    }
}

/// 一组弃牌按花色数一数（万 / 筒 / 条 / 字）。
fn suit_counts(tiles: &[Tile]) -> (usize, usize, usize, usize) {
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
    }
    if table.scene != speech.scene {
        speech.scene = table.scene;
        speech.fired.clear();
        speech.playing = None;
        speech.log_cursor = 0;
        speech.deadwall_seen = false;
        speech.judge_lines = 0;
        speech.judge_ask_at = 0.0;
        speech.histories = std::array::from_fn(|_| Vec::new());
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

    // 1) 判断器的回答：进历史 + 选要不要说
    let verdicts: Vec<Verdict> = match &speech.judge {
        Some(j) => j.rx.lock().unwrap().try_iter().collect(),
        None => Vec::new(),
    };
    for v in verdicts {
        speech.judging = false;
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
        let event_line = v.event.replace('\n', " / ");
        match &v.say {
            Some(t) => {
                info!(
                    "判断[{who}] {event_line} → 说「{t}」（理由：{}）（{:.2}s）",
                    v.why, v.secs
                );
                speech.speak_verdict(&table, &v, now);
            }
            None => {
                info!(
                    "判断[{who}] {event_line} → 不说（理由：{}）（{:.2}s）",
                    v.why, v.secs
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
            info!("节拍 {id} 的音频迟到 {:.2}s，过期不说", now - event_at);
            speech.fired.retain(|f| f.beat.id != id);
            continue;
        }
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
        // 上一句刚说完、还没到反应时间 → 压住
        let mut hold_at = speech.last_line_end + REACT_MIN;
        if let Some(l) = lane.as_deref() {
            hold_at = hold_at.max(l.free_at + 0.05);
        }
        if now < hold_at {
            if let Some((old, _)) = speech.held.take() {
                info!("（没播）压着的那句被顶掉：{}", old.text);
            }
            if speech.log {
                info!("节拍 {id} 到了，压到 {:.2}s 再说", hold_at - now);
            }
            speech.held = Some((ready, hold_at));
            continue;
        }
        speech.fired.retain(|f| f.beat.id != id);
        speech.recent.push_back(ready.text.clone());
        while speech.recent.len() > 5 {
            speech.recent.pop_front();
        }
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

    // 3) 确认过、但过了"该来"的窗还没来音频：收掉并记账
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

    // 4) 3 秒天花板
    if let Some(p) = &speech.playing
        && now >= p.until
    {
        kill(&mut commands, p.entity);
        speech.playing = None;
    }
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

/// 判定句从"事情发生"到"能播"最多允许多久（秒）。
const JUDGE_LATE: f64 = 4.5;

#[allow(clippy::too_many_arguments)]
fn play(
    commands: &mut Commands,
    speech: &mut Speech,
    ambience: &mut Option<ResMut<crate::ambience::Ambience>>,
    handle: Handle<AudioSource>,
    speed: f32,
    volume: f32,
    seat: usize,
    prio: u8,
    now: f64,
    seconds: Option<f32>,
    lane: &mut Option<ResMut<crate::audio::SpeechLane>>,
    subtitle: Option<&str>,
) {
    if let Some(p) = &speech.playing {
        if prio <= p.prio {
            info!(
                "（没播）上一句还在说，这一句让了：{}",
                subtitle.unwrap_or("")
            );
            return;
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
    let end = now + secs.min(majiang_talk::MAX_SECONDS) as f64;
    speech.last_line_end = speech.last_line_end.max(end);
    if let Some(l) = lane.as_deref_mut() {
        l.claim(end);
    }
    if let Some(t) = subtitle
        && !t.is_empty()
    {
        let name = crate::play::SEAT_NAMES.get(seat).copied().unwrap_or("他");
        if speech.log {
            info!("字幕：{name}：{t}");
        }
        speech.subtitle = Some((format!("{name}：{t}"), end + 0.3));
    }
    if let Some(amb) = ambience.as_deref_mut() {
        amb.note_voice((now as f32) + secs.min(3.0));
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
    info!("听到：{text}");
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

    /// 说话=关：不问判断器，也不播。
    #[test]
    fn 关了就一句不说() {
        let s = pitched(Mode::Off);
        assert!(s.judge_holdoff(100.0).is_some(), "关着就不该问");
    }

    /// 没有判断器（没 key）：不问，但也不崩。
    #[test]
    fn 没有渠道就不问() {
        let s = pitched(Mode::Live);
        assert!(s.judge_holdoff(100.0).is_some());
    }

    /// 一个在飞的问题：等它回来再问下一件；卡死 8 秒就放行。
    #[test]
    fn 一次只问一件() {
        let mut s = pitched(Mode::Live);
        s.judge = Some(Judge::stub());
        assert!(s.judge_holdoff(100.0).is_none(), "有渠道、没在忙就该问");
        s.judging = true;
        s.judge_ask_at = 100.0;
        assert!(s.judge_holdoff(100.5).is_some(), "一次只问一件");
        assert!(s.judge_holdoff(109.0).is_none(), "卡太久要放行");
    }

    /// 手牌要发给 LLM（自己的牌只有自己知道），张数要对得上。
    #[test]
    fn 手牌会进快照() {
        let t = table();
        let hand = hand_text(&t, 2);
        let n: usize = t.game.players[2].hand.iter().map(|c| *c as usize).sum();
        assert!(hand.contains('万') || hand.contains('筒') || hand.contains('条'));
        assert!(hand.contains(&format!("（{n} 张）")), "{hand}");
    }

    /// 快照里三样都在：牌河、自己的手牌、触发事件。
    #[test]
    fn 快照里有牌河手牌和事件() {
        let t = table();
        let s = snapshot(&t, 2, "老炮打出一张六筒");
        assert!(s.contains("【河里】"), "{s}");
        assert!(s.contains("【我的牌】"), "{s}");
        assert!(s.contains("【刚发生】老炮打出一张六筒"), "{s}");
        assert!(s.contains("【副露】"), "{s}");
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
        world.insert_resource(table());
        world.insert_resource(Mix::default());
        world.insert_resource(Assets::<AudioSource>::default());
        world.insert_resource(crate::audio::AudioClock::default());
        {
            let mut speech = pitched(Mode::Live);
            speech.scene = world.resource::<Table>().scene;
            speech.talking = Some(2);
            speech.worker = Some(majiang_talk::Talk::spawn(
                std::sync::Arc::new(Fake::ok("要")),
                Cache::new(None),
            ));
            speech.last_line_end = -5.0;
            let t = table();
            let v = Verdict {
                seat: 2,
                event: "老炮打出一张六筒".to_string(),
                user_text: String::new(),
                at: 0.0,
                asked_at: 0.0,
                raw: String::new(),
                say: Some("这张我要了".to_string()),
                why: String::new(),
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
