//! 声音：take 库、空间声源、念牌音、延迟队列、声音时钟。
//!
//! 这里只回答"什么时候响、响多响、从哪个方向响"，不碰牌局规则。
//! 节奏要用的"声音还有多久"由 [`AudioClock`] 提供，动画和 AI 都读它。

use bevy::prelude::*;

use majiang_core::engine::{Event, EventKind};

use crate::deal;
use crate::motion::anim_scale;
use crate::play::Table;
use crate::scene;
use crate::sfx_manifest;
use crate::tuning::tuning;

/// 音效种类。`sound_for()` 返回它，播放时再决定用哪几个 take。
///
/// 用枚举而不是字符串：以前名字是手写的 `&'static str`，拼错了只有运行时才看得见
/// （而且会被 `_ => bank.tile` 悄悄收走，变成"碰"响成"出牌"）。
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Sfx {
    /// 牌落桌：出牌
    Tile,
    /// 摸牌（含杠后补张）
    Draw,
    /// 碰：两张牌
    Pong,
    /// 杠：四张牌
    Kong,
    /// 洗牌（开局、换局、再来一将）
    Shuffle,
    /// 胡牌
    Win,
    /// 报听：一声清亮的叮
    Ting,
    /// 荒庄：低沉的一下
    DeadWall,
    /// 牌墙升起：桌面机关从台呢下面长出来
    WallRise,
}

/// 每类音效相对于念牌音的增益。
///
/// 资产本身已经按"起音后 60 ms 的 RMS"对齐过（落桌 -26 dB、人声约 -18 dB），
/// 这里的数字只管**谁该比谁响**，不是电平归一。
pub fn sfx_gain(sfx: Sfx) -> f32 {
    match sfx {
        Sfx::Tile => 1.0,
        // 摸牌比落桌轻；补张也走这一档
        Sfx::Draw => 0.85,
        // 碰/杠有念牌音报出来，音效只补一层牌声，别抢
        Sfx::Pong | Sfx::Kong => 0.95,
        // 洗牌：素材真峰 -1.2 dBFS，增益不能超过 1.14。
        // 以前是 1.6 —— 端到端录音里峰值到 1.345（11 个采样越过满刻度），削了。
        Sfx::Shuffle => 1.10,
        Sfx::Win => 1.0,
        Sfx::Ting => 0.9,
        Sfx::DeadWall => 1.0,
        // 素材已经压到 mean -26 dB（比洗牌轻一档）：这是背景机关，别抢牌声
        Sfx::WallRise => 1.0,
    }
}

/// 音效库：每组一堆 take，播放时随机挑一个。
///
/// 文件名清单是 `tools/sfx-import.py` 生成的（`sfx_manifest.rs`），别在这儿手写 ——
/// 否则素材一多，代码和目录就会各说各的。
/// 一段音频：句柄 + 它有多长。
///
/// 时长是给节奏用的 —— 声音也得"落定"了下一家才动手（用户："我牌还没念完他就动了"）。
#[derive(Clone)]
pub struct Clip {
    pub handle: Handle<AudioSource>,
    pub seconds: f32,
}

impl Clip {
    fn load(server: &AssetServer, path: &'static str) -> Self {
        Clip {
            handle: server.load(path),
            // 查不到就当 0.4 s：宁可按"一句话"算，也别把节奏压没
            seconds: crate::audio_durations::seconds(path).unwrap_or(0.4),
        }
    }
}

#[derive(Resource, Clone)]
pub struct SoundBank {
    tile: Vec<Clip>,
    draw: Vec<Clip>,
    pong: Vec<Clip>,
    kong: Vec<Clip>,
    shuffle: Vec<Clip>,
    win: Vec<Clip>,
    ting: Vec<Clip>,
    deadwall: Vec<Clip>,
    wall_rise: Vec<Clip>,
}

impl SoundBank {
    pub fn load(server: &AssetServer) -> Self {
        // 清单是 `&'static [&'static str]`：路径必须活到资源加载完，
        // 传临时 `&str` 的话 Handle 会借着一个已经没了的字符串
        let load = |files: &'static [&'static str]| -> Vec<Clip> {
            files.iter().map(|f| Clip::load(server, f)).collect()
        };
        SoundBank {
            tile: load(sfx_manifest::TILE_TAKES),
            draw: load(sfx_manifest::DRAW_TAKES),
            pong: load(sfx_manifest::PONG_TAKES),
            kong: load(sfx_manifest::KONG_TAKES),
            shuffle: load(sfx_manifest::SHUFFLE_TAKES),
            win: load(sfx_manifest::WIN_TAKES),
            ting: load(sfx_manifest::TING_TAKES),
            deadwall: load(sfx_manifest::DEADWALL_TAKES),
            wall_rise: load(sfx_manifest::WALL_RISE_TAKES),
        }
    }

    /// 这一组的全部 take（随机挑一个用）。
    pub fn takes(&self, sfx: Sfx) -> &[Clip] {
        match sfx {
            Sfx::Tile => &self.tile,
            Sfx::Draw => &self.draw,
            Sfx::Pong => &self.pong,
            Sfx::Kong => &self.kong,
            Sfx::Shuffle => &self.shuffle,
            Sfx::Win => &self.win,
            Sfx::Ting => &self.ting,
            Sfx::DeadWall => &self.deadwall,
            Sfx::WallRise => &self.wall_rise,
        }
    }

    /// 全部句柄，加载界面数进度用。
    pub fn handles(&self) -> Vec<&Handle<AudioSource>> {
        [
            Sfx::Tile,
            Sfx::Draw,
            Sfx::Pong,
            Sfx::Kong,
            Sfx::Shuffle,
            Sfx::Win,
            Sfx::Ting,
            Sfx::DeadWall,
            Sfx::WallRise,
        ]
        .into_iter()
        .flat_map(|s| self.takes(s).iter())
        .map(|c| &c.handle)
        .collect()
    }
}

