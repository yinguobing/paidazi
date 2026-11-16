//! 牌局驱动 + 交互：把引擎的 pending 变成屏幕上能点的牌。
//!
//! M6 的范围：
//! - 座位 0 是玩家，1~3 是 AI（按时拖延迟回一步，别像机器人一样瞬发）
//! - 悬停抬起 4 mm，点选抬起 8 mm；再点一次同一张 = 确认打出（两步操作，防误打）
//! - 引擎每次动作后整桌重建（M6 先求正确；动画在 M7 挂事件做）
//!
//! 玩家能自摸就自摸、能报听就报听（报听按钮 M7 再做）；别人的牌能碰能胡时
//! 自动过 —— 也是一样，M7 换成按钮。

use bevy::light::NotShadowCaster;
use bevy::prelude::*;
use bevy::window::PrimaryWindow;

use majiang_ai::{Difficulty, Persona, choose_claim, choose_turn_action};
use majiang_core::engine::{Action, Event, EventKind, Game, Pending, Phase, RoundResult, SeatSpec};
use majiang_core::hand::evaluate_discard;
use majiang_core::rules::Rules;
use majiang_core::tile::Tile;

use crate::deal::{self, DealPlan};
use crate::layout;
use crate::pacing;
use crate::rounds::Series;
use crate::scene::{self, TILE_H, TILE_T, TILE_W, TileAssets, TileView, spawn_tile};
use crate::sfx_manifest;
use crate::tuning::tuning;

/// 规则预设：`MJ3D_RULE=shanxi|taiyuan|yuci|changzhi`，默认山西。
///
/// 四套预设的差异（报听、缺门、七对、十三幺、立四锁牌）引擎里全都实现了，
/// 之前只是开局写死成山西 —— 这一步把它接出来。
/// 洗牌种子。
///
/// 引擎本身是确定的：同一个 seed 洗出同一副牌墙（corpus 重放靠这个）。但**开局**
/// 不该确定 —— 以前这里写死 1000，每次启动都是同一副牌。
/// 默认取系统时间，`MJ3D_SEED=12345` 可以固定下来复现某一副牌。
fn shuffle_seed(round_no: u32) -> u32 {
    let base = tuning().seed.unwrap_or_else(|| {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default();
        // 纳秒低位变得最快；混上秒，连续启动也不会撞
        (now.as_secs() as u32).rotate_left(13) ^ now.subsec_nanos()
    });
    // 同一进程里换局也要换牌墙
    base.wrapping_add(round_no)
}

fn rules_from_env() -> Rules {
    let key = &tuning().rule;
    let rules = Rules::preset(key).unwrap_or_else(|| {
        warn!("未知规则 {key}，用山西");
        Rules::shanxi()
    });
    // 圈风刻是本机规矩，不在 JS 预设里（`fan` 只放旧引擎有的那些番值）。
    // 这桌玩圈风：`MJ3D_CIRCLE_WIND=0` 可以关掉对照，别的数字就是改番值。
    rules.with_circle_wind(tuning().circle_wind)
}

/// AI 想多久（秒），来自 `Tuning`。
fn ai_delay_secs() -> f32 {
    tuning().ai_delay_secs()
}

/// 四家的名字（座位 0 是玩家）。界面文案、日志、结算都从这里取。
pub const SEAT_NAMES: [&str; 4] = ["你", "老炮", "苏苏", "老陈"];

/// 这一桌的四家：玩家是座位 0，其余三个是 AI。
///
/// 座位表只在这一个函数里拼 —— 以前有 9 处手写，改个名字要改 9 遍。
pub fn seats() -> Vec<SeatSpec> {
    SEAT_NAMES
        .iter()
        .enumerate()
        .map(|(i, name)| SeatSpec::new(*name, i == 0))
        .collect()
}

/// 整个牌局 + 交互状态。
#[derive(Resource)]
pub struct Table {
    pub game: Game,
    /// 鼠标悬停的牌（实体）
    pub hover: Option<Entity>,
    /// 报听模式：先按「报听」，下一次点牌就是用这张报听，而不是直接打出
    pub declare_mode: bool,
    /// 跨局的状态：第几局、本圈坐了几个庄位、一将打完没有、累计分
    pub series: Series,
    /// 引擎状态变了，需要重建桌上的牌
    pub dirty: bool,
    /// AI 这一次决策的计时器（时长按动作分档算，见 `pacing`）
    pub ai_timer: Timer,
    /// 这次决策对应的局面：`(座位, 类型, 日志长度)`。变了就是新的一手
    pub pace_key: Option<(usize, &'static str, usize)>,
    /// 这一手已经算好的动作（先算、再等、最后才落下去）
    pub pace_action: Option<Action>,
    /// 决策序号，用来给"手速抖动"当种子（确定性）
    pub pace_seq: u32,
    /// AI 出牌的基准思考时长（毫秒）。启动时取 `MJ3D_AI_DELAY_MS` 或存档，
    /// 游戏里按 `[` `]` 调，调完写回 `~/.config/majiang-3d/settings.conf`
    pub ai_base_ms: f32,
    /// 屏幕上短暂提示一行字（调设置时用），`(文字, 剩余秒数)`
    pub toast: Option<(String, f32)>,
    pub autoplay: bool,
    pub result_logged: bool,
    /// 刚开局/换局，欠一声洗牌
    pub shuffle_pending: bool,
    /// 开局发牌动画的计划。重建场景时演一次，演完取走。
    pub deal: Option<DealPlan>,
    /// 发牌动画还没演完（这段时间不接受点击，AI 也不出牌 ——
    /// 牌还在半空中就轮到人出牌，看着就像在打飞牌）
    pub deal_busy: Option<Timer>,
    /// 加载界面还扣着：谁都不许动。3D 那一两秒黑屏期间，牌局已经建好了，
    /// 这时候让 AI 出牌会把发牌动画的牌局搅乱（等发牌时牌已经打出去了）
    pub hold: bool,
}

impl Table {
    /// 造一张桌子。加载界面还扣着时 `hold = true`（AI 和点击都不许动）。
    ///
    /// 构造只留这一个入口：测试、开局、换局都走它，加字段不用满仓库找字面量（踩过）。
    pub fn new(game: Game, autoplay: bool, hold: bool) -> Self {
        Table {
            game,
            hover: None,
            declare_mode: false,
            series: Series::default(),
            dirty: true,
            ai_timer: Timer::from_seconds(0.0, TimerMode::Once),
            pace_key: None,
            pace_action: None,
            pace_seq: 0,
            ai_base_ms: ai_delay_secs() * 1000.0,
            toast: None,
            autoplay,
            result_logged: false,
            shuffle_pending: false,
            deal: None,
            deal_busy: None,
            hold,
        }
    }

    /// 现在不能接受输入（发牌动画中，或加载界面还扣着）。
    pub fn dealing(&self) -> bool {
        self.hold || self.deal_busy.is_some()
    }

    /// 加载界面撤了，可以开始打了。
    pub fn release(&mut self) {
        self.hold = false;
    }
}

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
        Sfx::Shuffle => 1.6,
        Sfx::Win => 1.0,
        Sfx::Ting => 0.9,
        Sfx::DeadWall => 1.0,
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
        ]
        .into_iter()
        .flat_map(|s| self.takes(s).iter())
        .map(|c| &c.handle)
        .collect()
    }
}

/// 念牌音：每个座位一个音色（JS 版是服务端 TTS，这里用离线烘好的 39 条音频）。
#[derive(Resource)]
pub struct VoiceBank {
    seats: Vec<SeatVoice>,
}

struct SeatVoice {
    /// 34 张牌的念牌音（t00..t33）
    tiles: Vec<Clip>,
    pong: Clip,
    kong: Clip,
    hu: Clip,
    zimo: Clip,
    ting: Clip,
}

/// 四个座位用的音色（素材来自 JS 仓库 `web/player-voices/`，由 Qwen3-TTS 离线生成）
const VOICE_IDS: [&str; 4] = ["vivian", "serena", "dylan", "eric"];

