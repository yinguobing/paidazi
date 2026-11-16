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
use std::collections::{HashMap, VecDeque};

use majiang_ai::{Difficulty, Persona, choose_claim, choose_turn_action};
use majiang_core::engine::{Action, Event, EventKind, Game, Pending, Phase, RoundResult, SeatSpec};
use majiang_core::hand::evaluate_discard;
use majiang_core::meld::MeldKind;
use majiang_core::rules::Rules;
use majiang_core::tile::{Tile, from_counts};

use crate::deal::{self, DealPlan};
use crate::scene::{self, TILE_H, TILE_T, TILE_W, TileAssets, TileView, spawn_tile};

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
    let base = std::env::var("MJ3D_SEED")
        .ok()
        .and_then(|v| v.trim().parse::<u32>().ok())
        .unwrap_or_else(|| {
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
    let key = std::env::var("MJ3D_RULE").unwrap_or_else(|_| "shanxi".into());
    let mut rules = Rules::preset(&key).unwrap_or_else(|| {
        warn!("未知规则 {key}，用山西");
        Rules::shanxi()
    });
    // 圈风刻：旧 JS 引擎没有风的概念，所以预设里这一项是 0；
    // 这桌玩圈风，把它打开（`MJ3D_CIRCLE_WIND=0` 可以关掉对照）。
    rules.fan.circle_wind = std::env::var("MJ3D_CIRCLE_WIND")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(2);
    rules
}

/// AI 想多久。默认 0.45 s（像在思考），验收脚本用 MJ3D_AI_DELAY_MS 拉到 0。
fn ai_delay_secs() -> f32 {
    std::env::var("MJ3D_AI_DELAY_MS")
        .ok()
        .and_then(|v| v.parse::<f32>().ok())
        .map(|ms| ms / 1000.0)
        .unwrap_or(0.45)
}

/// 整个牌局 + 交互状态。
#[derive(Resource)]
pub struct Table {
    pub game: Game,
    /// 鼠标悬停的牌（实体）
    pub hover: Option<Entity>,
    /// 报听模式：先按「报听」，下一次点牌就是用这张报听，而不是直接打出
    pub declare_mode: bool,
    /// 第几局（从 0 数；连庄也要 +1，它只用来换种子和写"第 N 局"）
    pub round_no: u32,
    /// 现在打的是哪一圈：0=东 1=南 2=西 3=北（只影响算番，圈风刻）
    pub circle: usize,
    /// 本圈已经坐完几个庄位（0..=3）。连庄不推进。
    pub zhuang_done: usize,
    /// 一将（四圈）打完了：结算面板只显示总分，按钮换成"再来一将"
    pub match_over: bool,
    /// 四家的累计分（跨局）
    pub carry: [i32; 4],
    /// 引擎状态变了，需要重建桌上的牌
    pub dirty: bool,
    pub ai_timer: Timer,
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
    /// 现在不能接受输入（发牌动画中，或加载界面还扣着）。
    pub fn dealing(&self) -> bool {
        self.hold || self.deal_busy.is_some()
    }

    /// 加载界面撤了，可以开始打了。
    pub fn release(&mut self) {
        self.hold = false;
    }
}

/// 四个音效的句柄。素材由 `tools/gen-sfx.mjs` 合成，见 assets/sfx。
#[derive(Resource, Clone)]
pub struct SoundBank {
    pub tile: Handle<AudioSource>,
    pub draw: Handle<AudioSource>,
    pub shuffle: Handle<AudioSource>,
    pub win: Handle<AudioSource>,
}

impl SoundBank {
    /// 四个音效的句柄，加载界面数进度用。
    pub fn handles(&self) -> [&Handle<AudioSource>; 4] {
        [&self.tile, &self.draw, &self.shuffle, &self.win]
    }
}

/// 念牌音：每个座位一个音色（JS 版是服务端 TTS，这里用离线烘好的 39 条音频）。
#[derive(Resource)]
pub struct VoiceBank {
    seats: Vec<SeatVoice>,
}

struct SeatVoice {
    /// 34 张牌的念牌音（t00..t33）
    tiles: Vec<Handle<AudioSource>>,
    pong: Handle<AudioSource>,
    kong: Handle<AudioSource>,
    hu: Handle<AudioSource>,
    zimo: Handle<AudioSource>,
    ting: Handle<AudioSource>,
}

/// 四个座位用的音色（素材来自 JS 仓库 `web/player-voices/`，由 Qwen3-TTS 离线生成）
const VOICE_IDS: [&str; 4] = ["vivian", "serena", "dylan", "eric"];

impl VoiceBank {
    pub fn load(asset_server: &AssetServer) -> Self {
        let seats = VOICE_IDS
            .iter()
            .map(|voice| SeatVoice {
                tiles: (0..34)
                    .map(|i| asset_server.load(format!("voice/{voice}/t{i:02}.ogg")))
                    .collect(),
                pong: asset_server.load(format!("voice/{voice}/pong.ogg")),
                kong: asset_server.load(format!("voice/{voice}/kong.ogg")),
                hu: asset_server.load(format!("voice/{voice}/hu.ogg")),
                zimo: asset_server.load(format!("voice/{voice}/zimo.ogg")),
                ting: asset_server.load(format!("voice/{voice}/ting.ogg")),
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
            let mut all: Vec<&Handle<AudioSource>> = seat.tiles.iter().collect();
            all.extend([&seat.pong, &seat.kong, &seat.hu, &seat.zimo, &seat.ting]);
            total += all.len();
            done += all
                .iter()
                .filter(|h| server.is_loaded_with_dependencies(**h))
                .count();
        }
        (done, total)
    }

    /// 某个事件该谁说哪句。
    fn clip_for(&self, event: &Event) -> Option<&Handle<AudioSource>> {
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

    let seats = vec![
        SeatSpec::new("你", true),
        SeatSpec::new("老炮", false),
        SeatSpec::new("苏苏", false),
        SeatSpec::new("老陈", false),
    ];
    let rules = rules_from_env();
    let seed = shuffle_seed(0);
    info!("开局 · 洗牌种子 {seed}（MJ3D_SEED={seed} 可复现这一副牌）");
    // 第一局的庄家。`MJ3D_DEALER=2` 可以直接坐对面开牌（验收牌墙从庄家那段起）
    let dealer = std::env::var("MJ3D_DEALER")
        .ok()
        .and_then(|v| v.trim().parse::<usize>().ok())
        .unwrap_or(0)
        % 4;
    let mut game = Game::new(rules, seed, seats, dealer);
    // 一将从东圈开始；`MJ3D_CIRCLE=1` 可以直接从南圈开打（验收圈风刻/圈的字）
    game.circle = std::env::var("MJ3D_CIRCLE")
        .ok()
        .and_then(|v| v.parse::<usize>().ok())
        .unwrap_or(0)
        .min(3);
    // 发牌计划要在 start() 之前算 —— 发完牌牌墙就短了
    let deal = DealPlan::for_game(&game);
    game.start();
    if std::env::var("MJ3D_KONG_AT_START").is_ok() {
        kong_at_start(&mut game);
    }
    let game_circle = game.circle;

    commands.insert_resource(Table {
        game,
        hover: None,
        declare_mode: false,
        round_no: 0,
        circle: game_circle,
        zhuang_done: 0,
        match_over: false,
        carry: [0; 4],
        dirty: true,
        ai_timer: Timer::from_seconds(ai_delay_secs(), TimerMode::Once),
        autoplay: std::env::var("MJ3D_AUTOPLAY").is_ok(),
        result_logged: false,
        shuffle_pending: true,
        // 发牌动画不在这儿挂：开局那一秒 3D 还可能画不出来（黑屏），
        // 由加载界面（boot）等到画面真的出来之后再 begin_deal
        deal_busy: None,
        deal: None,
        hold: true,
    });
    deal
}

/// 开局发牌动画要不要演。`MJ3D_NO_DEAL=1` 关掉：开局立刻就能打（调别的东西时省时间）。
fn deal_animation_on() -> bool {
    std::env::var("MJ3D_NO_DEAL").is_err()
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

/// 牌墙两个口子各取走多少张：`(队头, 队尾)`。
///
/// 牌墙是一条线（`Game::wall` 是队列）：发牌、摸牌一律 `pop_front`，
/// 只有杠后补张是从队尾取（`replacement` 的那些 Draw 事件）。
fn wall_eaten(game: &Game) -> (usize, usize) {
    let from_back = game
        .log
        .iter()
        .filter(|e| e.kind == EventKind::Draw && e.replacement)
        .count();
    (
        scene::WALL_TOTAL.saturating_sub(game.wall.len() + from_back),
        from_back,
    )
}

/// 牌墙从队头已经取走多少张。
fn wall_front_eaten(game: &Game) -> usize {
    wall_eaten(game).0
}

/// 这次摸的那张是队尾补来的吗？是的话它是队尾第几张（从 0 起）。
fn back_draw_k(game: &Game) -> Option<usize> {
    let last = game.log.iter().rev().find(|e| e.kind == EventKind::Draw)?;
    if !last.replacement {
        return None;
    }
    let k = game
        .log
        .iter()
        .filter(|e| e.kind == EventKind::Draw && e.replacement)
        .count();
    k.checked_sub(1)
}

/// 手牌上的标记：只用来认出"重建之前这排手牌摆在哪"，摸打时好让它们滑过去。
///
/// 弃牌、副露、牌墙都**不**打这个标记 —— 它们各有各的动画，不能跟手牌混在一起。
#[derive(Component)]
pub struct InHand;

/// 摸进来那张的入场：从目标格**上方**偏右一点跳下来。
///
/// 原来是从画面下方升上来（offset.y = -0.24），牌是从手牌行底边"顶"出来的，
/// 而且插回牌序时还得横着从别的牌身上滑过去。用户要的轨迹：从上面跳进那个空位。
pub fn hand_entry_offset() -> Vec3 {
    Vec3::new(0.055, 0.16, 0.0)
}

/// 入场再拱一下，像个"落下来"的动作（不拱就是直直地掉下来）。
pub const HAND_ENTRY_ARC: f32 = 0.04;

/// 手牌换位置（整排让位/重新排序）滑多久。`MJ3D_SLIDE_MS` 可以现场调。
///
/// 0.14 s 试过，用户反馈"还是一下就进去了" —— 短距离 + 缓出曲线，第一帧就冲掉大半。
/// 现在 0.26 s、两头慢的 smoothstep，眼睛能跟上。
pub const HAND_SLIDE: f32 = 0.26;

fn slide_dur() -> f32 {
    std::env::var("MJ3D_SLIDE_MS")
        .ok()
        .and_then(|v| v.parse::<f32>().ok())
        .map(|ms| ms / 1000.0)
        .unwrap_or(HAND_SLIDE)
        * anim_scale()
}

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

/// 挪位置该抬多高：横着跨过的牌越多，抬得越高。
///
/// 整排让位只挪半张（`offset.x` ≈ 半个牌距）→ 不抬，贴着牌列挪；
/// 插回牌序要跨过好几张 → 抬过牌顶（`TILE_H`）再落下，别从别的牌身上压过去。
fn slide_arc(offset: Vec3) -> f32 {
    let crossed = (offset.x.abs() - scene::TILE_PITCH * 0.5).max(0.0);
    (crossed * 0.55).clamp(0.0, scene::TILE_H * 1.05)
}

/// 从"上一手的位置表"里认领这张牌的位置。
///
/// 同一种牌的四张长得一模一样，所以只按牌面认：认到的就从表里删掉，
/// 手里有两张三万就删两张（顺序无所谓，位置本来就是一样的两格）。
fn take_prev(prev: &mut Vec<(Tile, Vec3)>, tile: Tile) -> Option<Vec3> {
    let at = prev.iter().position(|(t, _)| *t == tile)?;
    Some(prev.remove(at).1)
}

/// 手牌挪位置：从 `from` 滑回静止位（目标就是 `TileView::base`）。
///
/// 位置没变就不挂 —— 否则每次重建整排都会"动一下"。
fn slide_to(from: Vec3, to: Vec3) -> Option<Slide> {
    let offset = from - to;
    (offset.length() > 1e-4).then(|| Slide {
        from,
        arc: slide_arc(offset),
        dur: slide_dur(),
        elapsed: 0.0,
    })
}

/// 引擎状态一变就把桌上的牌重摆一遍。
///
/// 136 张牌重建一次只要几毫秒，M6 阶段这样最省事、也最不容易出现"屏幕和引擎不一致"。
/// M7 会换成事件驱动的增量更新（留给动画的余地）。
#[allow(clippy::too_many_arguments)]
pub fn sync_scene(
    mut commands: Commands,
    mut table: ResMut<Table>,
    assets: Res<TileAssets>,
    _camera: Option<Res<scene::MainCameraEntity>>,
    existing: Query<(Entity, &TileView, &Transform, Option<&InHand>), With<TileView>>,
    // 玩家摸牌第一段（世界上飞过去）演过没有：`(日志长度, 牌)`
    mut ghost_seen: Local<Option<(usize, Tile)>>,
    // 上一帧是哪一局：换局时整排牌都换了，别拿上一局的座位位置硬滑
    mut last_round: Local<Option<u32>>,
    // 上一帧看到的副露：用来认出"这一组是刚摆出来的"
    mut meld_seen: Local<MeldSnapshot>,
    // 只在 MJ3D_TRACE 时用：把动画是第几帧开始的打出来，好知道该截第几帧
    frames: Option<Res<crate::FpsMeter>>,
) {
    let frame_no = frames.as_ref().map(|f| f.total_frames()).unwrap_or(0);
    if !table.dirty {
        return;
    }
    table.dirty = false;
    // 开局发牌的计划只演一次（重建时取走；之后普通摸牌走 is_drawn 那条路）
    let deal = table.deal.take();
    let round_no = table.round_no;
    let new_round = *last_round != Some(round_no);
    *last_round = Some(round_no);

    // 手牌上一手摆在哪。重建是"全拆重摆"，不记这个的话摸打时整排牌会跳半张
    // （用户报的："摸牌瞬间和出牌瞬间，牌的位置会跳变，得重新定位"）。
    // 记的是 **Transform 当前值**而不是目标值：上一段滑动还没走完就接着滑，能接上。
    let mut prev_hand: [Vec<(Tile, Vec3)>; 4] = Default::default();
    for (_, view, transform, in_hand) in &existing {
        if in_hand.is_some()
            && let Some(seat) = view.seat
        {
            prev_hand[seat].push((view.tile, transform.translation));
        }
    }

    for (entity, ..) in &existing {
        commands.entity(entity).despawn();
    }

    let game = &table.game;
    let mut spawned = 0usize;
    // 这一轮重建里有多少张手牌是"滑过去"的（MJ3D_TRACE 验收用，按座位记）
    let mut slides = [0usize; 4];
    // 一局结束时胡的那张牌要抬起来跳：自己在手牌层，别家在摊开的那一行
    let win = match &game.result {
        Some(RoundResult::Win(w)) => Some(w),
        _ => None,
    };
    let mut winning_left = win.map(|w| (w.seat, w.tile));

    // 发牌队列：每家每种牌按发牌顺序排队，摆牌时一张一张取出来对时间。
    // 用队列而不是"第几张牌摆第几格"，是因为手牌按牌面排过序、庄家那张还被挪到了最后。
    let mut deal_queue: [HashMap<usize, VecDeque<(f32, usize)>>; 4] =
        std::array::from_fn(|_| HashMap::new());
    if let Some(plan) = &deal {
        for step in &plan.steps {
            deal_queue[step.seat]
                .entry(step.tile.id())
                .or_default()
                .push_back((step.delay, step.source_index));
        }
    }
    // 发牌动画期间，庄家多摸的那张也算"发出来的"，不走普通摸牌那条
    let deal_active = deal.is_some();

    // 手牌
    for (seat, p) in game.players.iter().enumerate() {
        let mut tiles = from_counts(&p.hand);
        // 手牌层：正交相机单独一层，不跟桌面同一套透视（MJ3D_HAND_LAYER=1）
        // 默认开；MJ3D_HAND_LAYER=0 可退回"手牌跟桌面同一套透视"
        let hand_layer = seat == 0
            && std::env::var("MJ3D_HAND_LAYER")
                .map(|v| v != "0")
                .unwrap_or(true);
        // 刚摸进来的那张：从手牌里抽出来，隔一条缝放到最右边（欢乐麻将的排法）。
        // 不再靠"抬高 3 mm"标记 —— 抬高这个动作只留给报听候选。
        let drawn_here = match &game.pending {
            Some(Pending::Turn { seat: s, drawn, .. }) if *s == seat => *drawn,
            _ => None,
        };
        let drawn = drawn_here.filter(|_| seat == 0);
        let drawn = drawn.filter(|t| tiles.contains(t)).and_then(|t| {
            let pos = tiles.iter().position(|x| *x == t)?;
            Some(tiles.remove(pos))
        });
        if let Some(t) = drawn {
            tiles.push(t);
        }
        let count = tiles.len();
        for (i, tile) in tiles.into_iter().enumerate() {
            spawned += 1;
            let pose = if hand_layer {
                let gap = if drawn.is_some() {
                    scene::HAND_DRAWN_GAP
                } else {
                    0.0
                };
                scene::hand_overlay_pose(i, count, gap)
            } else {
                scene::hand_pose(seat, i, count)
            };
            let layer = if hand_layer { 1 } else { 0 };
            // 一局结束要摊牌：别家那手也把牌面贴上（现在是立着、背对我们，
            // 直到倒下那一刻才翻出来）
            let reveal = game.phase == Phase::Ended && seat != 0;
            let entity = spawn_tile(
                &mut commands,
                &assets,
                tile,
                pose,
                seat == 0 || reveal,
                Some(seat),
                layer,
            );
            commands.entity(entity).insert(InHand);
            if reveal {
                // 一张接一张倒下，像真牌桌上把牌一推
                commands.entity(entity).insert(Fall {
                    delay: 0.18 + 0.02 * i as f32 * anim_scale(),
                    dur: 0.30 * anim_scale(),
                    elapsed: 0.0,
                });
            }
            // 摸牌 / 发牌是同一条路：都是"这张牌从牌墙里的某一格，飞到我手里"。
            // 摸牌一次飞一张（牌墙里刚被取走的那一格），发牌就是一批错开、连着飞。
            let is_drawn = if hand_layer {
                drawn.is_some() && i + 1 == count
            } else {
                Some(tile) == drawn_here
            };
            let deal_step = deal_queue[seat]
                .get_mut(&tile.id())
                .and_then(|q| q.pop_front());
            let (src, delay) = if is_drawn && !deal_active {
                // 四家摸的是同一格：牌墙里刚被取走的那一张。
                // 同一张牌只演一次 —— 场景重建时别再飞一遍。
                let key = (game.log.len(), tile);
                if *ghost_seen == Some(key) {
                    (None, 0.0)
                } else {
                    *ghost_seen = Some(key);
                    let eaten = wall_front_eaten(game);
                    // 杠后补张从队尾飞，普通摸牌从队头那一格飞
                    let src = match back_draw_k(game) {
                        Some(k) => Some(scene::wall_back_taken(k)),
                        None => eaten.checked_sub(1),
                    };
                    (src.and_then(|i| scene::wall_slot(i, game.dealer)), 0.0)
                }
            } else if let Some((delay, index)) = deal_step {
                (scene::wall_slot(index, game.dealer), delay * anim_scale())
            } else {
                (None, 0.0)
            };
            if winning_left == Some((seat, tile)) {
                winning_left = None;
                commands.entity(entity).insert(Highlight { elapsed: 0.0 });
            }
            if let Some(src) = src {
                fly_to_hand(
                    &mut commands,
                    &assets,
                    entity,
                    i,
                    count,
                    src,
                    &pose,
                    hand_layer,
                    delay,
                );
            } else if !deal_active && !new_round && game.phase != Phase::Ended {
                // 这张牌上一手就在手里，只是位置变了（摸牌整排让位、打牌后重新排）
                // → 从上一处滑过来。从牌墙飞进来的那张走上面那条路，不在这儿再滑一次。
                if let Some(from) = take_prev(&mut prev_hand[seat], tile)
                    && let Some(appear) = slide_to(from, pose.translation)
                {
                    slides[seat] += 1;
                    commands.entity(entity).insert(appear);
                }
            }
        }
    }

    // 副露：每家躺平在自己手牌前面
    for (seat, p) in game.players.iter().enumerate() {
        let mut leading = 0usize;
        // 这一组是不是刚摆出来的（碰/杠）：新的一组整组飞过来，补杠只飞多出来的那张
        let flights = plan_meld_flights(&mut meld_seen, round_no, seat, p, game);
        for (mi, meld) in p.melds.iter().enumerate() {
            let tiles = meld.kind.visible_tiles() as usize;
            for k in 0..tiles {
                let pose = scene::meld_pose(seat, leading, k, tiles);
                let entity =
                    spawn_tile(&mut commands, &assets, meld.tile, pose, true, Some(seat), 0);
                // 副露的牌不能点：点上去会把手里的同名牌打出去
                commands.entity(entity).insert(MeldTile);
                let from = flights
                    .get(mi)
                    .and_then(|f| f.as_ref())
                    .and_then(|f| f.from.get(k))
                    .copied()
                    .flatten();
                if let Some(from) = from {
                    if std::env::var("MJ3D_TRACE").is_ok() {
                        info!(
                            "副露动画 帧{frame_no} 座位{seat} 第{mi}组 第{k}张 {:?} → {:?}",
                            from, pose.translation
                        );
                    }
                    commands.entity(entity).insert(Appear {
                        offset: from - pose.translation,
                        from_rot: None,
                        arc: 0.0,
                        delay: k as f32 * 0.02 * anim_scale(),
                        dur: 0.22 * anim_scale(),
                        elapsed: 0.0,
                    });
                }
            }
            leading += tiles + 1;
        }
    }

    // 弃牌
    for (seat, p) in game.players.iter().enumerate() {
        for (i, tile) in p.discards.iter().enumerate() {
            let mut pose = scene::discard_pose(seat, i);
            // 最后一张打出的牌抬 6 mm，一眼能看出"刚才打的是哪张"
            let is_last = i + 1 == p.discards.len()
                && game.last_discard.map(|(s, t)| s == seat && t == *tile) == Some(true);
            if is_last {
                pose.translation.y += 0.006;
            }
            let entity = spawn_tile(&mut commands, &assets, *tile, pose, true, Some(seat), 0);
            if is_last {
                commands.entity(entity).insert((
                    Drop {
                        elapsed: 0.0,
                        height: 0.045,
                    },
                    // 从打牌那家的**右手侧**滑过来 —— 人手在右边，牌是从右边出手的
                    Appear {
                        offset: scene::seat_right(seat) * 0.20
                            + scene::seat_facing(seat) * Vec3::new(0.0, 0.05, 0.10),
                        from_rot: None,
                        arc: 0.0,
                        delay: 0.0,
                        dur: 0.22 * anim_scale(),
                        elapsed: 0.0,
                    },
                ));
            }
        }
    }

    if std::env::var("MJ3D_TRACE").is_ok() && slides.iter().any(|n| *n > 0) {
        info!(
            "手牌滑动 你{} 老炮{} 苏苏{} 老陈{} 张",
            slides[0], slides[1], slides[2], slides[3]
        );
    }

    // 牌墙
    let wall: Vec<Tile> = game.wall.iter().copied().collect();
    if std::env::var("MJ3D_TRACE").is_ok() {
        info!(
            "rebuild: 手牌{spawned} 墙{} 阶段{:?} pending={:?}",
            wall.len(),
            game.phase,
            game.pending.as_ref().map(|p| (p.kind_str(), p.seat()))
        );
    }
    // 两张一墩，围着桌心一圈。位置只跟"整副牌里第几张"有关：
    // 已经被取走的格子就空着（那就是取牌的位置），所以牌墙是一列一列空下去的。
    //
    // 队头（发牌、摸牌）和队尾（杠后补张）都在拆墩，两边都得"先上层后下层"，
    // 所以这里不能拿"队头取走的张数"直接当偏移 —— 队尾补走的那些格子得单独算掉，
    // 否则墙尾会漂着一张上层牌（`scene::wall_survivors` 负责这件事）。
    let (eaten, from_back) = wall_eaten(game);
    let slots = scene::wall_survivors(eaten, from_back);
    if std::env::var("MJ3D_TRACE").is_ok() {
        // 四段各剩多少张：验收"从庄家那段起、顺时针一列一列取"
        let mut sides = [0usize; 4];
        for slot in &slots {
            if let Some(t) = scene::wall_slot(*slot, game.dealer) {
                let p = t.translation;
                // 按"哪条坐标离桌心更远"判段：角落的牌两条坐标都大，不能只看一条
                let side = if p.z.abs() > p.x.abs() {
                    if p.z > 0.0 { 0 } else { 2 }
                } else if p.x > 0.0 {
                    1
                } else {
                    3
                };
                sides[side] += 1;
            }
        }
        info!(
            "牌墙分段 近{} 右{} 对{} 左{}（庄家 {}）",
            sides[0], sides[1], sides[2], sides[3], game.dealer
        );
        let dealer = game.dealer;
        let first = slots
            .first()
            .and_then(|s| scene::wall_slot(*s, dealer))
            .map(|t| t.translation);
        let last = slots
            .last()
            .and_then(|s| scene::wall_slot(*s, dealer))
            .map(|t| t.translation);
        info!(
            "墙 {} 张，队头取走 {eaten} 队尾补走 {from_back}，首 {:?} 末 {last:?}",
            wall.len(),
            first
        );
    }
    for (idx, tile) in wall.iter().enumerate() {
        let Some(pose) = slots
            .get(idx)
            .and_then(|slot| scene::wall_slot(*slot, game.dealer))
        else {
            break;
        };
        spawn_tile(&mut commands, &assets, *tile, pose, false, None, 0);
    }

    // 发牌期间，被取走的那几张**还躺在牌墙上** —— 它们要等自己那一手才消失。
    //
    // 不然会看到："牌墙已经摆成发完牌的样子，牌却从空位里长出来飞走"。
    // 加上这 53 张，发牌时牌墙就是完整的一圈，随着取牌点一张张变少，
    // 最后自然收在发完牌的样子，不需要额外重建。
    if let Some(plan) = &deal {
        for step in &plan.steps {
            if step.source_index >= scene::WALL_TOTAL {
                continue;
            }
            let Some(pose) = scene::wall_slot(step.source_index, game.dealer) else {
                continue;
            };
            let entity = spawn_tile(&mut commands, &assets, step.tile, pose, false, None, 0);
            commands.entity(entity).insert(WallTaken {
                // 比飞行体早 10 ms 撤：同位置两张牌叠着会闪
                at: (step.delay * anim_scale() - 0.01).max(0.0),
                elapsed: 0.0,
            });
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
            mat.base_color = nameplate_tint(seat == dealer, glow[seat], breathe);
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
pub fn nameplate_tint(is_dealer: bool, active: f32, breathe: f32) -> Color {
    let t = (active * breathe).clamp(0.0, 1.0);
    let base = Color::srgba(0.90, 0.88, 0.80, 0.60);
    let dealer = Color::srgba(0.98, 0.84, 0.52, 0.80);
    let lit = Color::srgba(1.0, 0.97, 0.88, 0.95);
    let from = if is_dealer { dealer } else { base };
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
    if table.game.phase != Phase::Ended || *celebrated == Some(table.round_no) {
        return;
    }
    *celebrated = Some(table.round_no);
    if !matches!(table.game.result, Some(RoundResult::Win(_))) {
        return;
    }
    if std::env::var("MJ3D_TRACE").is_ok() {
        // 帧号给人截图用：烟花只放一两秒，得知道该截第几帧
        let frame = frames.as_ref().map(|f| f.total_frames()).unwrap_or(0);
        info!("庆祝开始 帧{frame}");
    }
    // 固定种子的伪随机：同一局放出来的烟花一样，方便截图复现
    let mut seed = 0x9E37_79B9u32 ^ table.round_no.wrapping_mul(2_654_435_761);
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

/// 上一帧看到的副露（每家一组 `(类, 牌)`），用来认出"刚摆出来的那一组"。
///
/// 认"新出来的"而不是盯事件流，是因为补杠不新增一组、只把碰改成杠 ——
/// 比事件流多一条特判，直接对快照更省事。
#[derive(Default)]
pub struct MeldSnapshot {
    round: u32,
    seats: [Vec<(MeldKind, Tile)>; 4],
}

/// 一组副露的入场：每张牌的出发点，`None` 表示这张早就摆在那儿了、别动。
struct MeldFlight {
    from: Vec<Option<Vec3>>,
}

/// 算出每家每组副露要不要演、从哪儿飞。顺手把快照更新到当前状态。
fn plan_meld_flights(
    seen: &mut MeldSnapshot,
    round: u32,
    seat: usize,
    player: &majiang_core::engine::Player,
    game: &Game,
) -> Vec<Option<MeldFlight>> {
    if seen.round != round {
        *seen = MeldSnapshot {
            round,
            seats: Default::default(),
        };
    }
    let before = std::mem::take(&mut seen.seats[seat]);
    let mut out = Vec::with_capacity(player.melds.len());
    for (mi, meld) in player.melds.iter().enumerate() {
        let tiles = meld.kind.visible_tiles() as usize;
        let prev = before.get(mi).copied();
        let mut from = vec![None; tiles];
        if prev == Some((meld.kind, meld.tile)) {
            // 还是原来那一组
            out.push(None);
            continue;
        }
        // 补杠：那一组本来就是碰，只多补进来一张。别的都是整组新摆出来的。
        let extension = meld.kind == MeldKind::Added;
        let first = if extension { tiles - 1 } else { 0 };
        for (k, slot) in from.iter_mut().enumerate().skip(first) {
            *slot = Some(
                if k == 0 && matches!(meld.kind, MeldKind::Pong | MeldKind::Kong) {
                    // 碰/明杠的头一张是别人打出来的：从那张弃牌还在桌上时的位置飞过来。
                    // 引擎已经把这张从弃牌堆里拿走了，所以"它当时在第几格"就是这个长度。
                    let discarder = &game.players[meld.from];
                    scene::discard_pose(meld.from, discarder.discards.len()).translation
                } else {
                    // 剩下的从自己手牌那儿飞过来：手心抬高一截，牌是"从手里按到桌上"的
                    let spread = (k as f32 - (tiles as f32 - 1.0) / 2.0) * 0.05;
                    scene::hand_region(seat, spread) + Vec3::Y * 0.05
                },
            );
        }
        out.push(Some(MeldFlight { from }));
    }
    seen.seats[seat] = player.melds.iter().map(|m| (m.kind, m.tile)).collect();
    out
}

/// 念牌音的音量。默认 1.0 —— 音频本身已经归一化到 -18 dB（见
/// `tools/normalize-voice.sh`），再乘一个小于 1 的系数就听不清了。
/// `MJ3D_VOICE_VOL=0.7` 可以现场调。
fn voice_volume() -> f32 {
    env_volume("MJ3D_VOICE_VOL", 1.0)
}

/// 牌碰撞音效的音量。比念牌低一档，别把报牌盖掉。
fn sfx_volume() -> f32 {
    env_volume("MJ3D_SFX_VOL", 0.8)
}

fn env_volume(key: &str, default: f32) -> f32 {
    std::env::var(key)
        .ok()
        .and_then(|v| v.trim().parse::<f32>().ok())
        .filter(|v| *v >= 0.0)
        .unwrap_or(default)
}

/// 一个引擎事件该配哪个声音。纯函数，能直接测。
pub fn sound_for(event: &Event) -> Option<&'static str> {
    match event.kind {
        EventKind::Draw => Some("draw"),
        EventKind::Discard | EventKind::Pong | EventKind::Kong => Some("tile"),
        EventKind::Win => Some("win"),
        _ => None,
    }
}

/// 引擎日志新增一条事件就播一个声音。用日志长度做游标，不碰动作路径。
pub fn play_event_sounds(
    mut commands: Commands,
    table: Res<Table>,
    bank: Option<Res<SoundBank>>,
    voice: Option<Res<VoiceBank>>,
    mut cursor: Local<usize>,
) {
    let Some(bank) = bank else {
        return;
    };
    let log = &table.game.log;
    // 换局时日志从头开始
    if log.len() < *cursor {
        *cursor = 0;
    }
    for event in &log[*cursor..] {
        let Some(name) = sound_for(event) else {
            continue;
        };
        let source = match name {
            "draw" => bank.draw.clone(),
            "win" => bank.win.clone(),
            _ => bank.tile.clone(),
        };
        commands.spawn((
            AudioPlayer::new(source),
            PlaybackSettings::DESPAWN.with_volume(bevy::audio::Volume::Linear(sfx_volume())),
        ));
        // 念牌音压过音效：报牌比碰撞声重要
        if let Some(voice) = voice.as_ref().and_then(|v| v.clip_for(event)) {
            commands.spawn((
                AudioPlayer::new(voice.clone()),
                PlaybackSettings::DESPAWN.with_volume(bevy::audio::Volume::Linear(voice_volume())),
            ));
        }
    }
    *cursor = log.len();
}

// --- 拾取 --------------------------------------------------------------

/// 射线与一张牌（本地 ±TILE_W/2 × TILE_H/2 × TILE_T/2，四边各放 1.5 mm 命中盒）求交，
/// 返回命中距离。
///
/// 必须用 `GlobalTransform`：手牌层是相机的子实体，本地 Transform 是相对相机的，
/// 和世界空间的射线不在一个坐标系里 —— 这就是"手牌选不中"的原因。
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

/// 光标下的自己的手牌。只看 seat 0、牌面朝上的牌。
pub fn pick_own_hand(
    windows: &Query<&Window, With<PrimaryWindow>>,
    // 加载阶段的探针相机也在这张表里：它渲的是一张 16x16 的小图，射线打不中东西
    cameras: &Query<(&Camera, &GlobalTransform), Without<crate::boot::WarmProbeCamera>>,
    tiles: &Query<(Entity, &TileView, &GlobalTransform, Option<&MeldTile>)>,
) -> Option<Entity> {
    let window = windows.single().ok()?;
    let cursor = window.cursor_position()?;

    // 手牌是正交相机那一层，主相机的射线打不到它 —— 两台相机的射线都要试
    let mut best: Option<(f32, Entity)> = None;
    for (camera, camera_tf) in cameras {
        let Ok(ray) = camera.viewport_to_world(camera_tf, cursor) else {
            continue;
        };
        for (entity, view, transform, meld) in tiles {
            // 副露的牌跟手里的牌长一样，但它不在手上，点它不该打牌
            if view.seat != Some(0) || !view.face_up || meld.is_some() {
                continue;
            }
            if let Some(t) = ray_hits_tile(&ray, transform)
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
    tiles: Query<(Entity, &TileView, &GlobalTransform, Option<&MeldTile>)>,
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
    if std::env::var("MJ3D_DEMO_SELECT").is_err() || table.hover.is_some() {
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

/// 一张牌"从牌墙那一格飞到手上" —— 发牌和摸牌共用这一条。
///
/// 世界里的牌就一次 `Appear`：位置从牌墙那一格滑到静止位，**同时从躺着转成立着**。
/// 少了转向的话，发牌时牌墙上方会站起来一排牌（牌墙上是躺着的，手牌是立着的）。
///
/// 玩家自己的手牌画在正交相机那一层、跟桌面不是一个坐标系，所以还是两段：
/// 世界上飞一张**躺着**的牌到手牌区淡出，手牌层再从画面下方升上来。
#[allow(clippy::too_many_arguments)]
fn fly_to_hand(
    commands: &mut Commands,
    assets: &TileAssets,
    entity: Entity,
    index: usize,
    count: usize,
    src: Transform,
    pose: &Transform,
    hand_layer: bool,
    delay: f32,
) {
    let dur = deal::FLY * anim_scale();
    if hand_layer {
        if std::env::var("MJ3D_NO_GHOST").is_err() {
            // 落点必须是**自己手牌区**的最后一格（桌面右下角），不是弃牌区
            let to = scene::hand_pose(0, index, count).translation + Vec3::Y * 0.02;
            spawn_ghost(commands, assets, src, to, delay);
        }
        commands.entity(entity).insert(Appear {
            // 从上面跳进空位：牌是从桌上来的，天上落下来比从底边顶上来顺
            offset: hand_entry_offset(),
            from_rot: None,
            arc: HAND_ENTRY_ARC,
            // 等世界上那张飞完，再从上方落下来
            delay: delay + dur,
            dur: 0.26 * anim_scale(),
            elapsed: 0.0,
        });
    } else {
        let offset = src.translation - pose.translation;
        commands.entity(entity).insert(Appear {
            arc: flight_arc(offset),
            offset,
            from_rot: Some(src.rotation),
            delay,
            dur,
            elapsed: 0.0,
        });
    }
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
    std::env::var("MJ3D_ANIM_SCALE")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(1.0)
}

/// 抬牌系统要查的牌：位置、静止位、落下/入场动画组件。
type TileLiftQuery<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static TileView,
        &'static mut Transform,
        &'static mut Visibility,
        Option<&'static mut Drop>,
        Option<&'static mut Appear>,
        Option<&'static mut Highlight>,
        Option<&'static mut Fall>,
        Option<&'static mut Slide>,
    ),
>;

/// 抬牌：悬停 4 mm；报听模式下把"点了就能报听"的牌抬 6 mm；顺带把刚落下的牌落定。
pub fn apply_lift(table: Res<Table>, time: Res<Time>, mut tiles: TileLiftQuery) {
    let declare_tiles: Vec<Tile> = match &table.game.pending {
        Some(Pending::Turn {
            seat: 0, options, ..
        }) if table.declare_mode => options.declare_tiles.clone(),
        _ => Vec::new(),
    };
    for (entity, view, mut transform, mut visibility, drop, appear, highlight, fall, slide) in
        &mut tiles
    {
        let declare_hint =
            view.seat == Some(0) && view.face_up && declare_tiles.contains(&view.tile);
        let mut lift = if table.hover == Some(entity) {
            0.004
        } else if declare_hint {
            0.006
        } else {
            0.0
        };
        if let Some(mut highlight) = highlight {
            // 胡的那张：抬起来、一跳一跳。抬 2 cm 是"离开牌列"的意思，
            // 再配一点缩放脉动，一眼能看出胡的是哪张
            highlight.elapsed += time.delta_secs();
            let pulse = (highlight.elapsed * 4.0).sin();
            lift += 0.020 + 0.006 * pulse;
            transform.scale = Vec3::splat(1.0 + 0.05 * pulse.max(0.0));
        }
        if let Some(mut drop) = drop {
            drop.elapsed += time.delta_secs();
            let k = (drop.elapsed / 0.18).clamp(0.0, 1.0);
            lift += drop.height * (1.0 - k * k);
        }
        let mut pos = view.base;
        if let Some(mut fall) = fall {
            fall.elapsed += time.delta_secs();
            let t = (fall.elapsed - fall.delay).max(0.0);
            let (p, rot) = fall_pose(view.base, view.base_rot, t / fall.dur);
            pos = p;
            transform.rotation = rot;
        }
        if let Some(mut appear) = appear {
            appear.elapsed += time.delta_secs();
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
            pos = appear_pos_arc(view.base, appear.offset, appear.arc, k);
            if let Some(from) = appear.from_rot {
                transform.rotation = appear_rot(from, view.base_rot, k);
            }
        }
        // 换位置：从上一处滑到静止位（跟 Appear 不会同时出现）
        if let Some(mut slide) = slide {
            slide.elapsed += time.delta_secs();
            pos = slide_pos(slide.from, view.base, slide.elapsed / slide.dur, slide.arc);
        }
        transform.translation = pos + Vec3::Y * lift;
    }
}

// --- AI ----------------------------------------------------------------

fn persona_of(seat: usize) -> Persona {
    Persona::for_seat(seat)
}

/// AI 的回合：等一小会儿再动手，别像机器一样瞬发。
///
/// 玩家（座位 0）的回合不自动打牌；但"能自摸"和"能报听"会自动做 ——
/// 报听按钮在 M7，先让牌局能走通。
pub fn ai_driver(time: Res<Time>, mut table: ResMut<Table>) {
    let Some(pending) = table.game.pending.clone() else {
        return;
    };
    let seat = pending.seat();
    // 玩家自己的回合/响应：等底部按钮，不替他做决定（autoplay 除外）
    if seat == 0 && !table.autoplay {
        return;
    }
    // 发牌动画还在演：等牌都落定了再动，不然一开局就看见有人把飞着的牌打出去
    if table.dealing() {
        return;
    }

    table.ai_timer.tick(time.delta());
    if !table.ai_timer.is_finished() {
        return;
    }
    table.ai_timer.reset();

    let persona = persona_of(seat);
    let action = match &pending {
        Pending::Turn { .. } => choose_turn_action(&table.game, seat, persona, Difficulty::Normal),
        Pending::Claim { .. } => choose_claim(&table.game, seat, persona),
    };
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
            "第 {} 局（{}，庄家 {}）胡牌：座位 {} {}（底分 {}，{} 番种）",
            table.round_no + 1,
            scene::circle_name(table.circle),
            ["你", "老炮", "苏苏", "老陈"][table.game.dealer],
            w.seat,
            if w.self_draw { "自摸" } else { "点炮" },
            w.base,
            w.fan.len()
        );
    } else if matches!(table.game.result, Some(RoundResult::Draw)) {
        info!(
            "第 {} 局（{}）荒庄",
            table.round_no + 1,
            scene::circle_name(table.circle)
        );
    }
}

/// 这一局庄家连庄吗？庄家胡（含抢杠）和荒庄都连庄，别家胡就下庄。
pub fn keep_dealer(result: Option<&RoundResult>, dealer: usize) -> bool {
    match result {
        Some(RoundResult::Win(w)) => w.seat == dealer,
        _ => true,
    }
}

/// 一局结束后庄位怎么走：`(庄家, 本圈坐完的庄位数, 下一圈)`。
///
/// 一圈 = 四个庄位各坐一次（东家 → 南家 → 西家 → 北家），连庄不消耗庄位。
/// 四个庄位坐满就进下一圈；北圈坐满返回 `None` —— 一将打完。
pub fn advance(
    dealer: usize,
    zhuang_done: usize,
    circle: usize,
    keep: bool,
) -> (usize, usize, Option<usize>) {
    if keep {
        return (dealer, zhuang_done, Some(circle));
    }
    let dealer = (dealer + 1) % 4;
    let done = zhuang_done + 1;
    if done < 4 {
        return (dealer, done, Some(circle));
    }
    let next = circle + 1;
    if next < 4 {
        (dealer, 0, Some(next))
    } else {
        (dealer, 0, None)
    }
}

/// 开下一局：按上一局的结果走庄（连庄/下庄）、四个庄位坐满就进下一圈。
pub fn next_round(table: &mut Table) {
    if table.match_over {
        return;
    }
    let keep = keep_dealer(table.game.result.as_ref(), table.game.dealer);
    let (dealer, zhuang_done, circle) =
        advance(table.game.dealer, table.zhuang_done, table.circle, keep);
    let Some(circle) = circle else {
        // 北圈也坐完了：一将结束。累计分这时候才算齐
        for i in 0..4 {
            table.carry[i] += table.game.players[i].score;
        }
        table.zhuang_done = zhuang_done;
        table.match_over = true;
        info!(
            "一将打完（四圈）· 累计 你 {} 老炮 {} 苏苏 {} 老陈 {}",
            table.carry[0], table.carry[1], table.carry[2], table.carry[3]
        );
        return;
    };
    for i in 0..4 {
        table.carry[i] += table.game.players[i].score;
    }
    table.zhuang_done = zhuang_done;
    table.circle = circle;
    table.round_no += 1;
    start_round(table, dealer, circle);
}

/// 一将打完以后重开：分数清零、从东圈、东家重来。
pub fn new_match(table: &mut Table) {
    table.carry = [0; 4];
    table.round_no = 0;
    table.circle = 0;
    table.zhuang_done = 0;
    table.match_over = false;
    start_round(table, 0, 0);
}

/// 造一局新牌并开始发牌。庄家/圈由调用方决定（换局、重开一将都走这里）。
fn start_round(table: &mut Table, dealer: usize, circle: usize) {
    let seats = vec![
        SeatSpec::new("你", true),
        SeatSpec::new("老炮", false),
        SeatSpec::new("苏苏", false),
        SeatSpec::new("老陈", false),
    ];
    let rules = table.game.rules.clone();
    let seed = shuffle_seed(table.round_no);
    info!(
        "第 {} 局 · {} · 庄家 {} · 洗牌种子 {seed}（MJ3D_SEED 可复现）",
        table.round_no + 1,
        scene::circle_name(circle),
        ["你", "老炮", "苏苏", "老陈"][dealer]
    );
    let mut game = Game::new(rules, seed, seats, dealer);
    game.circle = circle;
    let deal = DealPlan::for_game(&game);
    game.start();
    for (i, p) in game.players.iter_mut().enumerate() {
        p.score = table.carry[i];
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

/// 结算时该显示的一行字。纯函数，方便测。
pub fn settlement_lines(table: &Table) -> Vec<String> {
    let mut lines = match &table.game.result {
        Some(RoundResult::Win(w)) => {
            let who = ["你", "老炮", "苏苏", "老陈"][w.seat];
            let mut lines = vec![format!(
                "{} · 第 {} 局 · {who}{}，底分 {}",
                scene::circle_name(table.circle),
                table.round_no + 1,
                if w.self_draw { "自摸" } else { "胡牌" },
                w.base
            )];
            let fans: Vec<String> = w.fan.iter().map(|f| f.name.to_string()).collect();
            if !fans.is_empty() {
                lines.push(fans.join("、"));
            }
            lines.push(format!(
                "分数  你 {} / 老炮 {} / 苏苏 {} / 老陈 {}",
                table.game.players[0].score,
                table.game.players[1].score,
                table.game.players[2].score,
                table.game.players[3].score
            ));
            lines
        }
        Some(RoundResult::Draw) => vec![
            format!(
                "{} · 第 {} 局 · 荒庄（连庄）",
                scene::circle_name(table.circle),
                table.round_no + 1
            ),
            format!(
                "分数  你 {} / 老炮 {} / 苏苏 {} / 老陈 {}",
                table.game.players[0].score,
                table.game.players[1].score,
                table.game.players[2].score,
                table.game.players[3].score
            ),
        ],
        _ => Vec::new(),
    };
    if table.match_over && !lines.is_empty() {
        lines.push("一将打完（东 南 西 北四圈）".into());
        let total = |i: usize| table.carry[i] + table.game.players[i].score;
        lines.push(format!(
            "总分  你 {} / 老炮 {} / 苏苏 {} / 老陈 {}",
            total(0),
            total(1),
            total(2),
            total(3)
        ));
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;
    use majiang_core::engine::TurnOptions;

    fn tile_at(pos: Vec3, yaw_deg: f32) -> GlobalTransform {
        Transform::from_translation(pos)
            .with_rotation(Quat::from_rotation_y(yaw_deg.to_radians()))
            .into()
    }

    /// 造一个"轮到玩家出牌"的表，用来量单击判定。
    fn my_turn(declare_tiles: Vec<Tile>) -> Table {
        let seats = vec![
            SeatSpec::new("你", true),
            SeatSpec::new("老炮", false),
            SeatSpec::new("苏苏", false),
            SeatSpec::new("老陈", false),
        ];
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
        Table {
            game,
            hover: None,
            declare_mode: false,
            round_no: 0,
            circle: 0,
            zhuang_done: 0,
            match_over: false,
            carry: [0; 4],
            dirty: false,
            ai_timer: Timer::from_seconds(0.45, TimerMode::Once),
            autoplay: false,
            result_logged: false,
            shuffle_pending: false,
            deal: None,
            deal_busy: None,
            hold: false,
        }
    }

    /// 手牌换位置要"滑过去"：同一种牌认领上一手的位置，认过的删掉。
    #[test]
    fn 手牌换位置从上一处滑过去() {
        let mut prev = vec![(Tile::new(0), Vec3::ZERO), (Tile::new(0), Vec3::X)];
        assert_eq!(take_prev(&mut prev, Tile::new(0)), Some(Vec3::ZERO));
        assert_eq!(take_prev(&mut prev, Tile::new(0)), Some(Vec3::X));
        assert_eq!(take_prev(&mut prev, Tile::new(0)), None, "手里只有两张");
        assert_eq!(take_prev(&mut prev, Tile::new(5)), None, "没这张牌");

        // 位置没变就不要再挂动画（否则每次重建整排都在晃）
        assert!(slide_to(Vec3::X, Vec3::X).is_none());
        let a = slide_to(Vec3::X, Vec3::ZERO).expect("换了位置就该滑");
        assert_eq!(a.from, Vec3::X);
        assert!(a.dur >= 0.2, "太短就又成「一下进去」了：{}", a.dur);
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

    /// 摸进来那张从**上面**跳进空位；插回牌序要从别的牌上面跨过去。
    #[test]
    fn 入场和插序都从上面走() {
        // 入场起点在目标格上方（y > 0），而且落在右边那个空位附近（x > 0）
        let entry = hand_entry_offset();
        assert!(entry.y > 0.0, "要从上面下来，不是从下面顶上来：{entry:?}");
        assert!(entry.x > 0.0, "空位在右边，起点也偏右：{entry:?}");

        // 半张牌的整排让位：不抬（贴着牌列挪）
        let half = Vec3::X * scene::TILE_PITCH * 0.5;
        assert_eq!(slide_arc(half), 0.0);

        // 插回牌序（跨 5 张）：抬过牌顶，中途不能压着别的牌
        let far = Vec3::X * scene::TILE_PITCH * 5.0;
        let arc = slide_arc(far);
        assert!(
            arc > scene::TILE_H * 0.6,
            "跨 5 张至少要抬到牌高的 0.6：{arc:.3}"
        );
        // 中途真的抬起来了，两头贴地
        let from = Vec3::ZERO;
        let to = far;
        assert_eq!(slide_pos(from, to, 0.0, arc).y, 0.0);
        assert_eq!(slide_pos(from, to, 1.0, arc).y, 0.0);
        assert!(slide_pos(from, to, 0.5, arc).y > arc * 0.9);
    }

    /// 庄位推进：连庄不消耗庄位，四个庄位坐满进下一圈，北圈打完一将结束。
    #[test]
    fn 庄位和圈怎么走() {
        // 连庄：庄家、庄位、圈都不动
        assert_eq!(advance(0, 0, 0, true), (0, 0, Some(0)));
        assert_eq!(advance(2, 1, 2, true), (2, 1, Some(2)));
        // 下庄：下家坐庄，庄位 +1
        assert_eq!(advance(0, 0, 0, false), (1, 1, Some(0)));
        // 一圈四个庄位（东→南→西→北）坐满：进下一圈，庄位清零
        assert_eq!(advance(3, 3, 0, false), (0, 0, Some(1)));
        assert_eq!(advance(1, 2, 1, false), (2, 3, Some(1)));
        // 北圈（circle=3）的第四个庄位也坐完：一将打完
        assert_eq!(advance(3, 3, 3, false), (0, 0, None));
    }

    /// 连庄的条件：庄家胡和荒庄都连庄，别家胡就下庄。
    #[test]
    fn 谁胡谁连庄() {
        assert!(keep_dealer(None, 0), "没打完（荒庄）连庄");
        let win = |seat: usize| {
            Some(RoundResult::Win(majiang_core::engine::WinResult {
                seat,
                self_draw: false,
                from: Some((seat + 1) % 4),
                tile: Tile::new(0),
                hand: Vec::new(),
                melds: Vec::new(),
                after_kong: false,
                base: 1,
                fan: Vec::new(),
            }))
        };
        assert!(keep_dealer(win(0).as_ref(), 0), "庄家胡要连庄");
        assert!(keep_dealer(win(2).as_ref(), 2), "庄家胡要连庄");
        assert!(!keep_dealer(win(1).as_ref(), 0), "别家胡要下庄");
    }

    /// 结算面板写清楚哪一圈第几局；一将打完再给总分。
    #[test]
    fn 结算写清圈和局() {
        let mut t = my_turn(Vec::new());
        t.circle = 1;
        t.round_no = 2;
        t.game.phase = Phase::Ended;
        t.game.result = Some(RoundResult::Draw);
        let lines = settlement_lines(&t);
        assert!(
            lines[0].starts_with("南圈 · 第 3 局"),
            "圈和局要写在第一行：{lines:?}"
        );
        assert!(lines[0].contains("荒庄"), "{lines:?}");
        assert!(!lines.iter().any(|l| l.contains("一将打完")), "{lines:?}");

        t.carry = [10, 20, 30, 40];
        t.match_over = true;
        let lines = settlement_lines(&t);
        assert!(lines.iter().any(|l| l.contains("一将打完")), "{lines:?}");
        assert!(
            lines.last().unwrap().starts_with("总分  你 10"),
            "{lines:?}"
        );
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
        t.circle = 2; // 西圈
        t.zhuang_done = 1;
        t.game.dealer = 1;
        t.game.phase = Phase::Ended;
        t.game.result = win_by(2); // 别家胡：下庄
        for p in t.game.players.iter_mut() {
            p.score = 3;
        }
        t.game.circle = 2;

        next_round(&mut t);
        assert_eq!(t.game.dealer, 2, "别家胡，庄家换下家");
        assert_eq!(t.zhuang_done, 2, "庄位 +1");
        assert_eq!(t.circle, 2, "还在西圈");
        assert_eq!(t.game.circle, 2, "新牌局要带着圈（算番靠它）");
        assert_eq!(t.carry, [3; 4], "本局的分进累计");

        // 北圈的第四个庄位坐完：一将打完，不再开新局
        let mut t = my_turn(Vec::new());
        t.circle = 3;
        t.zhuang_done = 3;
        t.game.dealer = 3;
        t.game.phase = Phase::Ended;
        t.game.result = win_by(0);
        t.game.players[0].score = 5;
        next_round(&mut t);
        assert!(t.match_over, "四圈打完就是一将结束");
        assert_eq!(t.carry[0], 5, "最后一局的分也要进累计");
    }

    /// 牌墙的取法：一条线，队头先取；杠后补张从队尾取，不算进队头。
    #[test]
    fn 队头取走的张数() {
        let seats = vec![
            SeatSpec::new("你", true),
            SeatSpec::new("老炮", false),
            SeatSpec::new("苏苏", false),
            SeatSpec::new("老陈", false),
        ];
        let mut game = Game::new(Rules::shanxi(), 7, seats, 0);
        game.start();
        // 开局发了 13*4+1 = 53 张，全是从队头取的
        assert_eq!(wall_front_eaten(&game), 53);
        // 杠后补张从队尾拿（墙少一张、日志多一条 replacement）：队头不该多算
        let taken = game.wall.pop_back();
        assert!(taken.is_some());
        game.log.push(Event {
            kind: EventKind::Draw,
            seat: Some(0),
            tile: None,
            self_draw: false,
            replacement: true,
            kong_kind: None,
            from: None,
            reason: None,
        });
        assert_eq!(wall_front_eaten(&game), 53, "补张不占队头");
    }

    /// 一墩牌有没有"上层飘着、下面空着"。
    fn 有悬空(slots: &[usize]) -> Option<usize> {
        slots
            .iter()
            .copied()
            .find(|s| scene::wall_layer(*s) == 1 && !slots.contains(&scene::wall_partner(*s)))
    }

    /// 杠后补张：墙尾那一墩也得**先上层后下层**。
    ///
    /// 旧写法是"队头取走的张数直接当偏移"（队尾补走的格子没单独算掉），
    /// 结果补走的是下层，上层那张就悬在墙尾 —— 截图里那张漂着的牌。
    #[test]
    fn 杠后补张不会让墙尾漂牌() {
        use majiang_core::engine::KongKind;

        let seats = vec![
            SeatSpec::new("你", true),
            SeatSpec::new("老炮", false),
            SeatSpec::new("苏苏", false),
            SeatSpec::new("老陈", false),
        ];
        let mut game = Game::new(Rules::shanxi(), 3, seats, 0);
        game.start();
        // 手里凑四张一万 + 其它十张（够杠就行，不追求胡牌）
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
        game.act(
            0,
            Action::Kong {
                tile: Some(Tile::new(0)),
                kind: Some(KongKind::Concealed),
            },
        )
        .expect("暗杠应该能打出去");

        let (front, back) = wall_eaten(&game);
        assert_eq!(back, 1, "杠了以后应该从队尾补走一张");
        assert_eq!(back_draw_k(&game), Some(0), "补的那张是队尾第一张");

        // 旧写法：队头取走的张数当偏移，一条线往后数
        let old: Vec<usize> = (front..front + game.wall.len()).collect();
        assert!(
            有悬空(&old).is_some(),
            "旧写法在这里本来就会漂一张 —— 这个 bug 是真的"
        );
        // 现在：两个口子都在拆墩，一张都不许悬空
        let now = scene::wall_survivors(front, back);
        assert_eq!(now.len(), game.wall.len());
        assert_eq!(有悬空(&now), None, "墙尾不该再有悬空的牌");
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

    #[test]
    fn 新碰的一组整组飞过来补杠只补一张() {
        use majiang_core::meld::Meld;

        let mut t = my_turn(vec![]);
        let tile = Tile::new(5);
        // 座位 1 碰了座位 0 打出的这张：牌进过弃牌堆，碰的时候被拿走了
        t.game.players[0].discards.push(tile);
        t.game.players[0].discards.pop();
        t.game.players[1]
            .melds
            .push(Meld::new(MeldKind::Pong, tile, 0));

        let mut seen = MeldSnapshot::default();
        let plan = |seen: &mut MeldSnapshot, round: u32, t: &Table| {
            plan_meld_flights(seen, round, 1, &t.game.players[1], &t.game)
        };

        // 第一帧：整组新出来，三张一起飞
        let flights = plan(&mut seen, 0, &t);
        let flight = flights[0].as_ref().expect("新摆出来的一组要演动画");
        assert_eq!(flight.from.len(), 3);
        // 头一张从那张弃牌还在桌上时的位置出发（引擎已经把它从弃牌堆拿走了，
        // 所以"当时在第几格"就是现在弃牌堆的长度）
        let discard_at = scene::discard_pose(0, 0).translation;
        assert!((flight.from[0].unwrap() - discard_at).length() < 1e-6);
        // 另外两张从自己手牌那片地方出发
        let hand_center = scene::hand_region(1, 0.0);
        for (k, slot) in flight.from.iter().enumerate().skip(1) {
            let from = slot.expect("手里的那两张也要飞");
            assert!(
                (from.xz() - hand_center.xz()).length() < 0.06,
                "第 {k} 张不是从手牌区来的"
            );
            assert!(
                from.y > hand_center.y + 0.03,
                "从手里出来的牌要抬起来再按下去"
            );
        }

        // 牌局没变：下一帧不能再演一遍
        assert!(plan(&mut seen, 0, &t)[0].is_none());

        // 补杠：碰改成杠，只有多补的那一张要飞
        t.game.players[1].melds[0].kind = MeldKind::Added;
        let flights = plan(&mut seen, 0, &t);
        let flight = flights[0].as_ref().expect("补杠要演");
        assert_eq!(flight.from.len(), 4);
        assert!(
            flight.from[..3].iter().all(|f| f.is_none()),
            "原来的三张不该动"
        );
        assert!(flight.from[3].is_some(), "补进来的那张要飞");
        assert!(plan(&mut seen, 0, &t)[0].is_none());

        // 换局：快照清掉，同样的一组要重新认成"新出来的"
        assert!(plan(&mut seen, 1, &t)[0].is_some());
    }

    /// 桌面标签的亮度层级：印点/印字 < 庄家金 < 轮到谁最亮。
    #[test]
    fn 桌面标签的亮度层级() {
        let alpha = |c: Color| c.alpha();
        for tint in [wind_tint as fn(bool, f32, f32) -> Color, nameplate_tint] {
            let idle = tint(false, 0.0, 1.0);
            let dealer = tint(true, 0.0, 1.0);
            let active = tint(false, 1.0, 1.0);
            assert!(
                alpha(idle) < alpha(dealer) && alpha(dealer) < alpha(active),
                "层级不对：{:.2} {:.2} {:.2}",
                alpha(idle),
                alpha(dealer),
                alpha(active)
            );
            // 平滑过渡扫的就是这个参数，亮度要一路往上
            let mut last = -1.0;
            for i in 0..=5 {
                let a = alpha(tint(false, i as f32 / 5.0, 1.0));
                assert!(a > last, "亮度该单调上升");
                last = a;
            }
        }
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
        let seats = vec![
            majiang_core::engine::SeatSpec::new("你", true),
            majiang_core::engine::SeatSpec::new("老炮", false),
            majiang_core::engine::SeatSpec::new("苏苏", false),
            majiang_core::engine::SeatSpec::new("老陈", false),
        ];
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
        // 语音默认满音量、音效低一档（语音文件本身已经归一化到 -18 dB）
        assert!((voice_volume() - 1.0).abs() < 1e-6);
        assert!((sfx_volume() - 0.8).abs() < 1e-6);
        // 负数当成没填，退回默认
        assert!((env_volume("MJ3D_不存在的变量", 0.5) - 0.5).abs() < 1e-6);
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
            if let Some(name) = sound_for(&event) {
                mapped.insert(name);
            }
        }
        // 四个动作必须有声音；纯信息类事件（pass/declare/end）可以没有
        assert!(mapped.contains("tile"), "落桌/碰/杠要响");
        assert!(mapped.contains("draw"), "摸牌要响");
        assert!(mapped.contains("win"), "胡牌要响");
    }

    #[test]
    fn 没轮到自己就打不出牌() {
        let seats = vec![majiang_core::engine::SeatSpec::new("你", true)];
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