/// 念牌音：每个座位一个音色（JS 版是服务端 TTS，这里用离线烘好的 39 条音频）。
#[derive(Resource, Clone)]
pub struct VoiceBank {
    seats: Vec<SeatVoice>,
    /// 每个座位用的音色 id（trace 里打出来，改错了才看得见）
    ids: Vec<&'static str>,
}

#[derive(Clone)]
struct SeatVoice {
    /// 34 张牌的念牌音（t00..t33）
    tiles: Vec<Clip>,
    pong: Clip,
    kong: Clip,
    hu: Clip,
    zimo: Clip,
    ting: Clip,
}

/// 座位 → 音色目录，顺序跟 `play::SEAT_NAMES` 一致（0 是你、1 老炮、2 苏苏、3 陈老师）。
///
/// 2026-11-24 换过一轮（用户定的）：
///
/// | 座位 | 谁 | 音色 | 声源 |
/// |---|---|---|---|
/// | 0 | 你 | `longshu` | 阿里云 3.1（沉稳磁性男，只报牌） |
/// | 1 | 老炮 | `xunanchuan` | 阿里云 3.1，**太原话 `zh-shan`** |
/// | 2 | 苏苏 | `yuxiaoyun` | 阿里云 3.1（有活力·亲切自然，292 Hz） |
/// | 3 | 陈老师 | `longsanshu` | 阿里云 3.1（沉稳、厚，107 Hz） |
///
/// 为什么三个人换成 DeepSeek：AI 的念牌音和台词必须是**同一个人**。以前念牌是
/// qwen3 克隆、台词是云端 tide/stella，同一个老炮两副嗓子。现在两边同源。
/// 2026-11-24 最终版：四个人全部用**阿里云 `qwen-audio-3.1-tts-flash`** 烘，
/// 一个模型、四把真音色（老炮还带太原话）。预烘和联网现场句同源。
///
/// 为什么不再用 DeepSeek TTS：它只有两个音色；用变调/变速捏第三把，怎么调都像
/// 同一个人的两种情绪。为什么不用 qwen3-tts-flash：它对 1~2 个字每次重新采样，
/// 同一句「碰」两次请求字节都不同（实测「一万」到「九万」时长 0.56~1.36 s）。
///
/// 2026-11-26 按**基频**重排（同一句话的中位 F0，`tools/bake-qwen31.py` 可复现）：
/// 老炮 84 · 陈老师 107 · 你·男 160 · 你·女 203 · 苏苏 250 —— 相邻至少 43 Hz。
/// 以前陈老师是 `huozhuoshi`（192 Hz，和"你"的 160 Hz 只差 32 Hz，听不出谁是谁）。
const VOICE_BY_SEAT: [&str; 4] = ["longshu", "xunanchuan", "yuxiaoyun", "longsanshu"];

impl VoiceBank {
    /// 载了几个音色（HUD 诊断用：0 = 念牌库根本没建起来）。
    pub fn seat_count(&self) -> usize {
        self.seats.len()
    }

    pub fn load(asset_server: &AssetServer) -> Self {
        let seats = VOICE_BY_SEAT
            .iter()
            .map(|voice| {
                // 念牌音的时长也在表里（0.4~0.9 s）—— 下一家要等它念完
                let clip = |name: &str| {
                    let path = format!("voice/{voice}/{name}.ogg");
                    Clip {
                        seconds: crate::audio_durations::seconds(&path).unwrap_or(0.5),
                        handle: asset_server.load(path),
                    }
                };
                SeatVoice {
                    tiles: (0..34).map(|i| clip(&format!("t{i:02}"))).collect(),
                    pong: clip("pong"),
                    kong: clip("kong"),
                    hu: clip("hu"),
                    zimo: clip("zimo"),
                    ting: clip("ting"),
                }
            })
            .collect();
        info!(
            "念牌音色：{}",
            crate::play::SEAT_NAMES
                .iter()
                .zip(VOICE_BY_SEAT)
                .map(|(seat, voice)| format!("{seat} {voice}"))
                .collect::<Vec<_>>()
                .join(" · ")
        );
        VoiceBank {
            seats,
            ids: VOICE_BY_SEAT.to_vec(),
        }
    }

    /// 这个座位用哪套音色。
    pub fn id_of(&self, seat: usize) -> Option<&'static str> {
        self.ids.get(seat).copied()
    }

    /// 念牌音落地了多少 / 一共多少（加载界面用）。
    ///
    /// 156 条音频，全是几百 KB 的小文件；不等它们的话第一声"碰"会是哑的。
    pub fn progress(&self, server: &AssetServer) -> (usize, usize) {
        let mut done = 0;
        let mut total = 0;
        for seat in &self.seats {
            let mut all: Vec<&Handle<AudioSource>> = seat.tiles.iter().map(|c| &c.handle).collect();
            all.extend([
                &seat.pong.handle,
                &seat.kong.handle,
                &seat.hu.handle,
                &seat.zimo.handle,
                &seat.ting.handle,
            ]);
            total += all.len();
            done += all
                .iter()
                .filter(|h| server.is_loaded_with_dependencies(**h))
                .count();
        }
        (done, total)
    }

    /// 某个事件该谁说哪句。
    fn clip_for(&self, event: &Event) -> Option<&Clip> {
        let voice = self.seats.get(event.seat?)?;
        match voice_clip(event)? {
            VoiceClip::Tile(id) => voice.tiles.get(id as usize),
            VoiceClip::Pong => Some(&voice.pong),
            VoiceClip::Kong => Some(&voice.kong),
            VoiceClip::Hu => Some(&voice.hu),
            VoiceClip::Zimo => Some(&voice.zimo),
            VoiceClip::Ting => Some(&voice.ting),
        }
    }
}