impl VoiceBank {
    pub fn load(asset_server: &AssetServer) -> Self {
        let seats = VOICE_IDS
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
        VoiceBank { seats }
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

/// 开局：建牌局、挂音效、发牌。
///
/// 由加载界面（`boot::boot_gate`）在素材落地之后调用 —— 不放在 `Startup`，
/// 是因为开局的那一秒就要用牌面和字体，异步素材还没到。
pub fn start_game(
    commands: &mut Commands,
    _assets: &TileAssets,
    _asset_server: &AssetServer,
    bank: SoundBank,
    voice: Option<VoiceBank>,
) -> DealPlan {
    commands.insert_resource(bank);
    if let Some(voice) = voice {
        commands.insert_resource(voice);
    }

    let seats = seats();
    let rules = rules_from_env();
    let seed = shuffle_seed(0);
    info!("开局 · 洗牌种子 {seed}（MJ3D_SEED={seed} 可复现这一副牌）");
    // 第一局的庄家。`MJ3D_DEALER=2` 可以直接坐对面开牌（验收牌墙从庄家那段起）
    let dealer = tuning().dealer;
    let mut game = Game::new(rules, seed, seats, dealer);
    // 一将从东圈开始；`MJ3D_CIRCLE=1` 可以直接从南圈开打（验收圈风刻/圈的字）
    game.circle = tuning().circle;
    // 发牌计划要在 start() 之前算 —— 发完牌牌墙就短了
    let deal = DealPlan::for_game(&game);
    game.start();
    if tuning().kong_at_start {
        kong_at_start(&mut game);
    }
    // 只为了验收：开局就把指定的人标成报听（`MJ3D_DECLARE=all` 能直接复现四个人都听牌）
    let declare_demo = tuning().declare_at_start;
    for (seat, player) in game.players.iter_mut().enumerate() {
        player.declared = declare_demo.covers(seat);
    }

    // 发牌动画不在这儿挂：开局那一秒 3D 还可能画不出来（黑屏），
    // 由加载界面（boot）等到画面真的出来之后再 begin_deal
    let mut table = Table::new(game, tuning().autoplay, true);
    // 玩家在游戏里调过的节奏优先于环境变量（环境变量只是默认值）
    if let Some(ms) = crate::settings::load().ai_delay_ms {
        table.ai_base_ms = ms.clamp(0.0, 3000.0);
    }
    table.shuffle_pending = true;
    commands.insert_resource(table);
    commands.init_resource::<DelayedSfx>();
    commands.init_resource::<AudioClock>();
    commands.insert_resource(SettingsFile(crate::settings::path()));
    deal
}

/// 开局发牌动画要不要演。`MJ3D_NO_DEAL=1` 关掉：开局立刻就能打（调别的东西时省时间）。
fn deal_animation_on() -> bool {
    !tuning().no_deal
}

/// 发牌动画该占多久：最后一张飞完，再留一手（玩家手牌那半段是升上来的）。
fn deal_busy_timer(plan: &DealPlan) -> Timer {
    Timer::from_seconds((plan.total() + 0.24) * anim_scale(), TimerMode::Once)
}

/// 把发牌动画挂上去（`MJ3D_NO_DEAL` 时不演）。
pub fn begin_deal(table: &mut Table, plan: DealPlan) {
    if !deal_animation_on() {
        return;
    }
    table.deal_busy = Some(deal_busy_timer(&plan));
    table.deal = Some(plan);
    table.dirty = true;
}

/// `MJ3D_KONG_AT_START`：开局先替玩家暗杠一次。
///
/// 杠要摸到四张同样的牌才可能有，自播时几乎碰不上（实测 2000 局零次），
/// 可"杠后从牌尾补一张"这条路上摆过一张悬空的牌 —— 得能随手复现。
fn kong_at_start(game: &mut Game) {
    let mut hand = [0u8; 34];
    hand[0] = 4;
    for tile in hand.iter_mut().skip(1).take(10) {
        *tile = 1;
    }
    game.players[0].hand = hand;
    game.phase = Phase::Turn;
    game.turn = 0;
    game.pending = Some(Pending::Turn {
        seat: 0,
        drawn: None,
        after_pong: false,
        after_kong: false,
        options: game.turn_options(0),
    });
    let _ = game.act(
        0,
        Action::Kong {
            tile: Some(Tile::new(0)),
            kind: Some(majiang_core::engine::KongKind::Concealed),
        },
    );
}

/// 手牌上的标记：只用来认出"重建之前这排手牌摆在哪"，摸打时好让它们滑过去。
///
/// 弃牌、副露、牌墙都**不**打这个标记 —— 它们各有各的动画，不能跟手牌混在一起。
#[derive(Component)]
pub struct InHand;

/// 摸进来那张的入场：从画面下方升上来（手牌行底边出来）。
///
/// 试过"从上方跳进空位"，用户否掉了：还是从下面升上来顺。
/// 只把时长从 0.16 s 放到 0.22 s（原来一闪就没）。
pub const HAND_ENTRY_OFFSET: Vec3 = Vec3::new(0.0, -0.24, 0.0);

/// 手牌换位置（整排让位/重新排序）滑多久。`MJ3D_SLIDE_MS` 可以现场调。
///
/// 0.14 s 试过，用户反馈"还是一下就进去了" —— 短距离 + 缓出曲线，第一帧就冲掉大半。
/// 现在 0.26 s、两头慢的 smoothstep，眼睛能跟上。
pub const HAND_SLIDE_MS: f32 = 260.0;

/// 手牌换位置的滑动（摸牌整排让位、打牌后重排）。
///
/// 不用 `Appear`：它的缓出曲线是"起步最快、落位最慢"，一上来就冲掉 3/4 的距离，
/// 短距离看着就是"啪一下进去"（用户的原话）。挪位置要两头都慢。
#[derive(Component)]
pub struct Slide {
    from: Vec3,
    /// 中途抬多高（米）：插回牌序的那张要从别的牌**上面**跨过去，不能压着它们滑。
    arc: f32,
    dur: f32,
    elapsed: f32,
}

/// 滑动进度：smoothstep —— 两头速度为 0，中间快。眼睛能跟上的关键就是这个曲线。
pub fn slide_k(k: f32) -> f32 {
    let k = k.clamp(0.0, 1.0);
    k * k * (3.0 - 2.0 * k)
}

/// 滑到哪儿：`from` → `to`，按 `slide_k` 走；中途再按 `arc` 抬一下（抛物线）。
pub fn slide_pos(from: Vec3, to: Vec3, k: f32, arc: f32) -> Vec3 {
    from.lerp(to, slide_k(k)) + Vec3::Y * (arc * arc_lift(k))
}

/// 手牌挪位置：从 `from` 滑回静止位（目标就是 `TileView::base`）。
///
/// 位置没变就不挂 —— 否则每次重建整排都会"动一下"。
fn slide_to(from: Vec3, to: Vec3, arc: f32) -> Option<Slide> {
    ((from - to).length() > 1e-4).then(|| Slide {
        from,
        arc,
        dur: tuning().slide_dur(),
        elapsed: 0.0,
    })
}

/// 引擎状态一变就把桌上的牌重摆一遍。
///
/// 桌上该有哪些牌是 `layout::layout()` 算出来的（纯函数，能单测）；这里只做两件事：
/// 把旧牌全收掉、把新布局落地成实体（挂上各自的动画）。以前这两件事搅在一个
/// 351 行的函数里，加一条动画就要在里头找位置。
#[allow(clippy::too_many_arguments)] // Bevy 系统参数多几个很正常
pub fn sync_scene(
    mut commands: Commands,
    mut table: ResMut<Table>,
    time: Res<Time>,
    clock: Res<AudioClock>,
    assets: Res<TileAssets>,
    // 现在桌上还站着的牌（全部收掉重摆）
    existing: Query<Entity, With<TileView>>,
    // 场景记忆：上一手每张牌摆在哪、哪些动画已经演过。动画的连续性全靠它
    mut mem: Local<layout::SceneMemory>,
    // 只在 MJ3D_TRACE 时用：把动画是第几帧开始的打出来，好知道该截第几帧
    frames: Option<Res<crate::FpsMeter>>,
    // 上一次重建时日志有多长：一次涨太多 = 这一手跑了一串动作（都报听时会这样）
    mut shown_log: Local<usize>,
) {
    if !table.dirty {
        return;
    }
    table.dirty = false;
    let frame_no = frames.as_ref().map(|f| f.total_frames()).unwrap_or(0);
    // 开局发牌的计划只演一次（重建时取走；之后普通摸牌走"刚摸到的"那条路）
    let deal = table.deal.take();

    if table.game.log.len() < *shown_log {
        *shown_log = 0; // 换局
    }
    let grew = table.game.log.len().saturating_sub(*shown_log);
    *shown_log = table.game.log.len();
    // 一次重建里涨了 4 条以上事件：正常一步只有"弃牌 + 下家摸牌"（或报听的
    // "报听 + 弃牌 + 摸牌"）三条。超了就是掉帧把几步攒到一起了 ——
    // 这种时候逐张动画只会互相打架（用户："四个人都听牌时动画断断续续"）。
    // 引擎已经不会替人连打了（PLAN §15），这里只是掉帧保险。
    let fast_forward = grew > 3;
    if fast_forward && tuning().trace {
        info!("快进：这一手日志涨了 {grew} 条，跳过逐张动画");
    }
    let cfg = layout::Cfg {
        fast_forward,
        // 手牌层：正交相机单独一层，不跟桌面同一套透视（默认开，`MJ3D_HAND_LAYER=0` 可退回）
        hand_layer: tuning().hand_layer,
        // 上家打牌落地以后，下家才摸牌（引擎是一步做完的，这里补节奏）。
        // 传**没缩放**的秒：`apply_anim` 会统一乘动画倍率。
        // 另外要等**声音落定**：念牌还没念完，下一家不该摸牌（用户："我牌还没念完他就动了"）
        draw_pause: draw_wait(&clock, time.elapsed_secs()),
    };
    let placements = layout::layout(
        &table.game,
        table.series.round_no,
        deal.as_ref(),
        &mut mem,
        cfg,
    );

    // 旧牌全收掉：136 张重建一次只要几毫秒，这样屏幕和引擎永远不会不一致
    for entity in &existing {
        commands.entity(entity).despawn();
    }

    // 落地
    let mut counts = [0usize; 6];
    let mut stats = AnimStats::default();
    for p in &placements {
        let entity = spawn_tile(&mut commands, &assets, p.tile, p.pose, p.spec);
        match p.role {
            layout::Role::Hand => {
                counts[0] += 1;
                commands.entity(entity).insert(InHand);
            }
            layout::Role::Meld => {
                counts[1] += 1;
                // 副露的牌不能点：点上去会把手里的同名牌打出去
                commands.entity(entity).insert(MeldTile);
            }
            layout::Role::Discard => counts[2] += 1,
            layout::Role::Wall => counts[3] += 1,
            layout::Role::DealOverlay => counts[4] += 1,
            // 等着被摸走的那张：算在墙上（它确实还躺在墙上）
            layout::Role::WallKeep => counts[5] += 1,
        }
        apply_anim(&mut commands, &assets, entity, p, &mut stats);
    }

    if tuning().trace {
        info!(
            "rebuild 帧{frame_no}: 手牌{} 副露{} 弃牌{} 墙{} 发牌覆盖{} 待摸{} 入场{} 阶段{:?} 墙剩{}",
            counts[0],
            counts[1],
            counts[2],
            counts[3],
            counts[4],
            counts[5],
            stats.entry,
            table.game.phase,
            table.game.wall.len()
        );
        if stats.slides.iter().any(|n| *n > 0) {
            info!(
                "手牌滑动 你{} 老炮{} 苏苏{} 老陈{} 张（其中 {} 张跳）",
                stats.slides[0], stats.slides[1], stats.slides[2], stats.slides[3], stats.hops
            );
        }
        if stats.meld > 0 {
            info!("副露飞行 {} 张", stats.meld);
        }
        // 四段各剩多少张：验收"从庄家那段起、顺时针一列一列取"
        let mut sides = [0usize; 4];
        for p in placements.iter().filter(|p| p.role == layout::Role::Wall) {
            let pos = p.pose.translation;
            let side = if pos.z.abs() > pos.x.abs() {
                if pos.z > 0.0 { 0 } else { 2 }
            } else if pos.x > 0.0 {
                1
            } else {
                3
            };
            sides[side] += 1;
        }
        info!(
            "牌墙分段 近{} 右{} 对{} 左{}（庄家 {}）· 队头取走{:?}",
            sides[0],
            sides[1],
            sides[2],
            sides[3],
            table.game.dealer,
            layout::wall_eaten(&table.game)
        );
    }
}

/// 这一次重建里挂了多少个动画（只给 `MJ3D_TRACE` 验收用）。
#[derive(Default)]
struct AnimStats {
    slides: [usize; 4],
    /// 其中抬起来跳的有几张（插队的那张）
    hops: usize,
    /// 入场动画（从墙上飞过来 / 从下面升上来）挂了几张 —— 为 0 就是"动画没了"
    entry: usize,
    meld: usize,
}

/// 把 `layout` 算出来的动画落到实体上。
///
/// 时间从这里才乘 `MJ3D_ANIM_SCALE` —— `layout()` 里全是没缩放的秒，纯函数不读环境。
fn apply_anim(
    commands: &mut Commands,
    assets: &TileAssets,
    entity: Entity,
    p: &layout::Placement,
    stats: &mut AnimStats,
) {
    let scale = anim_scale();
    for anim in &p.anims {
        match anim {
            layout::Anim::Fly { src, delay } => {
                stats.entry += 1;
                let offset = src.translation - p.pose.translation;
                commands.entity(entity).insert(Appear {
                    arc: flight_arc(offset),
                    offset,
                    from_rot: Some(src.rotation),
                    delay: delay * scale,
                    dur: deal::FLY * scale,
                    elapsed: 0.0,
                });
            }
            layout::Anim::Rise {
                ghost_from,
                ghost_to,
                delay,
            } => {
                stats.entry += 1;
                if !tuning().no_ghost {
                    spawn_ghost(commands, assets, *ghost_from, *ghost_to, delay * scale);
                }
                // 等世界上那张飞完，再从画面下方升上来
                commands.entity(entity).insert(Appear {
                    offset: HAND_ENTRY_OFFSET,
                    from_rot: None,
                    arc: 0.0,
                    delay: (delay + deal::FLY) * scale,
                    dur: 0.22 * scale,
                    elapsed: 0.0,
                });
            }
            layout::Anim::Slide { from, arc } => {
                if let Some(slide) = slide_to(*from, p.pose.translation, *arc) {
                    if let Some(seat) = p.spec.seat {
                        stats.slides[seat] += 1;
                    }
                    if *arc > 0.0 {
                        stats.hops += 1;
                    }
                    commands.entity(entity).insert(slide);
                }
            }
            layout::Anim::Fall { delay } => {
                commands.entity(entity).insert(Fall {
                    delay: delay * scale,
                    dur: 0.30 * scale,
                    elapsed: 0.0,
                });
            }
            layout::Anim::Highlight => {
                commands.entity(entity).insert(Highlight { elapsed: 0.0 });
            }
            layout::Anim::DiscardDrop { offset, height } => {
                commands.entity(entity).insert((
                    Drop {
                        elapsed: 0.0,
                        height: *height,
                    },
                    Appear {
                        offset: *offset,
                        from_rot: None,
                        arc: 0.0,
                        delay: 0.0,
                        dur: 0.22 * scale,
                        elapsed: 0.0,
                    },
                ));
            }
            layout::Anim::MeldFly { from, delay } => {
                stats.meld += 1;
                commands.entity(entity).insert(Appear {
                    offset: *from - p.pose.translation,
                    from_rot: None,
                    arc: 0.0,
                    delay: delay * scale,
                    dur: 0.22 * scale,
                    elapsed: 0.0,
                });
            }
            layout::Anim::GhostLeg { from, to, delay } => {
                if !tuning().no_ghost {
                    spawn_ghost(commands, assets, *from, *to, delay * scale);
                }
                stats.entry += 1;
            }
            layout::Anim::Flip { from, delay } => {
                // 已经躺平、背朝上：绕牌的长边翻半圈，翻过来就是牌面
                commands.entity(entity).insert(Appear {
                    offset: Vec3::ZERO,
                    from_rot: Some(*from),
                    arc: 0.0,
                    delay: delay * scale,
                    dur: 0.30 * scale,
                    elapsed: 0.0,
                });
            }
            layout::Anim::Declare { from, delay } => {
                // 扣倒：位置和朝向都从"立着"插值到"躺平"
                commands.entity(entity).insert(Appear {
                    offset: from.translation - p.pose.translation,
                    from_rot: Some(from.rotation),
                    arc: 0.0,
                    delay: delay * scale,
                    dur: 0.30 * scale,
                    elapsed: 0.0,
                });
            }
            layout::Anim::WallTaken { at } => {
                commands.entity(entity).insert(WallTaken {
                    // 比飞行体早 10 ms 撤：同位置两张牌叠着会闪
                    at: (at * scale - 0.01).max(0.0),
                    elapsed: 0.0,
                });
            }
        }
    }
}

/// 发牌时还留在墙上、等自己那一手才消失的牌（见 `sync_scene` 里的说明）。
#[derive(Component)]
pub struct WallTaken {
    /// 什么时候从墙上消失（秒）
    at: f32,
    elapsed: f32,
}

/// 取牌点走到哪，牌墙就少到哪。没它的话牌墙会"提前摆好"。
pub fn tick_wall_taken(
    mut commands: Commands,
    time: Res<Time>,
    mut taken: Query<(Entity, &mut WallTaken)>,
) {
    for (entity, mut wall_taken) in &mut taken {
        wall_taken.elapsed += time.delta_secs();
        if wall_taken.elapsed >= wall_taken.at {
            if tuning().trace {
                info!("墙牌消失（等摸走的那张）");
            }
            commands.entity(entity).despawn();
        }
    }
}

// --- 发牌 / 副露动画 ---------------------------------------------------

/** 摊牌：立着的牌绕着自己的底边倒下，牌面朝上。
 *
 * 只转朝向 + 顺着圆弧挪位置，不换网格 —— 牌面从一开始就贴在正面上，
 * 立着的时候背对我们看不见，倒下就翻出来了（真牌桌翻牌就是这个动作）。
 */
#[derive(Component)]
pub struct Fall {
    /// 这一张什么时候开始倒（摊牌是一张接一张）
    delay: f32,
    dur: f32,
    elapsed: f32,
}

/// 倒下动画在进度 `k` 处：绕底边转 `90° * ease(k)`，中心沿圆弧走。
///
/// 返回 (位置, 旋转)。抽成纯函数好测：k=0 是原来立着的样子，k=1 是平躺。
pub fn fall_pose(base: Vec3, base_rot: Quat, k: f32) -> (Vec3, Quat) {
    let k = k.clamp(0.0, 1.0);
    let ease = 1.0 - (1.0 - k) * (1.0 - k);
    // 手牌是"朝向座位、略微后仰 8°"立着的。先把这 8° 从 base_rot 里剥掉，
    // 只让俯仰角从 -8° 倒到 -90°，朝向（座位）一点不动。
    let tilt = scene::HAND_TILT_DEG.to_radians();
    let facing = base_rot * Quat::from_rotation_x(tilt);
    let standing = facing * Quat::from_rotation_x(-tilt);
    let pitch = -scene::HAND_TILT_DEG + (-90.0 + scene::HAND_TILT_DEG) * ease;
    let rot = facing * Quat::from_rotation_x(pitch.to_radians());
    // 绕"后下方那条棱"倒下：棱始终贴在桌面上，牌身绕着它翻，最后正好躺在桌上
    // （只绕中心平面那条边转会陷进去半张牌厚）
    let arm = Vec3::new(0.0, TILE_H / 2.0, TILE_T / 2.0);
    let pivot = base + standing * Vec3::new(0.0, -TILE_H / 2.0, -TILE_T / 2.0);
    let pos = pivot + rot * arm;
    (pos, rot)
}

/// 桌面上的两块信息：桌心四个方位字（谁坐庄、轮到谁）+ 边栏三块座位名牌。
///
/// 面片和材质在场景搭建时就摆好了，这里只改**颜色/透明度**：
/// 不新建材质、不换网格，牌局中途不会临时编译管线。
///
/// 三层含义只有颜色不同：印字（很淡）< 庄家（金）< 轮到谁（亮 + 呼吸）。
pub fn sync_table_labels(
    table: Option<Res<Table>>,
    assets: Option<Res<TileAssets>>,
    time: Res<Time>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut glow: Local<[f32; 4]>,
) {
    let (Some(table), Some(assets)) = (table, assets) else {
        return;
    };
    let dealer = table.game.dealer;
    let turn = table.game.pending.as_ref().map(|p| p.seat());

    // 轮到谁，谁亮起来：亮度先平滑追过去（别一换人就"啪"一下），追到位再叠呼吸
    let dt = time.delta_secs();
    let breathe = 0.72 + 0.28 * (time.elapsed_secs() * 3.2).sin().abs();
    for seat in 0..4 {
        let target = if turn == Some(seat) { 1.0 } else { 0.0 };
        glow[seat] += (target - glow[seat]) * (1.0 - (-12.0 * dt).exp());
    }

    // 桌心方位字：东南西北一直印在那儿，庄家金、轮到谁最亮
    for (seat, handle) in assets.wind_materials.iter().enumerate() {
        if let Some(mut mat) = materials.get_mut(handle) {
            mat.base_color = wind_tint(seat == dealer, glow[seat], breathe);
        }
    }
    // 边栏名牌：暗金底色常亮，庄家那家亮一档
    for (i, handle) in assets.seat_plate_materials.iter().enumerate() {
        let seat = i + 1;
        if let Some(mut mat) = materials.get_mut(handle) {
            let declared = table.game.players[seat].declared;
            mat.base_color = nameplate_tint(seat == dealer, declared, glow[seat], breathe);
        }
    }
}

/// 桌心方位字的颜色：印字（很淡）< 庄家（金）< 轮到谁（亮 + 呼吸）。
///
/// 方位按座位固定，所以"谁坐庄"只能靠金色标出来 —— 这一层就是它存在的理由。
pub fn wind_tint(is_dealer: bool, active: f32, breathe: f32) -> Color {
    let t = (active * breathe).clamp(0.0, 1.0);
    let base = Color::srgba(0.86, 0.84, 0.76, 0.10);
    let dealer = Color::srgba(0.98, 0.82, 0.46, 0.55);
    let lit = Color::srgba(1.0, 0.97, 0.88, 0.85);
    let from = if is_dealer { dealer } else { base };
    from.mix(&lit, t)
}

/// 名牌的亮度：平时就很清楚，庄家再亮一档，轮到的更亮一点
pub fn nameplate_tint(is_dealer: bool, declared: bool, active: f32, breathe: f32) -> Color {
    let t = (active * breathe).clamp(0.0, 1.0);
    let base = Color::srgba(0.90, 0.88, 0.80, 0.60);
    let dealer = Color::srgba(0.98, 0.84, 0.52, 0.80);
    // 报听：暖红金，比庄家的金更"热"一档 —— 报听是这一桌最要紧的信息
    let declared_tint = Color::srgba(1.0, 0.70, 0.45, 0.88);
    let lit = Color::srgba(1.0, 0.97, 0.88, 0.95);
    let from = if is_dealer {
        dealer
    } else if declared {
        declared_tint
    } else {
        base
    };
    from.mix(&lit, t)
}

/// 胡的那张牌：抬起来、轻轻跳。纯靠位移/缩放，不换材质 ——
/// 换材质就是一条新管线，同步编译下会在庆祝那一刻卡一下。
#[derive(Component)]
pub struct Highlight {
    elapsed: f32,
}

/// 烟花粒子：从桌面上方炸开，越飞越小，落地前消失。
///
/// 用不透明方块 + 缩小代替淡出：alpha 混合是另一条管线，不值得为庆祝再编一次。
#[derive(Component)]
pub struct Spark {
    vel: Vec3,
    life: f32,
    max_life: f32,
    base_scale: f32,
    spin: f32,
}

/// 一局结束时放一簇烟花（只有胡牌放，荒庄不放）。每局只放一次。
pub fn celebrate(
    mut commands: Commands,
    assets: Option<Res<TileAssets>>,
    table: Res<Table>,
    frames: Option<Res<crate::FpsMeter>>,
    mut celebrated: Local<Option<u32>>,
) {
    let Some(assets) = assets else {
        return;
    };
    if table.game.phase != Phase::Ended || *celebrated == Some(table.series.round_no) {
        return;
    }
    *celebrated = Some(table.series.round_no);
    if !matches!(table.game.result, Some(RoundResult::Win(_))) {
        return;
    }
    if tuning().trace {
        // 帧号给人截图用：烟花只放一两秒，得知道该截第几帧
        let frame = frames.as_ref().map(|f| f.total_frames()).unwrap_or(0);
        info!("庆祝开始 帧{frame}");
    }
    // 固定种子的伪随机：同一局放出来的烟花一样，方便截图复现
    let mut seed = 0x9E37_79B9u32 ^ table.series.round_no.wrapping_mul(2_654_435_761);
    let mut rnd = move || {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (seed >> 8) as f32 / 16_777_216.0
    };
    for burst in 0..3 {
        // 高度很讲究：相机俯角 50°，桌面中央上方只有 0.35 m 左右在画面里，
        // 再高就飞出视野了（第一版放 0.4~0.7 m，截图里一颗都看不见）
        let center = Vec3::new(
            (rnd() - 0.5) * 0.36,
            0.15 + 0.07 * burst as f32 + rnd() * 0.03,
            0.10 + (rnd() - 0.5) * 0.30,
        );
        for i in 0..48 {
            let theta = rnd() * std::f32::consts::TAU;
            let z = rnd() * 2.0 - 1.0;
            let ring = (1.0 - z * z).max(0.0).sqrt();
            let dir = Vec3::new(ring * theta.cos(), z, ring * theta.sin());
            let speed = 0.30 + 0.42 * rnd();
            let base_scale = 0.008 + 0.006 * rnd();
            let max_life = (0.85 + 0.55 * rnd()) * anim_scale();
            commands.spawn((
                Mesh3d(assets.spark_mesh.clone()),
                MeshMaterial3d(assets.spark_materials[i % assets.spark_materials.len()].clone()),
                Transform::from_translation(center).with_scale(Vec3::splat(base_scale)),
                // 烟花不投影：省一次阴影绘制，也不会有"方块影子"乱飞
                NotShadowCaster,
                Spark {
                    vel: (dir * speed + Vec3::Y * 0.16) / anim_scale(),
                    life: 0.0,
                    max_life,
                    base_scale,
                    spin: (rnd() - 0.5) * 8.0,
                },
            ));
        }
    }
}

/// 烟花粒子的推进：重力 + 缩小 + 到点销毁。
pub fn update_sparks(
    mut commands: Commands,
    time: Res<Time>,
    mut sparks: Query<(Entity, &mut Spark, &mut Transform)>,
) {
    let dt = time.delta_secs();
    for (entity, mut spark, mut transform) in &mut sparks {
        spark.life += dt;
        if spark.life >= spark.max_life {
            commands.entity(entity).despawn();
            continue;
        }
        spark.vel.y -= 1.7 * dt / anim_scale();
        transform.translation += spark.vel * dt;
        transform.rotation *= Quat::from_rotation_y(spark.spin * dt);
        let k = spark.life / spark.max_life;
        let s = spark.base_scale * (1.0 - k * k);
        transform.scale = Vec3::splat(s.max(0.0004));
    }
}

/// 发牌动画演完之前，不接受点击、AI 也不出牌。
pub fn tick_deal(time: Res<Time>, mut table: ResMut<Table>) {
    let Some(timer) = table.deal_busy.as_mut() else {
        return;
    };
    timer.tick(time.delta());
    if timer.is_finished() {
        table.deal_busy = None;
    }
}

/// 副露的牌：点它不该把手里的同名牌打出去。
#[derive(Component)]
pub struct MeldTile;

/// 念牌音的音量（默认 1.0，音频已经归一化）。
fn voice_volume() -> f32 {
    tuning().voice_volume()
}

/// 牌碰撞音效的音量（比念牌低一档）。
fn sfx_volume() -> f32 {
    tuning().sfx_volume()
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
fn seat_gain(seat: Option<usize>) -> f32 {
    match seat {
        Some(1) | Some(3) => 0.92,
        Some(2) => 0.85,
        _ => 1.0,
    }
}

/// 音效在世界里的位置。`None` = 桌心（洗牌、荒庄这种不分座位的）。
fn sound_at(seat: Option<usize>) -> Vec3 {
    match seat {
        Some(seat) => scene::hand_region(seat, 0.0),
        None => Vec3::Y * scene::TABLE_TOP_Y,
    }
}

/// 这一下用哪个 take。
///
/// 不用真随机：序号乘一个奇数再取模，跑两遍完全一样（录音/截图验收要可复现），
/// 而连续几十次出牌的分布看着也够乱。
fn take_index(seq: u32, takes: usize) -> usize {
    if takes <= 1 {
        return 0;
    }
    ((seq.wrapping_mul(2_654_435_761) >> 8) as usize) % takes
}

/// 每次播放的音高/时长微调：0.97~1.03 循环。同一个 take 连响十次也不会像复读机。
fn take_speed(seq: u32) -> f32 {
    0.97 + 0.06 * ((seq % 7) as f32 / 6.0)
}

/// 引擎日志新增一条事件就播一个声音。用日志长度做游标，不碰动作路径。
#[allow(clippy::too_many_arguments)]
pub fn play_event_sounds(
    mut commands: Commands,
    time: Res<Time>,
    table: Res<Table>,
    bank: Option<Res<SoundBank>>,
    voice: Option<Res<VoiceBank>>,
    mut clock: ResMut<AudioClock>,
    mut delayed: ResMut<DelayedSfx>,
    // (日志游标, take 序号)。放一个 Local 里，省得系统参数多到 clippy 抱怨
    mut progress: Local<(usize, u32)>,
) {
    let Some(bank) = bank else {
        return;
    };
    let log = &table.game.log;
    // 换局时日志从头开始
    if log.len() < progress.0 {
        progress.0 = 0;
    }
    // 这一帧新冒出来的第一条事件的下标：用来判断"两条事件是不是同一帧一起出来的"
    let first_new = progress.0;
    // 同一帧最多两个牌声：四家同时动作时叠四个采样会削波，听着是"炸"不是"热闹"
    let mut played = 0;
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
        let auto_wait = if auto_discard {
            draw_wait(&clock, now) * anim_scale() + deal::FLY * anim_scale()
        } else {
            0.0
        };

        // 念牌音压在音效之上：报牌比碰撞重要
        if let Some(clip) = voice.as_ref().and_then(|v| v.clip_for(event)) {
            clock.add(now + auto_wait, clip.seconds);
            if auto_wait > 0.0 {
                // 自动出牌的念牌音要等"摸"那一段飞完
                delayed.due.push(DueSound {
                    at: now + auto_wait,
                    sfx: None,
                    seat: event.seat,
                    take: 0,
                    speed: 1.0,
                    volume: voice_volume(),
                    voice: Some(clip.handle.clone()),
                });
            } else {
                commands.spawn((
                    AudioPlayer::new(clip.handle.clone()),
                    PlaybackSettings::DESPAWN
                        .with_volume(bevy::audio::Volume::Linear(voice_volume())),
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
        let volume = sfx_volume() * sfx_gain(sfx) * seat_gain(event.seat) * spatial_comp;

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
                sfx,
                event.seat,
                take,
                speed,
                volume,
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

/// 延迟播放队列。现在只有摸牌用它（上家打牌要落地，下家才摸）。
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
#[allow(clippy::too_many_arguments)]
fn spawn_sound(
    commands: &mut Commands,
    bank: &SoundBank,
    clock: &mut AudioClock,
    now: f32,
    sfx: Sfx,
    seat: Option<usize>,
    take: usize,
    speed: f32,
    volume: f32,
) {
    // take 由调用方从 `bank.takes(sfx)` 里算出来；拿不到就不响（不 panic）
    let Some(clip) = bank.takes(sfx).get(take) else {
        return;
    };
    // 这段声音什么时候落定 —— 下一家动手前要等它
    clock.add(now, clip.seconds / speed.max(0.01));
    let source = clip.handle.clone();
    let mut settings = PlaybackSettings::DESPAWN
        .with_volume(bevy::audio::Volume::Linear(volume))
        .with_speed(speed);
    // 只有"某一家做的事"才需要方位；洗牌、荒庄在桌心
    if seat.is_some() {
        settings = settings.with_spatial(true);
    }
    commands.spawn((
        AudioPlayer::new(source),
        settings,
        Transform::from_translation(sound_at(seat)),
    ));
}

/// 到点的延迟音效该响了。
pub fn play_delayed_sfx(
    mut commands: Commands,
    time: Res<Time>,
    bank: Option<Res<SoundBank>>,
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
                PlaybackSettings::DESPAWN.with_volume(bevy::audio::Volume::Linear(voice_volume())),
            ));
        }
        if let Some(sfx) = d.sfx {
            spawn_sound(
                &mut commands,
                &bank,
                &mut clock,
                now,
                sfx,
                d.seat,
                d.take,
                d.speed,
                d.volume,
            );
        }
        if tuning().trace {
            info!("音效 {:?} seat={:?}（延迟到点）", d.sfx, d.seat);
        }
    }
}

/// 设置文件路径（资源化是为了测试：测试指向临时文件，别动用户真配置）。
#[derive(Resource)]
pub struct SettingsFile(pub Option<std::path::PathBuf>);

/// 调一档 AI 思考时长（`slower` = 慢 100 ms，`faster` = 快 100 ms）。
///
/// 返回"真的变了没有"：已经到 0 或 3000 ms 就别再写盘、别再弹提示。
pub fn nudge_pace(table: &mut Table, slower: bool, faster: bool) -> bool {
    let step = if slower {
        100.0
    } else if faster {
        -100.0
    } else {
        return false;
    };
    let before = table.ai_base_ms;
    table.ai_base_ms = (table.ai_base_ms + step).clamp(0.0, 3000.0);
    if (table.ai_base_ms - before).abs() < 1.0 {
        return false;
    }
    table.toast = Some((format!("AI 思考 {:.2}s", table.ai_base_ms / 1000.0), 1.6));
    true
}

/// 游戏里调 AI 思考时长：`[` 慢一档、`]` 快一档（100 ms），按住会连发。
///
/// 为什么挂在游戏里而不是只留环境变量：环境变量对"给家里人玩"是不存在的。
/// 调完写进 `~/.config/majiang-3d/settings.conf`，下次启动还是这个数。
pub fn adjust_pace(
    keys: Res<ButtonInput<KeyCode>>,
    time: Res<Time>,
    mut table: ResMut<Table>,
    config: Option<Res<SettingsFile>>,
    mut repeat: Local<f32>,
) {
    // toast 倒计时（调完那一行字自己消失）
    if let Some((_, left)) = &mut table.toast {
        *left -= time.delta_secs();
        if *left <= 0.0 {
            table.toast = None;
        }
    }

    // `[` `]` 和 `-` `=` 都行：后者在键盘上挨着，家里人更好找
    let slower = keys.pressed(KeyCode::BracketLeft) || keys.pressed(KeyCode::Minus);
    let faster = keys.pressed(KeyCode::BracketRight) || keys.pressed(KeyCode::Equal);
    let pressed_now = keys.just_pressed(KeyCode::BracketLeft)
        || keys.just_pressed(KeyCode::BracketRight)
        || keys.just_pressed(KeyCode::Minus)
        || keys.just_pressed(KeyCode::Equal);
    if !pressed_now {
        *repeat += time.delta_secs();
        if *repeat < 0.12 || (!slower && !faster) {
            return;
        }
        *repeat = 0.0;
    }
    if nudge_pace(&mut table, slower, faster) {
        let text = table
            .toast
            .as_ref()
            .map(|(t, _)| t.clone())
            .unwrap_or_default();
        info!("{text}");
        let settings = crate::settings::Settings {
            ai_delay_ms: Some(table.ai_base_ms),
        };
        match config.as_ref().and_then(|c| c.0.clone()) {
            Some(p) => crate::settings::save_to(&p, &settings),
            None => crate::settings::save(&settings),
        }
    }
}

/// 洗牌声：开局、换局、再来一将各响一次。/// 洗牌声：开局、换局、再来一将各响一次。
///
/// 以前 `shuffle_pending` 这个字段只是被设成 true，没人读 —— 换局其实是静音的，
/// 只有第一次开局在加载界面那边顺手放了一声。
pub fn play_shuffle(
    mut commands: Commands,
    time: Res<Time>,
    mut table: ResMut<Table>,
    bank: Option<Res<SoundBank>>,
    mut clock: ResMut<AudioClock>,
) {
    if !table.shuffle_pending || table.hold {
        return;
    }
    table.shuffle_pending = false;
    let Some(bank) = bank else {
        return;
    };
    if bank.takes(Sfx::Shuffle).is_empty() {
        return;
    }
    spawn_sound(
        &mut commands,
        &bank,
        &mut clock,
        time.elapsed_secs(),
        Sfx::Shuffle,
        None,
        0,
        1.0,
        sfx_volume() * sfx_gain(Sfx::Shuffle),
    );
    if tuning().trace {
        info!("音效 Shuffle（换局洗牌）");
    }
}

// --- 拾取 --------------------------------------------------------------

/// 射线与一张牌（本地 ±TILE_W/2 × TILE_H/2 × TILE_T/2，四边各放 1.5 mm 命中盒）求交，
/// 返回命中距离。
///
/// 传进来的必须是**世界坐标**下的变换（用 `settled_transform`，别用动画中的 `Transform`）。
pub fn ray_hits_tile(ray: &Ray3d, transform: &GlobalTransform) -> Option<f32> {
    let inv = transform.affine().inverse();
    let origin = inv.transform_point3(ray.origin);
    let dir = inv.transform_vector3(*ray.direction);
    let half = Vec3::new(
        TILE_W / 2.0 + 0.0015,
        TILE_H / 2.0 + 0.0015,
        TILE_T / 2.0 + 0.0015,
    );

    let mut tmin = f32::NEG_INFINITY;
    let mut tmax = f32::INFINITY;
    for axis in 0..3 {
        let o = origin[axis];
        let d = dir[axis];
        if d.abs() < 1e-6 {
            if o < -half[axis] || o > half[axis] {
                return None;
            }
            continue;
        }
        let mut t1 = (-half[axis] - o) / d;
        let mut t2 = (half[axis] - o) / d;
        if t1 > t2 {
            std::mem::swap(&mut t1, &mut t2);
        }
        tmin = tmin.max(t1);
        tmax = tmax.min(t2);
        if tmin > tmax {
            return None;
        }
    }
    if tmax < 0.0 {
        None
    } else {
        Some(tmin.max(0.0))
    }
}

/// 一张牌的**静止位**（世界坐标）。
///
/// 拾取用这个，不用这一帧的 Transform：牌在滑动/升起时位置一直在变，点哪儿都追不上；
/// 而且 `GlobalTransform` 在 Update 里还是上一帧传播的值，动画中的牌会差一帧。
/// 静止位从生成那一刻就定了，稳定、可预测 —— 点的就是它将要去的那一格。
pub fn settled_transform(view: &TileView) -> GlobalTransform {
    Transform::from_translation(view.base)
        .with_rotation(view.base_rot)
        .into()
}

/// 光标下的自己的手牌。只看 seat 0、牌面朝上的牌。
pub fn pick_own_hand(
    windows: &Query<&Window, With<PrimaryWindow>>,
    // 加载阶段的探针相机也在这张表里：它渲的是一张 16x16 的小图，射线打不中东西
    cameras: &Query<(&Camera, &GlobalTransform), Without<crate::boot::WarmProbeCamera>>,
    tiles: &Query<(Entity, &TileView, Option<&MeldTile>)>,
) -> Option<Entity> {
    let window = windows.single().ok()?;
    let cursor = window.cursor_position()?;

    // 手牌是正交相机那一层，主相机的射线打不到它 —— 两台相机的射线都要试
    let mut best: Option<(f32, Entity)> = None;
    for (camera, camera_tf) in cameras {
        let Ok(ray) = camera.viewport_to_world(camera_tf, cursor) else {
            continue;
        };
        for (entity, view, meld) in tiles {
            // 副露的牌跟手里的牌长一样，但它不在手上，点它不该打牌
            if view.seat != Some(0) || !view.face_up || meld.is_some() {
                continue;
            }
            if let Some(t) = ray_hits_tile(&ray, &settled_transform(view))
                && best.is_none_or(|(bt, _)| t < bt)
            {
                best = Some((t, entity));
            }
        }
    }
    best.map(|(_, e)| e)
}

pub fn update_hover(
    windows: Query<&Window, With<PrimaryWindow>>,
    cameras: Query<(&Camera, &GlobalTransform), Without<crate::boot::WarmProbeCamera>>,
    tiles: Query<(Entity, &TileView, Option<&MeldTile>)>,
    mut table: ResMut<Table>,
) {
    // 发牌动画没演完，牌还在半空中：这时候不接受拾取
    if table.dealing() {
        return;
    }
    table.hover = pick_own_hand(&windows, &cameras, &tiles);
}

/// 点自己的手牌 = 直接打出（单击，不再两步）。
///
/// 报听要点牌，所以做成一个模式：先按「报听」，下一次点牌就是用那张报听，
/// 这时牌会提前抬起来提示哪几张可行；点错牌就取消模式，不会误打。
pub fn click_select(
    mouse: Res<ButtonInput<MouseButton>>,
    windows: Query<&Window, With<PrimaryWindow>>,
    layout: Res<crate::ui::BarLayout>,
    tiles: Query<&TileView>,
    mut table: ResMut<Table>,
) {
    // 报听模式只在"轮到自己、还没出牌"时有意义；回合过去就自动关掉，
    // 免得下一轮点牌莫名变成报听
    if table.declare_mode && !matches!(table.game.pending, Some(Pending::Turn { seat: 0, .. })) {
        table.declare_mode = false;
    }
    if !mouse.just_pressed(MouseButton::Left) {
        return;
    }
    // 发牌动画还没演完：牌还在飞，这时候点下去等于瞎打一张
    if table.dealing() {
        return;
    }
    // 点在按钮上就交给按钮处理，别同时又去点牌
    if crate::ui::cursor_on_bar(&windows, &layout) {
        return;
    }
    let Some(entity) = table.hover else {
        return;
    };
    let Ok(view) = tiles.get(entity) else {
        return;
    };
    // 只认自己的手牌（牌墙、弃牌、别人手牌都不响应）
    if view.seat != Some(0) || !view.face_up {
        return;
    }
    match click_outcome(&table, view.seat, view.face_up, view.tile) {
        ClickOutcome::Ignore => {}
        ClickOutcome::DeclareRefused(tile) => {
            warn!("{} 打出去不听牌，报听已取消", tile.name());
            table.declare_mode = false;
        }
        ClickOutcome::Declare(tile) => match player_declare(&mut table.game, tile) {
            Ok(()) => {
                table.dirty = true;
                table.declare_mode = false;
                table.hover = None;
            }
            Err(err) => {
                warn!("报听失败：{err}");
                table.declare_mode = false;
            }
        },
        ClickOutcome::Discard(tile) => match player_discard(&mut table.game, tile) {
            Ok(()) => {
                table.dirty = true;
                table.hover = None;
            }
            Err(err) => warn!("打牌失败：{err}（{}）", tile.name()),
        },
    }
}

/// 单击一张牌该发生什么。抽成纯函数，好在测试里把每种情形都走一遍。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClickOutcome {
    /// 直接打出这张
    Discard(Tile),
    /// 用这张报听（打完就听）
    Declare(Tile),
    /// 报听模式下点了不听牌的牌：取消模式，不打出
    DeclareRefused(Tile),
    /// 不是你的手牌 / 不是你的回合
    Ignore,
}

/// 单击判定：只认自己的手牌，且必须轮到自己。
pub fn click_outcome(
    table: &Table,
    seat: Option<usize>,
    face_up: bool,
    tile: Tile,
) -> ClickOutcome {
    if seat != Some(0) || !face_up {
        return ClickOutcome::Ignore;
    }
    let Some(Pending::Turn {
        seat: 0, options, ..
    }) = &table.game.pending
    else {
        return ClickOutcome::Ignore;
    };
    // 报听之后手牌锁死：这一步由驱动自动打刚摸的那张，点了也没得选
    if options.forced.is_some() {
        return ClickOutcome::Ignore;
    }
    if table.declare_mode {
        if options.declare_tiles.contains(&tile) {
            ClickOutcome::Declare(tile)
        } else {
            ClickOutcome::DeclareRefused(tile)
        }
    } else {
        ClickOutcome::Discard(tile)
    }
}

/// 报听：把 `tile` 打出去并报听。跟 `player_discard` 一样，只在引擎里检查一次。
pub fn player_declare(game: &mut Game, tile: Tile) -> Result<(), String> {
    if !matches!(game.pending, Some(Pending::Turn { seat: 0, .. })) {
        return Err("还没轮到你".into());
    }
    game.act(0, Action::declare(tile))
        .map(|_| ())
        .map_err(|e| e.0)
}

/// 玩家打一张牌的统一入口：双击、Enter、界面按钮都走这里。
///
/// 比起散在三个地方各自判一遍"轮到我了吗"，不如只有一处做检查。
pub fn player_discard(game: &mut Game, tile: Tile) -> Result<(), String> {
    if !matches!(game.pending, Some(Pending::Turn { seat: 0, .. })) {
        return Err("还没轮到你".into());
    }
    if game.players[0].hand[tile.id()] == 0 {
        return Err(format!("手里没有 {}", tile.name()));
    }
    game.act(0, Action::discard(tile))
        .map(|_| ())
        .map_err(|e| e.0)
}

/// 验收用：`MJ3D_DEMO_SELECT=1` 时自动把光标"放"在一张手牌上，
/// 好把悬停抬牌（以及报听模式的提示抬牌）截进图里。
pub fn demo_select(mut table: ResMut<Table>, tiles: Query<(Entity, &TileView)>) {
    if !tuning().demo_select || table.hover.is_some() {
        return;
    }
    if !matches!(table.game.pending, Some(Pending::Turn { seat: 0, .. })) {
        return;
    }
    let mut own: Vec<Entity> = tiles
        .iter()
        .filter(|(_, view)| view.seat == Some(0) && view.face_up)
        .map(|(entity, _)| entity)
        .collect();
    own.sort();
    if let Some(entity) = own.get(4) {
        table.hover = Some(*entity);
    }
}

/// 刚落下的牌：从 `height` 高度掉下来，0.18 s 落定。
#[derive(Component)]
pub struct Drop {
    pub elapsed: f32,
    pub height: f32,
}

/// 入场动画：从 `offset` 处滑到静止位置（按 `dur` 缓出）。
///
/// 为什么是"重建后挂个组件"而不是增量更新：整桌重建只要几毫秒，比增量同步少一大坨
/// 状态 bug；动画只需要知道"哪几张是刚出现的"，重建时顺手标记即可。
#[derive(Component)]
pub struct Appear {
    /// 相对静止位置的初始偏移（静止位置见 `TileView::base`）
    pub offset: Vec3,
    /// 出发时的朝向：从牌墙上抓起来的牌是躺着的，落位时才转成手牌那样立着。
    /// `None` = 朝向不动（自己手牌从画面下方升上来那种）
    pub from_rot: Option<Quat>,
    /// 飞行拱高（米）：直线飞会横穿牌墙，走抛物线才是"扔过去"的样子。
    /// 0 = 贴着直线走（弃牌、副露这些短距离不用拱）
    pub arc: f32,
    /// 先等多久（秒）再开始滑 —— 玩家摸牌是两段：世界上飞过来 → 手牌层从下方滑出
    pub delay: f32,
    pub dur: f32,
    pub elapsed: f32,
}

/// 飞牌该抬多高：按水平距离给，短距离不拱、远距离抬起来越过牌墙。
///
/// 牌墙高两张牌（`2 * TILE_T`），拱高至少要比它高出一截才不穿墙；
/// 横穿牌桌的那种长距离再高一点，看着像"扔过去"。
fn flight_arc(offset: Vec3) -> f32 {
    let horizontal = Vec3::new(offset.x, 0.0, offset.z).length();
    (0.045 + horizontal * 0.16).clamp(0.045, 0.18)
}

/// 生成"玩家摸牌第一段"里的那张飞行体。
///
/// 它是**躺在牌墙上那张牌的复制品**（牌身 + 绿色牌背，全部用共享网格和材质）：
/// - 用共享材质，是为了启动/发牌时不再凭空多出两种 blend 管线 —— 着色器同步编译
///   之后，一个新管线就是一次卡顿；而且原来每张幽灵都新建两个材质，用完再删
/// - 只带牌背不带牌面：牌墙上的牌本来就是背面朝上，飞过来的路上也该是背面
///
/// `delay` 让发牌动画里十几张牌错开发车（摸牌自己用的时候就是 0）。
#[allow(clippy::too_many_arguments)]
fn spawn_ghost(
    commands: &mut Commands,
    assets: &TileAssets,
    src: Transform,
    to: Vec3,
    delay: f32,
) -> Entity {
    let from = src.translation;
    let entity = commands
        .spawn((
            // 牌墙上那张是**躺着**的：照抄它的朝向，不然飞行体在牌墙上站着
            Transform::from_translation(from).with_rotation(src.rotation),
            Visibility::default(),
            Ghost {
                from,
                to,
                dur: deal::FLY * anim_scale(),
                arc: flight_arc(to - from),
                delay,
                elapsed: 0.0,
            },
        ))
        .id();
    commands.entity(entity).with_children(|p| {
        // 跟牌墙上的牌长得一样：前半段象牙 + 后半段深绿 + 绿牌背
        p.spawn((
            Mesh3d(assets.body_front_mesh.clone()),
            MeshMaterial3d(assets.ivory.clone()),
        ));
        p.spawn((
            Mesh3d(assets.body_back_mesh.clone()),
            MeshMaterial3d(assets.green.clone()),
        ));
        p.spawn((
            Mesh3d(assets.back_mesh.clone()),
            MeshMaterial3d(assets.green.clone()),
        ));
    });
    entity
}

/// 玩家摸牌的第一段：一张牌从牌墙那一格飞到自己的手牌区。
///
/// 为什么要这么绕：手牌层是独立的正交相机 + 独立图层，世界坐标过不去。
/// 所以"从牌墙飞过来"只能在世界里演一遍，飞到手牌区就不管了；手牌层再从下方滑出。
/// 两段动画各在自己的坐标系里，接得上、也不用做跨相机投影。
///
/// 不做淡出：飞行体落地的那一格在画面外（手牌行下面 / 被手牌盖住），
/// 直接收掉看不见。以前用透明材质淡出，代价是启动时多编译一种 blend 管线。
#[derive(Component)]
pub struct Ghost {
    from: Vec3,
    to: Vec3,
    /// 飞行时长
    dur: f32,
    /// 拱高：直线飞会横穿牌墙，走抛物线才像扔过去
    arc: f32,
    /// 先等多久再起飞（发牌时十几张牌错开）
    delay: f32,
    elapsed: f32,
}

/// 飞行体推进 + 收尾。
pub fn animate_ghost(
    mut commands: Commands,
    time: Res<Time>,
    mut ghosts: Query<(Entity, &mut Ghost, &mut Transform, &mut Visibility)>,
) {
    for (entity, mut ghost, mut transform, mut visibility) in &mut ghosts {
        ghost.elapsed += time.delta_secs();
        // 还没到它的出发时刻：先别露头（否则发牌时会在牌墙上排一列等着）
        let want = if ghost.elapsed < ghost.delay {
            Visibility::Hidden
        } else {
            Visibility::Inherited
        };
        if *visibility != want {
            *visibility = want;
        }
        let flying = (ghost.elapsed - ghost.delay).max(0.0);
        let k = (flying / ghost.dur).clamp(0.0, 1.0);
        transform.translation = ghost.from.lerp(ghost.to, 1.0 - (1.0 - k) * (1.0 - k))
            + Vec3::Y * (ghost.arc * arc_lift(k));
        if flying >= ghost.dur {
            commands.entity(entity).despawn();
        }
    }
}

/// 一条抛物线在进度 `k` 处的抬升：两端为 0，中间最高。
///
/// 牌从牌墙飞到手牌得走拱形：直线飞会横穿牌墙（实测截图里牌直接从墙里穿出来）。
pub fn arc_lift(k: f32) -> f32 {
    let k = k.clamp(0.0, 1.0);
    4.0 * k * (1.0 - k)
}

/// 入场动画在进度 `k` 处的位置：从 `base + offset` 沿抛物线缓出到 `base`。
///
/// 抽成纯函数，好在测试里断言"起点、终点、单调逼近"，不用起渲染。
pub fn appear_pos(base: Vec3, offset: Vec3, k: f32) -> Vec3 {
    let k = k.clamp(0.0, 1.0);
    // 缓出：起步快、落位轻
    let ease = 1.0 - (1.0 - k) * (1.0 - k);
    base + offset * (1.0 - ease)
}

/// 带拱高的入场位置（飞牌用）。
pub fn appear_pos_arc(base: Vec3, offset: Vec3, arc: f32, k: f32) -> Vec3 {
    appear_pos(base, offset, k) + Vec3::Y * (arc * arc_lift(k))
}

/// 入场动画在进度 `k` 处的朝向：从出发点朝向转到静止朝向。
///
/// 跟位置用同一条缓出曲线 —— 牌是"抓起来、转正、落下"一整套动作。
pub fn appear_rot(from: Quat, to: Quat, k: f32) -> Quat {
    let k = k.clamp(0.0, 1.0);
    let ease = 1.0 - (1.0 - k) * (1.0 - k);
    from.slerp(to, ease)
}

/// 动画时长倍率。`MJ3D_ANIM_SCALE=8` 把动画放慢 8 倍，截屏才抓得到中间帧。
pub fn anim_scale() -> f32 {
    tuning().anim_scale
}

/// 入场/落位要查的牌：静止位、动画组件。
type TileEntryQuery<'w, 's> = Query<
    'w,
    's,
    (
        &'static TileView,
        &'static mut scene::Pose,
        &'static mut Visibility,
        Option<&'static mut Appear>,
        Option<&'static mut Fall>,
        Option<&'static mut Slide>,
    ),
>;

/// 入场/落位：把"这张牌从哪儿来"算进 `Pose`。
///
/// 只认三条路：`Appear`（从牌墙飞过来、从画面下方升上来）、`Slide`（手牌让位/重排）、
/// `Fall`（一局结束摊牌倒下）。抬牌和缩放归 `animate_lift` —— 两条路各写 `Pose`
/// 的不同字段，最后由 `apply_pose` 合成一次，谁也压不掉谁。
pub fn animate_entry(time: Res<Time>, mut tiles: TileEntryQuery) {
    let dt = time.delta_secs();
    for (view, mut pose, mut visibility, appear, fall, slide) in &mut tiles {
        // 摊牌：一张接一张绕底边倒下
        if let Some(mut fall) = fall {
            fall.elapsed += dt;
            let t = (fall.elapsed - fall.delay).max(0.0);
            let (pos, rot) = fall_pose(view.base, view.base_rot, t / fall.dur);
            if pose.pos != Some(pos) {
                pose.pos = Some(pos);
            }
            if pose.rot != Some(rot) {
                pose.rot = Some(rot);
            }
        }
        if let Some(mut appear) = appear {
            appear.elapsed += dt;
            // 还没轮到它出发就先藏着：不然发牌时一墙躺着/立着的牌会提前摆在桌面上
            let waiting = appear.elapsed < appear.delay;
            let want = if waiting {
                Visibility::Hidden
            } else {
                Visibility::Inherited
            };
            if *visibility != want {
                *visibility = want;
            }
            let t = (appear.elapsed - appear.delay).max(0.0);
            let k = t / appear.dur;
            let pos = appear_pos_arc(view.base, appear.offset, appear.arc, k);
            if pose.pos != Some(pos) {
                pose.pos = Some(pos);
            }
            if let Some(from) = appear.from_rot {
                let rot = appear_rot(from, view.base_rot, k);
                if pose.rot != Some(rot) {
                    pose.rot = Some(rot);
                }
            }
        }
        // 换位置：从上一处滑到静止位（跟 Appear 不会同时出现）
        if let Some(mut slide) = slide {
            slide.elapsed += dt;
            let pos = slide_pos(slide.from, view.base, slide.elapsed / slide.dur, slide.arc);
            if pose.pos != Some(pos) {
                pose.pos = Some(pos);
            }
        }
    }
}

/// 抬牌要查的牌：悬停/报听提示看牌局状态，落下/高亮看自己的计时。
type TileLiftQuery<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static TileView,
        &'static mut scene::Pose,
        Option<&'static mut Drop>,
        Option<&'static mut Highlight>,
    ),
>;

/// 抬牌：悬停 4 mm；报听模式下把"点了就能报听"的牌抬 6 mm；顺带推落下和高亮。
///
/// 只写 `Pose.lift` / `Pose.scale` —— 位置和朝向归 `animate_entry`。
pub fn animate_lift(table: Res<Table>, time: Res<Time>, mut tiles: TileLiftQuery) {
    let declare_tiles: Vec<Tile> = match &table.game.pending {
        Some(Pending::Turn {
            seat: 0, options, ..
        }) if table.declare_mode => options.declare_tiles.clone(),
        _ => Vec::new(),
    };
    let dt = time.delta_secs();
    for (entity, view, mut pose, drop, highlight) in &mut tiles {
        let declare_hint =
            view.seat == Some(0) && view.face_up && declare_tiles.contains(&view.tile);
        let mut lift = if table.hover == Some(entity) {
            0.004
        } else if declare_hint {
            0.006
        } else {
            0.0
        };
        let mut scale = Vec3::ONE;
        if let Some(mut highlight) = highlight {
            // 胡的那张：抬起来、一跳一跳。抬 2 cm 是"离开牌列"的意思，
            // 再配一点缩放脉动，一眼能看出胡的是哪张
            highlight.elapsed += dt;
            let pulse = (highlight.elapsed * 4.0).sin();
            lift += 0.020 + 0.006 * pulse;
            scale = Vec3::splat(1.0 + 0.05 * pulse.max(0.0));
        }
        if let Some(mut drop) = drop {
            drop.elapsed += dt;
            let k = (drop.elapsed / 0.18).clamp(0.0, 1.0);
            lift += drop.height * (1.0 - k * k);
        }
        // 值没变就不写：静止的牌不该每帧标记"改过"
        if pose.lift != lift {
            pose.lift = lift;
        }
        if pose.scale != scale {
            pose.scale = scale;
        }
    }
}

/// 把 `Pose` 落到 Transform 上：值没变就不写。
///
/// 用 `set_if_neq` 而不是"逐个字段比再赋值"：光是把 `Mut<Transform>` 转成
/// `&mut Transform` 就已经把组件标成"改过"了，后面再怎么比都白费。
pub fn pose_into(
    view: &TileView,
    pose: &scene::Pose,
    transform: &mut impl DetectChangesMut<Inner = Transform>,
) {
    let (pos, rot, scale) = pose.settled(view.base, view.base_rot);
    transform.set_if_neq(
        Transform::from_translation(pos)
            .with_rotation(rot)
            .with_scale(scale),
    );
}

/// 最后一个写牌的 Transform 的系统。
///
/// 动画系统只改 `Pose`，这里负责把"想摆在哪"变成真的 Transform ——
/// 一张牌每帧最多被写一次，而且没变就不写。
pub fn apply_pose(mut tiles: Query<(&TileView, &scene::Pose, &mut Transform)>) {
    for (view, pose, mut transform) in &mut tiles {
        pose_into(view, pose, &mut transform);
    }
}

// --- AI ----------------------------------------------------------------

fn persona_of(seat: usize) -> Persona {
    Persona::for_seat(seat)
}

/// AI 的回合：**先算好动作，再按动作类型等一会儿，到点才落下去**。
///
/// 为什么先算再等：等待时长要看"这个动作有多难"。人看一张没用的牌，
/// 瞥一眼就过（0.2 s）；要碰、要报听、要杠，才会顿一下。以前不管做什么
/// 都是同一个 450 ms 定时器，一局下来像节拍器 —— 这就是"像机器"的根源。
///
/// 等待的秒数由 `pacing::delay` 给：动作分档 × 性格手速 × 随机抖动 × 偶尔长考。
/// 全程确定性，同一局同一步的时长永远一样（截图和日志才对得上）。
pub fn ai_driver(time: Res<Time>, clock: Res<AudioClock>, mut table: ResMut<Table>) {
    let Some(pending) = table.game.pending.clone() else {
        return;
    };
    let seat = pending.seat();
    // 发牌动画还在演：等牌都落定了再动，不然一开局就看见有人把飞着的牌打出去
    if table.dealing() {
        return;
    }
    // 玩家自己的回合/响应：等底部按钮，不替他做决定（autoplay 除外）。
    // 例外是报听之后：手牌锁死、只能打刚摸的那张，没有"决定"可做，
    // 让他自己一张一张点反而是负担 —— 这时候也走自动，跟 AI 一样有节奏。
    let forced = pending.forced().is_some();
    if seat == 0 && !table.autoplay && !forced {
        return;
    }

    let key = (seat, pending.kind_str(), table.game.log.len());
    if table.pace_key != Some(key) {
        // 新的一手：现在就把动作想好，再决定要想多久
        table.pace_key = Some(key);
        let persona = persona_of(seat);
        let action = match &pending {
            Pending::Turn { .. } => {
                choose_turn_action(&table.game, seat, persona, Difficulty::Normal)
            }
            Pending::Claim { .. } => choose_claim(&table.game, seat, persona),
        };
        let kind = pacing::classify(&action, &pending);
        // 摸牌那一手要等牌先落到手上再开始"想"，不然会出现"牌还在半空就打出"
        let wait_draw = if layout::just_drew(&table.game) {
            tuning().draw_pause()
        } else {
            0.0
        };
        let mut secs =
            pacing::delay(table.ai_base_ms / 1000.0, kind, seat, table.pace_seq) + wait_draw;
        // 声音还没落定就别动手：念牌念 0.5 s，手快也不能 0.2 s 就出牌
        secs = secs.max(clock.remaining(time.elapsed_secs()) + AUDIO_TAIL);
        if wait_draw > 0.0 {
            // 摸牌那一手：牌从墙上飞过来要 `deal::FLY`，别在它还没落定时就打出去
            // （不然会看到"动画没了"——牌刚起飞就被下一次重建收掉）
            secs = secs.max(wait_draw + deal::FLY * anim_scale() + 0.05);
        }
        table.pace_seq = table.pace_seq.wrapping_add(1);
        if tuning().trace {
            info!("座位 {seat} 想 {secs:.2}s（{kind:?}）{action:?}");
        }
        table.pace_action = Some(action);
        table.ai_timer = Timer::from_seconds(secs, TimerMode::Once);
        return;
    }

    // 用夹过的 delta 推进：切出去再切回来、或者某一帧卡了半秒，
    // 那一帧的 delta 会把"思考"整个吃掉 —— 看起来就是"AI 突然秒出一张"
    let dt = time.delta_secs();
    let dt = if dt > 0.25 {
        if tuning().trace {
            warn!("一帧 {dt:.2}s，AI 的思考时间按 0.25s 记");
        }
        0.25
    } else {
        dt
    };
    table.ai_timer.tick(std::time::Duration::from_secs_f32(dt));
    if !table.ai_timer.is_finished() {
        return;
    }
    let Some(action) = table.pace_action.take() else {
        return;
    };
    if tuning().trace {
        info!(
            "座位 {seat} 落子（设定 {:.2}s，实等 {:.2}s）",
            table.ai_timer.duration().as_secs_f32(),
            table.ai_timer.elapsed_secs(),
        );
    }
    match table.game.act(seat, action) {
        Ok(_) => table.dirty = true,
        Err(err) => warn!("座位 {seat} 动作失败：{err}"),
    }
}

/// 能报听的话挑一张打出（有效张最多的那张）。
#[cfg_attr(not(test), allow(dead_code))]
fn best_declare_tile(game: &Game, seat: usize) -> Option<Tile> {
    let opts = game.turn_options(seat);
    if !opts.declare {
        return None;
    }
    let p = &game.players[seat];
    let seen = game.seen_by(seat);
    let win_opts = game.win_opts();
    let mut best: Option<(i32, Tile)> = None;
    for tile in &opts.declare_tiles {
        let ev = evaluate_discard(&p.hand, *tile, p.melds.len(), win_opts, Some(&seen), true);
        if best.is_none_or(|(u, _)| ev.ukeire > u) {
            best = Some((ev.ukeire, *tile));
        }
    }
    best.map(|(_, t)| t)
}

/// 牌局结束后打一行结果，方便命令行验收。
pub fn log_result(mut table: ResMut<Table>) {
    if table.result_logged || table.game.phase != Phase::Ended {
        return;
    }
    table.result_logged = true;
    if let Some(RoundResult::Win(w)) = &table.game.result {
        info!(
            "{}（庄家 {}）胡牌：座位 {} {}（底分 {}，{} 番种）",
            round_label(table.game.circle, table.series.round_no),
            SEAT_NAMES[table.game.dealer],
            w.seat,
            if w.self_draw { "自摸" } else { "点炮" },
            w.base,
            w.fan.len()
        );
    } else if matches!(table.game.result, Some(RoundResult::Draw)) {
        info!(
            "{} 荒庄",
            round_label(table.game.circle, table.series.round_no)
        );
    }
}

/// 开下一局：走庄、记分、进圈都交给 `rounds::Series`，这里只负责建牌局。
pub fn next_round(table: &mut Table) {
    if table.series.match_over {
        return;
    }
    let scores: [i32; 4] = std::array::from_fn(|i| table.game.players[i].score);
    let next = table.series.finish_round(
        table.game.result.as_ref(),
        table.game.dealer,
        table.game.circle,
        |i| scores[i],
    );
    let Some(next) = next else {
        // 北圈也坐完了：一将结束，累计分这时候才算齐
        let total = table.series.totals(|_| 0);
        info!("一将打完（四圈）· {}", score_line("总分", |i| total[i]));
        return;
    };
    start_round(table, next.dealer, next.circle);
}

/// 一将打完以后重开：分数清零、从东圈、东家重来。
pub fn new_match(table: &mut Table) {
    table.series.reset();
    start_round(table, 0, 0);
}

/// 造一局新牌并开始发牌。庄家/圈由调用方决定（换局、重开一将都走这里）。
fn start_round(table: &mut Table, dealer: usize, circle: usize) {
    let seats = seats();
    let rules = table.game.rules.clone();
    let seed = shuffle_seed(table.series.round_no);
    info!(
        "{} · 庄家 {} · 洗牌种子 {seed}（MJ3D_SEED 可复现）",
        round_label(circle, table.series.round_no),
        SEAT_NAMES[dealer]
    );
    let mut game = Game::new(rules, seed, seats, dealer);
    game.circle = circle;
    let deal = DealPlan::for_game(&game);
    game.start();
    for (i, p) in game.players.iter_mut().enumerate() {
        p.score = table.series.carry[i];
    }

    table.game = game;
    table.declare_mode = false;
    table.hover = None;
    table.dirty = true;
    table.result_logged = false;
    table.shuffle_pending = true;
    begin_deal(table, deal);
    table.ai_timer.reset();
}

/// "东圈 · 第 3 局"：圈和局是一将里最先要看的两件事。
///
/// HUD、结算、日志都从这里取 —— 以前三处各拼一份，改一处就漏两处。
pub fn round_label(circle: usize, round_no: u32) -> String {
    format!("{} · 第 {} 局", scene::circle_name(circle), round_no + 1)
}

/// 一行分数：`"本局 你 12 / 老炮 -3 / 苏苏 5 / 老陈 0"`。
///
/// `score(i)` 给出第 i 家的数字。HUD 的"本局/累计"和结算的"分数/总分"共用一份格式，
/// 座位名只从 `SEAT_NAMES` 来（以前结算里是四个写死的名字）。
pub fn score_line(label: &str, score: impl Fn(usize) -> i32) -> String {
    let mut s = format!("{label} ");
    for (i, name) in SEAT_NAMES.iter().enumerate() {
        if i > 0 {
            s.push_str(" / ");
        }
        s.push_str(&format!("{name} {}", score(i)));
    }
    s
}

/// 结算面板要显示的内容：一行大字 + 下面几行小字。
///
/// 以前返回 `Vec<String>`，UI 靠 `i == 0` 猜哪行该用大字号；换成结构体以后
/// 排版由语义决定，多一行少一行都不会把字号带错。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Settlement {
    /// 大字：圈 · 第几局 · 胡法/荒庄 · 底分
    pub headline: String,
    /// 小字：番种、本局分数、（一将打完时）总分
    pub details: Vec<String>,
}

impl Settlement {
    /// 没有内容（开局、发牌中）—— 面板不该出现。
    pub fn is_empty(&self) -> bool {
        self.headline.is_empty()
    }
}

/// 这一局结束该显示什么。纯函数，方便测。
pub fn settlement(table: &Table) -> Settlement {
    let label = round_label(table.game.circle, table.series.round_no);
    let scores = score_line("分数", |i| table.game.players[i].score);
    let mut s = match &table.game.result {
        Some(RoundResult::Win(w)) => {
            let mut details = Vec::new();
            let fans: Vec<&str> = w.fan.iter().map(|f| f.name).collect();
            if !fans.is_empty() {
                details.push(fans.join("、"));
            }
            details.push(scores);
            Settlement {
                headline: format!(
                    "{label} · {}{}，底分 {}",
                    SEAT_NAMES[w.seat],
                    if w.self_draw { "自摸" } else { "胡牌" },
                    w.base
                ),
                details,
            }
        }
        Some(RoundResult::Draw) => Settlement {
            headline: format!("{label} · 荒庄（连庄）"),
            details: vec![scores],
        },
        _ => Settlement::default(),
    };
    if table.series.match_over && !s.is_empty() {
        s.details.push("一将打完（东 南 西 北四圈）".into());
        s.details.push(score_line("总分", |i| {
            table.series.carry[i] + table.game.players[i].score
        }));
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use majiang_core::engine::TurnOptions;
    use majiang_core::tile::from_counts;

    fn tile_at(pos: Vec3, yaw_deg: f32) -> GlobalTransform {
        Transform::from_translation(pos)
            .with_rotation(Quat::from_rotation_y(yaw_deg.to_radians()))
            .into()
    }

    /// 造一个"轮到玩家出牌"的表，用来量单击判定。
    fn my_turn(declare_tiles: Vec<Tile>) -> Table {
        let seats = crate::play::seats();
        let mut game = Game::new(Rules::shanxi(), 7, seats, 0);
        game.pending = Some(Pending::Turn {
            seat: 0,
            drawn: None,
            after_pong: false,
            after_kong: false,
            options: TurnOptions {
                discard: true,
                declare: !declare_tiles.is_empty(),
                declare_tiles,
                ..Default::default()
            },
        });
        Table::new(game, false, false)
    }

    /// 滑动曲线：两头慢、中间快。起步慢是重点 —— 缓出曲线第一帧就冲掉大半，
    /// 短距离看着就是"啪一下"。
    #[test]
    fn 滑动曲线两头慢() {
        assert_eq!(slide_k(0.0), 0.0);
        assert_eq!(slide_k(1.0), 1.0);
        // 单调
        let mut last = -1.0;
        for i in 0..=10 {
            let k = slide_k(i as f32 / 10.0);
            assert!(k > last, "进度该单调上升");
            last = k;
        }
        // 前半段比匀速慢（不是一上来就冲出去），后半段比匀速快
        assert!(slide_k(0.25) < 0.25, "起步要慢：{}", slide_k(0.25));
        assert!(slide_k(0.75) > 0.75, "收尾要快：{}", slide_k(0.75));
        // 起点/终点
        let from = Vec3::new(0.1, 0.0, 0.0);
        let to = Vec3::new(0.2, 0.0, 0.0);
        assert_eq!(slide_pos(from, to, 0.0, 0.0), from);
        assert_eq!(slide_pos(from, to, 1.0, 0.0), to);
        // 走一步是一步，不会跳
        assert!((slide_pos(from, to, 0.5, 0.0) - Vec3::new(0.15, 0.0, 0.0)).length() < 1e-6);
    }

    /// 静止的牌一帧都不该被写：136 个 Transform 每帧全标成"改过"，
    /// Bevy 的变更检测就白费了（B3 的初衷）。动了才写，而且只写那一次。
    #[test]
    fn 牌没动就不写_transform() {
        use bevy::ecs::system::{IntoSystem, RunSystemOnce, System};

        let mut world = World::new();
        let base = Vec3::new(0.10, 0.20, 0.30);
        let view = TileView {
            tile: Tile::new(0),
            face_up: true,
            seat: Some(0),
            base,
            base_rot: Quat::IDENTITY,
        };
        let entity = world
            .spawn((
                view,
                scene::Pose::default(),
                Transform::from_translation(base),
            ))
            .id();
        // 数一帧里有多少张牌被标成"Transform 改过"
        let mut changed =
            IntoSystem::into_system(|q: Query<&Transform, Changed<Transform>>| q.iter().count());
        changed.initialize(&mut world);
        let _ = changed.run((), &mut world).unwrap(); // 吃掉 spawn 那一下

        world.run_system_once(apply_pose).unwrap();
        assert_eq!(
            changed.run((), &mut world).unwrap(),
            0,
            "静止的牌不该被写 Transform"
        );

        // 抬起来：这一帧要写，而且只写一次
        world.get_mut::<scene::Pose>(entity).unwrap().lift = 0.01;
        world.run_system_once(apply_pose).unwrap();
        assert_eq!(
            changed.run((), &mut world).unwrap(),
            1,
            "抬起来了就该写一次"
        );
        assert_eq!(
            world.get::<Transform>(entity).unwrap().translation,
            base + Vec3::Y * 0.01
        );

        // 同样的值再来一帧：不该再写
        world.run_system_once(apply_pose).unwrap();
        assert_eq!(changed.run((), &mut world).unwrap(), 0, "值没变又写了一遍");
    }

    /// 入场还是从下面升上来（试过从上面跳，用户否掉了）。
    #[test]
    fn 入场从下面升上来() {
        let entry = HAND_ENTRY_OFFSET;
        assert!(entry.y < 0.0, "入场要从下面上来：{entry:?}");
        assert_eq!(entry.x, 0.0, "就从目标格正下方升上来");
    }

    /// 结算面板写清楚哪一圈第几局；一将打完再给总分。
    #[test]
    fn 结算写清圈和局() {
        let mut t = my_turn(Vec::new());
        t.game.circle = 1;
        t.series.round_no = 2;
        t.game.phase = Phase::Ended;
        t.game.result = Some(RoundResult::Draw);
        let panel = settlement(&t);
        assert!(
            panel.headline.starts_with("南圈 · 第 3 局"),
            "圈和局要写在标题里：{panel:?}"
        );
        assert!(panel.headline.contains("荒庄"), "{panel:?}");
        assert!(
            !panel.details.iter().any(|l| l.contains("一将打完")),
            "{panel:?}"
        );

        t.series.carry = [10, 20, 30, 40];
        t.series.match_over = true;
        let panel = settlement(&t);
        assert!(
            panel.details.iter().any(|l| l.contains("一将打完")),
            "{panel:?}"
        );
        assert!(
            panel.details.last().unwrap().starts_with("总分 你 10"),
            "{panel:?}"
        );
    }

    /// 座位名只有一个来源：结算里不该出现写死的名字。
    #[test]
    fn 结算分数行用的是座位表() {
        let mut t = my_turn(Vec::new());
        t.game.phase = Phase::Ended;
        t.game.result = Some(RoundResult::Draw);
        t.game.players[0].score = 7;
        let panel = settlement(&t);
        let line = panel
            .details
            .iter()
            .find(|l| l.starts_with("分数"))
            .unwrap();
        for name in SEAT_NAMES {
            assert!(line.contains(name), "分数行要带上每个座位名：{line}");
        }
        assert!(line.contains("你 7"), "{line}");
    }

    /// 各项分数行格式统一：HUD 的"本局/累计"和结算的"分数/总分"同一份实现。
    #[test]
    fn 分数行格式一致() {
        let line = score_line("本局", |i| (i as i32 + 1) * 10);
        assert_eq!(
            line,
            format!(
                "本局 {} 10 / {} 20 / {} 30 / {} 40",
                SEAT_NAMES[0], SEAT_NAMES[1], SEAT_NAMES[2], SEAT_NAMES[3]
            )
        );
        assert_eq!(round_label(0, 0), "东圈 · 第 1 局");
        assert_eq!(round_label(3, 11), "北圈 · 第 12 局");
    }

    /// 造一个"某家胡了"的结算结果（只关心座位，别的字段随便填）。
    fn win_by(seat: usize) -> Option<RoundResult> {
        Some(RoundResult::Win(majiang_core::engine::WinResult {
            seat,
            self_draw: true,
            from: None,
            tile: Tile::new(0),
            hand: vec![Tile::new(0)],
            melds: Vec::new(),
            after_kong: false,
            base: 4,
            fan: Vec::new(),
        }))
    }

    /// 换局：圈、庄位、累计分都要跟着走，新牌局也要带着圈走（算番要用）。
    #[test]
    fn 换局会把圈和庄家带进新牌局() {
        let mut t = my_turn(Vec::new());
        t.game.circle = 2; // 西圈
        t.series.zhuang_done = 1;
        t.game.dealer = 1;
        t.game.phase = Phase::Ended;
        t.game.result = win_by(2); // 别家胡：下庄
        for p in t.game.players.iter_mut() {
            p.score = 3;
        }
        t.game.circle = 2;

        next_round(&mut t);
        assert_eq!(t.game.dealer, 2, "别家胡，庄家换下家");
        assert_eq!(t.series.zhuang_done, 2, "庄位 +1");
        assert_eq!(t.game.circle, 2, "新牌局要带着圈（算番靠它）");
        assert_eq!(t.series.carry, [3; 4], "本局的分进累计");

        // 北圈的第四个庄位坐完：一将打完，不再开新局
        let mut t = my_turn(Vec::new());
        t.game.circle = 3;
        t.series.zhuang_done = 3;
        t.game.dealer = 3;
        t.game.phase = Phase::Ended;
        t.game.result = win_by(0);
        t.game.players[0].score = 5;
        next_round(&mut t);
        assert!(t.series.match_over, "四圈打完就是一将结束");
        assert_eq!(t.series.carry[0], 5, "最后一局的分也要进累计");
    }

    /// 牌墙一圈是按**顺时针**取的，而且一墩里先取上层（不然上层那张会悬空）。
    #[test]
    fn 牌墙顺时针一圈且先取上层() {
        let at = |i: usize| scene::wall_slot(i, 0).expect("取不到").translation;
        let per = scene::WALL_SIDE_TILES;

        // 起点：自己面前那段、靠右手那一头
        let first = at(0);
        assert!(first.z > 0.2 && first.x > 0.15, "从自己这段的右手那头起手");

        // 一墩两张：同一个位置，先上层后下层
        let second = at(1);
        assert!(
            (first.x - second.x).abs() < 1e-4 && (first.z - second.z).abs() < 1e-4,
            "前两张是同一墩"
        );
        assert!(
            first.y > second.y + TILE_T * 0.5,
            "先取上层再取下层 —— 反过来的话上层那张会悬空"
        );

        // 顺时针：近 → 左 → 对 → 右
        assert!(at(per).x < -0.2, "自己这段之后接左手边");
        assert!(at(per * 2).z < -0.2, "左手边之后接对面");
        assert!(at(per * 3).x > 0.2, "对面之后接右手边");
        // 一整圈是连着的：相邻两张最多隔一个墙角的距离
        for i in 1..scene::WALL_TOTAL {
            let step = (at(i) - at(i - 1)).length();
            assert!(
                step < scene::TILE_PITCH * 3.0,
                "第 {i} 张跟前一张隔了 {step:.3} m，断了"
            );
        }
    }

    /// 牌墙从**庄家**那段起算：庄家换人，开牌的位置跟着转，方向还是顺时针。
    #[test]
    fn 牌墙从庄家那段开牌() {
        let start = |dealer: usize| scene::wall_slot(0, dealer).expect("取不到").translation;
        // 座位 0 面的近侧、座位 1 右手、座位 2 对面、座位 3 左手
        assert!(start(0).z > 0.2, "庄家 0：从自己面前起");
        assert!(start(1).x > 0.2, "庄家 1：从右手那段起");
        assert!(start(2).z < -0.2, "庄家 2：从对面那段起");
        assert!(start(3).x < -0.2, "庄家 3：从左手那段起");
        // 方向还是同一个顺时针圈：近 → 左 → 对 → 右 → 近
        // 所以庄家 1（右手那段）的下一段是近侧，庄家 2（对面）的下一段是右手那段
        let next = |dealer: usize| {
            scene::wall_slot(scene::WALL_SIDE_TILES, dealer)
                .expect("取不到")
                .translation
        };
        assert!(next(1).z > 0.2, "庄家 1 之后是近侧");
        assert!(next(2).x > 0.2, "庄家 2 之后是右手那段");
        assert!(next(3).z < -0.2, "庄家 3 之后是对面");
    }

    /// 桌面标签的亮度层级：印点/印字 < 庄家金 / 报听暖红 < 轮到谁最亮。
    #[test]
    fn 桌面标签的亮度层级() {
        let alpha = |c: Color| c.alpha();

        // 桌心方位字：印字 < 庄家 < 轮到谁
        let idle = wind_tint(false, 0.0, 1.0);
        let dealer = wind_tint(true, 0.0, 1.0);
        let active = wind_tint(false, 1.0, 1.0);
        assert!(
            alpha(idle) < alpha(dealer) && alpha(dealer) < alpha(active),
            "方位字层级不对：{:.2} {:.2} {:.2}",
            alpha(idle),
            alpha(dealer),
            alpha(active)
        );
        // 平滑过渡扫的就是这个参数，亮度要一路往上
        let mut last = -1.0;
        for i in 0..=5 {
            let a = alpha(wind_tint(false, i as f32 / 5.0, 1.0));
            assert!(a > last, "方位字亮度该单调上升");
            last = a;
        }

        // 名牌：平时 < 庄家金 / 报听暖红 < 轮到谁最亮
        let idle = nameplate_tint(false, false, 0.0, 1.0);
        let dealer = nameplate_tint(true, false, 0.0, 1.0);
        let declared = nameplate_tint(false, true, 0.0, 1.0);
        let active = nameplate_tint(false, false, 1.0, 1.0);
        assert!(alpha(idle) < alpha(dealer), "庄家要比平时亮");
        assert!(alpha(idle) < alpha(declared), "报听要比平时亮");
        assert!(alpha(dealer) < alpha(active) && alpha(declared) < alpha(active));
    }

    /// 桌心四个方位字围着桌心，边栏三块名牌在牌墙外面那条空边上。
    #[test]
    fn 桌心方位字和边栏名牌的位置() {
        for seat in 0..4 {
            let p = scene::wind_glyph_pose(seat).translation;
            let r = (p.x * p.x + p.z * p.z).sqrt();
            assert!(
                (r - scene::WIND_TEXT_RADIUS).abs() < 1e-3,
                "方位字离桌心 {r:.4}"
            );
            assert!(p.y < 0.01, "方位字要贴在台呢上");
        }
        // 四个字是一圈，两两不叠：邻角的空隙 = 半径 × √2 − 面片边长
        let gap = scene::WIND_TEXT_RADIUS * std::f32::consts::SQRT_2 - scene::WIND_QUAD_SIZE;
        assert!(gap > 0.03, "四个字挤在一起了（空隙 {gap:.3}）");
        let mut plates = Vec::new();
        for seat in 1..4 {
            let p = scene::seat_plate_pose(seat).translation;
            let r = (p.x * p.x + p.z * p.z).sqrt();
            assert!(
                (r - scene::SEAT_PLATE_RADIUS).abs() < 1e-3,
                "名牌离桌心 {r:.4}"
            );
            // 牌墙的牌中心在 0.315、半张牌长 0.0216 —— 名牌必须整个在墙外面。
            // 每块都朝自己那一家，所以径向占的是**牌高**的一半
            let half = scene::SEAT_PLATE_SIZE.1 / 2.0;
            assert!(
                r - half > 0.315 + scene::TILE_H / 2.0,
                "名牌压到牌墙上了（内沿 {:.3}）",
                r - half
            );
            plates.push(p);
        }
        for i in 0..3 {
            for j in i + 1..3 {
                assert!(plates[i].distance(plates[j]) > 0.1, "两块名牌挤在一起了");
            }
        }
    }

    /// 摊牌是"立着的牌绕底边倒下、牌面翻上来"，不是复制一份平牌。
    #[test]
    fn 摊牌是倒下翻面() {
        let base = Vec3::new(0.1, TILE_H / 2.0, 0.42);
        let seat_rot = scene::seat_facing(0) * Quat::from_rotation_x(-8f32.to_radians());
        // k=0：还是原来立着的样子
        let (p0, r0) = fall_pose(base, seat_rot, 0.0);
        assert!((p0 - base).length() < 1e-6);
        assert!(r0.angle_between(seat_rot) < 1e-6);
        // k=1：躺平，牌面朝上（本地 +Z 变成世界 +Y），中心抬到半张牌厚
        let (p1, r1) = fall_pose(base, seat_rot, 1.0);
        let face = r1 * Vec3::Z;
        assert!(face.y > 0.95, "倒下之后牌面要朝上，实际 {face:?}");
        // 立着时本来就后仰 8°，底棱比桌面略低 1.5 mm，躺平后中心也就差这么点
        assert!(
            (p1.y - TILE_T / 2.0).abs() < 2e-3,
            "躺平后中心离桌 {:.4}",
            p1.y
        );
        // 躺平后整张牌都不该陷进桌子：按牌的最大半径算最低点
        // 牌的本地轴：宽 X、高 Y、厚 Z
        let half = Vec3::new(TILE_W / 2.0, TILE_H / 2.0, TILE_T / 2.0);
        for sx in [-1.0f32, 1.0] {
            for sy in [-1.0f32, 1.0] {
                for sz in [-1.0f32, 1.0] {
                    let corner = p1 + r1 * (half * Vec3::new(sx, sy, sz));
                    assert!(corner.y > -0.003, "倒下后有角陷进桌子：{:.4}", corner.y);
                }
            }
        }
        // 整个倒下过程中，牌的任何一角都不该陷进桌子（绕贴桌那条棱转，天然满足）
        for i in 0..=6 {
            let (p, r) = fall_pose(base, seat_rot, i as f32 / 6.0);
            for sx in [-1.0f32, 1.0] {
                for sy in [-1.0f32, 1.0] {
                    for sz in [-1.0f32, 1.0] {
                        let corner = p + r * (half * Vec3::new(sx, sy, sz));
                        assert!(corner.y > -0.003, "k={i} 时有角陷进桌子：{:.4}", corner.y);
                    }
                }
            }
        }
    }

    /// 飞牌走抛物线：两端贴地，中间抬起来 —— 直线飞会横穿牌墙。
    #[test]
    fn 飞牌走抛物线() {
        assert!(arc_lift(0.0).abs() < 1e-6);
        assert!((arc_lift(0.5) - 1.0).abs() < 1e-6, "中间最高");
        assert!(arc_lift(1.0).abs() < 1e-6);
        // 前半程单调上升
        let mut last = -1.0;
        for i in 0..=5 {
            let v = arc_lift(i as f32 / 10.0);
            assert!(v >= last, "前半程不该往下走");
            last = v;
        }

        // 同一段飞行：中途的位置要比直线高，两端不动
        let base = Vec3::new(0.0, 0.0, 0.0);
        let offset = Vec3::new(0.42, 0.0, 0.30);
        let straight = appear_pos(base, offset, 0.5);
        let arced = appear_pos_arc(base, offset, 0.08, 0.5);
        assert!(arced.y - straight.y > 0.07, "中途要抬起来越过牌墙");
        assert!((appear_pos_arc(base, offset, 0.08, 0.0) - (base + offset)).length() < 1e-6);
        assert!((appear_pos_arc(base, offset, 0.08, 1.0) - base).length() < 1e-6);

        // 拱高按水平距离给：都得比牌墙（两张牌高）高出一截
        let short = flight_arc(Vec3::new(0.05, 0.0, 0.0));
        let long = flight_arc(Vec3::new(0.7, 0.0, 0.4));
        assert!(short >= 2.0 * TILE_T, "短距离也得越过牌墙");
        assert!(long > short, "长距离拱得更高");
        assert!(long <= 0.18, "别拱成气球");
    }

    #[test]
    fn 入场动画从偏移处缓出到静止位置() {
        let base = Vec3::new(1.0, 0.0, -2.0);
        let offset = Vec3::new(0.0, 0.06, 0.26);
        assert!((appear_pos(base, offset, 0.0) - (base + offset)).length() < 1e-6);
        assert!((appear_pos(base, offset, 1.0) - base).length() < 1e-6);
        // 越界也夹住，不会飞出去
        assert!((appear_pos(base, offset, 2.0) - base).length() < 1e-6);
        // 中点是单调逼近，且靠后段更慢（缓出）
        let a = appear_pos(base, offset, 0.25);
        let b = appear_pos(base, offset, 0.5);
        let c = appear_pos(base, offset, 0.75);
        let dist = |p: Vec3| (p - base).length();
        assert!(dist(a) > dist(b) && dist(b) > dist(c));
        assert!(dist(b) - dist(c) < dist(a) - dist(b), "缓出应该是越来越慢");
    }

    #[test]
    fn 事件对得上念牌音() {
        // `Event::new` 在引擎里是私有的，这里直接构造结构体
        let ev = |kind: EventKind, seat: Option<usize>, tile: Option<Tile>| Event {
            kind,
            seat,
            tile,
            self_draw: false,
            replacement: false,
            kong_kind: None,
            from: None,
            reason: None,
        };
        assert_eq!(voice_clip(&ev(EventKind::Draw, Some(0), None)), None);
        assert_eq!(
            voice_clip(&ev(EventKind::Discard, Some(2), Some(Tile::new(9)))),
            Some(VoiceClip::Tile(9))
        );
        assert_eq!(
            voice_clip(&ev(EventKind::Pong, Some(1), None)),
            Some(VoiceClip::Pong)
        );
        assert_eq!(
            voice_clip(&ev(EventKind::Kong, Some(1), None)),
            Some(VoiceClip::Kong)
        );
        assert_eq!(
            voice_clip(&ev(EventKind::Declare, Some(0), None)),
            Some(VoiceClip::Ting)
        );
        let mut win = ev(EventKind::Win, Some(0), None);
        assert_eq!(voice_clip(&win), Some(VoiceClip::Hu));
        win.self_draw = true;
        assert_eq!(voice_clip(&win), Some(VoiceClip::Zimo));
        // 弃牌事件没带牌就不念
        assert_eq!(voice_clip(&ev(EventKind::Discard, Some(0), None)), None);
    }

    #[test]
    fn 单击手牌就是打出() {
        let t = my_turn(vec![]);
        let tile = Tile::new(3);
        assert_eq!(
            click_outcome(&t, Some(0), true, tile),
            ClickOutcome::Discard(tile)
        );
    }

    #[test]
    fn 别人的牌和没轮到自己都不响应() {
        let t = my_turn(vec![]);
        let tile = Tile::new(3);
        // 别人的手牌
        assert_eq!(click_outcome(&t, Some(2), true, tile), ClickOutcome::Ignore);
        // 牌背（不是自己的明牌）
        assert_eq!(
            click_outcome(&t, Some(0), false, tile),
            ClickOutcome::Ignore
        );
        // 不是自己回合
        let mut idle = my_turn(vec![]);
        idle.game.pending = None;
        assert_eq!(
            click_outcome(&idle, Some(0), true, tile),
            ClickOutcome::Ignore
        );
    }

    #[test]
    fn 报听模式点合法牌走报听点别的取消() {
        let mut t = my_turn(vec![Tile::new(5)]);
        t.declare_mode = true;
        assert_eq!(
            click_outcome(&t, Some(0), true, Tile::new(5)),
            ClickOutcome::Declare(Tile::new(5))
        );
        assert_eq!(
            click_outcome(&t, Some(0), true, Tile::new(9)),
            ClickOutcome::DeclareRefused(Tile::new(9))
        );
        // 没进报听模式，点同一张牌就是普通打出
        t.declare_mode = false;
        assert_eq!(
            click_outcome(&t, Some(0), true, Tile::new(5)),
            ClickOutcome::Discard(Tile::new(5))
        );
    }

    #[test]
    fn 玩家路径能打完一整局() {
        // 用界面上那套逻辑（player_discard + 能胡就胡/能报听就报听）把一局走完，
        // 证明"轮到谁"的判断不会把玩家的动作吃掉。
        let seats = seats();
        let mut game = Game::new(Rules::shanxi(), 11, seats, 0);
        game.start();

        let mut steps = 0;
        while let Some(pending) = game.pending.clone() {
            steps += 1;
            assert!(steps < 3000, "牌局卡住了");
            let seat = pending.seat();
            if seat == 0 {
                match &pending {
                    Pending::Turn { .. } => {
                        if game.can_self_win(0) {
                            game.act(0, Action::Win).unwrap();
                        } else if let Some(tile) = best_declare_tile(&game, 0) {
                            game.act(0, Action::declare(tile)).unwrap();
                        } else {
                            let tile = from_counts(&game.players[0].hand)[0];
                            player_discard(&mut game, tile).unwrap();
                        }
                    }
                    Pending::Claim { options, .. } => {
                        let action = if options.win {
                            Action::Win
                        } else {
                            Action::Pass
                        };
                        game.act(0, action).unwrap();
                    }
                }
            } else {
                let persona = Persona::for_seat(seat);
                let action = match &pending {
                    Pending::Turn { .. } => {
                        choose_turn_action(&game, seat, persona, Difficulty::Normal)
                    }
                    Pending::Claim { .. } => choose_claim(&game, seat, persona),
                };
                game.act(seat, action).unwrap();
            }
        }
        assert!(game.result.is_some(), "一局应当以胡牌或荒庄结束");
    }

    #[test]
    fn 音量默认值和开关() {
        // 语音默认满音量；音效也是 1.0 —— 素材在生成阶段已经按响度对齐过
        // （落桌比人声低 8 dB），不需要在播放时再压一档
        assert!((voice_volume() - 1.0).abs() < 1e-6);
        assert!((sfx_volume() - 1.0).abs() < 1e-6);
        // 负数当成没填，退回默认（`MJ3D_VOICE_VOL=-1` 时还是 1.0）
        let t = crate::tuning::Tuning {
            voice_vol: None,
            sfx_vol: Some(0.3),
            ..crate::tuning::Tuning::default()
        };
        assert!((t.voice_volume() - 1.0).abs() < 1e-6);
        assert!((t.sfx_volume() - 0.3).abs() < 1e-6);
    }

    #[test]
    fn 事件都该有对应的声音() {
        use majiang_core::engine::EventKind;
        use std::collections::BTreeSet;

        let kinds = [
            EventKind::Draw,
            EventKind::Discard,
            EventKind::Declare,
            EventKind::Pong,
            EventKind::Kong,
            EventKind::RobKongWindow,
            EventKind::Pass,
            EventKind::Win,
            EventKind::End,
        ];
        let mut mapped = BTreeSet::new();
        for kind in kinds {
            let event = Event {
                kind,
                seat: None,
                tile: None,
                self_draw: false,
                replacement: false,
                kong_kind: None,
                from: None,
                reason: None,
            };
            if let Some(sfx) = sfx_for(&event) {
                mapped.insert(sfx);
            }
        }
        // 每个动作都要有自己的声音：碰和杠不再跟出牌共用同一个采样
        for want in [
            Sfx::Tile,
            Sfx::Draw,
            Sfx::Pong,
            Sfx::Kong,
            Sfx::Win,
            Sfx::Ting,
        ] {
            assert!(mapped.contains(&want), "{want:?} 要响");
        }
        // 荒庄是 End + reason，单独测
        let draw_end = Event {
            kind: EventKind::End,
            seat: None,
            tile: None,
            self_draw: false,
            replacement: false,
            kong_kind: None,
            from: None,
            reason: Some("荒庄"),
        };
        assert_eq!(sfx_for(&draw_end), Some(Sfx::DeadWall));
        // 纯信息类事件（pass / 杠后窗口）不出声
        for kind in [EventKind::Pass, EventKind::RobKongWindow] {
            let e = Event {
                kind,
                seat: None,
                tile: None,
                self_draw: false,
                replacement: false,
                kong_kind: None,
                from: None,
                reason: None,
            };
            assert_eq!(sfx_for(&e), None, "{kind:?} 不该有声音");
        }
    }

    /// 每类音效都得有增益、而且听得见（不能是 0）。
    #[test]
    fn 每类音效都有音量() {
        for sfx in [
            Sfx::Tile,
            Sfx::Draw,
            Sfx::Pong,
            Sfx::Kong,
            Sfx::Shuffle,
            Sfx::Win,
            Sfx::Ting,
            Sfx::DeadWall,
        ] {
            let g = sfx_gain(sfx);
            assert!(g > 0.5 && g <= 2.0, "{sfx:?} 增益 {g} 不合理");
        }
    }

    /// 按住 `[` / `]` 调节奏：一次一档 100 ms，到 0 和 3000 ms 就顶住不动。
    #[test]
    fn 按键调节奏() {
        let seats = seats();
        let game = Game::new(Rules::shanxi(), 7, seats, 0);
        let mut t = Table::new(game, false, false);
        t.ai_base_ms = 680.0;
        assert!(nudge_pace(&mut t, false, true), "快一档应当有变化");
        assert_eq!(t.ai_base_ms, 580.0);
        assert!(t.toast.is_some(), "调完要有一行提示");

        t.ai_base_ms = 0.0;
        assert!(!nudge_pace(&mut t, false, true), "已经瞬发了，再快没意义");
        assert_eq!(t.ai_base_ms, 0.0);

        t.ai_base_ms = 2950.0;
        assert!(nudge_pace(&mut t, true, false));
        assert_eq!(t.ai_base_ms, 3000.0, "上限 3 秒，别调到卡死");
        assert!(!nudge_pace(&mut t, true, false), "到顶了不再变");
        assert!(!nudge_pace(&mut t, false, false), "没按键不动");
    }

    /// 按 `]` 一档：AI 基准真的变小、存档真的写出来（写临时文件，不碰用户配置）。
    #[test]
    fn 按键调节奏会写进存档() {
        use bevy::ecs::system::RunSystemOnce;

        let mut world = World::new();
        world.insert_resource(Time::<()>::default());
        let mut keys = ButtonInput::<KeyCode>::default();
        keys.press(KeyCode::BracketRight);
        world.insert_resource(keys);
        let tmp = std::env::temp_dir().join("majiang-3d-test-settings.conf");
        world.insert_resource(SettingsFile(Some(tmp.clone())));
        let seats = seats();
        let game = Game::new(Rules::shanxi(), 7, seats, 0);
        let mut table = Table::new(game, false, false);
        table.ai_base_ms = 680.0;
        world.insert_resource(table);

        world.run_system_once(adjust_pace).unwrap();
        assert_eq!(world.resource::<Table>().ai_base_ms, 580.0);
        let text = std::fs::read_to_string(&tmp).expect("存档该写出来");
        assert!(text.contains("ai_delay_ms=580"), "存档内容：{text}");
        assert!(
            world.resource::<Table>().toast.is_some(),
            "调完要有一行提示"
        );
        let _ = std::fs::remove_file(&tmp);
    }

    /// 玩家想很久，不该吃掉 AI 的思考时间。
    ///
    /// 用户的报障："我摸牌后等的时间久一点，接下来的 AI 会快速出牌，动画都没了，
    /// 似乎我等待的时间占用了它们的思考时间。" 这条用真的系统跑一遍：
    /// 先让玩家的回合空转 30 秒，再出牌，然后量 AI 从"轮到它"到"它动手"用了多久。
    #[test]
    fn 玩家想很久不会吃掉ai的思考时间() {
        use bevy::ecs::system::RunSystemOnce;

        let seats = seats();
        let mut game = Game::new(Rules::shanxi(), 7, seats, 0);
        game.start();
        let drawn = game.players[0].last_drawn.expect("庄家起手多一张");
        let mut table = Table::new(game, false, false); // 玩家自己打，不 autoplay
        table.ai_base_ms = 1000.0;

        let mut world = World::new();
        world.insert_resource(Time::<()>::default());
        world.insert_resource(AudioClock::default());
        world.insert_resource(table);

        // 玩家盯着手牌想了 30 秒，每 50 ms 跑一帧
        for _ in 0..600 {
            world
                .resource_mut::<Time<()>>()
                .advance_by(std::time::Duration::from_millis(50));
            world.run_system_once(ai_driver).unwrap();
        }

        // 玩家出牌
        {
            let mut t = world.resource_mut::<Table>();
            player_discard(&mut t.game, drawn).expect("打出去");
            t.dirty = true;
        }

        // 这一手算出来的等待时长，和它实际等了多久必须对得上
        let mut world = world;
        world.run_system_once(ai_driver).unwrap(); // 新的一手：起窗口
        let wait = world.resource::<Table>().ai_timer.duration().as_secs_f32();
        let before = world.resource::<Table>().game.log.len();
        let mut acted_ms = None;
        for i in 0..200 {
            world
                .resource_mut::<Time<()>>()
                .advance_by(std::time::Duration::from_millis(50));
            world.run_system_once(ai_driver).unwrap();
            if world.resource::<Table>().game.log.len() > before {
                acted_ms = Some((i + 1) * 50);
                break;
            }
        }
        let acted_ms = acted_ms.expect("AI 该动手了");
        let expected_ms = (wait * 1000.0) as u32;
        assert!(
            acted_ms + 60 >= expected_ms && acted_ms <= expected_ms + 60,
            "选手说等 {expected_ms} ms，实际 {acted_ms} ms —— 玩家的等待被算进去了"
        );
    }

    /// 一帧卡住半秒（切窗口回来、编译着色器）不该把 AI 的思考整个吃掉。
    #[test]
    fn 掉帧不会吃掉ai的思考时间() {
        use bevy::ecs::system::RunSystemOnce;

        let seats = seats();
        let mut game = Game::new(Rules::shanxi(), 7, seats, 0);
        game.start();
        let drawn = game.players[0].last_drawn.expect("庄家起手多一张");
        let mut table = Table::new(game, false, false);
        table.ai_base_ms = 1000.0;
        let mut world = World::new();
        world.insert_resource(Time::<()>::default());
        world.insert_resource(AudioClock::default());
        world.insert_resource(table);

        // 玩家出牌，AI 进入"想"的阶段
        {
            let mut t = world.resource_mut::<Table>();
            player_discard(&mut t.game, drawn).expect("打出去");
            t.dirty = true;
        }
        world.run_system_once(ai_driver).unwrap(); // 起窗口
        let before = world.resource::<Table>().game.log.len();
        // 紧接着来一帧 5 秒的卡顿（切出去再切回来）
        world
            .resource_mut::<Time<()>>()
            .advance_by(std::time::Duration::from_secs(5));
        world.run_system_once(ai_driver).unwrap();
        assert_eq!(
            world.resource::<Table>().game.log.len(),
            before,
            "一帧卡 5 秒就替 AI 把牌打了 —— 思考时间被吃掉"
        );
    }

    /// 声音也有时长：念牌念 0.5 s，下一家就不能在 0.2 s 时动手。
    #[test]
    fn 等声音念完才动手() {
        use bevy::ecs::system::RunSystemOnce;

        let seats = seats();
        let mut game = Game::new(Rules::shanxi(), 7, seats, 0);
        game.start();
        let drawn = game.players[0].last_drawn.expect("庄家起手多一张");
        let mut table = Table::new(game, false, false);
        table.ai_base_ms = 100.0; // 手很快，好看出"等声音"那一段
        let mut world = World::new();
        world.insert_resource(Time::<()>::default());
        world.insert_resource(table);
        let mut clock = AudioClock::default();
        clock.add(0.0, 0.5); // 有人正在念牌，念到 0.5 s
        world.insert_resource(clock);

        {
            let mut t = world.resource_mut::<Table>();
            player_discard(&mut t.game, drawn).expect("打出去");
            t.dirty = true;
        }
        world.run_system_once(ai_driver).unwrap();
        let wait = world.resource::<Table>().ai_timer.duration().as_secs_f32();
        assert!(wait >= 0.5, "念牌要 0.5 s，AI 却只打算等 {wait:.2} s");
    }

    /// 延迟队列：到点才交出来，没到点的留在队里。
    #[test]
    fn 延迟音效到点才响() {
        let mut q = DelayedSfx::default();
        q.due.push(DueSound {
            at: 1.0,
            sfx: Some(Sfx::Draw),
            seat: Some(1),
            take: 0,
            speed: 1.0,
            volume: 1.0,
            voice: None,
        });
        q.due.push(DueSound {
            at: 2.0,
            sfx: Some(Sfx::Draw),
            seat: Some(2),
            take: 1,
            speed: 1.0,
            volume: 1.0,
            voice: None,
        });
        assert!(q.take_due(0.9).is_empty(), "还没到点");
        assert_eq!(q.take_due(1.5).len(), 1, "1.0 那条该响了");
        assert_eq!(q.due.len(), 1, "2.0 那条还得等着");
        assert_eq!(q.take_due(2.1).len(), 1);
        assert!(q.due.is_empty());
    }

    /// take 轮换必须落在范围内，而且不该总是同一个（否则"多变体"是假的）。
    #[test]
    fn take_轮换不越界也不总是同一个() {
        let n = 8;
        let picked: Vec<usize> = (1..=40).map(|s| take_index(s, n)).collect();
        assert!(picked.iter().all(|&i| i < n), "越界：{picked:?}");
        let distinct: std::collections::BTreeSet<_> = picked.iter().collect();
        assert!(
            distinct.len() >= 4,
            "40 次只挑到 {} 个 take",
            distinct.len()
        );
        assert_eq!(take_index(5, 1), 0, "只有一个 take 时永远用它");
        // 音高抖动在 ±3% 内，且不是一个常数
        let speeds: Vec<f32> = (1..=7).map(take_speed).collect();
        assert!(speeds.iter().all(|s| (0.968..=1.032).contains(s)));
        assert!(speeds.iter().any(|&s| (s - speeds[0]).abs() > 1e-3));
    }

    /// 座位方向：自己最响、对面最远；洗牌在桌心（没有座位）。
    #[test]
    fn 座位有远近() {
        assert_eq!(seat_gain(Some(0)), 1.0);
        assert_eq!(seat_gain(Some(1)), seat_gain(Some(3)), "左右对称");
        assert!(seat_gain(Some(2)) < seat_gain(Some(1)), "对面比左右轻");
        assert_eq!(sound_at(None).x, 0.0);
        assert_eq!(sound_at(None).z, 0.0);
    }

    /// 报听之后手牌锁死：这一步驱动会自己打刚摸的那张，点牌不该有反应，
    /// 也不该弹一句"报听之后只能打 X"烦人。
    #[test]
    fn 报听之后点牌不响应() {
        let mut game = Game::new(Rules::shanxi(), 7, crate::play::seats(), 0);
        game.start();
        game.players[0].declared = true;
        let drawn = game.players[0].last_drawn.expect("庄家起手多摸一张");
        game.pending = Some(Pending::Turn {
            seat: 0,
            drawn: Some(drawn),
            after_pong: false,
            after_kong: false,
            options: game.turn_options(0),
        });
        let t = Table::new(game, false, false);
        assert_eq!(
            t.game.pending.as_ref().and_then(|p| p.forced()),
            Some(drawn)
        );
        let tile = drawn;
        assert_eq!(click_outcome(&t, Some(0), true, tile), ClickOutcome::Ignore);
        // 按钮栏也空着：没有可点的
        assert!(crate::ui::buttons_for(&t).is_empty());
    }

    #[test]
    fn 没轮到自己就打不出牌() {
        let seats = vec![SeatSpec::new(SEAT_NAMES[0], true)];
        let mut game = Game::new(Rules::shanxi(), 3, seats, 0);
        // 直接打牌：pending 为空，应当被拦下
        let tile = Tile::new(0);
        assert!(player_discard(&mut game, tile).is_err());
    }

    #[test]
    fn 射线正对牌面能命中() {
        let tf = tile_at(Vec3::new(0.0, 0.0, 0.0), 0.0);
        // 从牌面正前方 10 cm 往 -z 打
        let ray = Ray3d::new(Vec3::new(0.0, 0.0, 0.1), Dir3::NEG_Z);
        assert!(ray_hits_tile(&ray, &tf).is_some());
    }

    #[test]
    fn 偏出命中盒就落空() {
        let tf = tile_at(Vec3::ZERO, 0.0);
        let half = TILE_W / 2.0;
        // 偏出牌宽一大截：打不到
        let ray = Ray3d::new(Vec3::new(half + 0.02, 0.0, 0.1), Dir3::NEG_Z);
        assert!(ray_hits_tile(&ray, &tf).is_none());
        // 稍微往里一点还在盒里
        let ray = Ray3d::new(Vec3::new(half - 0.001, 0.0, 0.1), Dir3::NEG_Z);
        assert!(ray_hits_tile(&ray, &tf).is_some());
    }

    #[test]
    fn 命中盒比模型大_1_5_mm() {
        let tf = tile_at(Vec3::ZERO, 0.0);
        let edge = TILE_W / 2.0 + 0.0015;
        // 刚好在余量里：还能点到
        let ray = Ray3d::new(Vec3::new(edge - 0.0005, 0.0, 0.1), Dir3::NEG_Z);
        assert!(ray_hits_tile(&ray, &tf).is_some());
        // 再往外 0.5 mm：落空
        let ray = Ray3d::new(Vec3::new(edge + 0.0005, 0.0, 0.1), Dir3::NEG_Z);
        assert!(ray_hits_tile(&ray, &tf).is_none());
    }

    #[test]
    fn 背后打过来也要能命中() {
        let tf = tile_at(Vec3::ZERO, 0.0);
        let ray = Ray3d::new(Vec3::new(0.0, 0.0, -0.1), Dir3::Z);
        assert!(ray_hits_tile(&ray, &tf).is_some());
    }

    #[test]
    fn 转过的牌按本地坐标判() {
        // 牌绕 y 转 90°：本地 z 指向世界 x。从世界 +x 方向打才命中正中间
        let tf = tile_at(Vec3::ZERO, 90.0);
        let ray = Ray3d::new(Vec3::new(0.1, 0.0, 0.0), Dir3::NEG_X);
        assert!(ray_hits_tile(&ray, &tf).is_some());
        // 从世界 +z 方向打，是牌的窄边（半厚 + 命中余量），稍微偏一点就落空
        let ray = Ray3d::new(Vec3::new(TILE_T / 2.0 + 0.002, 0.0, 0.1), Dir3::NEG_Z);
        assert!(ray_hits_tile(&ray, &tf).is_none());
    }
}