/// **说话通道**：同一时刻只许一个人开口。
///
/// 念牌音（"六筒"）和台词（"这张没用"）分属两条播放路径，以前只做了音量让路，
/// 结果同一个人能把牌名和短评叠在一起说 —— 用户 2026-11-24："一个人的念牌和
/// 短评重叠了……对于人类来说，抢别人话是不礼貌的。"
///
/// 现在两句都先占这条通道：`free_at` 之前不许开口。念牌音占得早（它跟着动作
/// 一起出），台词就排在它后面；反过来台词在播时，下一句念牌音等它说完。
#[derive(Resource, Debug, Default)]
pub struct SpeechLane {
    /// 到这一刻之前，通道都被人占着
    pub free_at: f64,
}

impl SpeechLane {
    /// 通道现在能开口吗（`at` 是打算开口的时刻）。
    pub fn free(&self, at: f64) -> bool {
        at >= self.free_at - 1e-3
    }

    /// 占住通道到 `end`。
    pub fn claim(&mut self, end: f64) {
        self.free_at = self.free_at.max(end);
    }

    /// 从 `at` 开始说 `seconds` 秒，返回**实际**开口时刻（被占就往后挪）。
    pub fn schedule(&mut self, at: f64, seconds: f32) -> f64 {
        let start = at.max(self.free_at);
        self.free_at = start + seconds as f64;
        start
    }
}

/// 念牌音的实体标记。
///
/// 牌搭子（`talk::duck`）说话时要把念牌音压到 45%：念牌音是玩法
/// （"八万"听不清没法打），但也不能让它跟人声打架。没有这个标记，
/// 那句查询就只能靠"所有 AudioSink"——会把牌声也一起压了。
#[derive(Component)]
pub struct VoiceLine;

/// 设置里改了音量 → 混音跟着变。
///
/// 以前只有"新开一局"会重算 `Mix`：菜单里把牌声调到 30%，回到牌局还是 100%，
/// 得重开一局才生效（用户 2026-11-23 加「搭子音量」时才发现）。这条盯着
/// `Prefs` 变没变，变了就重算 —— 顺带把牌声/人声/环境声都修好了。
pub fn sync_mix(
    prefs: Res<crate::driver::Prefs>,
    mut mix: ResMut<Mix>,
    mut last: Local<Option<crate::settings::Settings>>,
) {
    if *last == Some(prefs.0) {
        return;
    }
    *last = Some(prefs.0);
    *mix = Mix::from_prefs(&prefs.0);
}

/// 一个事件该念哪句。抽成纯函数，好在测试里把每种情形走一遍。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VoiceClip {
    /// 牌名（34 张牌的 id）
    Tile(u8),
    Pong,
    Kong,
    Hu,
    Zimo,
    Ting,
}

pub fn voice_clip(event: &Event) -> Option<VoiceClip> {
    match event.kind {
        EventKind::Discard => Some(VoiceClip::Tile(event.tile?.id() as u8)),
        EventKind::Pong => Some(VoiceClip::Pong),
        EventKind::Kong => Some(VoiceClip::Kong),
        EventKind::Declare => Some(VoiceClip::Ting),
        EventKind::Win if event.self_draw => Some(VoiceClip::Zimo),
        EventKind::Win => Some(VoiceClip::Hu),
        _ => None,
    }
}

/// 音量：牌声和念牌音分开调（素材已经按响度对齐，1.0 就是设计电平）。
///
/// 以前这两个数是从 `Tuning` 里读死的，只有改环境变量能变；要"游戏里调音量"就得
/// 有一个能在运行时改的地方。默认值来自环境变量，玩家调过的优先（存档）。
#[derive(Resource, Clone, Copy, Debug)]
pub struct Mix {
    pub sfx: f32,
    pub voice: f32,
    /// 环境声（虫鸣/风叶/溪流三层共用一个总音量）。默认 0.62 是量出来的：
    /// 三层叠加 -31.6 LUFS，比念牌音低 11 dB（见 `ambience.rs` 与 `docs/PLAN.md` §28）。
    pub ambience: f32,
    /// 牌搭子说话那一路。独立一格：它是"桌外的人在说话"，
    /// 玩家可能想让它比牌声小一点（默认 0.9）。
    pub talk: f32,
}

impl Default for Mix {
    fn default() -> Self {
        Mix {
            sfx: tuning().sfx_volume(),
            voice: tuning().voice_volume(),
            ambience: tuning().ambience_volume(),
            talk: tuning().talk_volume(),
        }
    }
}

impl Mix {
    /// 从设置文件算混音：**环境变量是最低档默认值，玩家存过的赢**。
    ///
    /// 装一局（`session::install_game`）必须走这个函数，不能 `init_resource::<Mix>()`。
    /// 以前"从存档继续 / 重放牌谱"两条路用的是默认值，玩家调好的音量一继续就回到 100%
    /// —— 症状很轻（"怎么变响了"），所以藏了很久（PLAN 2026-11-19）。
    pub fn from_prefs(prefs: &crate::settings::Settings) -> Self {
        let mut mix = Mix::default();
        if let Some(v) = prefs.sfx_volume {
            mix.sfx = v.clamp(0.0, 1.5);
        }
        if let Some(v) = prefs.voice_volume {
            mix.voice = v.clamp(0.0, 1.5);
        }
        if let Some(v) = prefs.ambience_volume {
            mix.ambience = v.clamp(0.0, 1.5);
        }
        if let Some(v) = prefs.talk_volume {
            mix.talk = v.clamp(0.0, 1.5);
        }
        mix
    }
}

/// 一个引擎事件该响什么。纯函数，能直接测。
///
/// 以前碰、杠、出牌共用 `tile` 一个采样，听着分不出动作；现在各自一组 take，
/// 碰是两张牌、杠是四张牌（生成阶段就叠好了，见 `tools/sfx-import.py`）。
pub fn sfx_for(event: &Event) -> Option<Sfx> {
    match event.kind {
        EventKind::Draw => Some(Sfx::Draw),
        EventKind::Discard => Some(Sfx::Tile),
        EventKind::Pong => Some(Sfx::Pong),
        EventKind::Kong => Some(Sfx::Kong),
        EventKind::Declare => Some(Sfx::Ting),
        EventKind::Win => Some(Sfx::Win),
        // 荒庄：牌墙摸完，引擎会发一个 `End`（reason = "荒庄"）
        EventKind::End if event.reason == Some("荒庄") => Some(Sfx::DeadWall),
        _ => None,
    }
}

/// 声音落定之后再留一点余量（秒）：余音/混响的尾巴也算在"这一手"里。
pub const AUDIO_TAIL: f32 = 0.08;

/// 摸牌前要等多久（秒，**没缩放**）：停顿的底，加上"声音还没念完"。
///
/// 动画和声音都用它 —— 两边各算一套的话，牌会比声音早到（或反过来）。
pub fn draw_wait(clock: &AudioClock, now: f32) -> f32 {
    tuning()
        .draw_pause_base()
        .max(clock.remaining(now) + AUDIO_TAIL)
}

/// 音效从哪个方向来：0 是自己（正前），1 右边，2 对面，3 左边。
///
/// Bevy 0.20 的"空间音频"只是 rodio 的左右声像（没有 HRTF），而且 `1/d²` 的距离
/// 衰减在 1 m 内被夹平成 1 —— 我们这张桌子全在 1 m 里，所以**远近只能自己乘**。
pub(crate) fn seat_gain(seat: Option<usize>) -> f32 {
    match seat {
        Some(1) | Some(3) => 0.92,
        Some(2) => 0.85,
        _ => 1.0,
    }
}

/// 音效在世界里的位置。`None` = 桌心（洗牌、荒庄这种不分座位的）。
pub(crate) fn sound_at(seat: Option<usize>) -> Vec3 {
    match seat {
        Some(seat) => scene::hand_region(seat, 0.0),
        None => Vec3::Y * scene::TABLE_TOP_Y,
    }
}

/// 这一下用哪个 take。
///
/// 不用真随机：序号乘一个奇数再取模，跑两遍完全一样（录音/截图验收要可复现），
/// 而连续几十次出牌的分布看着也够乱。
pub(crate) fn take_index(seq: u32, takes: usize) -> usize {
    if takes <= 1 {
        return 0;
    }
    ((seq.wrapping_mul(2_654_435_761) >> 8) as usize) % takes
}

/// 每次播放的音高/时长微调：0.97~1.03 循环。同一个 take 连响十次也不会像复读机。
pub(crate) fn take_speed(seq: u32) -> f32 {
    0.97 + 0.06 * ((seq % 7) as f32 / 6.0)
}

/// 引擎日志新增一条事件就播一个声音。用日志长度做游标，不碰动作路径。
/// 参数多是因为它是 Bevy 系统：每个 `Res`/`Local` 都是一份要读的状态。
#[allow(clippy::too_many_arguments)]
pub fn play_event_sounds(
    mut commands: Commands,
    time: Res<Time>,
    table: Res<Table>,
    mut lane: ResMut<SpeechLane>,
    bank: Option<Res<SoundBank>>,
    voice: Option<Res<VoiceBank>>,
    mix: Res<Mix>,
    mut ambience: Option<ResMut<crate::ambience::Ambience>>,
    mut clock: ResMut<AudioClock>,
    mut delayed: ResMut<DelayedSfx>,
    // (日志游标, take 序号)。放一个 Local 里，省得系统参数多到 clippy 抱怨
    mut progress: Local<(usize, u32)>,
    // 这条系统在这个进程里跑过没有：用来处理"一上来日志里就已经有一堆事件"
    mut seeded: Local<bool>,
) {
    let Some(bank) = bank else {
        return;
    };
    let log = &table.game.log;
    // **从存档继续 / 牌谱重放**：第一帧日志里已经有几十条旧事件，它们不是"刚发生的"，
    // 不能从 0 开始念 —— 用户实测："再次打开继续游戏，会从第一张牌开始报牌"
    // （实测：34 手的存档一进来连报 44 句念牌，一句 0.5 s，报半分钟）。
    // 判据用 `record.steps` 非空：正常开局是空的，从 0 开始照常报。
    if !*seeded {
        *seeded = true;
        if !table.record.steps.is_empty() {
            progress.0 = log.len();
            info!(
                "从存档/牌谱接上：日志里已有 {} 条事件，跳过不重播",
                log.len()
            );
        }
    }
    // 换局时日志从头开始
    if log.len() < progress.0 {
        progress.0 = 0;
    }
    // 这一帧新冒出来的第一条事件的下标：用来判断"两条事件是不是同一帧一起出来的"
    let first_new = progress.0;
    // 同一帧最多两个牌声：四家同时动作时叠四个采样会削波，听着是"炸"不是"热闹"
    let mut played = 0;
    // 这一帧念到什么时候：同一批事件里的念牌音排成一列，不叠在一起
    let mut voice_until = 0.0f32;
    for (idx, event) in log.iter().enumerate().skip(progress.0) {
        // 报听那家的摸和打要是**同一帧**一起冒出来的：他的牌声**和念牌音**都要往后挪，
        // 不然会跟上一家的弃牌声撞在一起（用户："声音和我的弃牌声音同步了"）。
        // 现在引擎一步一张，正常情况下摸牌声早就响过了（`idx - 1 < first_new`），
        // 这里只是给"一帧里连着走了两步"的极端情况留的保险。
        let auto_discard = event.kind == EventKind::Discard
            && idx > first_new
            && log[idx - 1].kind == EventKind::Draw
            && log[idx - 1].seat == event.seat
            && event.seat.is_some_and(|s| table.game.players[s].declared);
        let now = time.elapsed_secs();
        // 报听那一下引擎一次发两条：`Declare`（"报听"）紧跟 `Discard`（牌名）。
        // 两个人的声音同时开口就听不清了 —— 牌名排到"报听"念完之后（见下面的 voice_until）。
        // 另外这两条都要等"刚摸的那张"飞稳，跟摸牌动画同一个数。
        // 只认"同一帧里刚冒出来的那条摸牌"：上一帧的摸牌早就演完了，
        // 再等一次会把每张牌名都往后推 0.43 s（第一版就这么错了）。
        let prev = idx.checked_sub(1).map(|i| &log[i]);
        let after_draw = idx > first_new
            && prev.is_some_and(|p| p.kind == EventKind::Draw && p.seat == event.seat);
        let base_wait = if auto_discard || after_draw {
            draw_wait(&clock, now) * anim_scale()
                + if auto_discard {
                    deal::FLY * anim_scale()
                } else {
                    0.0
                }
        } else {
            0.0
        };

        // 念牌音压在音效之上：报牌比碰撞重要
        if let Some(clip) = voice.as_ref().and_then(|v| v.clip_for(event)) {
            // 同一帧里前一条还在念：排队，别抢话（典型就是 报听 + 牌名）。
            // 还要看**说话通道**：别人（台词/短评）在说的时候，牌名等他说完。
            let desired = (now + base_wait).max(voice_until);
            let at = lane.schedule(desired as f64, clip.seconds) as f32;
            clock.add(at, clip.seconds);
            // 环境声给念牌音让路（`ambience::DUCK_DEPTH`）：蛐蛐不该盖住"碰"
            if let Some(amb) = ambience.as_deref_mut() {
                amb.note_voice(at + clip.seconds);
            }
            // 念完的尾巴留 40 ms，两句连得太紧像一个人喘不上气
            voice_until = at + clip.seconds + 0.04;
            if tuning().trace {
                let voice_id = event
                    .seat
                    .and_then(|s| voice.as_ref().and_then(|v| v.id_of(s)))
                    .unwrap_or("?");
                info!(
                    "念牌 {:?} seat={:?}（{voice_id}）（{:.2}s 后开口）",
                    event.kind,
                    event.seat,
                    at - now
                );
            }
            if at > now + 1e-4 {
                delayed.due.push(DueSound {
                    at,
                    sfx: None,
                    seat: event.seat,
                    take: 0,
                    speed: 1.0,
                    volume: mix.voice,
                    voice: Some(clip.handle.clone()),
                });
            } else {
                commands.spawn((
                    AudioPlayer::new(clip.handle.clone()),
                    PlaybackSettings::DESPAWN.with_volume(bevy::audio::Volume::Linear(mix.voice)),
                    VoiceLine,
                ));
            }
        }
        let Some(sfx) = sfx_for(event) else {
            continue;
        };
        if played >= 2 {
            continue;
        }
        let takes = bank.takes(sfx);
        if takes.is_empty() {
            continue;
        }
        played += 1;
        progress.1 += 1;
        let take = take_index(progress.1, takes.len());
        let speed = take_speed(progress.1);
        // 空间音频的代价：rodio 的声像在"正前"会把两只耳朵各乘 0.75（-2.5 dB）。
        // 不补的话，自己的牌声会凭空比别人轻一档，整套电平表就白算了。
        let spatial_comp = if event.seat.is_some() { 1.33 } else { 1.0 };
        let volume = mix.sfx * sfx_gain(sfx) * seat_gain(event.seat) * spatial_comp;

        // 摸牌要等上家那张牌落地：引擎里"打牌 + 下家摸牌"是一步，声音得自己往后挪，
        // 不然会先听见摸牌、牌却还在半空
        let mut wait = 0.0;
        if sfx == Sfx::Draw || auto_discard {
            // 等多久：和动画用同一个数（`draw_wait`），不然牌和声会对不上
            let base = draw_wait(&clock, time.elapsed_secs()) * anim_scale();
            wait = if auto_discard {
                // 报听那家：先飞一段"摸"，再落桌
                base + deal::FLY * anim_scale()
            } else {
                base
            };
            delayed.due.push(DueSound {
                at: now + wait,
                sfx: Some(sfx),
                seat: event.seat,
                take,
                speed,
                volume,
                voice: None,
            });
        } else {
            spawn_sound(
                &mut commands,
                &bank,
                &mut clock,
                time.elapsed_secs(),
                SoundSpec {
                    sfx,
                    take,
                    speed,
                    volume,
                    seat: event.seat,
                },
            );
        }
        if tuning().trace {
            info!(
                "音效 {sfx:?} seat={:?} take={} gain={volume:.2} speed={speed:.3}{}",
                event.seat,
                take + 1,
                if wait > 0.0 {
                    format!("（延后 {wait:.2}s）")
                } else {
                    String::new()
                },
            );
        }
    }
    progress.0 = log.len();
}

/// 一条等着响的音效。
#[derive(Clone, Debug)]
pub struct DueSound {
    /// 到点的时刻（`Time::elapsed_secs`）
    pub at: f32,
    /// 牌声；`None` = 这一条只有念牌音（报听那家的自动出牌）
    pub sfx: Option<Sfx>,
    pub seat: Option<usize>,
    pub take: usize,
    pub speed: f32,
    pub volume: f32,
    /// 跟着一起响的念牌音
    pub voice: Option<Handle<AudioSource>>,
}

/// 声音什么时候落定。节奏要等它 —— 念牌还没念完，下一家不该动手。
#[derive(Resource, Default)]
pub struct AudioClock {
    /// 所有正在响的声音里，最晚结束的时刻（`Time::elapsed_secs`）
    pub until: f32,
}

impl AudioClock {
    /// 还要等多久（秒）。已经都响完了就是 0。
    pub fn remaining(&self, now: f32) -> f32 {
        (self.until - now).max(0.0)
    }

    /// 记一段新的声音：`now` 开始、`seconds` 长。
    pub fn add(&mut self, now: f32, seconds: f32) {
        self.until = self.until.max(now + seconds);
    }
}

/// 延迟播放队列：摸牌（上家打牌落地、下家才摸）和发牌前的洗牌声。
#[derive(Resource, Default)]
pub struct DelayedSfx {
    pub due: Vec<DueSound>,
}

impl DelayedSfx {
    /// 到点的取出来（纯函数，方便测）。
    pub fn take_due(&mut self, now: f32) -> Vec<DueSound> {
        let (due, later): (Vec<_>, Vec<_>) = self.due.drain(..).partition(|d| d.at <= now);
        self.due = later;
        due
    }
}

/// 真正生成一个音效实体。
fn spawn_sound(
    commands: &mut Commands,
    bank: &SoundBank,
    clock: &mut AudioClock,
    now: f32,
    spec: SoundSpec,
) {
    // take 由调用方从 `bank.takes(sfx)` 里算出来；拿不到就不响（不 panic）
    let Some(clip) = bank.takes(spec.sfx).get(spec.take) else {
        return;
    };
    // 这段声音什么时候落定 —— 下一家动手前要等它
    clock.add(now, clip.seconds / spec.speed.max(0.01));
    let source = clip.handle.clone();
    let mut settings = PlaybackSettings::DESPAWN
        .with_volume(bevy::audio::Volume::Linear(spec.volume))
        .with_speed(spec.speed);
    // 只有"某一家做的事"才需要方位；洗牌、荒庄在桌心
    if spec.seat.is_some() {
        settings = settings.with_spatial(true);
    }
    commands.spawn((
        AudioPlayer::new(source),
        settings,
        Transform::from_translation(sound_at(spec.seat)),
    ));
}

/// 一段要马上响的声音：哪个 take、多快、多响、从哪个座位来。
#[derive(Clone, Copy, Debug)]
struct SoundSpec {
    sfx: Sfx,
    take: usize,
    speed: f32,
    volume: f32,
    seat: Option<usize>,
}

/// 到点的延迟音效该响了。
pub fn play_delayed_sfx(
    mut commands: Commands,
    time: Res<Time>,
    bank: Option<Res<SoundBank>>,
    mix: Res<Mix>,
    mut clock: ResMut<AudioClock>,
    mut delayed: ResMut<DelayedSfx>,
) {
    let Some(bank) = bank else {
        return;
    };
    let now = time.elapsed_secs();
    for d in delayed.take_due(now) {
        if let Some(handle) = d.voice {
            commands.spawn((
                AudioPlayer::new(handle),
                PlaybackSettings::DESPAWN.with_volume(bevy::audio::Volume::Linear(mix.voice)),
                VoiceLine,
            ));
        }
        if let Some(sfx) = d.sfx {
            spawn_sound(
                &mut commands,
                &bank,
                &mut clock,
                now,
                SoundSpec {
                    sfx,
                    take: d.take,
                    speed: d.speed,
                    volume: d.volume,
                    seat: d.seat,
                },
            );
        }
        if tuning().trace {
            info!("音效 {:?} seat={:?}（延迟到点）", d.sfx, d.seat);
        }
    }
}

/// 发牌开始时该响的那一声洗牌。
///
/// 谁开始演发牌（`sync_scene` 拿到 `DealPlan` 的那一帧），谁把**绝对时刻**填进来
/// —— 牌墙升起 + 停顿之后。`play_shuffle` 只负责把它排进延迟队列。
///
/// 用户 2026-11-20："牌下沉与牌墙升起的声音和洗牌声音是不一样的，所以，请将洗牌声
/// 赋予发牌动画，并调整发牌动画时间，使之与洗牌声音长度一致。"
/// 三段动画里只有最后一段（发牌）配洗牌声；收桌和墙升起是桌面机关，不配。
#[derive(Resource, Default, Debug)]
pub struct RoundSoundAt {
    /// 发牌开始那一刻的洗牌声
    pub shuffle: Option<f32>,
    /// 牌墙开始升起的时刻（就是重建的那一帧）
    pub wall_rise: Option<f32>,
}

/// 牌墙升起时该响的那一声。
///
/// 谁重建了这一局的桌面（`motion::sync_scene` 拿到 `DealPlan` 的那一帧），谁把
/// **绝对时刻**填进来 —— 就是现在：收桌演完、墙刚开始长的那一帧。
///
/// 用户 2026-11-22："牌墙升起的音效得麻烦你网上找找。"（洗牌声是发牌那一段，
/// 收桌/墙升起原来一直是静音。）
/// 牌墙升起：桌面机关从台呢下面长出来那一下。
pub fn play_wall_rise(
    mut at: ResMut<RoundSoundAt>,
    bank: Option<Res<SoundBank>>,
    mix: Res<Mix>,
    mut delayed: ResMut<DelayedSfx>,
) {
    let Some(start) = at.wall_rise.take() else {
        return;
    };
    let Some(bank) = bank else {
        return;
    };
    if bank.takes(Sfx::WallRise).is_empty() {
        return;
    }
    delayed.due.push(DueSound {
        at: start,
        sfx: Some(Sfx::WallRise),
        seat: None,
        take: 0,
        speed: 1.0,
        volume: mix.sfx * sfx_gain(Sfx::WallRise),
        voice: None,
    });
    if tuning().trace {
        info!("音效 WallRise：排在牌墙升起（{start:.2}s）");
    }
}

/// 洗牌声：**发牌那一段**的声音（开局、换局、再来一将都有）。
pub fn play_shuffle(
    mut at: ResMut<RoundSoundAt>,
    bank: Option<Res<SoundBank>>,
    mix: Res<Mix>,
    mut delayed: ResMut<DelayedSfx>,
) {
    let Some(start) = at.shuffle.take() else {
        return;
    };
    let Some(bank) = bank else {
        return;
    };
    if bank.takes(Sfx::Shuffle).is_empty() {
        return;
    }
    delayed.due.push(DueSound {
        at: start,
        sfx: Some(Sfx::Shuffle),
        seat: None,
        take: 0,
        speed: 1.0,
        volume: mix.sfx * sfx_gain(Sfx::Shuffle),
        voice: None,
    });
    if tuning().trace {
        info!("音效 Shuffle：排在发牌开始（{start:.2}s）");
    }
}

// --- 拾取 --------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::ecs::system::RunSystemOnce;

    /// 说话通道：谁先占谁先说完，后来的人往后挪，绝不重叠。
    #[test]
    fn 说话通道排得开() {
        let mut lane = SpeechLane::default();
        assert!(lane.free(100.0));
        // 第一句 100 秒开始、说 1.0 秒
        assert!((lane.schedule(100.0, 1.0) - 100.0).abs() < 1e-6);
        // 第二句本来想 100.2 秒开口，被顶到 101.0
        let at = lane.schedule(100.2, 0.8);
        assert!((at - 101.0).abs() < 1e-6, "被占时该往后挪，实际 {at}");
        // 第三句想 101.2，又撞上第二句（到 101.8）→ 顶到 101.8
        assert!((lane.schedule(101.2, 0.5) - 101.8).abs() < 1e-6);
        // 已经空出来的时候不挪
        assert!(lane.free(102.5));
        assert!((lane.schedule(102.5, 0.4) - 102.5).abs() < 1e-6);
    }
    use majiang_core::engine::{Event, Game, SeatSpec};
    use majiang_core::rules::Rules;
    use majiang_core::tile::Tile;

    /// 设置里的音量变了才重算混音；**没变的时候别覆盖游戏里手调的值**。
    ///
    /// 后半句是重点：`-` `=` 那套键直接改 `Mix`（不进设置文件），
    /// 如果这条系统每帧都 `Mix::from_prefs`，玩家一调音量就被抹回去。
    #[test]
    fn 设置变了才重算混音() {
        use crate::settings::Settings;
        let mut app = App::new();
        app.insert_resource(crate::driver::Prefs(Settings::default()));
        app.insert_resource(Mix::default());
        app.add_systems(Update, sync_mix);
        app.update();
        // 手调（等于按了 `-` 键），设置没变 → 不许覆盖
        app.world_mut().resource_mut::<Mix>().sfx = 0.2;
        app.update();
        assert!((app.world().resource::<Mix>().sfx - 0.2).abs() < 1e-6);
        // 设置变了 → 重算
        app.insert_resource(crate::driver::Prefs(Settings {
            sfx_volume: Some(0.3),
            ..Default::default()
        }));
        app.update();
        assert!((app.world().resource::<Mix>().sfx - 0.3).abs() < 1e-6);
    }

    /// 设置文件里的音量要真的算进混音（曾经只有"新开一局"那条路算，继续/重放不算）
    #[test]
    fn 混音跟着设置走() {
        let prefs = crate::settings::Settings {
            sfx_volume: Some(0.3),
            voice_volume: Some(0.5),
            ambience_volume: Some(0.4),
            ..Default::default()
        };
        let mix = Mix::from_prefs(&prefs);
        assert!((mix.sfx - 0.3).abs() < 1e-6, "牌声 {}", mix.sfx);
        assert!((mix.voice - 0.5).abs() < 1e-6, "念牌 {}", mix.voice);
        assert!((mix.ambience - 0.4).abs() < 1e-6, "环境 {}", mix.ambience);
        // 没存过的项沿用默认（环境变量给的出厂值）
        let empty = crate::settings::Settings::default();
        let d = Mix::from_prefs(&empty);
        assert_eq!(d.sfx, tuning().sfx_volume());
    }

    /// 牌墙升起那一声：清单里得真有这个文件，而且时长和墙升起（0.85 s）对得上。
    /// 路径写错的话运行时只是"没声音"，不会报错 —— 这条把它挡在测试里。
    #[test]
    fn 牌墙升起那一声有素材且长度合适() {
        use crate::sfx_manifest::WALL_RISE_TAKES;
        assert!(!WALL_RISE_TAKES.is_empty());
        for f in WALL_RISE_TAKES {
            let s =
                crate::audio_durations::seconds(f).unwrap_or_else(|| panic!("时长表里没有 {f}"));
            assert!(
                (0.5..=1.5).contains(&s),
                "{f} 时长 {s:.2}s 不合适（墙升起是 0.85s）"
            );
        }
    }

    fn clip(seconds: f32) -> Clip {
        Clip {
            handle: Handle::default(),
            seconds,
        }
    }

    fn bank() -> SoundBank {
        SoundBank {
            tile: vec![clip(0.2)],
            draw: vec![clip(0.2)],
            pong: vec![clip(0.3)],
            kong: vec![clip(0.3)],
            shuffle: vec![clip(2.0)],
            win: vec![clip(0.8)],
            ting: vec![clip(0.4)],
            deadwall: vec![clip(0.8)],
            wall_rise: vec![clip(0.85)],
        }
    }

    fn voice_bank() -> VoiceBank {
        VoiceBank {
            ids: (0..4).map(|_| "test").collect(),
            seats: (0..4)
                .map(|_| SeatVoice {
                    tiles: vec![clip(0.5); 34],
                    pong: clip(0.5),
                    kong: clip(0.5),
                    hu: clip(0.5),
                    zimo: clip(0.5),
                    // 报听那一句比牌名长一点，正好能看清有没有撞在一起
                    ting: clip(0.9),
                })
                .collect(),
        }
    }

    fn event(kind: EventKind, seat: usize) -> Event {
        Event {
            kind,
            seat: Some(seat),
            tile: Some(Tile::new(5)),
            self_draw: false,
            replacement: false,
            kong_kind: None,
            from: None,
            reason: None,
        }
    }

    /// 座位和音色的对应关系是**有意的**，不是目录顺序：老炮用北京话男声、苏苏用轻柔女声。
    ///
    /// 这条测试挂在这里，是因为这四个字符串一被"顺手排个序"就会静默换人 ——
    /// 不会报错，只会打一局之后才觉得"声音怎么不对"。
    #[test]
    fn 谁用哪个音色() {
        let table: Vec<(&str, &str)> = crate::play::SEAT_NAMES
            .iter()
            .copied()
            .zip(VOICE_BY_SEAT)
            .collect();
        assert_eq!(
            table,
            vec![
                ("你", "longshu"),
                ("老炮", "xunanchuan"),
                ("苏苏", "yuxiaoyun"),
                ("陈老师", "longsanshu")
            ]
        );
    }

    /// 报听那一下引擎一次发两条事件（报听 + 打牌），两条念牌音不能同时开口。
    #[test]
    fn 报听和牌名不抢话() {
        let seats: Vec<SeatSpec> = ["你", "下家", "对家", "上家"]
            .iter()
            .map(|n| SeatSpec::new(*n))
            .collect();
        let mut game = Game::new(Rules::shanxi(), 7, seats, 0);
        game.start();
        game.log.clear();
        game.log.push(event(EventKind::Draw, 0));
        game.log.push(event(EventKind::Declare, 0));
        game.log.push(event(EventKind::Discard, 0));

        let mut world = World::new();
        world.insert_resource(Time::<()>::default());
        world.insert_resource(Table::new(game, false, false));
        world.insert_resource(bank());
        world.insert_resource(voice_bank());
        world.insert_resource(Mix::default());
        world.insert_resource(AudioClock::default());
        world.insert_resource(DelayedSfx::default());
        world.insert_resource(SpeechLane::default());

        world.run_system_once(play_event_sounds).unwrap();

        let due = &world.resource::<DelayedSfx>().due;
        let voices: Vec<&DueSound> = due.iter().filter(|d| d.voice.is_some()).collect();
        assert_eq!(voices.len(), 2, "报听和牌名各一条：{due:?}");
        // 手指一算：报听那条排在"刚摸的牌落稳"之后，牌名再排在它后面
        assert!(
            voices[1].at >= voices[0].at + 0.9 - 1e-3,
            "牌名不能跟报听同时开口：{:?} / {:?}",
            voices[0].at,
            voices[1].at
        );
        // 音频时钟也要算到后一句念完为止，下一家才不会抢
        let until = world.resource::<AudioClock>().until;
        assert!(until >= voices[1].at + 0.5, "时钟该算到牌名念完");
    }
}
