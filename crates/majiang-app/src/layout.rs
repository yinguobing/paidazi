//! 桌面上的牌该摆成什么样 —— 纯函数。
//!
//! 这些逻辑原来长在 `play::sync_scene` 里（351 行），既读牌局、又调 ECS、又决定动画。
//! 想验证"这副牌该摆成什么样"只能开着窗口看。现在拆成两步：
//!
//! 1. `layout()`：牌局状态 + 场景记忆 → 一批 [`Placement`]（每张牌的位置、样子、动画）
//! 2. `play::sync_scene`：把 `Placement` 落地成实体
//!
//! `layout()` **不碰 ECS、不读环境变量**，所以能直接在测试里断言：这副牌有几张、
//! 手牌谁排第几、哪些牌该演动画。

use std::collections::{HashMap, VecDeque};

use bevy::prelude::*;
use majiang_core::engine::{EventKind, Game, Pending, Phase, Player, RoundResult};
use majiang_core::meld::MeldKind;
use majiang_core::tile::{Tile, from_counts};

use crate::deal::{self, DealPlan};
use crate::motion;
use crate::scene::{self, TileSpec};

/// 一张牌的身份：用来跟上一帧对齐。
///
/// 手牌必须按**牌面 + 同种牌里的第几张**认，不能按"第几格" —— 摸牌整排让位、
/// 出牌后重排，格子号全变了，按格子认会得到"所有牌都在动"。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum PlaceKey {
    Hand {
        seat: usize,
        tile: Tile,
        /// 同一种牌里的第几张（0 起）
        nth: u8,
    },
    Meld {
        seat: usize,
        group: usize,
        index: usize,
    },
    Discard {
        seat: usize,
        index: usize,
    },
    Wall {
        slot: usize,
    },
    /// 等着被摸走的那张墙牌（和 `Wall` 同格，但到点会消失）
    WallKeep {
        slot: usize,
    },
    /// 发牌时"还挂在墙上、等自己那一手才消失"的牌
    DealOverlay {
        step: usize,
    },
}

/// 牌的角色。落地时只用来挂标记（手牌要 `InHand`、副露要 `MeldTile`）。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Role {
    Hand,
    Meld,
    Discard,
    Wall,
    DealOverlay,
    /// 马上要被摸走的那张：牌墙上先留着，等飞行开始的那一帧才消失
    WallKeep,
}

/// 要演的动画。一张牌可以同时有几种（最后一张弃牌是"飞过来 + 落下"）。
///
/// 时间都是**没缩放**的秒；`MJ3D_ANIM_SCALE` 由落地那边统一乘。
#[derive(Clone, Debug, PartialEq)]
pub enum Anim {
    /// 从牌墙那一格飞过来（发牌、摸牌、杠后补张）：桌面上的手牌和发牌都走这条。
    ///
    /// `dur` 是飞行时长 —— 按出发点到落点的距离算（`deal::fly_secs`），
    /// 不是固定值：手边那一格 0.157 s，对面那一格 0.279 s。
    Fly {
        src: Transform,
        delay: f32,
        dur: f32,
        /// 已经演了多少秒（重建打断时用来接着演；第一次挂上是 0）
        elapsed: f32,
        /// 被打断过、这是接着演的一段
        resumed: bool,
    },
    /// 玩家自己的手牌：世界里飞一段（飞行体），手牌层从画面下方升上来
    Rise {
        from: Transform,
        to: Vec3,
        delay: f32,
        /// 飞行体在世界上飞多久；升上来要等它飞完
        dur: f32,
        /// 已经演了多少秒（重建打断时用来接着演；第一次挂上是 0）
        elapsed: f32,
        /// 被打断过、这是接着演的一段
        resumed: bool,
    },
    /// 在牌列里挪位置（摸牌让位、出牌后重排）。
    ///
    /// `arc` 是中途要不要抬起来：**只有插队的那张要抬**（它跨过别的牌），
    /// 整排让位/补位一律贴着挪 —— 用户报的"插入位置右侧的手牌集体小跳跃"
    /// 就是这里判断错了（按位移大小给拱高，整排被多算了一点点）。
    ///
    /// `delay` 是"先站住不动"的时间（秒，没缩放）。刚摸完牌的那一手，整排要让位
    /// 给新摸的牌 —— 但那张牌还在上家弃牌的动画里飞着，让位必须跟它一起发生。
    /// 以前让位是零延迟：上家的牌刚出手，下一家的整排手牌就自己先滑开了，
    /// 看着像"手在动但牌还没来"（用户报的动画顺序瑕疵）。
    Slide {
        from: Vec3,
        arc: f32,
        delay: f32,
        /// 覆盖默认滑动时长（手牌挪位用默认；牌墙入场要慢一些）
        dur: Option<f32>,
    },
    /// 沉进台呢（结算换内容时旧的那一组退场）：从静止位往下走 60 mm。
    Sink { delay: f32, dur: f32 },
    /// 摊牌：从"立着"的那个位姿**插值**到布局给的"躺平"位姿。
    ///
    /// 以前是从 `base_rot` 里反解出朝向再算俯仰 —— 左右两家（面朝 ±90°）算出来的
    /// 终点和布局给的不一致，牌最后是**侧着立**在桌上的（用户 2026-11-18：
    /// "上家下家的手牌不对：好像多翻了 90 度"）。现在把起点明写出来，两端都是已知位姿，
    /// 怎么转都不会错。
    Fall { from: Transform, delay: f32 },
    /// 胡的那张：抬起来跳
    Highlight,
    /// 刚打出的那张：从打牌那家的手里飞进弃牌区，抛物线越过牌墙
    DiscardEntry {
        /// 出发时的位姿（立着的那种朝向，飞的过程里倒下去）
        from: Transform,
        /// `None` = 出发时就摆成弃牌那样（人类玩家：起点在世界坐标里没有"立着的牌"）
        from_rot: Option<Quat>,
        /// 拱高：起点和落点之间横着牌墙，不拱就是穿墙
        arc: f32,
    },
    /// 副露：一张一张从手里（或别人那张弃牌）飞过来
    MeldFly { from: Vec3, delay: f32 },
    /// 发牌时还留在墙上，到点消失
    WallTaken { at: f32 },
    /// 报听：把整排手牌扣倒（躺平、背朝上）
    Declare { from: Transform, delay: f32 },
    /// 只飞一段"飞行体"（世界里一张牌从 A 到 B），不挂在手牌上。
    /// 报听那家"摸完立刻打"，靠它补出"摸"的那一段。
    FlyLeg {
        from: Transform,
        to: Vec3,
        delay: f32,
    },
    /// 一局结束：扣倒的牌翻过来（已经躺平了，只翻面，不再"倒下"）
    Flip { from: Quat, delay: f32 },
}

/// 一张牌：摆在哪、长什么样、要演什么。
#[derive(Clone, Debug)]
pub struct Placement {
    pub key: PlaceKey,
    pub tile: Tile,
    pub pose: Transform,
    pub spec: TileSpec,
    pub role: Role,
    pub anims: Vec<Anim>,
}

impl Placement {
    fn new(key: PlaceKey, tile: Tile, pose: Transform, spec: TileSpec, role: Role) -> Self {
        Self {
            key,
            tile,
            pose,
            spec,
            role,
            anims: Vec::new(),
        }
    }
}

/// 上一手看到的场景。动画的连续性全靠它 —— 以前散在 4 个 `Local` 里，
/// 现在只有这一份，加新动画时在 `layout()` 里读/写，不会再有"第 5 个快照"。
#[derive(Default)]
pub struct SceneMemory {
    /// 已经给哪一次摸牌摆过"等着被摸走"的墙牌：`(日志长度, 格子)`
    wall_keep_seen: Option<(usize, usize)>,
    /// 已经播过"落下"的是哪一次打牌（记日志下标，而不是"最后一张"这个状态）。
    /// `is_last` 是个状态：只要没人再打牌，它就一直是最后一张，中间任何一次重建
    /// （比如别人点"过"）都会让它再落一次 —— 用户报的"动画重复"。
    /// 不用（座位, 序号）当身份：被碰走以后牌堆会缩短，下一张会落在同一个序号上。
    drop_shown: Option<usize>,
    /// 已经演过"报听立正"的是哪一次报听（日志下标）
    declare_shown: Option<usize>,
    /// 上一手是哪一局：换局时上一局的格子位置全部作废
    round_no: Option<u32>,
    /// 桌面代次（`Table::scene`）：新开一局也算"新"
    scene: Option<u32>,
    /// 这一代的牌墙是从哪一帧开始长的（发牌那一帧）；重演要防
    wall_intro: Option<u32>,
    /// 这一代的"推倒手牌"已经演过没有（换局才重置）
    reveal_shown: Option<u32>,
    /// 上一次摆的是牌河还是成就牌（换面时新的那组要升上来）
    view_plaques: Option<bool>,
    /// 上一手每张手牌摆在哪、摆在第几格（挪位置的起点；格子号用来判断有没有插队）
    hand_pos: HashMap<PlaceKey, (Vec3, usize)>,
    /// 上一次重建时手牌放在哪一层（`Cfg.hand_layer`）。
    ///
    /// 换了层就等于换了坐标系：`hand_pos` 里记的是**另一个空间**的坐标。
    /// 拿它当滑动起点，牌会从 1.46 m 高的地方掉到桌上 —— 用户 2026-11-18：
    /// "切到俯视时，手牌有一个空中掉落的动画"。
    hand_layer: Option<bool>,
    /// 上一手每张弃牌摆在哪：一局结束"收拢到两边"时，滑动要从这里出发
    discard_pos: HashMap<PlaceKey, Vec3>,
    /// 还在飞（或刚落地）的入场牌：重建会把它们一起收掉，重摆时按已过的秒数接着演。
    flying: Vec<FlyingIn>,
    /// 最近一次"已经演过入场动画"的摸牌：`(日志长度, 牌)`。
    ///
    /// 只用来防"同一张牌飞两遍"：动画演完之后还会有重建（同一步被触发两次），
    /// 那时 `flying` 里那条已经清掉了，得靠它知道"这张不用再飞"。
    animated: Option<(usize, Tile)>,
    /// 上一帧看到的副露
    meld: MeldSnapshot,
    /// 上一次重建时日志有多长。用来判断"两条事件是不是同一次动作里出来的" ——
    /// 引擎以前会把报听那家的摸和打塞进同一个动作，动画得靠这个补一段"幽灵摸牌"；
    /// 现在每一步都是独立动作，这个数就等于"这两条不是同时发生的，别补"。
    seen_log: usize,
}

/// 布局要用到的开关。环境变量由调用方读一次，纯函数里不碰环境。
#[derive(Clone, Copy, Debug)]
pub struct Cfg {
    /// 玩家自己的手牌放在独立的正交图层（`MJ3D_HAND_LAYER=0` 时退回桌面透视）
    pub hand_layer: bool,
    /// 快进：这一手一口气跑完了一串动作（四个人都报听时会这样），
    /// 那就不再演逐张动画 —— 桌子直接落到终态，让念牌音把过程说完。
    pub fast_forward: bool,
    /// 这一帧的时钟（秒）。只用来把被打断的入场动画"接着演"：
    /// 记下动画开始的那一刻，重建时按 `now - 开始` 补进度。
    pub now: f32,
    /// 摸牌入场前先等多久（**没缩放**的秒；`apply_anim` 会乘 `MJ3D_ANIM_SCALE`）。
    /// 上家刚打出去的牌得先落地、停一下，才轮到下家摸 ——
    /// 引擎里"打牌 + 轮到下家摸牌"是一步完成的，节奏只能在这一层补。
    /// 下家整排手牌的**让位**也用这个数（见 `layout_hands` 里的 `slide_delay`）：
    /// 摸牌和让位是同一个动作的两半，各有各的延迟就成了"手先动、牌后到"。
    pub draw_pause: f32,
    /// 结算时"这一家的弃牌暂时不显示"（换成成就牌视图时传赢家座位）。
    pub hide_discards: Option<usize>,
    /// 当前结算看的是不是成就牌（用来判断"刚换到牌河"，该让牌河升上来）
    pub view_plaques: bool,
    /// 牌河正在**沉下去**（切到成就牌的那 0.3 s）
    pub settle_sink_discards: bool,
    /// 桌上摆不摆牌。菜单**离场那 0.9 s** 先清空：新开一局时整桌牌（墙、手牌、
    /// 弃牌）都要等玩家入席才摆出来 —— 在镜头推进里摆的话，人坐定时墙已经长了一半，
    /// 手牌还会先出现、再"飞回去"重发一遍（用户 2026-11-20 报的）。
    pub show_pieces: bool,
}

impl Default for Cfg {
    fn default() -> Self {
        Cfg {
            hand_layer: true,
            fast_forward: false,
            now: 0.0,
            draw_pause: 0.0,
            hide_discards: None,
            show_pieces: true,
            view_plaques: false,
            settle_sink_discards: false,
        }
    }
}

/// 牌墙两个口子各取走多少张：`(队头, 队尾)`。
///
/// 牌墙是一条线（`Game::wall` 是队列）：发牌、摸牌一律 `pop_front`，
/// 只有杠后补张是从队尾取（`replacement` 的那些 Draw 事件）。
pub fn wall_eaten(game: &Game) -> (usize, usize) {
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
pub fn wall_front_eaten(game: &Game) -> usize {
    wall_eaten(game).0
}

/// 这次摸的那张是队尾补来的吗？是的话它是队尾第几张（从 0 起）。
pub fn back_draw_k(game: &Game) -> Option<usize> {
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

/// 引擎里第 `index` 张牌该摆在桌面哪里（含骰子开牌位置的偏移）。
///
/// 牌墙、发牌起点、摸牌飞行、杠后补张全都走这一个入口 —— 以前各自
/// `scene::wall_slot(x, game.dealer)`，加了骰子以后少传一个参数就会
/// "有的牌从破口飞、有的从庄家面前飞"。
fn slot_pose(game: &Game, index: usize) -> Option<Transform> {
    scene::wall_slot(index, game.dealer, game.wall_cut())
}

/// 墙升起动画的先后：按**桌面上的第几格**算，不按引擎里的第几张。
///
/// 破口跟着骰子挪，但"墙从哪一头开始长"必须固定 —— 否则墙会从破口那一摞长起来，
/// 骰子还没露点数，答案已经写在桌上了（用户 2026-11-22："骰子掉落出数字正好卡在
/// 切牌位置，暴露了"）。第 0 格就是庄家自己那段墙的起点，一圈顺时针数下去。
fn rise_step(game: &Game, index: usize) -> usize {
    (index + game.wall_cut()) % scene::WALL_TOTAL
}

/// 摸牌起点在牌墙里占的那一格（普通摸牌从队头，杠后补张从队尾）。
fn draw_source_slot(game: &Game) -> Option<usize> {
    match back_draw_k(game) {
        Some(k) => Some(scene::wall_back_taken(k)),
        None => wall_front_eaten(game).checked_sub(1),
    }
}

/// 算这一帧桌上该有哪些牌。顺手更新 `mem`。
///
/// `round_no` 是"这一局是第几局"（`Table.round_no`），只在换局时用来作废上一局的位置。
pub fn layout(
    game: &Game,
    round_no: u32,
    scene: u32,
    deal: Option<&DealPlan>,
    mem: &mut SceneMemory,
    cfg: Cfg,
) -> Vec<Placement> {
    // "桌面重来"= 换局**或**换了代次（新开一局时代次变、局号可能没变）
    let new_round = mem.round_no != Some(round_no) || mem.scene != Some(scene);
    mem.round_no = Some(round_no);
    mem.scene = Some(scene);
    if new_round {
        // 换局：上一局的格子位置全部作废，别拿它硬滑。
        // 其它"演过没有"的记忆也要清 —— 它们记的是**日志下标**，
        // 新一局日志从头开始，不清就会"这一局该演的动画被上一局记过"而不演。
        mem.hand_pos.clear();
        mem.discard_pos.clear();
        mem.drop_shown = None;
        mem.declare_shown = None;
        mem.wall_keep_seen = None;
        mem.flying.clear();
        mem.animated = None;
        mem.seen_log = 0;
    }
    // 手牌换了投影（屏幕下方那一层 ↔ 桌面那一排）：上一帧的位置作废。
    // 不清就会把"从 1.46 m 高的手牌层滑到桌面"当成一次挪位置 —— 那就是一段
    // 空中掉落。换层本来就是瞬切（两边都在画面外时才换，见 `scene::peek_exit`），
    // 这里只需要"摆到位"，不需要任何动画。
    if mem.hand_layer != Some(cfg.hand_layer) {
        mem.hand_layer = Some(cfg.hand_layer);
        mem.hand_pos.clear();
    }
    if !cfg.show_pieces {
        // 菜单离场：桌子先空着。位置记忆一并清掉 —— 入席后第一帧该是"全新摆一遍"，
        // 不能拿菜单里那批位置当滑动起点。
        mem.hand_pos.clear();
        mem.discard_pos.clear();
        mem.seen_log = game.log.len();
        return Vec::new();
    }
    let deal_active = deal.is_some();
    // 牌墙入场挂在**发牌开始的那一帧**：发牌只有在入席后才有 DealPlan（`session::enter_play`）。
    // 挂在 `new_round` 上的话，菜单里那 0.9 s 镜头推进时墙就已经开始长了。
    let wall_intro = deal_active && mem.wall_intro != Some(scene);
    if wall_intro {
        mem.wall_intro = Some(scene);
        if crate::tuning::tuning().trace {
            info!(
                "牌墙入场：场景 {scene}（发牌 {} 张）",
                deal.map(|d| d.steps.len()).unwrap_or(0)
            );
        }
    }
    // 结算时切"牌河/成就牌"会重建整桌 —— 手牌**不该再倒一次**（用户 2026-11-20 报的）
    let reveal_anim = game.phase == Phase::Ended && mem.reveal_shown != Some(scene);
    if reveal_anim {
        mem.reveal_shown = Some(scene);
    }

    let mut out = Vec::new();
    layout_hands(
        game,
        deal,
        mem,
        cfg,
        new_round,
        deal_active,
        reveal_anim,
        &mut out,
    );
    layout_melds(game, round_no, &mut mem.meld, &mut out);
    // 换面：从成就牌回到牌河的那一刻，牌河要**升上来**
    let view_changed = mem.view_plaques.is_some_and(|was| was != cfg.view_plaques);
    let rise_discards = view_changed && !cfg.view_plaques;
    mem.view_plaques = Some(cfg.view_plaques);
    layout_discards(game, mem, cfg, rise_discards, &mut out);
    layout_wall(game, wall_intro, &mut out);
    layout_wall_keep(game, cfg, mem, &mut out);
    if let Some(deal) = deal {
        layout_deal_overlay(game, deal, wall_intro, &mut out);
    }

    // 记下这次重建看到哪儿了：下次重建拿它判断"摸和打是不是同一次动作"
    mem.seen_log = game.log.len();

    // 记下这一手每张手牌的位置和格子号（下一帧滑动的起点）
    mem.hand_pos.clear();
    let mut next_slot = [0usize; 4];
    for p in &out {
        if p.role != Role::Hand {
            continue;
        }
        let seat = p.spec.seat.unwrap_or(0);
        mem.hand_pos
            .insert(p.key, (p.pose.translation, next_slot[seat]));
        next_slot[seat] += 1;
    }
    out
}

/// 手牌。按牌面排序；玩家自己刚摸的那张单独放在最右边（隔一条缝）。
#[allow(clippy::too_many_arguments)] // 纯函数，参数就是这一手要用的全部输入
fn layout_hands(
    game: &Game,
    deal: Option<&DealPlan>,
    mem: &mut SceneMemory,
    cfg: Cfg,
    new_round: bool,
    deal_active: bool,
    reveal_anim: bool,
    out: &mut Vec<Placement>,
) {
    // 发牌队列：每家每种牌按发牌顺序排队，摆牌时一张一张取出来对时间。
    let mut deal_queue: [HashMap<usize, VecDeque<(f32, usize)>>; 4] =
        std::array::from_fn(|_| HashMap::new());
    if let Some(plan) = deal {
        for step in &plan.steps {
            deal_queue[step.seat]
                .entry(step.tile.id())
                .or_default()
                .push_back((step.delay, step.source_index));
        }
    }

    // 演完的入场记录先清掉（多留 0.5 s 兜住"压线重建"）。
    // 必须在认领之前清：留在里面的过期记录会被当成"还在飞"再演一次。
    mem.flying.retain(|f| cfg.now <= f.launch + f.dur + 0.5);

    // 一局结束时胡的那张牌要抬起来跳（只抬一张）
    let mut winning_left = match &game.result {
        Some(RoundResult::Win(w)) => Some((w.seat, w.tile)),
        _ => None,
    };

    for (seat, p) in game.players.iter().enumerate() {
        let mut tiles = from_counts(&p.hand);
        let hand_layer = seat == 0 && cfg.hand_layer;
        // 这家这一次要不要演"扣倒"：每家只判一次。
        // （以前写成每张牌判一次，第一张就把记忆写掉，后面 12 张全不演）
        let lay_down_now = match last_declare(game) {
            Some((idx, who)) if who == seat && !hand_layer && mem.declare_shown != Some(idx) => {
                mem.declare_shown = Some(idx);
                true
            }
            _ => false,
        };
        // 刚摸进来的那张：从手牌里抽出来，隔一条缝放到最右边（欢乐麻将的排法）
        let drawn_here = match &game.pending {
            Some(Pending::Turn { seat: s, drawn, .. }) if *s == seat => *drawn,
            _ => None,
        };
        // 开局那 14 张不分"摸进来的"。
        //
        // 庄家起手就是 14 张（引擎在 `start()` 里发给他的），可它不是"牌局进行中摸的
        // 那第 14 张" —— 用户："问题出在第14张孤零零的站在最右侧——这是牌局中的做法。
        // 在牌局刚开始，这一张应当并入13张队列里，形成排好顺序的14张。"
        //
        // 判据：日志还是空的。`start()` 不发 `Draw` 事件（那是发牌的一部分），
        // 所以"开局"恰好就是"一条日志都没有"；打掉第一张以后就再也不成立了。
        let opening = game.log.is_empty();
        let separate = drawn_here.is_some() && !opening;
        // "摸进来那张"要不要从序列里抽出来、隔一条缝摆在最右边：
        //
        // - 自己那手（手牌层）一直是这样（欢乐麻将的排法）；
        // - **报听的人手牌锁死了**，新摸的牌不该插进排好的序列里 —— 真实牌桌上
        //   报听以后只能把摸到的牌搁在右手边想一想，然后打出去。AI 也是人，
        //   以前它摸完直接插进有序位、再打出来，看着就是"先归位再打"（用户 2026-11-20）。
        let locked = game.players[seat].declared;
        let drawn = drawn_here.filter(|_| separate && (seat == 0 || locked));
        let drawn = drawn.filter(|t| tiles.contains(t)).and_then(|t| {
            let pos = tiles.iter().position(|x| *x == t)?;
            Some(tiles.remove(pos))
        });
        if let Some(t) = drawn {
            tiles.push(t);
        }
        let count = tiles.len();
        // 这一手已经"认领"了哪几条 `flying` 记录（见下面的 `resume_at`）
        let mut consumed: Vec<usize> = Vec::new();
        // 这一手整排要不要"等一下再让位"。
        //
        // 引擎把"上家打牌"和"下家摸牌"塞进同一步：重建那一刻，上家那张牌刚开始飞，
        // 而下一家的手牌已经要腾出摸牌的位置了。真实牌桌上顺序是反的 ——
        // 上家的牌先落地、停一下，下家才摸，摸了才腾位置。所以让位得等
        // `draw_pause`（跟摸牌入场用的是同一个数，见 `draw_pause`）。
        // 这一家刚打出去一张吗？（打完之后手牌回到 13 张，`separate` 为假）
        //
        // 真牌桌上的顺序是：牌**离手 → 飞到牌河 → 落下**，然后手里才把那条缝补上。
        // 引擎这边是"打完立刻重建"，重建时手牌已经按 13 张摆好了 —— 于是牌还在
        // 半空飞着，手里那条缝已经合上（用户 2026-11-30 报的现象；正常速度下
        // 只是一闪，把飞行放慢 8 倍去跟拍时非常明显）。
        // 所以补位要等弃牌落地：`DISCARD_FLY` 是它的飞行时长。
        let just_discarded = game.last_discard.map(|(s, _)| s == seat).unwrap_or(false);
        let slide_delay = if !deal_active && !cfg.fast_forward {
            if separate {
                draw_pause(game, cfg)
            } else if just_discarded {
                DISCARD_FLY
            } else {
                0.0
            }
        } else {
            0.0
        };
        // 这一手先攒在一起：滑动要不要抬，得看"整排挪了多少"，要等全排算完才知道
        let mut seat_out: Vec<Seated> = Vec::with_capacity(count);
        // 同种牌里的第几张：同一个牌面可能有好几张，得逐个认
        let mut nth: HashMap<Tile, u8> = HashMap::new();
        // 每种牌面最后一张的下标：同款牌分不清谁是谁时，只让最后那张当"刚摸的"
        let mut last_of_kind: HashMap<Tile, usize> = HashMap::new();
        for (i, tile) in tiles.iter().enumerate() {
            last_of_kind.insert(*tile, i);
        }
        for (i, tile) in tiles.into_iter().enumerate() {
            let n = nth.entry(tile).or_insert(0);
            let this_nth = *n;
            let key = PlaceKey::Hand {
                seat,
                tile,
                nth: this_nth,
            };
            *n += 1;

            // 一局结束：**四家的手牌都摊开**（用户 2026-11-18："游戏结束后四家摊牌，
            // 我的牌也应该是牌面向上"）。自己那手从"屏幕下方那一层"换回桌面上的
            // 那一排，再一起倒下 —— 手牌层的开关在 `motion.rs` 里按 phase 切。
            let reveal = game.phase == Phase::Ended;
            // 报听了要把手牌扣倒 —— 但只扣**别家**的。自己那手还得看：
            // 报听以后虽然不改牌，也得知道自己在等哪张。
            let declared = game.players[seat].declared && !hand_layer;
            // 摸进来那张前面的缝（没有就是 0）
            let gap = if drawn.is_some() {
                scene::HAND_DRAWN_GAP
            } else {
                0.0
            };
            // **锁死的手牌不动**：报听以后那 13 张是钉住的，新摸的牌只能搁在
            // 右手边（`locked_row`）—— 不许把整排重新居中、也不许插进序列里。
            let locked_row = locked && drawn.is_some() && !hand_layer && !reveal;
            let standing = if hand_layer {
                scene::hand_overlay_pose(i, count, gap)
            } else if locked_row {
                if i + 1 == count {
                    // 摸到的那张：排在 13 张的右边缘之外，中间留一条缝
                    let mut tf = scene::hand_lay_pose(seat, count - 2, count - 1);
                    tf.translation += scene::seat_facing(seat)
                        * Vec3::X
                        * (scene::TILE_PITCH + scene::HAND_DRAWN_GAP);
                    tf
                } else {
                    // 原来的 13 张：按 13 张的排法摆，一张都不许挪
                    scene::hand_lay_pose(seat, i, count - 1)
                }
            } else {
                scene::hand_pose_gap(seat, i, count, gap)
            };
            let pose = if reveal {
                // 摊牌：四家一样，躺平、面朝上
                scene::hand_reveal_pose(seat, i, count)
            } else if declared {
                // 报听（局还没完）：真躺平、背朝上
                if locked_row {
                    standing
                } else {
                    scene::hand_lay_pose_gap(seat, i, count, gap)
                }
            } else {
                standing
            };
            let spec = if reveal {
                // 摊牌：别家那手也把牌面贴上（立着时背对我们，倒下才翻出来）
                TileSpec::face_up(Some(seat))
            } else if declared {
                TileSpec::hand_lay(seat)
            } else if hand_layer {
                TileSpec::hand_overlay(seat)
            } else {
                TileSpec::hand(seat)
            };
            let mut placement = Placement::new(key, tile, pose, spec, Role::Hand);

            if reveal && reveal_anim {
                if declared && !hand_layer {
                    // 报听那家已经躺平、背朝上：翻个面就行（再"倒下"会扭成麻花）。
                    // 起点必须是"背朝上"那个朝向，终点是布局给的"面朝上"
                    placement.anims.push(Anim::Flip {
                        from: scene::hand_lay_pose_gap(seat, i, count, gap).rotation,
                        delay: 0.0,
                    });
                } else {
                    // 一张接一张倒下，像真牌桌上把牌一推
                    placement.anims.push(Anim::Fall {
                        from: scene::hand_pose(seat, i, count),
                        delay: 0.18 + 0.02 * i as f32,
                    });
                }
            }

            // 摸牌 / 发牌是同一条路：都是"这张牌从牌墙里的某一格，飞到我手里"
            let is_drawn = if hand_layer || drawn.is_some() {
                // 摸到的那张已经被单独拎到最右边（最后一格）：**只认位置，别认牌面**。
                // 手里本来就有一张同牌面的牌时，按牌面认会把两张都当成"刚摸的"——
                // 于是手牌里那张凭空消失、墙上同时飞来两张（用户 2026-11-20 报的）。
                drawn.is_some() && i + 1 == count
            } else {
                // 没被单独拎出来（别家没报听、按序归位）：只能按牌面认。
                // 开局那 14 张都是发出来的（`separate` 为假），不是"摸了一张"。
                //
                // **同款牌只认最后一张**：手里有两张 1 万时按牌面认会把两张都当成
                // "刚摸的"，两张一起从墙上飞过来（跟玩家那边同一个毛病，2026-11-23 修）。
                separate && Some(tile) == drawn_here && last_of_kind.get(&tile) == Some(&i)
            };
            let deal_step = deal_queue[seat]
                .get_mut(&tile.id())
                .and_then(|q| q.pop_front());
            // 这张牌上一次重建时还在飞：接着演，别摆到位、也别重新起飞。
            //
            // 重建会把桌上所有牌收掉重摆，还在飞的那张就断了。打断随时会发生
            // （AI 落子、玩家点弃牌、点"过"），所以不能靠"不打断"来保证，
            // 只能靠"断了接着演"。
            //
            // 一手最多一张在飞，但同牌面的可能有第二张 —— 用 `consumed` 保证
            // 一条记录只认一张牌，不然两张会一起从墙上飞过来。
            // 摸到的那张被拎到最右边时，同牌面的手牌（还在序列里）**不许认领**
            // 那条"还在飞"的记录 —— 它只属于最右边那一张。
            let can_resume = drawn.is_none() || i + 1 == count;
            let resume_at = if can_resume {
                mem.flying.iter().enumerate().position(|(k, f)| {
                    f.seat == seat && f.tile == tile && f.nth == this_nth && !consumed.contains(&k)
                })
            } else {
                None
            };
            let resuming = resume_at.map(|k| {
                consumed.push(k);
                let f = &mem.flying[k];
                // 还要等多久才起飞 / 已经飞了多久。幽灵只在"还没起飞"时补放：
                // 它是独立实体，重建不收它，再放一张桌上就有两张牌在半空。
                let lead = (f.launch - cfg.now).max(0.0);
                let since = (cfg.now - f.launch).max(0.0);
                (f.src, lead, since)
            });
            if let Some((src, lead, since)) = resuming {
                placement.anims.push(enter_anim(
                    hand_layer,
                    i,
                    count,
                    src,
                    placement.pose.translation,
                    lead,
                    since,
                    Entry::Resume,
                ));
            } else if is_drawn && !deal_active && !cfg.fast_forward {
                // 演完了才重建到这里：飞都飞完了，别再飞一遍（同一张牌飞两遍）
                let seen = Some((game.log.len(), tile));
                if mem.animated != seen
                    && let Some(src) = draw_source_slot(game).and_then(|slot| slot_pose(game, slot))
                {
                    mem.animated = seen;
                    let delay = draw_pause(game, cfg);
                    // 记下来：万一这次动画演到一半就被下一次重建收掉，好接着演
                    let (_, dur) =
                        entry_flight(hand_layer, i, count, src, placement.pose.translation);
                    mem.flying.push(FlyingIn {
                        seat,
                        tile,
                        nth: this_nth,
                        launch: cfg.now + delay,
                        dur,
                        src,
                    });
                    // 刚摸到的这张：先等上家那张牌落定，再飞/升上来
                    placement.anims.push(enter_anim(
                        hand_layer,
                        i,
                        count,
                        src,
                        placement.pose.translation,
                        delay,
                        0.0,
                        Entry::Fresh,
                    ));
                }
            } else if let Some((delay, index)) = deal_step
                && let Some(src) = slot_pose(game, index)
            {
                placement.anims.push(enter_anim(
                    hand_layer,
                    i,
                    count,
                    src,
                    placement.pose.translation,
                    delay,
                    0.0,
                    Entry::Fresh,
                ));
            }

            // 报听：整排扣倒 —— 从立牌转到躺平，一张接一张
            if lay_down_now && !cfg.fast_forward {
                // 整排一起倒：错开 30 ms 的"波浪"看着像一排锯齿（用户截图里那种）
                placement.anims.push(Anim::Declare {
                    from: standing,
                    delay: 0.0,
                });
            }

            if winning_left == Some((seat, tile)) {
                winning_left = None;
                placement.anims.push(Anim::Highlight);
            }
            // 挪位置的候选：这一手上一帧就在、只是位置变了。
            // 正在接着演入场动画的那张不算 —— 两条动画会互相抢位置
            // （`animate_entry` 里 Slide 写在 Appear 后面，会把它拽回起点）。
            let from =
                if resuming.is_none() && !deal_active && !new_round && game.phase != Phase::Ended {
                    mem.hand_pos.get(&key).copied()
                } else {
                    None
                };
            seat_out.push(Seated {
                placement,
                from,
                slot: i,
            });
        }

        // 谁该跳：**插队的那张**。
        //
        // 判据是"顺序有没有变"（置换里的逆序），不是"挪得多远"：
        // 整排让位/补位是整体平移，所有人相对顺序不变 → 一张都不跳；
        // 新摸的牌从最右边插回牌序，越过了谁，谁的位置就落在它的路上 → 它得抬起来。
        // 按"位移大于一张牌距"判断踩过坑：整排会因为行重新居中多挪半个牌缝，
        // 插入位置右边那排被误判成插队，集体小跳一下。
        let moves: Vec<(usize, usize)> = seat_out
            .iter()
            .filter_map(|s| s.from.map(|(_, old)| (old, s.slot)))
            .collect();
        for Seated {
            mut placement,
            from,
            slot,
        } in seat_out
        {
            if let Some((from_pos, from_slot)) = from {
                let hop = if should_hop(from_slot, slot, &moves) {
                    scene::TILE_H * 1.05
                } else {
                    0.0
                };
                if (from_pos - placement.pose.translation).length() > 1e-4 {
                    placement.anims.push(Anim::Slide {
                        from: from_pos,
                        arc: hop,
                        delay: slide_delay,
                        dur: None,
                    });
                }
            }
            out.push(placement);
        }
    }
}

/// 一张"入场动画还没演完"的牌。
///
/// 重建会把桌上所有牌收掉重摆，还在飞的那张就断了。以前的做法是"这张已经演过，跳过"，
/// 于是断过一次的牌直接被摆到手上 —— 用户报的"偶发极短时间的，牌瞬移过去了"。
/// 现在把"从哪一刻开始飞、从哪儿起飞"记下来，重建时把已过的秒数补进进度，接着演。
#[derive(Clone, Debug)]
struct FlyingIn {
    seat: usize,
    tile: Tile,
    /// 同一种牌里的第几张（跟 `PlaceKey::Hand` 同一个编号）。
    ///
    /// **少了它就分不出两张同款牌**：玩家手里一张 1 万、又摸到一张 1 万，
    /// 把摸到的那张打出去以后，留下的那张会拿"按牌面认"的规则认领这条记录，
    /// 于是从牌墙那一格重新飞一遍 —— 看着就是"原地打滚"（用户 2026-11-23 报的）。
    nth: u8,
    /// **起飞时刻**（绝对秒，`Cfg::now` 的钟）。
    ///
    /// 记绝对时刻而不是记"延迟多少秒"：入场延迟里包含"等念牌音念完"，
    /// 那个数每隔一会儿就变一次（`audio::draw_wait` 取 `clock.remaining`），
    /// 事后重算必然对不上 —— 实测差过 0.24 s。
    launch: f32,
    /// 飞完这一段要多久（没缩放）
    dur: f32,
    /// 出发位姿：牌墙上的那一格（记下来，别指望事后还能算出来 —— 牌墙一直在往前走）
    src: Transform,
}

/// 手牌循环里攒下来的一张：摆放结果、上一手的位置和格子号、这一手的格子号。
struct Seated {
    placement: Placement,
    /// `(位置, 格子号)`：上一手它摆在哪
    from: Option<(Vec3, usize)>,
    /// 这一手它占第几格
    slot: usize,
}

/// 这张牌从第 `old` 格挪到第 `new` 格，途中越过了几张牌（相对顺序变了的）。
///
/// `moves` 是这一手**所有**牌的 `(老格子, 新格子)`。整体平移（大家新旧格子差一样）
/// 逆序数是 0；插队的那张跟它越过的每一张都构成一对逆序。
pub fn should_hop(old: usize, new: usize, moves: &[(usize, usize)]) -> bool {
    // 逆序是成对的：插队那张越过了谁，被越过的那张也算"跟它构成了逆序"。
    // 所以要再要求"自己挪了不止一格" —— 被越过的那些只挪一格（或原地不动）。
    old.abs_diff(new) > 1 && crossed(old, new, moves) > 0
}

pub fn crossed(old: usize, new: usize, moves: &[(usize, usize)]) -> usize {
    moves
        .iter()
        .filter(|(was, now)| {
            let (d_old, d_new) = (*was as i64 - old as i64, *now as i64 - new as i64);
            (d_old > 0 && d_new < 0) || (d_old < 0 && d_new > 0)
        })
        .count()
}

/// 这张牌怎么"入场"：手牌层是"幽灵飞一段 + 自己升上来"，桌面上的手牌直接飞。
/// 一次入场动画是"全新起飞"还是"被打断之后接着演"。
///
/// 以前这里是裸 `bool`，结果调用点写反了一次：全新起飞被标成"接着演"，
/// 于是玩家自己那手**不再放幽灵牌** —— 摸牌动画整个消失（AI 看不出问题，
/// 他们的动画是牌自己飞，不靠幽灵）。用枚举就没法传反了。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Entry {
    Fresh,
    Resume,
}

/// 这张牌要飞多远、飞多久（没缩放秒）。`enter_anim` 和"记下还在飞的牌"共用。
fn entry_flight(
    hand_layer: bool,
    index: usize,
    count: usize,
    src: Transform,
    target: Vec3,
) -> (Vec3, f32) {
    if hand_layer {
        // 落点必须是**自己手牌区**的最后一格（桌面右下角），不是弃牌区
        let to = scene::hand_pose(0, index, count).translation + Vec3::Y * 0.02;
        (to, deal::fly_secs((src.translation - to).length()))
    } else {
        (target, deal::fly_secs((src.translation - target).length()))
    }
}

#[allow(clippy::too_many_arguments)]
fn enter_anim(
    hand_layer: bool,
    index: usize,
    count: usize,
    src: Transform,
    target: Vec3,
    delay: f32,
    elapsed: f32,
    entry: Entry,
) -> Anim {
    let resumed = matches!(entry, Entry::Resume);
    let (to, dur) = entry_flight(hand_layer, index, count, src, target);
    if hand_layer {
        Anim::Rise {
            from: src,
            to,
            delay,
            dur,
            elapsed,
            resumed,
        }
    } else {
        Anim::Fly {
            src,
            delay,
            dur,
            elapsed,
            resumed,
        }
    }
}

/// 这一手是不是"刚摸完牌"（日志最后一条是摸牌）。
///
/// 引擎把"上家打牌"和"下一家摸牌"放在同一个动作里完成，所以摸牌动画得自己往后挪：
/// 真实牌桌是"牌落地 → 停一下 → 下家才摸"。
pub fn just_drew(game: &Game) -> bool {
    matches!(game.log.last(), Some(e) if e.kind == EventKind::Draw)
}

/// 摸牌要等多久：刚摸完牌的这一手，等上家那张落地再入场；其它时候不等。
fn draw_pause(game: &Game, cfg: Cfg) -> f32 {
    if just_drew(game) { cfg.draw_pause } else { 0.0 }
}

/// 最后那次报听在日志里的位置和是谁。
fn last_declare(game: &Game) -> Option<(usize, usize)> {
    game.log
        .iter()
        .enumerate()
        .rev()
        .find(|(_, e)| e.kind == EventKind::Declare)
        .and_then(|(i, e)| e.seat.map(|seat| (i, seat)))
}

/// 副露：躺平在自己手牌前面。
fn layout_melds(game: &Game, round_no: u32, seen: &mut MeldSnapshot, out: &mut Vec<Placement>) {
    for (seat, p) in game.players.iter().enumerate() {
        let mut leading = 0usize;
        // 这一组是不是刚摆出来的（碰/杠）：新的一组整组飞过来，补杠只飞多出来的那张
        let flights = plan_meld_flights(seen, round_no, seat, p, game);
        for (mi, meld) in p.melds.iter().enumerate() {
            let tiles = meld.kind.visible_tiles() as usize;
            for k in 0..tiles {
                let pose = scene::meld_pose(seat, leading, k, tiles);
                let mut placement = Placement::new(
                    PlaceKey::Meld {
                        seat,
                        group: mi,
                        index: k,
                    },
                    meld.tile,
                    pose,
                    TileSpec::face_up(Some(seat)),
                    Role::Meld,
                );
                if let Some(from) = flights
                    .get(mi)
                    .and_then(|f| f.as_ref())
                    .and_then(|f| f.from.get(k))
                    .copied()
                    .flatten()
                {
                    placement.anims.push(Anim::MeldFly {
                        from,
                        delay: k as f32 * 0.02,
                    });
                }
                out.push(placement);
            }
            leading += tiles + 1;
        }
    }
}

/// 弃牌入场的时长（秒，没缩放）。比摸牌（`deal::FLY`）短一点：出手该脆。
pub const DISCARD_FLY: f32 = 0.26;

/// 飞越牌墙时牌底离墙顶至少留多少余量（米）。
const WALL_CLEARANCE: f32 = 0.008;

/// 算出来的拱高再乘一点余量：贴着上限飞，落地前几帧看着像擦着墙顶过。
const ARC_HEADROOM: f32 = 1.1;

/// 完全不需要越墙时的最小拱高（米）：也得有点"扔"的姿态。
const MIN_DISCARD_ARC: f32 = 0.05;

/// 弃牌自己占多大（沿段、径向各半个牌身）：判断"头顶有没有墙"时要把它撑开。
///
/// 牌在空中从立着翻成躺着，竖直方向上最坏情况是牌长的一半（斜着的那一瞬），
/// 再加 2 mm 兜住角度换算的零头。
fn discard_pad() -> Vec2 {
    Vec2::new(scene::TILE_W / 2.0, scene::TILE_H / 2.0)
}

/// 弃牌竖直方向的半个厚度（用来判断"牌底离墙顶还有多少"）。
fn discard_half_height() -> f32 {
    scene::TILE_H / 2.0 + 0.002
}

/// 弃牌入场算拱高时的采样点数。0.4 m 的路径上大约 1.5 mm 一个点，
/// 足够保证"没有一个采样点穿墙"。
const ARC_SAMPLES: usize = 256;

/// 弃牌的入口：从**打牌那家自己手牌的右侧**飞进弃牌区，走抛物线。
///
/// 为什么要拱起来（用户："前点和落点中间隔了牌墙，所以轨迹是抛物线才对"）：
/// - 起点在打牌那家手牌行的右端，径向约 0.42 m；
/// - 落点在弃牌行，径向 0.24 m；
/// - 中间正好横着自己那一段牌墙，径向 0.293 ~ 0.337 m，两层牌高 4.8 cm。
///
/// 所以直线一定穿墙。以前是"抬高 5 cm + 竖直落下"硬翻过去：牌在半空悬着，
/// 看着像飘；现在高度随进度走抛物线，落地那一下正好是竖直速度最大的地方。
///
/// 起点是**打出去的那张牌自己的位置**：打手里哪一张，就从哪一格出手
/// （`slot` / `count` 是它**打出去之前**在手牌行里的格子号和那一手的张数）。
///
/// 以前一律从"手牌行最右端再往右一格"起飞 —— 那是**刚摸进来那张**的位置。
/// AI 打的是摸来的那张时看着没问题，打手里别的牌时牌就从最右边凭空冒出来
/// （用户 2026-11-23 报的："牌是从最右侧固定位置飞出，而不是它的真实位置"）。
///
/// 人类玩家自己的手牌在独立图层里（正交相机 + layer 1），世界坐标里没有实体，
/// 只能用桌子右下方顶替（`scene::human_discard_origin`）。
fn discard_entry(seat: usize, slot: usize, count: usize, hand_layer: bool, target: Vec3) -> Anim {
    let (from, from_rot) = if seat == 0 && hand_layer {
        (
            Transform::from_translation(scene::human_discard_origin()),
            None,
        )
    } else {
        let hand = scene::hand_pose(seat, slot, count);
        (hand, Some(hand.rotation))
    };
    Anim::DiscardEntry {
        from,
        from_rot,
        arc: discard_arc(from.translation, target),
    }
}

/// 刚打出去的那张牌，**打出去之前**摆在哪一格：`(格子号, 那一手的张数)`。
///
/// 张数不能拿"打完之后剩几张 + 1"糊弄：碰杠之后行会重排，两个数会错开一格。
/// 上一帧那家的手牌格子号就在 `mem.hand_pos` 里（0..count），取最大 + 1 就是当时的张数。
/// 没记到（刚开这一局、或者这张是刚摸进来还没摆过）就退回最右端那一格 ——
/// 那是摸牌的位置，也是以前的行为。
fn discard_origin(mem: &SceneMemory, seat: usize, tile: Tile, fallback: usize) -> (usize, usize) {
    let slots: Vec<(Tile, usize)> = mem
        .hand_pos
        .iter()
        .filter_map(|(k, (_, slot))| match k {
            PlaceKey::Hand { seat: s, tile, .. } if *s == seat => Some((*tile, *slot)),
            _ => None,
        })
        .collect();
    if slots.is_empty() {
        return (fallback, fallback + 1);
    }
    let count = slots.iter().map(|(_, slot)| *slot).max().unwrap_or(0) + 1;
    // 同款有好几张：挑最靠右的那张（"刚摸的排在后面"这条排序规则）
    let slot = slots
        .iter()
        .filter(|(t, _)| *t == tile)
        .map(|(_, slot)| *slot)
        .max();
    match slot {
        Some(slot) => (slot, count),
        // 上一帧手里没有这张（刚摸进来）：就是摸牌那一格
        None => (count.saturating_sub(1), count),
    }
}

/// 弃牌的拱高：**只抬到刚够越过牌墙**，多一点都不要。
///
/// 沿路径采样，凡是被牌墙占住的那一点，都按"这一点需要多高"反推拱高，取最大值。
/// 不叠 `flight_arc` 那种"长距离扔高一点"的装饰高度 —— 弃牌是从手边甩出去的，
/// 抬得越高越像飘，用户第一次报的就是"牌悬在半空"。
///
/// 牌在空中是翻倒的（从立着的牌变成躺平的弃牌），所以最坏情况半高按牌长算，
/// 不是按厚度算：翻到一半时牌是斜的，最低点比坐着的时候低。
fn discard_arc(from: Vec3, to: Vec3) -> f32 {
    let offset = from - to;
    let half = discard_half_height();
    let pad = discard_pad();
    let mut needed = 0.0f32;
    for i in 0..=ARC_SAMPLES {
        let k = i as f32 / ARC_SAMPLES as f32;
        let p = motion::appear_pos(to, offset, k);
        let Some(top) = scene::wall_top_at(p, pad) else {
            continue;
        };
        let lift = motion::arc_lift(k);
        // 采样点正好压在起点/终点上时 `lift` 是 0：那两点本来就在墙外，
        // 拿它反推会除出无穷大。跳过 —— 测试里另有断言保证这两点不在墙里。
        if lift < 0.02 {
            continue;
        }
        needed = needed.max((top + half + WALL_CLEARANCE - p.y) / lift);
    }
    // 起点、落点都在墙外，正常路径必然会在墙上取到一个正值；万一没碰到墙
    // （比如将来的短距离弃牌），也给个最小拱高，别贴着桌面平移。
    needed.max(MIN_DISCARD_ARC) * ARC_HEADROOM
}

/// 弃牌：一桌两行。最新打出的那张**点亮**（不抬起来 —— 抬起来会被看成悬在半空）。
fn layout_discards(
    game: &Game,
    mem: &mut SceneMemory,
    cfg: Cfg,
    rise_discards: bool,
    out: &mut Vec<Placement>,
) {
    // 一局结束：把**这张桌子要结算的那一侧**的弃牌收拢到两边，中间腾给结算牌。
    // 赢家是谁就清谁那一侧（用户的四步：先清赢家前方的弃牌，腾出区域）；
    // 荒庄没有赢家，清玩家自己这一侧 —— 结算牌就摆在玩家面前。
    // 让多宽由**这一局要摆的结算牌**决定（`settle::band_half`）：番数越多那排牌越长，
    // 弃牌就得让得越开。写死一个数会在番数多的时候撞上（用户 2026-11-18 报的）。
    // 压力测试（`MJ3D_LAYOUT_STRESS=1`）：把弃牌区填到上限，站"最糟那一侧"的座位收拢，
    // 目的是让人在游戏里直接调"避让后的位置"，不用等一局打到 20 张。
    let stress = crate::debug_layout::stress();
    let stress_seat = crate::debug_layout::stress_seat();
    let fake: Option<Vec<Vec<Tile>>> = stress.then(|| {
        (0..4)
            .map(|s| crate::debug_layout::fake_discards(s, scene::DISCARD_CAP))
            .collect()
    });
    // 用户 2026-11-19 定：**结算时弃牌不再避让**（结算牌改到机关牌两侧）。
    // `MJ3D_GATHER=1` 才回到"收拢到两边"的老行为，留作对照。
    let gather_on = std::env::var("MJ3D_GATHER").is_ok_and(|v| v != "0");
    let gathered: Option<(usize, usize, f32)> = if stress {
        Some((
            stress_seat,
            scene::DISCARD_CAP,
            crate::settle::row_half(
                stress_seat,
                crate::debug_layout::fake_fans().len(),
                crate::settle::PLAQUE_W,
                crate::settle::PLAQUE_H,
            ),
        ))
    } else if gather_on {
        crate::settle::band_half(game.result.as_ref())
            .map(|(seat, half)| (seat, game.players[seat].discards.len(), half))
    } else {
        None
    };
    // 最后那次"打牌"在日志里的位置，就是这张弃牌的身份
    let last_discard_event = game.log.iter().rposition(|e| e.kind == EventKind::Discard);
    // 报听那家是"摸完立刻打"（引擎在同一个动作里做完）：这张弃牌不该从右手边滑出来，
    // 而该从牌墙飞出来 —— 否则看上去像"没摸牌就打了"。
    let auto: Option<(usize, Transform)> = last_discard_event
        // 摸和打是**同一次**重建里一起冒出来的吗？`seen_log` 是上次重建时的日志长度：
        // 报听的人现在也一步一张（引擎把回合交回来），摸牌早就演过了，
        // 再补一段幽灵摸牌会看成"凭空又摸了一张"。
        .filter(|&i| i > mem.seen_log)
        .and_then(|i| {
            let discard = &game.log[i];
            let prev = &game.log[i - 1];
            let seat = discard.seat?;
            (prev.kind == EventKind::Draw && prev.seat == Some(seat) && game.players[seat].declared)
                .then_some((seat, i))
        })
        .and_then(|(seat, i)| {
            // 那一次摸牌是队头第几张 → 牌墙上占哪一格
            let k = game.log[..i]
                .iter()
                .filter(|e| e.kind == EventKind::Draw && !e.replacement)
                .count();
            let slot = k.checked_sub(1)?;
            Some((seat, slot_pose(game, slot)?))
        });

    // 这一手打出去以后手里还剩几张 → 摸进来那张本来是第几格（0 起）
    let hand_slot = |seat: usize| -> (usize, usize) {
        let n = from_counts(&game.players[seat].hand).len();
        (n, n + 1)
    };
    for (seat, p) in game.players.iter().enumerate() {
        // 成就牌视图：赢家那侧的弃牌暂时收起来，把地方让给成就牌
        if cfg.hide_discards == Some(seat) {
            continue;
        }
        let shown: &[Tile] = match &fake {
            Some(f) => &f[seat],
            None => &p.discards,
        };
        for (i, tile) in shown.iter().enumerate() {
            let pose = match gathered {
                Some((s, total, half)) if s == seat => {
                    scene::discard_pose_gathered(seat, i, total, half)
                }
                _ => scene::discard_pose(seat, i, shown.len()),
            };
            let is_last = !stress
                && i + 1 == shown.len()
                && game.last_discard.map(|(s, t)| s == seat && t == *tile) == Some(true);
            // 最新那张靠**点亮**做标记。以前是抬 6 mm，用户看成"动画没演完、牌悬着"
            // —— 恰好那正是动画的有效状态，位置一动就误会。
            let spec = if is_last {
                TileSpec::face_up(Some(seat)).marked()
            } else {
                TileSpec::face_up(Some(seat))
            };
            let mut placement = Placement::new(
                PlaceKey::Discard { seat, index: i },
                *tile,
                pose,
                spec,
                Role::Discard,
            );
            // 结算换内容：牌河沉下去（切到成就牌）／升上来（切回牌河）。
            // 用和牌墙入场同一套竖向动作，桌面上就只剩一种"出现/消失"的语言。
            let is_winner = match game.result.as_ref() {
                Some(majiang_core::engine::RoundResult::Win(w)) => w.seat == seat,
                Some(majiang_core::engine::RoundResult::Draw) => seat == 0,
                None => false,
            };
            if is_winner && !stress {
                if cfg.settle_sink_discards {
                    // 沉要比升慢：只压 10 mm 就被台呢挡住，太快会看成"啪一下没"
                    placement.anims.push(Anim::Sink {
                        delay: 0.004 * i as f32,
                        dur: crate::settle::SINK_SECS,
                    });
                } else if rise_discards {
                    placement.anims.push(Anim::Slide {
                        from: pose.translation - Vec3::Y * 0.060,
                        arc: 0.0,
                        delay: 0.012 * i as f32,
                        dur: Some(0.28),
                    });
                }
            }
            // 只在"这一张刚成为最后一张"时演一次。同一次重建之后
            // 再因为别的事情（别人点过、点按钮）重建，它不该再落一遍。
            if is_last
                && !cfg.fast_forward
                && let Some(event) = last_discard_event
                && mem.drop_shown != Some(event)
            {
                mem.drop_shown = Some(event);
                match auto.filter(|t| t.0 == seat) {
                    // 报听那家：先补"摸"（幽灵从墙上飞到手上），再"打"（从手上飞进弃牌区）
                    Some((_, wall)) => {
                        let (i, count) = hand_slot(seat);
                        let hand = scene::hand_pose(seat, i, count);
                        placement.anims.push(Anim::FlyLeg {
                            from: wall,
                            to: hand.translation,
                            delay: cfg.draw_pause,
                        });
                        // 幽灵先飞完那一段（时长看距离），才轮到这张牌飞进弃牌区
                        let ghost_dur =
                            deal::fly_secs((hand.translation - wall.translation).length());
                        placement.anims.push(Anim::Fly {
                            src: hand,
                            delay: cfg.draw_pause + ghost_dur,
                            dur: deal::fly_secs((hand.translation - pose.translation).length()),
                            elapsed: 0.0,
                            resumed: false,
                        });
                    }
                    // 正常出牌：从**那一张自己的格子**飞进弃牌区，抛物线越过牌墙。
                    None => {
                        let (slot, count) = discard_origin(mem, seat, *tile, hand_slot(seat).0);
                        placement.anims.push(discard_entry(
                            seat,
                            slot,
                            count,
                            cfg.hand_layer,
                            pose.translation,
                        ));
                    }
                }
            }
            // 收拢：位置跟上一手不一样就滑过去（一局只发生一次）。
            // 一张一张错开 0.045 s，像有人从中间往两边推牌，而不是整排瞬移。
            let from = mem.discard_pos.insert(placement.key, pose.translation);
            if !cfg.fast_forward
                && let Some(from) = from
                && (from - pose.translation).length() > 1e-4
                && !placement
                    .anims
                    .iter()
                    .any(|a| matches!(a, Anim::DiscardEntry { .. }))
            {
                placement.anims.push(Anim::Slide {
                    from,
                    arc: 0.0,
                    delay: 0.045 * i as f32,
                    dur: None,
                });
            }
            out.push(placement);
        }
    }
}

/// 牌墙：两张一墩围一圈。位置只跟"整副牌里第几张"有关，取走的格子就空着。
/// 新一局的第一帧：牌墙从台呢下面**长出来**（每张从下方 60 mm 升到自己的格子），
/// 按发牌顺序错开 4 ms 一张 —— 一圈看下来像有人把墙"推"了出来。
///
/// 用户 2026-11-20："牌墙现在是'闪现'在桌面上的，太突然。" 发牌被推迟 `WALL_RISE`
/// （见 `deal::round_delay`），所以不会出现"牌从还没浮出来的格子里飞走"。
const WALL_RISE_FROM: f32 = 0.060;

fn layout_wall(game: &Game, new_round: bool, out: &mut Vec<Placement>) {
    let (front, back) = wall_eaten(game);
    let slots = scene::wall_survivors(front, back);
    for (idx, tile) in game.wall.iter().enumerate() {
        let Some(slot) = slots.get(idx).copied() else {
            break;
        };
        let Some(pose) = slot_pose(game, slot) else {
            continue;
        };
        let mut placement = Placement::new(
            PlaceKey::Wall { slot },
            *tile,
            pose,
            TileSpec::wall(),
            Role::Wall,
        );
        if new_round {
            // 延迟按**格位**算，不按"剩下的第几张"—— 否则墙从发牌吃进去的位置起长，
            // 前半圈（发牌覆盖层）是直接摆在那儿的（用户 2026-11-20 报的）。
            // 而且格位是**含骰子偏移**的：破口怎么挪，墙都从庄家那一头长（`rise_step`）。
            placement.anims.push(Anim::Slide {
                from: pose.translation - Vec3::Y * WALL_RISE_FROM,
                arc: 0.0,
                delay: rise_step(game, slot) as f32 * crate::deal::WALL_RISE_STAGGER,
                dur: Some(crate::deal::WALL_RISE_DUR),
            });
        }
        out.push(placement);
    }
}

/// 马上要被摸走的那张：牌墙上先留着，等飞行开始的那一帧才消失。
///
/// 用户的要求："牌消失 → 牌飞走"必须一一对应。可牌墙是从引擎的剩余牌渲染的，
/// 摸牌那一帧它就已经从墙上少了一张 —— 于是会先看见"墙上少一张"，
/// 过 0.4 s 才有牌飞过来（中间那段就是"牌凭空没了"）。
///
/// 所以摸牌前把那张按原样补回墙上，`WallTaken.at = 停顿`：和飞行同一帧消失。
fn layout_wall_keep(game: &Game, cfg: Cfg, mem: &mut SceneMemory, out: &mut Vec<Placement>) {
    if !just_drew(game) || cfg.draw_pause <= 0.0 {
        return;
    }
    let Some(slot) = draw_source_slot(game) else {
        return;
    };
    let Some(tile) = game.log.last().and_then(|e| e.tile) else {
        return;
    };
    // 只摆一次：后面同一次摸牌导致的重建别再补一张回来
    let key = (game.log.len(), slot);
    if mem.wall_keep_seen == Some(key) {
        return;
    }
    mem.wall_keep_seen = Some(key);
    let Some(pose) = slot_pose(game, slot) else {
        return;
    };
    let mut p = Placement::new(
        PlaceKey::WallKeep { slot },
        tile,
        pose,
        TileSpec::wall(),
        Role::WallKeep,
    );
    p.anims.push(Anim::WallTaken { at: cfg.draw_pause });
    out.push(p);
}

/// 发牌期间，被取走的那几张**还躺在牌墙上** —— 它们要等自己那一手才消失。
///
/// 不然会看到："牌墙已经摆成发完牌的样子，牌却从空位里长出来飞走"。
fn layout_deal_overlay(game: &Game, deal: &DealPlan, new_round: bool, out: &mut Vec<Placement>) {
    for (step_index, step) in deal.steps.iter().enumerate() {
        if step.source_index >= scene::WALL_TOTAL {
            continue;
        }
        let Some(pose) = slot_pose(game, step.source_index) else {
            continue;
        };
        let mut placement = Placement::new(
            PlaceKey::DealOverlay { step: step_index },
            step.tile,
            pose,
            TileSpec::wall(),
            Role::DealOverlay,
        );
        // 发牌覆盖层也是墙的一部分：墙升起的时候它得跟着长，不然前半圈是"直接出现"的。
        // 延迟同样走 `rise_step`：跟剩下的墙用同一套格位，接缝才连得上。
        if new_round {
            placement.anims.push(Anim::Slide {
                from: pose.translation - Vec3::Y * WALL_RISE_FROM,
                arc: 0.0,
                delay: rise_step(game, step.source_index) as f32 * crate::deal::WALL_RISE_STAGGER,
                dur: Some(crate::deal::WALL_RISE_DUR),
            });
        }
        placement.anims.push(Anim::WallTaken { at: step.delay });
        out.push(placement);
    }
}

// --- 副露的差分 --------------------------------------------------------

/// 上一帧看到的副露：`(轮次, 每家每组是哪种副露、哪张牌)`。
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
    player: &Player,
    game: &Game,
) -> Vec<Option<MeldFlight>> {
    if seen.round != round {
        seen.round = round;
        seen.seats = Default::default();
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
                    scene::discard_pose(
                        meld.from,
                        discarder.discards.len(),
                        discarder.discards.len() + 1,
                    )
                    .translation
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::play::Table;
    use majiang_core::engine::{Action, Event};
    use majiang_core::meld::MeldKind;
    use majiang_core::rules::Rules;
    use std::collections::HashSet;

    /// 摆一桌：手牌张数、身份唯一、牌墙就是引擎里剩下的那些。
    #[test]
    fn 布局摆出整桌的牌() {
        let mut game = Game::new(Rules::shanxi(), 7, crate::play::seats(), 0);
        game.start();
        let mut mem = SceneMemory::default();
        let ps = layout(&game, 0, 1, None, &mut mem, Cfg::default());

        let hands = ps.iter().filter(|p| p.role == Role::Hand).count();
        assert_eq!(hands, 14 + 13 * 3, "庄家 14 张、其余各 13 张");
        let wall = ps.iter().filter(|p| p.role == Role::Wall).count();
        assert_eq!(wall, game.wall.len(), "牌墙就是引擎里剩下的那些");

        // 身份不能重复：跟上一帧对齐全靠它
        let keys: HashSet<_> = ps.iter().map(|p| p.key).collect();
        assert_eq!(keys.len(), ps.len(), "同一张牌不能有两个身份");
        // 没在发牌：没有"还挂在墙上"的那批
        assert!(ps.iter().all(|p| p.role != Role::DealOverlay));
    }

    /// 玩家自己的手牌：刚摸的那张排在最右边，跟前面那张隔一条缝。
    #[test]
    fn 摸进来的那张排在最右() {
        let game = 玩家刚摸牌的局面();
        let mut mem = SceneMemory::default();
        let ps = layout(&game, 0, 1, None, &mut mem, Cfg::default());
        let hands: Vec<&Placement> = ps
            .iter()
            .filter(|p| p.role == Role::Hand && p.spec.seat == Some(0))
            .collect();
        assert_eq!(hands.len(), 14);
        let gap = hands[13].pose.translation.x - hands[12].pose.translation.x;
        assert!(
            gap > scene::TILE_PITCH * 1.5,
            "摸进来的那张要隔开：{gap:.3}"
        );
    }

    /// 重建打断入场动画时**接着演**，不是把牌直接摆到位。
    ///
    /// 用户："偶发极短时间的，牌瞬移过去了"。
    ///
    /// 根因：重建会把还在飞的牌一起收掉重摆，而旧代码用"这张已经演过就跳过"处理 ——
    /// 断过一次的那张直接落到手上。打断几乎必然发生（AI 落子、玩家点弃牌、点"过"
    /// 都是重建，掏的是**新的**日志长度），所以"按日志长度记演过没有"根本挡不住。
    #[test]
    fn 打断以后接着演不瞬移() {
        let cfg = |now: f32| Cfg {
            draw_pause: 0.43,
            now,
            ..Cfg::default()
        };
        // 这一手唯一在入场的那张：`(还要等多久才起飞, 已经飞了多久, 是不是接续)`
        let flight = |ps: &[Placement]| -> Option<(f32, f32, bool)> {
            ps.iter().find_map(|p| {
                p.anims.iter().find_map(|a| match a {
                    Anim::Rise {
                        delay,
                        elapsed,
                        resumed,
                        ..
                    }
                    | Anim::Fly {
                        delay,
                        elapsed,
                        resumed,
                        ..
                    } => Some((*delay, *elapsed, *resumed)),
                    _ => None,
                })
            })
        };

        let mut game = 玩家刚摸牌的局面();
        let mut mem = SceneMemory::default();
        let first = layout(&game, 0, 1, None, &mut mem, cfg(100.0));
        assert_eq!(
            flight(&first),
            Some((0.43, 0.0, false)),
            "第一次：等 0.43 s 再飞，而且必须是**全新起飞** —— \
             标成接续的话玩家那手就不放幽灵牌，摸牌动画整个消失（用户报过）"
        );
        // 起飞时刻 = 100.0 + 0.43
        let launch = 100.43;

        // 出牌的人摸完 0.17 s 就出了一张（手快 / AI 到点）。
        // 这一次重建换了日志长度，刚摸的那张已经不是 pending 里那张了，
        // 但它的入场动画还在半空。
        let Some(Pending::Turn { drawn, .. }) = game.pending.clone() else {
            panic!("该轮到玩家");
        };
        let drawn = drawn.expect("刚摸过牌");
        let other = from_counts(&game.players[0].hand)
            .into_iter()
            .find(|t| *t != drawn)
            .expect("手里还有别的牌");
        game.act(0, Action::discard(other)).expect("打出去");

        let now = launch + 0.17;
        let again = layout(&game, 0, 1, None, &mut mem, cfg(now));
        let (lead, since, resumed) = flight(&again).expect("被打断的那张必须接着演，不能跳过");
        assert!(resumed, "第二次重建是接续，不是又飞一遍");
        assert_eq!(lead, 0.0, "已经起飞了，不该再等");
        assert!(
            (since - 0.17).abs() < 1e-4,
            "应当从 0.17 s 处接着演，实际 {since:.3}"
        );
        // 接着演的那张不许再叠一条滑动（Slide 会把位置拽回起点）
        assert!(
            again
                .iter()
                .filter(|p| p.role == Role::Hand && p.spec.seat == Some(0))
                .filter(|p| {
                    p.anims
                        .iter()
                        .any(|a| matches!(a, Anim::Rise { elapsed, .. } if *elapsed > 0.0))
                })
                .all(|p| !p.anims.iter().any(|a| matches!(a, Anim::Slide { .. }))),
            "接着演的牌不能再叠一条滑动"
        );

        // 演完以后就不再记着了：按普通手牌摆
        let _ = layout(&game, 0, 1, None, &mut mem, cfg(now + 3.0));
        assert!(mem.flying.is_empty(), "演完了就该清掉");
    }

    /// 摸牌那一段的时长**确实**接到了动画上：等于 `fly_secs(出发点到落点的距离)`。
    ///
    /// 用户交代过："参数改了没反应，先怀疑线没接上。"这条测的就是那根线。
    #[test]
    fn 摸牌时长按距离接到动画上() {
        let game = 玩家刚摸牌的局面();
        let mut mem = SceneMemory::default();
        let ps = layout(
            &game,
            0,
            1,
            None,
            &mut mem,
            Cfg {
                draw_pause: 0.43,
                ..Cfg::default()
            },
        );
        let (src, delay, dur, target) = ps
            .iter()
            .find_map(|p| {
                p.anims.iter().find_map(|a| match a {
                    // 自己那手走"飞行体 + 升起"（`hand_layer`），别家才走桌面上的 `Fly`
                    Anim::Rise {
                        from,
                        to,
                        delay,
                        dur,
                        ..
                    } => Some((*from, *delay, *dur, *to)),
                    Anim::Fly {
                        src, delay, dur, ..
                    } => Some((*src, *delay, *dur, p.pose.translation)),
                    _ => None,
                })
            })
            .expect("玩家该摸了一张");
        let want = deal::fly_secs((src.translation - target).length());
        assert!(
            (dur - want).abs() < 1e-6,
            "飞行时长要是 fly_secs(距离)，实际 {dur:.3} 期望 {want:.3}"
        );
        assert!(
            (deal::FLY_MIN..=deal::FLY_MAX).contains(&dur),
            "飞行时长越界：{dur:.3}"
        );
        assert_eq!(delay, 0.43, "停顿还是那 0.43 s");
    }

    /// 开局的 14 张是"起手"，不是"摸了一张"：并进同一排，按牌序排好。
    ///
    /// 用户："问题出在第14张孤零零的站在最右侧——这是牌局中的做法。
    /// 在牌局刚开始，这一张应当并入13张队列里，形成排好顺序的14张。"
    #[test]
    fn 开局的十四张排成一排() {
        let mut game = Game::new(Rules::shanxi(), 7, crate::play::seats(), 0);
        game.start();
        let mut mem = SceneMemory::default();
        let ps = layout(&game, 0, 1, None, &mut mem, Cfg::default());
        let hands: Vec<&Placement> = ps
            .iter()
            .filter(|p| p.role == Role::Hand && p.spec.seat == Some(0))
            .collect();
        assert_eq!(hands.len(), 14, "庄家起手就是 14 张");

        // 一个缝都没有：每两张之间的间距就是牌距
        for w in hands.windows(2) {
            let pitch = (w[1].pose.translation.x - w[0].pose.translation.x).abs();
            assert!(
                (pitch - scene::TILE_PITCH).abs() < 1e-4,
                "起手牌要等距排开，实际 {pitch:.4}（牌距 {:.4}）",
                scene::TILE_PITCH
            );
        }
        // 而且是按牌序排的：从左到右牌面单调递增
        let ids: Vec<u8> = hands.iter().map(|p| p.tile.id() as u8).collect();
        let mut sorted = ids.clone();
        sorted.sort_unstable();
        assert_eq!(ids, sorted, "起手牌从左到右就是牌序");
    }

    /// 发牌那 53 张还挂在墙上，各自到点消失，不会晚于整场发牌时长。
    #[test]
    fn 发牌期间墙上还留着那五十三张() {
        let mut game = Game::new(Rules::shanxi(), 7, crate::play::seats(), 0);
        let plan = DealPlan::for_game(&game);
        game.start();
        let mut mem = SceneMemory::default();
        let ps = layout(&game, 0, 1, Some(&plan), &mut mem, Cfg::default());
        let overlay: Vec<&Placement> = ps.iter().filter(|p| p.role == Role::DealOverlay).collect();
        assert_eq!(overlay.len(), 53, "发出去的 53 张要留在墙上等自己那一手");
        for p in overlay {
            let at = p.anims.iter().find_map(|a| match a {
                Anim::WallTaken { at } => Some(*at),
                _ => None,
            });
            assert!(at.is_some(), "留下的那批都得有消失时刻");
            assert!(at.unwrap() <= plan.total(), "消失时刻不能晚于发牌总时长");
        }
    }

    /// 整排平移不跳，插队才跳（用户的报障：插入位置右边那排集体小跳）。
    ///
    /// 判据是"顺序有没有变"：整排平移时所有人新旧格子差一样（逆序 0），
    /// 插队那张跟越过的每一张都构成逆序。
    #[test]
    fn 整排平移不跳插队才跳() {
        // 整排一起往后挪一格（一次摸打里最常见）
        let shift: Vec<(usize, usize)> = (0..13).map(|i| (i, i + 1)).collect();
        for i in 0..13 {
            assert_eq!(crossed(i, i + 1, &shift), 0, "整排平移不该跳");
        }
        // 副露：手牌一次少三格，整排一起往前挪三格 —— 还是平移
        let pong: Vec<(usize, usize)> = (3..13).map(|i| (i, i - 3)).collect();
        for i in 3..13 {
            assert_eq!(crossed(i, i - 3, &pong), 0, "整排平移三格也不跳");
        }
        // 插队：最右边那张（摸进来的）插到第 2 格，越过了 2..=11
        let mut insert: Vec<(usize, usize)> = (0..12).map(|i| (i, i)).collect();
        insert[2..].iter_mut().for_each(|(_, now)| *now += 1);
        insert.push((12, 2));
        assert_eq!(crossed(12, 2, &insert), 10, "越过几张就记几对逆序");
        // 它左边那几张没被越过
        assert_eq!(crossed(0, 0, &insert), 0);
        // 插到最右边（紧挨着）不算插队：没有越过任何人
        let mut last: Vec<(usize, usize)> = (0..13).map(|i| (i, i)).collect();
        last.push((13, 12));
        assert_eq!(crossed(13, 12, &last), 0);

        // 跳不跳：插队那张跳，被它越过的那些（只挪一格）不跳
        assert!(should_hop(12, 2, &insert), "插队那张要跳");
        assert!(!should_hop(0, 0, &insert), "没动的别跳");
        assert!(
            !should_hop(2, 3, &insert),
            "被越过的那张也会算出逆序，但它只挪一格，不该跳"
        );
        assert!(!should_hop(0, 1, &shift), "整排平移不跳");
        assert!(!should_hop(3, 0, &pong), "整排往前挪三格也不跳");
    }

    /// 打出一张：整排重排时最多只有一张（插队的那张）跳。
    #[test]
    fn 打一张以后最多一张跳() {
        let mut game = Game::new(Rules::shanxi(), 7, crate::play::seats(), 0);
        game.start();
        let mut mem = SceneMemory::default();
        layout(&game, 0, 1, None, &mut mem, Cfg::default());

        let drawn = game.players[0].last_drawn.expect("庄家起手多摸一张");
        let mut others: Vec<Tile> = from_counts(&game.players[0].hand)
            .into_iter()
            .filter(|t| *t != drawn)
            .collect();
        others.sort();

        // 两个方向都验：打最小（插入点在左边）、打最大（插入点在右边）。
        // 用户报的是"插入位置右边的牌集体跳"，所以右边那半必须一起看。
        for discard in [others[0], *others.last().unwrap()] {
            let mut game = Game::new(Rules::shanxi(), 7, crate::play::seats(), 0);
            game.start();
            let mut mem = SceneMemory::default();
            layout(&game, 0, 1, None, &mut mem, Cfg::default());
            game.act(0, Action::discard(discard)).expect("打到手里");
            let after = layout(&game, 0, 1, None, &mut mem, Cfg::default());
            check_hops(&after);
        }
    }

    /// 换手牌投影时**不许**有"空中掉落"。
    ///
    /// 手牌层那排站在 1.46 m 高的半空里（正交/独立相机看着它），桌面那排贴着台呢。
    /// 换层的时候如果拿上一帧的位置当滑动起点，牌就会从天上掉到桌上
    /// （用户 2026-11-18："切到俯视时，手牌有一个空中掉落的动画"）。
    /// 正确做法是摆到位就完事 —— 换层发生在两边都在画面外的时候，本来就看不出切换。
    #[test]
    fn 换手牌投影时不从空中掉下来() {
        let mut game = Game::new(Rules::shanxi(), 7, crate::play::seats(), 0);
        game.start();
        let mut mem = SceneMemory::default();
        let overlay = Cfg {
            hand_layer: true,
            ..Cfg::default()
        };
        let table = Cfg {
            hand_layer: false,
            ..Cfg::default()
        };

        // (这张牌摆在哪, 它从哪儿滑过来——没有滑动就是 None)
        let hands = |ps: &[Placement]| -> Vec<(Vec3, Option<Vec3>)> {
            ps.iter()
                .filter(|p| p.role == Role::Hand && p.spec.seat == Some(0))
                .map(|p| {
                    let from = p.anims.iter().find_map(|a| match a {
                        Anim::Slide { from, .. } => Some(*from),
                        _ => None,
                    });
                    (p.pose.translation, from)
                })
                .collect()
        };

        let first = layout(&game, 0, 1, None, &mut mem, overlay);
        let before = hands(&first);
        assert!(!before.is_empty(), "开局玩家手里得是十三四张");
        let high = before.iter().map(|(p, _)| p.y).fold(0.0f32, f32::max);
        assert!(high > 1.0, "手牌层那排应当在半空（实测最高 {high:.2} m）");

        // 切到桌面那一排：牌落到台呢高度，而且一张都不许滑
        let after = layout(&game, 0, 1, None, &mut mem, table);
        let rows = hands(&after);
        assert_eq!(rows.len(), before.len(), "换层不该多出/少掉牌");
        let high = rows.iter().map(|(p, _)| p.y).fold(0.0f32, f32::max);
        assert!(high < 0.1, "桌面上那排应当贴着台呢（实测最高 {high:.2} m）");
        let sliding: Vec<Vec3> = rows.iter().filter_map(|(_, from)| *from).collect();
        assert!(
            sliding.is_empty(),
            "换投影不该有滑动（那就是空中掉落）：{} 张在滑，起点最高 {:.2} m",
            sliding.len(),
            sliding.iter().map(|p| p.y).fold(0.0f32, f32::max)
        );
    }

    /// 一次重建里，手牌最多一张在跳，而且在动的牌不止一张。
    fn check_hops(after: &[Placement]) {
        {
            let hops = after
                .iter()
                .filter(|p| {
                    p.role == Role::Hand
                        && p.spec.seat == Some(0)
                        && p.anims
                            .iter()
                            .any(|a| matches!(a, Anim::Slide { arc, .. } if *arc > 0.0))
                })
                .count();
            assert!(hops <= 1, "插队只可能有一张，实际跳了 {hops} 张");
            // 在动的牌不止一张（整排在让位），它们都不许跳
            let moving = after
                .iter()
                .filter(|p| {
                    p.role == Role::Hand
                        && p.spec.seat == Some(0)
                        && p.anims.iter().any(|a| matches!(a, Anim::Slide { .. }))
                })
                .count();
            assert!(moving > 1, "整排都在动，实际 {moving} 张");
        }
    }

    /// 找一手"打牌之后直接摸牌"的局面。
    ///
    /// 引擎里"上家打牌 → 下家摸牌"可以是同一个动作，也可以是"有人能碰"的分支
    /// （先问响应，摸牌往后挪）。所以这些测试先去搜一个确凿的局面，别假设一定发生。
    /// 找一手"轮到玩家（座位 0）摸完牌、还没打"的局面。
    fn 玩家刚摸牌的局面() -> Game {
        'search: for seed in 1..300u32 {
            let mut game = Game::new(Rules::shanxi(), seed, crate::play::seats(), 0);
            game.start();
            for _ in 0..4 {
                while matches!(game.pending, Some(Pending::Claim { .. })) {
                    let Some(seat) = game.pending.as_ref().map(|p| p.acting_seat()) else {
                        continue 'search;
                    };
                    if game.act(seat, Action::Pass).is_err() {
                        continue 'search;
                    }
                }
                let Some(Pending::Turn { seat, drawn, .. }) = game.pending.clone() else {
                    continue 'search;
                };
                let tile = drawn.or_else(|| from_counts(&game.players[seat].hand).first().copied());
                let Some(tile) = tile else { continue 'search };
                if game.act(seat, Action::discard(tile)).is_err() {
                    continue 'search;
                }
            }
            // 打了一圈：现在轮到座位 0，而且刚摸完
            if matches!(
                game.pending,
                Some(Pending::Turn {
                    seat: 0,
                    drawn: Some(_),
                    ..
                })
            ) && just_drew(&game)
            {
                return game;
            }
        }
        panic!("找不到这种局面：轮到玩家摸完牌");
    }

    /// 玩家手里本来就有一张 1 万，又摸进来一张同样的 —— 找出这种局面。
    ///
    /// 用户 2026-11-23 报的毛病就出在这儿：**把摸到的那张打出去以后，
    /// 手里留下的那张会原地打滚一下**（它认领了"刚摸到的那张还在飞"的记录，
    /// 于是从牌墙那一格重新飞了一遍）。同款牌分不出谁是谁，只能靠 `nth` 认。
    fn 摸到同款牌的局面() -> (Game, Tile) {
        'search: for seed in 1..400u32 {
            let mut game = Game::new(Rules::shanxi(), seed, crate::play::seats(), 0);
            game.start();
            for _ in 0..8 {
                while matches!(game.pending, Some(Pending::Claim { .. })) {
                    let Some(seat) = game.pending.as_ref().map(|p| p.acting_seat()) else {
                        continue 'search;
                    };
                    if game.act(seat, Action::Pass).is_err() {
                        continue 'search;
                    }
                }
                let Some(Pending::Turn { seat, drawn, .. }) = game.pending.clone() else {
                    continue 'search;
                };
                // 开局那 14 张不是"摸"的（日志还是空的），那种局面验不到这条
                if seat == 0
                    && !game.log.is_empty()
                    && let Some(drawn) = drawn
                {
                    let count = from_counts(&game.players[0].hand)
                        .iter()
                        .filter(|t| **t == drawn)
                        .count();
                    if count >= 2 {
                        return (game, drawn);
                    }
                }
                let tile = drawn.or_else(|| from_counts(&game.players[seat].hand).first().copied());
                let Some(tile) = tile else { continue 'search };
                if game.act(seat, Action::discard(tile)).is_err() {
                    continue 'search;
                }
            }
        }
        panic!("找不到这种局面：摸到一张手里已有的牌");
    }

    /// 打掉摸到的那张同款牌以后，**留下的那张不许再飞一次**（原地打滚）。
    #[test]
    fn 打掉摸到的同款牌_留下的那张不重新飞() {
        let (mut game, drawn) = 摸到同款牌的局面();
        let mut mem = SceneMemory::default();
        // 第一帧：刚摸到 → 最后一张演"从牌墙飞过来"，并记一条还在飞的记录
        let _ = layout(&game, 0, 1, None, &mut mem, Cfg::default());
        assert!(!mem.flying.is_empty(), "刚摸到的那张应该有一条在飞记录");
        assert!(
            game.act(0, Action::discard(drawn)).is_ok(),
            "打掉摸到的那张"
        );
        let ps = layout(&game, 0, 1, None, &mut mem, Cfg::default());
        let left = ps
            .iter()
            .find(|p| matches!(p.key, PlaceKey::Hand { seat: 0, tile, .. } if tile == drawn))
            .expect("手里还留着一张同款");
        let flies: Vec<&Anim> = left
            .anims
            .iter()
            .filter(|a| matches!(a, Anim::Fly { .. } | Anim::Rise { .. }))
            .collect();
        assert!(flies.is_empty(), "留下的同款牌不该再飞一次：{flies:?}");
    }

    /// 别家摸到同款牌、再把摸到的那张打掉：留下的那张同样不许重新飞。
    ///
    /// 别家那手没法按"最后一格"认出摸到的是哪张（引擎里手牌只是计数），
    /// 只能按牌面认 —— 所以**认的时候必须挑同款里最后一张**，飞的那张和
    /// `flying` 记录里那条才指同一个身份；否则打掉以后留下的那张会对上记录，
    /// 又从牌墙飞一遍（跟玩家那手是同一个毛病）。
    #[test]
    fn 别家打掉摸到的同款牌_留下的那张不重新飞() {
        'search: for seed in 1..400u32 {
            let mut game = Game::new(Rules::shanxi(), seed, crate::play::seats(), 0);
            game.start();
            for _ in 0..10 {
                while matches!(game.pending, Some(Pending::Claim { .. })) {
                    let Some(seat) = game.pending.as_ref().map(|p| p.acting_seat()) else {
                        continue 'search;
                    };
                    if game.act(seat, Action::Pass).is_err() {
                        continue 'search;
                    }
                }
                let Some(Pending::Turn { seat, drawn, .. }) = game.pending.clone() else {
                    continue 'search;
                };
                let Some(drawn) = drawn else { continue 'search };
                // 只管普通别家（自己那手、报听那家各有各的摆法）
                let plain = seat != 0 && !game.players[seat].declared && !game.log.is_empty();
                let dup = from_counts(&game.players[seat].hand)
                    .iter()
                    .filter(|t| **t == drawn)
                    .count()
                    >= 2;
                if plain && dup {
                    let mut mem = SceneMemory::default();
                    let _ = layout(&game, 0, 1, None, &mut mem, Cfg::default());
                    assert!(!mem.flying.is_empty(), "别家刚摸到的那张应该有在飞记录");
                    assert!(game.act(seat, Action::discard(drawn)).is_ok());
                    let ps = layout(&game, 0, 1, None, &mut mem, Cfg::default());
                    let left = ps
                        .iter()
                        .find(|p| {
                            matches!(p.key, PlaceKey::Hand { seat: s, tile, .. } if s == seat && tile == drawn)
                        })
                        .expect("手里还留着一张同款");
                    let flies: Vec<&Anim> = left
                        .anims
                        .iter()
                        .filter(|a| matches!(a, Anim::Fly { .. } | Anim::Rise { .. }))
                        .collect();
                    assert!(flies.is_empty(), "留下的同款牌不该再飞一次：{flies:?}");
                    return;
                }
                if game.act(seat, Action::discard(drawn)).is_err() {
                    continue 'search;
                }
            }
        }
        panic!("找不到这种局面：别家摸到手里已有的牌");
    }

    /// 别家出牌：起点必须是**打出去的那张牌自己那一格**，不是手牌行最右端。
    ///
    /// 用户 2026-11-23 的观察："AI 出牌，牌是从最右侧固定位置飞出，而不是它的真实位置"。
    /// 以前 `discard_entry` 的起点写死成"打完剩几张 + 1"那一格 —— 那是刚摸进来那张的
    /// 位置；AI 打手里别的牌时，牌就从最右边凭空冒出来。
    #[test]
    fn 别家出牌从自己那一格飞出去() {
        'search: for seed in 1..400u32 {
            let mut game = Game::new(Rules::shanxi(), seed, crate::play::seats(), 0);
            game.start();
            for _ in 0..10 {
                while matches!(game.pending, Some(Pending::Claim { .. })) {
                    let Some(seat) = game.pending.as_ref().map(|p| p.acting_seat()) else {
                        continue 'search;
                    };
                    if game.act(seat, Action::Pass).is_err() {
                        continue 'search;
                    }
                }
                let Some(Pending::Turn {
                    seat,
                    drawn: Some(drawn),
                    ..
                }) = game.pending.clone()
                else {
                    continue 'search;
                };
                let plain = seat != 0 && !game.players[seat].declared && !game.log.is_empty();
                if plain {
                    // 故意打**手里中间那张**：它不在最右端，旧写法一定露馅
                    let hand = from_counts(&game.players[seat].hand);
                    let Some(&pick) = hand.get(hand.len() / 2) else {
                        continue 'search;
                    };
                    let mut mem = SceneMemory::default();
                    let _ = layout(&game, 0, 1, None, &mut mem, Cfg::default());
                    let (slot_before, count_before) = {
                        let slots: Vec<(Tile, usize)> = mem
                            .hand_pos
                            .iter()
                            .filter_map(|(k, (_, slot))| match k {
                                PlaceKey::Hand { seat: s, tile, .. } if *s == seat => {
                                    Some((*tile, *slot))
                                }
                                _ => None,
                            })
                            .collect();
                        let count = slots.iter().map(|(_, s)| *s).max().unwrap_or(0) + 1;
                        let slot = slots
                            .iter()
                            .filter(|(t, _)| *t == pick)
                            .map(|(_, s)| *s)
                            .max()
                            .unwrap_or(0);
                        (slot, count)
                    };
                    if slot_before + 1 >= count_before {
                        // 挑中的正好在最右端：这个局面验不出问题，换一局
                        if game.act(seat, Action::discard(drawn)).is_err() {
                            continue 'search;
                        }
                        continue;
                    }
                    assert!(
                        game.act(seat, Action::discard(pick)).is_ok(),
                        "打掉中间那张"
                    );
                    let ps = layout(&game, 0, 1, None, &mut mem, Cfg::default());
                    let from = ps.iter().find_map(|p| match p.key {
                        PlaceKey::Discard { seat: s, .. } if s == seat => {
                            p.anims.iter().find_map(|a| match a {
                                Anim::DiscardEntry { from, .. } => Some(*from),
                                _ => None,
                            })
                        }
                        _ => None,
                    });
                    let Some(from) = from else {
                        continue 'search;
                    };
                    let want = scene::hand_pose(seat, slot_before, count_before).translation;
                    let right_end =
                        scene::hand_pose(seat, count_before - 1, count_before).translation;
                    assert!(
                        (from.translation - want).length() < 1e-3,
                        "出手位置 ({:.3}, {:.3}) 应该是那一格 ({:.3}, {:.3})",
                        from.translation.x,
                        from.translation.z,
                        want.x,
                        want.z
                    );
                    assert!(
                        (from.translation - right_end).length() > 0.02,
                        "起点不该是最右端那一格（旧写法）"
                    );
                    return;
                }
                if game.act(seat, Action::discard(drawn)).is_err() {
                    continue 'search;
                }
            }
        }
        panic!("找不到这种局面：别家摸完牌、手里能有中间那张可打");
    }

    /// 报听那家**摸啥打啥**：摸到的那张本来就摆在最右端，所以它出牌就该从最右端飞 ——
    /// 这跟"从那张牌自己那一格飞"是同一条规则，不是两套。
    ///
    /// 盯的是"改完以后报听那家没被带歪"：手牌锁死 + 摸到的那张在最右端时，
    /// `discard_origin` 必须仍然给"最右端那一格"，跟旧写法一模一样。
    #[test]
    fn 报听那家出牌仍然从最右端飞() {
        let seat = 1;
        let tiles: Vec<Tile> = (0..13).map(Tile::new).collect();
        let drawn = tiles[12]; // 摸到一张手里本来就有的（最坏的情况：同款）
        // 上一帧的记忆：13 张锁死的手牌占 0..12 格，摸到的那张单独摆在最右端（第 13 格）
        let mut mem = SceneMemory::default();
        for (slot, tile) in tiles.iter().enumerate() {
            mem.hand_pos.insert(
                PlaceKey::Hand {
                    seat,
                    tile: *tile,
                    nth: 0,
                },
                (Vec3::ZERO, slot),
            );
        }
        mem.hand_pos.insert(
            PlaceKey::Hand {
                seat,
                tile: drawn,
                nth: 1,
            },
            (Vec3::ZERO, 13),
        );
        let (slot, count) = discard_origin(&mem, seat, drawn, 13);
        assert_eq!(
            (slot, count),
            (13, 14),
            "报听那家摸到的那张该在第 13 格、共 14 张"
        );
        // 跟旧写法（`打完剩几张 + 1`）落点必须完全一样
        let now = scene::hand_pose(seat, slot, count).translation;
        let old = scene::hand_pose(seat, 13, 14).translation;
        assert!(
            (now - old).length() < 1e-6,
            "报听那家被带歪了：{now:?} vs {old:?}"
        );
    }

    /// 摸和打是同一步做完的时候，上一帧根本没摆过那张牌（没有记录）：
    /// 这时候退回"最右端那一格"—— 也就是旧行为，不比以前差。
    #[test]
    fn 没有上一帧记录时退回最右端() {
        let mem = SceneMemory::default();
        assert_eq!(
            discard_origin(&mem, 1, Tile::new(3), 13),
            (13, 14),
            "没记录就该退回旧写法那一格"
        );
    }

    fn 找到刚摸牌的局面() -> Game {
        'search: for seed in 1..200u32 {
            for id in 0..34u8 {
                let mut game = Game::new(Rules::shanxi(), seed, crate::play::seats(), 0);
                game.start();
                if game.players[0].hand[id as usize] == 0 {
                    continue;
                }
                if game.act(0, Action::discard(Tile::new(id))).is_err() {
                    continue;
                }
                if just_drew(&game) {
                    return game;
                }
                continue 'search;
            }
        }
        panic!("找不到这种局面：打牌后直接摸牌");
    }

    /// 摸牌要等上家那张牌落地。
    #[test]
    fn 摸牌先等上家的牌落地() {
        let game = 找到刚摸牌的局面();
        let draw_delay = |pause: f32| -> f32 {
            let mut mem = SceneMemory::default();
            let cfg = Cfg {
                draw_pause: pause,
                ..Cfg::default()
            };
            let ps = layout(&game, 0, 1, None, &mut mem, cfg);
            let p = ps
                .iter()
                .find(|p| {
                    p.role == Role::Hand
                        && p.spec.seat == Some(1)
                        && p.anims.iter().any(|a| matches!(a, Anim::Fly { .. }))
                })
                .expect("下家该有摸牌入场");
            p.anims
                .iter()
                .find_map(|a| match a {
                    Anim::Fly { delay, .. } => Some(*delay),
                    _ => None,
                })
                .unwrap()
        };
        assert!(
            (draw_delay(0.43) - 0.43).abs() < 1e-6,
            "摸牌应当等上家的牌落地"
        );
        assert_eq!(draw_delay(0.0), 0.0, "关掉停顿就是立刻摸");
    }

    /// 让位得等摸牌，不能抢在上家弃牌前面（用户报的动画顺序瑕疵）。
    ///
    /// 引擎把"上家打牌 + 下家摸牌"塞进同一步：重建那一刻，上家那张牌才开始飞，
    /// 而下一家整排手牌已经开始腾位置了 —— 看着像"手先动，牌后到"。
    /// 正确顺序：上家的牌落地（`DISCARD_FLY` = 0.26 s）→ 停一下（0.43 s）
    /// → 下家摸的牌入场 **同时** 整排让位。
    #[test]
    fn 让位跟摸牌一起而不是跟上家弃牌一起() {
        // 打出去不一定就轮到下家摸（别人能碰时要先问响应），所以先搜一个确凿的局面
        let mut found = None;
        'search: for seed in 1..200u32 {
            for id in 0..34u8 {
                let mut game = Game::new(Rules::shanxi(), seed, crate::play::seats(), 0);
                game.start();
                let mut mem = SceneMemory::default();
                // 先摆一次：记住各家手牌这一帧摆在哪，下一手才有"从哪儿滑过来"
                layout(&game, 0, 1, None, &mut mem, Cfg::default());
                if game.players[0].hand[id as usize] == 0 {
                    continue;
                }
                if game.act(0, Action::discard(Tile::new(id))).is_err() || !just_drew(&game) {
                    continue;
                }
                found = Some((game, mem));
                break 'search;
            }
        }
        let (game, mut mem) = found.expect("找不到'打牌后直接摸牌'的局面");

        let pause = 0.43;
        let cfg = Cfg {
            draw_pause: pause,
            ..Cfg::default()
        };
        let after = layout(&game, 0, 1, None, &mut mem, cfg);

        let slide_delays = |seat: usize| -> Vec<f32> {
            after
                .iter()
                .filter(|p| p.role == Role::Hand && p.spec.seat == Some(seat))
                .filter_map(|p| {
                    p.anims.iter().find_map(|a| match a {
                        Anim::Slide { delay, .. } => Some(*delay),
                        _ => None,
                    })
                })
                .collect()
        };

        let next = slide_delays(1);
        assert!(!next.is_empty(), "下家摸牌要腾出位置，得滑");
        assert!(
            next.iter().all(|d| (*d - pause).abs() < 1e-6),
            "下家让位必须跟摸牌同时出发，实际 {next:?}"
        );

        // 打牌那家自己的补位：**等那张牌飞出去**再合缝。
        //
        // 原来这条断言写的是"立刻重排"，理由是"牌已经离手了"。可用户 2026-11-30
        // 从特写里看出来的正是它的反面：牌还在半空飞，手里那条缝已经合上了。
        // 正常速度下只是一闪，把飞行放慢 8 倍跟拍时非常明显。
        let mine = slide_delays(0);
        assert!(!mine.is_empty(), "打牌那家剩下的手牌要重排");
        assert!(
            mine.iter().all(|d| (*d - DISCARD_FLY).abs() < 1e-6),
            "自己打牌后的补位要等弃牌落地（{DISCARD_FLY} s），实际 {mine:?}"
        );

        // 整条时间轴：弃牌 0.000 → 0.260 落地；让位和摸牌都在 0.430 起步。
        // 也就是"上家的牌落地以后还停 0.17 s，下家才动手"，顺序不会反。
        assert!(
            DISCARD_FLY < pause,
            "弃牌还没落地，下家就该开始动了（{DISCARD_FLY} vs {pause}）"
        );
    }

    /// 换局要把"演过没有"的记忆清干净：那些记的是日志下标，新一局从头开始。
    #[test]
    fn 换局以后动画照演() {
        let mut game = Game::new(Rules::shanxi(), 7, crate::play::seats(), 0);
        game.start();
        let drawn = game.players[0].last_drawn.expect("庄家起手多一张");
        game.act(0, Action::discard(drawn)).expect("打出去");
        let mut mem = SceneMemory::default();
        let _ = layout(&game, 0, 1, None, &mut mem, Cfg::default());

        // 同一份记忆，换到"下一局"：上一局的日志下标不该挡住这一局的动画
        let mut next = Game::new(Rules::shanxi(), 9, crate::play::seats(), 0);
        next.start();
        let drawn = next.players[0].last_drawn.expect("庄家起手多一张");
        next.act(0, Action::discard(drawn)).expect("打出去");
        let ps = layout(&next, 1, 1, None, &mut mem, Cfg::default());
        let entry = ps.iter().filter(|p| {
            p.role == Role::Hand
                && p.anims
                    .iter()
                    .any(|a| matches!(a, Anim::Fly { .. } | Anim::Rise { .. }))
        });
        assert!(entry.count() > 0, "新一局的摸牌动画被上一局的记忆挡掉了");
    }

    /// 弃牌的"落下"只演一次：中间别人点"过"再重建，不该又落一遍（用户报的瑕疵）。
    #[test]
    fn 弃牌落下只演一次() {
        let drops = |ps: &[Placement]| {
            ps.iter()
                .filter(|p| p.role == Role::Discard)
                .filter(|p| {
                    p.anims
                        .iter()
                        .any(|a| matches!(a, Anim::DiscardEntry { .. }))
                })
                .count()
        };

        let mut game = Game::new(Rules::shanxi(), 7, crate::play::seats(), 0);
        game.start();
        let drawn = game.players[0].last_drawn.expect("庄家起手多一张");
        game.act(0, Action::discard(drawn)).expect("打出去");

        let mut mem = SceneMemory::default();
        let ps = layout(&game, 0, 1, None, &mut mem, Cfg::default());
        assert_eq!(drops(&ps), 1, "刚打出的那张要落一下");

        // 同一局面再摆一遍（同一次重建被触发两次）——不该再演
        let ps = layout(&game, 0, 1, None, &mut mem, Cfg::default());
        assert_eq!(drops(&ps), 0, "同一局面重建两次，落下动画不该重播");

        // 有人能碰/杠："过"一声也会重建 —— 旧的那张更不该再落
        while matches!(game.pending, Some(Pending::Claim { .. })) {
            let seat = game.pending.as_ref().unwrap().acting_seat();
            game.act(seat, Action::Pass).expect("过");
            let ps = layout(&game, 0, 1, None, &mut mem, Cfg::default());
            assert_eq!(drops(&ps), 0, "点「过」之后旧弃牌不该重新落下");
        }
    }

    /// 最新的那张弃牌**不许抬起来**，标记靠旁边那支箭头。
    ///
    /// 用户把抬 6 mm 那个标记看成了"动画卡在中间状态、牌悬在半空" ——
    /// 位置一动手就容易被当成动画没演完。
    #[test]
    fn 最新弃牌不动位置() {
        let mut game = Game::new(Rules::shanxi(), 11, crate::play::seats(), 0);
        game.start();
        let first = game.players[0].last_drawn.expect("庄家起手多一张");
        game.act(0, Action::discard(first)).expect("打出去");
        let mut mem = SceneMemory::default();
        let ps = layout(&game, 0, 1, None, &mut mem, Cfg::default());

        let discards: Vec<&Placement> = ps.iter().filter(|p| p.role == Role::Discard).collect();
        assert_eq!(discards.len(), 1);
        let last = discards[0];
        assert!(last.spec.marked, "唯一那张弃牌该带箭头标记");
        // 位置就是弃牌行本身，一点都不能偏
        let slot = scene::discard_pose(0, 0, 1);
        assert!(
            (last.pose.translation - slot.translation).length() < 1e-6,
            "最新弃牌被抬离了弃牌行：{:?} vs {:?}",
            last.pose.translation,
            slot.translation
        );
        // 只标一张
        assert_eq!(ps.iter().filter(|p| p.spec.marked).count(), 1, "只能标一张");

        // 下家打一张：标记要跟着移动过去，旧的恢复原样
        let Some(Pending::Turn { seat, options, .. }) = game.pending.clone() else {
            panic!("轮到下家摸牌了");
        };
        let next = options
            .forced
            .or_else(|| from_counts(&game.players[seat].hand).first().copied())
            .expect("手里有牌");
        game.act(seat, Action::discard(next)).expect("下家打一张");

        let ps = layout(&game, 0, 1, None, &mut mem, Cfg::default());
        let marked: Vec<&Placement> = ps.iter().filter(|p| p.spec.marked).collect();
        assert_eq!(marked.len(), 1, "带标记的那张只能有一张");
        assert_eq!(
            marked[0].key,
            PlaceKey::Discard { seat, index: 0 },
            "标记该跟到最新那一张（而且是下家的第一张）"
        );
    }

    /// 箭头：躺在最新那张弃牌**朝桌心那一侧的边上**（屏幕上是牌的顶部）、
    /// 尖朝回指着它，不许压到牌、不许出桌。
    #[test]
    fn 最新弃牌旁边有箭头() {
        for seat in 0..4 {
            for index in [0usize, 3, 5, 6, 12, 17] {
                let tile = scene::discard_pose(seat, index, index + 1).translation;
                let tip = scene::marker_tip(seat, tile);
                let facing = scene::seat_facing(seat);
                let local = |p: Vec3| facing.inverse() * p;

                // 1) 躺着：贴着台呢，不许立起来（立起来就成了"悬空"那类问题）
                assert!(
                    (0.0..=3.0 * scene::MARKER_HEIGHT).contains(&(tip.y - scene::TABLE_TOP_Y)),
                    "座位{seat}#{index}：箭头离台呢 {:.4}",
                    tip.y - scene::TABLE_TOP_Y
                );
                // 2) 在牌**朝桌心**那一侧的边上、留一条缝，且在同一列上
                let (t, a) = (local(tile), local(tip));
                let gap = t.z - scene::TILE_H / 2.0 - a.z;
                assert!(
                    (gap - scene::MARKER_GAP).abs() < 1e-5,
                    "座位{seat}#{index}：箭头离牌边 {gap:.4}，该是 {:.4}",
                    scene::MARKER_GAP
                );
                assert!(
                    a.z < t.z,
                    "座位{seat}#{index}：箭头该在牌的靠桌心一侧（z 更小），却在外侧"
                );
                assert!(
                    (a.x - t.x).abs() < 1e-5,
                    "座位{seat}#{index}：箭头该在牌正前方那一列上"
                );

                // 3) 两根杆：都从尖往右张开，最远端比尖端离牌**更远**（= 尖指着牌）
                let bars = scene::discard_marker_bars(seat, tile);
                let d_tip = (tip - tile).length();
                for (i, bar) in bars.iter().enumerate() {
                    let far = bar.translation + bar.rotation * Vec3::X * scene::MARKER_ARM / 2.0;
                    assert!(
                        (far - tile).length() > d_tip,
                        "座位{seat}#{index} 第{i}根：箭头反了"
                    );
                    // 杆都在桌面内
                    let p = local(far);
                    assert!(
                        p.x.abs() <= scene::TABLE_SIZE / 2.0
                            && p.z.abs() <= scene::TABLE_SIZE / 2.0,
                        "座位{seat}#{index}：箭头出了桌子 {p:?}"
                    );
                }
                // 4) 两根杆对"牌中线"对称（看着才像一支箭头）
                let (b0, b1) = (local(bars[0].translation), local(bars[1].translation));
                assert!((b0.x + b1.x - 2.0 * a.x).abs() < 1e-5, "箭头不对称");
                assert!((b0.z - b1.z).abs() < 1e-5, "箭头不对称");
            }
        }
    }

    /// 弃牌入场的几何：起点在打牌那家**手牌的右侧**，落点在弃牌行，
    /// 中间横着牌墙 —— 所以直线一定穿墙，只能走抛物线（用户原话：
    /// "起点就是在玩家手牌右侧的……前点和落点中间隔了牌墙，轨迹是抛物线才对"）。
    #[test]
    fn 弃牌从手牌右侧抛物线越过牌墙() {
        // 起点跟着**打出去那张牌自己的格子**走（不再固定在最右端），
        // 所以每一格都要验一遍拱高够不够：手里的牌从哪儿都有
        for (slot, index) in [(0usize, 0usize), (0, 17), (7, 5), (13, 0), (13, 17)] {
            for seat in 0..4 {
                for hand_layer in [true, false] {
                    // `hand_layer` 只影响玩家自己那一家
                    if !hand_layer && seat != 0 {
                        continue;
                    }
                    let to = scene::discard_pose(seat, index, index + 1).translation;
                    let (from, from_rot, arc) = match discard_entry(seat, slot, 14, hand_layer, to)
                    {
                        Anim::DiscardEntry {
                            from,
                            from_rot,
                            arc,
                        } => (from, from_rot, arc),
                        other => panic!("座位{seat}：弃牌该走入场动画，得到 {other:?}"),
                    };
                    let offset = from.translation - to;
                    // 1) 起点在墙外（靠玩家那一侧）
                    assert!(
                        scene::wall_top_at(from.translation, discard_pad()).is_none(),
                        "座位{seat}：起点落在牌墙占位上 —— 牌会从墙里冒出来"
                    );
                    // 2) 直着飞一定穿墙：这条动画不是白拱的
                    let straight_hits = (0..=ARC_SAMPLES)
                        .map(|i| i as f32 / ARC_SAMPLES as f32)
                        .filter(|&k| {
                            scene::wall_top_at(motion::appear_pos(to, offset, k), discard_pad())
                                .is_some()
                        })
                        .count();
                    assert!(
                        straight_hits > 0,
                        "座位{seat}(index={index}, hand_layer={hand_layer})：\
                         起点到落点居然不经过牌墙，那这条抛物线就白拱了"
                    );
                    // 3) 拱高够：任何落在墙上的采样点，牌底都在墙顶之上
                    let half = discard_half_height();
                    for i in 0..=ARC_SAMPLES {
                        let k = i as f32 / ARC_SAMPLES as f32;
                        let p = motion::appear_pos_arc(to, offset, arc, k);
                        if let Some(top) = scene::wall_top_at(p, discard_pad()) {
                            assert!(
                                p.y - half >= top + WALL_CLEARANCE - 1e-6,
                                "座位{seat}(index={index}) k={k:.3}：牌底 {:.3} 低于墙顶 {top:.3} —— 穿墙",
                                p.y - half
                            );
                        }
                        assert!(
                            p.y >= scene::TILE_T / 2.0 - 1e-6,
                            "座位{seat}(index={index}) k={k:.3}：牌陷进桌面了（y={:.3}）",
                            p.y
                        );
                    }
                    // 4) 拱高别太夸张（超过 25 cm 就是"把牌扔上天"）
                    assert!(arc > 0.02 && arc < 0.25, "座位{seat}：拱高 {arc:.3} 不合理");
                    // 5) 起点在**手牌那一行上**；摸牌那一格（最右）才在右手最外
                    if from_rot.is_none() {
                        assert_eq!(seat, 0, "只有玩家自己那家没有世界坐标里的手牌");
                    } else {
                        let local = scene::seat_facing(seat).inverse()
                            * Vec3::new(from.translation.x, 0.0, from.translation.z);
                        assert!(
                            local.z > 0.38,
                            "座位{seat}(slot={slot})：起点该在手牌那一行上（径向 {:.3}）",
                            local.z
                        );
                        if slot == 13 {
                            let right = (scene::seat_facing(seat) * Vec3::X).dot(Vec3::new(
                                from.translation.x,
                                0.0,
                                from.translation.z,
                            ));
                            assert!(
                                right > 0.1,
                                "座位{seat}：摸牌那一格该在手牌右侧（右手方向 {right:.3}）"
                            );
                        }
                    }
                }
            }
        }
    }

    /// 人类玩家的手牌在独立图层里，世界坐标里没有实体：
    /// 起点固定在桌子右下方（屏幕上=手牌右端再往右下）。
    #[test]
    fn 人类玩家从桌子右下方飞牌() {
        let origin = scene::human_discard_origin();
        assert!(origin.x > 0.25, "起点该在桌面右侧：x={:.3}", origin.x);
        assert!(origin.z > 0.4, "起点该在靠近玩家那一边：z={:.3}", origin.z);
        assert!(
            scene::wall_top_at(origin, discard_pad()).is_none(),
            "起点不能落在牌墙里"
        );
        // 落在桌面内（别飞到桌子外面去）
        assert!(origin.x < scene::TABLE_SIZE / 2.0 && origin.z < scene::TABLE_SIZE / 2.0);
        // 比弃牌落点（0.24）和外圈手牌行（0.42）之间的那条缝更靠外一点点：
        // 牌是从玩家这一侧、手背后翻出来的
        let nearest = scene::discard_pose(0, 0, 1).translation;
        assert!(
            origin.z > nearest.z + 0.15,
            "起点该明显比弃牌行更靠近玩家：{:.3} vs {:.3}",
            origin.z,
            nearest.z
        );
    }

    /// 报听那家是"摸完立刻打"（引擎一步做完）：弃牌要从牌墙飞出来，
    /// 不能从右手边滑进来 —— 否则看上去像"没摸牌就打了"。
    #[test]
    fn 报听的自动出牌只演落下那一下() {
        // 一桌：座位 1 报听，座位 0 打一张，然后轮到座位 1 —— 引擎现在**停**在这里
        // 等他打刚摸的那张（`Pending::Turn.forced`），不再替他把摸打做完。
        let mut game = declared_after_discard();

        let mut mem = SceneMemory::default();
        layout(
            &game,
            0,
            1,
            None,
            &mut mem,
            Cfg {
                draw_pause: 0.43,
                ..Cfg::default()
            },
        );

        let forced = game
            .pending
            .as_ref()
            .and_then(|p| p.forced())
            .expect("报听的下家该被锁到刚摸的那张");
        game.act(1, Action::discard(forced)).expect("打出去");

        // 第二步重建：只有"打"，摸那一段上一步已经演完了
        let ps = layout(
            &game,
            0,
            1,
            None,
            &mut mem,
            Cfg {
                draw_pause: 0.43,
                ..Cfg::default()
            },
        );
        let auto = ps
            .iter()
            .rev()
            .find(|p| p.role == Role::Discard && p.spec.seat == Some(1))
            .expect("下家该有一张弃牌");
        assert!(
            !auto
                .anims
                .iter()
                .any(|a| matches!(a, Anim::FlyLeg { .. } | Anim::Fly { .. })),
            "摸牌是上一步演的，这里再补一段幽灵摸就是「凭空又摸了一张」"
        );
        assert!(
            auto.anims
                .iter()
                .any(|a| matches!(a, Anim::DiscardEntry { .. })),
            "报听的人出牌也该从自己手里飞出来，跟别人一样"
        );
    }

    /// 掉帧/卡顿时"摸"和"打"会挤在同一次重建里（引擎升级前是常态）。
    /// 这种情况下两条事件的分隔没了，只能靠幽灵摸牌把"先摸后打"补回来。
    #[test]
    fn 摸打挤在同一帧时补幽灵摸牌() {
        let mut game = declared_after_discard();
        let forced = game.pending.as_ref().and_then(|p| p.forced()).unwrap();
        game.act(1, Action::discard(forced)).expect("打出去");

        // 一次重建看两条事件：`SceneMemory` 是新的
        let ps = layout(
            &game,
            0,
            1,
            None,
            &mut SceneMemory::default(),
            Cfg {
                draw_pause: 0.43,
                ..Cfg::default()
            },
        );
        let auto = ps
            .iter()
            .rev()
            .find(|p| p.role == Role::Discard && p.spec.seat == Some(1))
            .expect("下家该有一张弃牌");
        let ghost = auto
            .anims
            .iter()
            .find_map(|a| match a {
                Anim::FlyLeg { from, delay, .. } => Some((*from, *delay)),
                _ => None,
            })
            .expect("补出「摸」的那一段");
        let fly = auto
            .anims
            .iter()
            .find_map(|a| match a {
                Anim::Fly { src, delay, .. } => Some((*src, *delay)),
                _ => None,
            })
            .expect("弃牌要从手上飞进弃牌区");
        assert!(
            !auto
                .anims
                .iter()
                .any(|a| matches!(a, Anim::DiscardEntry { .. })),
            "不该再走「从手里飞出来」那套"
        );
        assert!((ghost.1 - 0.43).abs() < 1e-6, "摸牌段在停顿之后");
        // 打牌段等幽灵飞完：幽灵飞多久由距离决定，不是固定值
        let ghost_dur = crate::deal::fly_secs((fly.0.translation - ghost.0.translation).length());
        assert!(
            (fly.1 - (0.43 + ghost_dur)).abs() < 1e-6,
            "打牌段在摸牌段之后（幽灵飞 {ghost_dur:.3}s）"
        );
        assert!(
            (fly.0.translation - ghost.0.translation).length() > 0.1,
            "摸牌段从牌墙出发（不是原地）"
        );
    }

    /// 造一个"座位 1 报听、座位 0 打完牌轮到他"的局面。
    fn declared_after_discard() -> Game {
        for seed in 1..400u32 {
            for id in 0..34u8 {
                let mut game = Game::new(Rules::shanxi(), seed, crate::play::seats(), 0);
                game.start();
                if game.players[0].hand[id as usize] == 0 {
                    continue;
                }
                game.players[1].declared = true;
                if game.act(0, Action::discard(Tile::new(id))).is_err() {
                    continue;
                }
                // 不能有人能碰/胡座位 0 的牌，否则停的是响应窗口
                if matches!(
                    game.pending,
                    Some(majiang_core::engine::Pending::Turn { seat: 1, .. })
                ) {
                    return game;
                }
            }
        }
        panic!("找不到这种局面：下家报听后轮到他打牌");
    }

    /// 报听（手牌锁死）以后摸到的那张：**不进排序序列**，单独摆在最右边留一条缝。
    ///
    /// 用户 2026-11-20："AI 听牌后摸到的牌会先放入手牌的正确位置（排序后），然后再打出。
    /// 实际上听牌后手牌应当锁死，摸到的牌应当在手牌最右侧短暂停留，然后打出。"
    #[test]
    fn 报听后摸到的牌不进手牌序列() {
        let game = declared_after_discard();
        let Some(majiang_core::engine::Pending::Turn {
            seat: 1,
            drawn: Some(drawn),
            ..
        }) = game.pending.clone()
        else {
            panic!("这一手该是\"座位 1 摸完了\"");
        };
        let ps = layout(
            &game,
            0,
            1,
            None,
            &mut SceneMemory::default(),
            Cfg::default(),
        );
        let hand: Vec<&Placement> = ps
            .iter()
            .filter(|p| matches!(p.key, PlaceKey::Hand { seat: 1, .. }))
            .collect();
        assert_eq!(hand.len(), 14, "报听那家手里该是 14 张（摸了一张）");
        let last = *hand.last().unwrap();
        assert_eq!(last.tile, drawn, "最右边那张应该就是刚摸的");
        // 位置 = 13 张那排的右边缘之外，再留一条缝
        let mut want = scene::hand_lay_pose(1, 12, 13);
        want.translation +=
            scene::seat_facing(1) * Vec3::X * (scene::TILE_PITCH + scene::HAND_DRAWN_GAP);
        assert!(
            (last.pose.translation - want.translation).length() < 1e-6,
            "摸到的牌该单独摆在 13 张的右手边（{:?} vs {:?}）",
            last.pose.translation,
            want.translation
        );
        // **锁死的那 13 张一张都不许挪**：跟"手里只有 13 张时"的位置完全一样
        for (i, p) in hand.iter().take(13).enumerate() {
            let base = scene::hand_lay_pose(1, i, 13);
            assert!(
                (p.pose.translation - base.translation).length() < 1e-6,
                "第 {i} 张被挪动了：{:?} vs {:?}",
                p.pose.translation,
                base.translation
            );
        }
        // 而且跟前面那格之间**多出一条缝**
        let prev = hand[12].pose.translation;
        let dist = (last.pose.translation - prev).length();
        assert!(
            dist > scene::TILE_PITCH * 1.2,
            "摸牌缝没留出来（间距 {dist:.4}，牌距 {:.4}）",
            scene::TILE_PITCH
        );
    }

    /// 报听后摸到一张**手里已经有的同牌面**：不能当成两张一起"摸到"。
    ///
    /// 用户 2026-11-20："如果摸到的牌与手牌是相同的花色，手牌里的那张牌会消失，
    /// 然后牌墙上有两张牌飞到了对应的位置。" 根因是入场动画按**牌面**认「刚摸的那张」，
    /// 同牌面两张都命中。
    #[test]
    fn 报听后摸到同牌面不会认错两张() {
        // 找一个「座位 1 报听、摸到的牌手里本来就有」的局面
        let mut found = None;
        for seed in 1..600u32 {
            for id in 0..34u8 {
                let mut game = Game::new(Rules::shanxi(), seed, crate::play::seats(), 0);
                game.start();
                if game.players[0].hand[id as usize] == 0 {
                    continue;
                }
                game.players[1].declared = true;
                if game.act(0, Action::discard(Tile::new(id))).is_err() {
                    continue;
                }
                let Some(majiang_core::engine::Pending::Turn {
                    seat: 1,
                    drawn: Some(d),
                    ..
                }) = game.pending.clone()
                else {
                    continue;
                };
                if game.players[1].hand[d.id()] >= 1 {
                    found = Some(game);
                    break;
                }
            }
            if found.is_some() {
                break;
            }
        }
        let game = found.expect("找不到「报听后摸到同牌面」的局面");
        let Some(majiang_core::engine::Pending::Turn {
            seat: 1,
            drawn: Some(drawn),
            ..
        }) = game.pending.clone()
        else {
            unreachable!()
        };
        let ps = layout(
            &game,
            0,
            1,
            None,
            &mut SceneMemory::default(),
            Cfg::default(),
        );
        let hand: Vec<&Placement> = ps
            .iter()
            .filter(|p| matches!(p.key, PlaceKey::Hand { seat: 1, .. }))
            .collect();
        assert_eq!(hand.len(), 14);
        // 同牌面两张都在：13 张序列里那张 + 最右边那张
        let same: Vec<&&Placement> = hand.iter().filter(|p| p.tile == drawn).collect();
        assert_eq!(same.len(), 2, "同牌面的两张都得在桌上（{:?}）", drawn);
        assert_eq!(hand[13].tile, drawn, "最右边那张才是刚摸的");
        // **只有最右边那一张**带入场动画（飞牌/升起）
        let with_entry: Vec<usize> = hand
            .iter()
            .enumerate()
            .filter(|(_, p)| {
                p.anims.iter().any(|a| {
                    matches!(
                        a,
                        Anim::Fly { .. } | Anim::Rise { .. } | Anim::FlyLeg { .. }
                    )
                })
            })
            .map(|(i, _)| i)
            .collect();
        assert_eq!(
            with_entry,
            vec![13],
            "只有「刚摸的那张」该有入场动画，实际带动画的是 {with_entry:?}"
        );
    }

    /// 对照：**没报听**的时候，摸到的那张照常归位排序（不单独摆在右边）。
    #[test]
    fn 没报听时摸到的牌照常归位() {
        let mut game = declared_after_discard();
        game.players[1].declared = false;
        let Some(majiang_core::engine::Pending::Turn {
            seat: 1,
            drawn: Some(drawn),
            ..
        }) = game.pending.clone()
        else {
            panic!("这一手该是\"座位 1 摸完了\"");
        };
        let ps = layout(
            &game,
            0,
            1,
            None,
            &mut SceneMemory::default(),
            Cfg::default(),
        );
        let hand: Vec<&Placement> = ps
            .iter()
            .filter(|p| matches!(p.key, PlaceKey::Hand { seat: 1, .. }))
            .collect();
        assert_eq!(hand.len(), 14);
        // 摸到的牌应该落在它"排好序该在"的那一格上
        let mut sorted = from_counts(&game.players[1].hand);
        sorted.sort();
        let rank = sorted
            .iter()
            .position(|t| *t == drawn)
            .expect("手里该有这张");
        assert_eq!(
            hand[rank].tile, drawn,
            "没报听时该按牌面排在序列里（第 {rank} 格）"
        );
        // 最后一格没有额外的缝
        let want = scene::hand_pose(1, 13, 14).translation;
        assert!(
            (hand[13].pose.translation - want).length() < 1e-6,
            "没报听时不该留摸牌缝"
        );
    }

    /// 和牌时扣倒的手牌只能翻面：它已经躺平了，再走"从立牌倒下"会扭成一团麻花。
    #[test]
    fn 扣倒的牌和牌时只翻面() {
        let mut game = Game::new(Rules::shanxi(), 7, crate::play::seats(), 0);
        game.start();
        game.players[1].declared = true;
        let drawn = game.players[0].last_drawn.expect("庄家起手多一张");
        game.act(0, Action::discard(drawn)).expect("打出去");
        // 直接把它摆成"一局结束"的样子
        game.phase = Phase::Ended;
        game.result = Some(RoundResult::Draw);

        let ps = layout(
            &game,
            0,
            1,
            None,
            &mut SceneMemory::default(),
            Cfg::default(),
        );
        let hand: Vec<&Placement> = ps
            .iter()
            .filter(|p| p.role == Role::Hand && p.spec.seat == Some(1))
            .collect();
        assert!(!hand.is_empty());
        assert!(
            hand.iter()
                .all(|p| p.anims.iter().any(|a| matches!(a, Anim::Flip { .. }))),
            "扣倒的牌摊开时应当翻面"
        );
        assert!(
            hand.iter()
                .all(|p| !p.anims.iter().any(|a| matches!(a, Anim::Fall { .. }))),
            "已经躺平的牌不能再倒一次"
        );

        // 摊开必须是"躺平、**面朝上**"：牌身是个壳，面朝下又没挂牌背时，
        // 从背面看就是空的 —— 用户截图里那种"只剩四个边框"
        let up = scene::hand_reveal_pose(1, 0, hand.len());
        let down = scene::hand_lay_pose(1, 0, hand.len());
        for p in &hand {
            assert!(p.spec.face_up, "摊开的牌要贴正面");
            assert!(
                p.pose.rotation.dot(up.rotation).abs() > 0.999,
                "摊开的朝向要面朝上"
            );
            assert!(
                (p.pose.translation.y - up.translation.y).abs() < 1e-6,
                "躺平的高度对不上"
            );
            let from = p.anims.iter().find_map(|a| match a {
                Anim::Flip { from, .. } => Some(*from),
                _ => None,
            });
            assert!(
                from.is_some_and(|f| f.dot(down.rotation).abs() > 0.999),
                "翻面应当从背朝上开始"
            );
        }
    }

    /// 报听扣倒：**只扣别家**，自己那手还要看得见；而且只演一次。
    #[test]
    fn 报听只扣别家的牌() {
        let mut game = Game::new(Rules::shanxi(), 7, crate::play::seats(), 0);
        game.start();
        // 直接造一个"座位上家（1）报听"的局面：布局只看状态和日志
        game.players[1].declared = true;
        game.log.push(Event {
            kind: EventKind::Declare,
            seat: Some(1),
            tile: None,
            self_draw: false,
            replacement: false,
            kong_kind: None,
            from: None,
            reason: None,
        });

        let declares = |ps: &[Placement]| {
            ps.iter()
                .filter(|p| p.anims.iter().any(|a| matches!(a, Anim::Declare { .. })))
                .count()
        };
        let mut mem = SceneMemory::default();
        let ps = layout(&game, 0, 1, None, &mut mem, Cfg::default());

        // 上家那手：躺平、背朝上，而且有扣倒动画
        let theirs: Vec<&Placement> = ps
            .iter()
            .filter(|p| p.role == Role::Hand && p.spec.seat == Some(1))
            .collect();
        assert!(!theirs.is_empty());
        for p in &theirs {
            assert!(!p.spec.face_up, "报听那家要扣倒（只看得到牌背）");
            assert!(
                p.anims.iter().any(|a| matches!(a, Anim::Declare { .. })),
                "扣倒要演一下"
            );
        }
        assert_eq!(declares(&ps), theirs.len(), "只有报听那家扣倒");

        // 自己那手：照旧看得见牌面，也不该有扣倒动画
        let own: Vec<&Placement> = ps
            .iter()
            .filter(|p| p.role == Role::Hand && p.spec.seat == Some(0))
            .collect();
        for p in &own {
            assert!(p.spec.face_up, "自己的牌要看得到");
            assert!(!p.anims.iter().any(|a| matches!(a, Anim::Declare { .. })));
        }

        // 同一局面重建：不再演，但还是扣着
        let ps = layout(&game, 0, 1, None, &mut mem, Cfg::default());
        assert_eq!(declares(&ps), 0, "扣倒只演一次");
        assert!(
            ps.iter()
                .filter(|p| p.role == Role::Hand && p.spec.seat == Some(1))
                .all(|p| !p.spec.face_up),
            "第二遍仍旧扣着"
        );
    }

    /// 自己报听也一样：自己的牌不扣。
    #[test]
    fn 自己报听不扣自己的牌() {
        let mut game = Game::new(Rules::shanxi(), 7, crate::play::seats(), 0);
        game.start();
        game.players[0].declared = true;
        game.log.push(Event {
            kind: EventKind::Declare,
            seat: Some(0),
            tile: None,
            self_draw: false,
            replacement: false,
            kong_kind: None,
            from: None,
            reason: None,
        });
        let mut mem = SceneMemory::default();
        let ps = layout(&game, 0, 1, None, &mut mem, Cfg::default());
        let own: Vec<&Placement> = ps
            .iter()
            .filter(|p| p.role == Role::Hand && p.spec.seat == Some(0))
            .collect();
        assert!(!own.is_empty());
        assert!(own.iter().all(|p| p.spec.face_up), "自己的手牌不能被扣倒");
        assert!(
            own.iter()
                .all(|p| !p.anims.iter().any(|a| matches!(a, Anim::Declare { .. }))),
            "自己的手牌也不该躺平"
        );
    }

    /// "牌消失 → 牌飞走"必须一一对应：墙牌留在原处，等飞行开始的那一帧才消失，
    /// 而且消失的就是飞行起点那一格。
    #[test]
    fn 墙牌和摸牌一一对应() {
        let game = 找到刚摸牌的局面();
        let mut mem = SceneMemory::default();
        let ps = layout(
            &game,
            0,
            1,
            None,
            &mut mem,
            Cfg {
                draw_pause: 0.43,
                ..Cfg::default()
            },
        );
        let keep = ps
            .iter()
            .find(|p| p.role == Role::WallKeep)
            .expect("摸牌前那张墙牌得先留着");
        let at = keep
            .anims
            .iter()
            .find_map(|a| match a {
                Anim::WallTaken { at } => Some(*at),
                _ => None,
            })
            .expect("留着的墙牌要有消失时刻");
        assert!((at - 0.43).abs() < 1e-6, "消失时刻 = 摸牌停顿");

        let fly_src = ps
            .iter()
            .find_map(|p| {
                p.anims.iter().find_map(|a| match a {
                    Anim::Fly { src, .. } => Some(src.translation),
                    _ => None,
                })
            })
            .expect("下家该有摸牌飞行");
        assert!(
            (keep.pose.translation - fly_src).length() < 1e-6,
            "墙牌消失的位置必须就是飞行起点：{:?} vs {fly_src:?}",
            keep.pose.translation
        );

        // 关掉停顿：不留墙牌（摸牌就地开始）
        let mut mem = SceneMemory::default();
        let ps = layout(
            &game,
            0,
            1,
            None,
            &mut mem,
            Cfg {
                draw_pause: 0.0,
                hide_discards: None,
                ..Cfg::default()
            },
        );
        assert!(ps.iter().all(|p| p.role != Role::WallKeep));
    }

    /// 牌墙的入场：**整圈 136 格**从庄家那一段起依次从台呢下面升上来。
    ///
    /// 用户 2026-11-20："起点位于发完牌后的摸牌位置……只有部分牌墙会有升起动画，
    /// 该位置前的牌墙直接出现。" —— 因为被发掉的 53 格以"发牌覆盖层"出现，
    /// 它们没跟着长。现在两层一起按格位错开。
    #[test]
    fn 牌墙按顺序依次长出来() {
        let mut game = Game::new(Rules::shanxi(), 7, crate::play::seats(), 0);
        let plan = DealPlan::for_game(&game);
        game.start();
        let mut mem = SceneMemory::default();
        let ps = layout(&game, 0, 1, Some(&plan), &mut mem, Cfg::default());
        let mut delays: Vec<f32> = ps
            .iter()
            .filter(|p| matches!(p.role, Role::Wall | Role::DealOverlay))
            .filter_map(|p| {
                p.anims.iter().find_map(|a| match a {
                    Anim::Slide { delay, from, .. } => {
                        // 起步应当在台呢下面（比落点低一个 WALL_RISE_FROM）
                        assert!(
                            (p.pose.translation.y - from.y - WALL_RISE_FROM).abs() < 1e-5,
                            "牌墙不是从台呢下面升上来的"
                        );
                        Some(*delay)
                    }
                    _ => None,
                })
            })
            .collect();
        delays.sort_by(f32::total_cmp);
        assert_eq!(
            delays.len(),
            crate::scene::WALL_TOTAL,
            "整圈 136 格都得长出来（剩下的墙 + 发牌覆盖层）"
        );
        assert!(
            (delays[0]).abs() < 1e-6,
            "从第 0 格（庄家那一段的起点）开始长，实际第一张延迟 {:.3}",
            delays[0]
        );
        for w in delays.windows(2) {
            assert!(w[1] >= w[0], "延迟应当递增：{w:?}");
        }
        let last = *delays.last().unwrap();
        assert!(
            (0.45..0.55).contains(&last),
            "最后一张的延迟 {last:.3}s 不在合理范围（放慢之后 82 × 6 ms ≈ 0.49）"
        );
    }

    /// 墙升起的位置**不跟着破口转**：换一副骰子（破口挪到别家墙上），
    /// 第一张升起的牌还是同一格（庄家自己那段墙的起点）。
    ///
    /// 用户 2026-11-22："牌墙现在的升起动画是从切牌位置升起的，然后骰子掉落出数字
    /// 正好卡在切牌位置 —— 暴露了。"
    #[test]
    fn 墙从庄家那头长起来不跟着破口转() {
        use majiang_core::dice::Dice;
        let mut first_pose = None;
        for (a, b) in [(3u8, 6u8), (5, 5), (1, 1)] {
            let mut game = Game::with_dice(
                Rules::shanxi(),
                7,
                crate::play::seats(),
                0,
                Some(Dice::new(a, b)),
            );
            let plan = DealPlan::for_game(&game);
            game.start();
            let mut mem = SceneMemory::default();
            let ps = layout(&game, 0, 1, Some(&plan), &mut mem, Cfg::default());
            let mut rising: Vec<(f32, Vec3)> = ps
                .iter()
                .filter(|p| matches!(p.role, Role::Wall | Role::DealOverlay))
                .filter_map(|p| {
                    p.anims.iter().find_map(|a| match a {
                        Anim::Slide { delay, .. } => Some((*delay, p.pose.translation)),
                        _ => None,
                    })
                })
                .collect();
            rising.sort_by(|x, y| x.0.total_cmp(&y.0));
            assert_eq!(rising.len(), crate::scene::WALL_TOTAL, "整圈都得长出来");
            assert!(
                rising[0].0.abs() < 1e-6,
                "{a}+{b}：墙不是从第 0 格开始长，第一张延迟 {:.3}s",
                rising[0].0
            );
            match first_pose {
                None => first_pose = Some(rising[0].1),
                Some(want) => assert!(
                    (want - rising[0].1).length() < 1e-6,
                    "{a}+{b}：第一张升起的位置跟着破口跑了：{:?} vs {want:?}",
                    rising[0].1
                ),
            }
        }
    }

    /// 现在靠 `Table::scene`（单调递增的代次）：换代次就重演，同一代次不重演。
    #[test]
    fn 新开一局牌墙也要重新长出来() {
        let mut game = Game::new(Rules::shanxi(), 7, crate::play::seats(), 0);
        let plan = DealPlan::for_game(&game);
        game.start();
        let wall_rise = |ps: &[Placement]| {
            ps.iter()
                .filter(|p| p.role == Role::Wall)
                .filter(|p| p.anims.iter().any(|a| matches!(a, Anim::Slide { .. })))
                .count()
        };
        let mut mem = SceneMemory::default();
        // 没有发牌（菜单期）时墙不摆，更不会长
        let menu = layout(
            &game,
            0,
            1,
            None,
            &mut mem,
            Cfg {
                show_pieces: false,
                ..Cfg::default()
            },
        );
        assert!(menu.is_empty(), "菜单离场时整桌牌都不摆");
        let first = layout(&game, 0, 1, Some(&plan), &mut mem, Cfg::default());
        assert!(wall_rise(&first) > 60, "入席发牌那一刻墙要长出来");
        // 同一代次再摆一次：不许重演
        let again = layout(&game, 0, 1, Some(&plan), &mut mem, Cfg::default());
        assert_eq!(wall_rise(&again), 0, "同一次重建不该再长一遍");
        // 换代次（点了"新开一局"）且发牌开始：要重新长
        let restart = layout(&game, 0, 2, Some(&plan), &mut mem, Cfg::default());
        assert!(wall_rise(&restart) > 60, "新开一局也要长出来");
    }

    /// 结算时切"牌河/成就牌"会重建整桌：**手牌不许再倒一次**（用户 2026-11-20 报的）。
    #[test]
    fn 推倒手牌只演一次() {
        let mut game = Game::new(Rules::shanxi(), 7, crate::play::seats(), 0);
        game.start();
        game.phase = Phase::Ended;
        let falls = |ps: &[Placement]| {
            ps.iter()
                .filter(|p| p.role == Role::Hand)
                .filter(|p| {
                    p.anims
                        .iter()
                        .any(|a| matches!(a, Anim::Fall { .. } | Anim::Flip { .. }))
                })
                .count()
        };
        let mut mem = SceneMemory::default();
        let first = layout(&game, 0, 7, None, &mut mem, Cfg::default());
        assert!(falls(&first) > 40, "摊牌那一刻手牌要倒：{}", falls(&first));
        // 切视图触发的重建：同一代次，不该再倒
        let again = layout(&game, 0, 7, None, &mut mem, Cfg::default());
        assert_eq!(falls(&again), 0, "切换视图时手牌又倒了一次");
        // 换代次（新开一局后又摊牌）：该重新倒
        let next = layout(&game, 0, 8, None, &mut mem, Cfg::default());
        assert!(falls(&next) > 40, "新一局的摊牌要照常倒");
    }

    /// 结算换内容：切到成就牌时牌河**沉下去**；切回牌河时**升上来**。
    #[test]
    fn 牌河会沉也会升() {
        let mut game = Game::new(Rules::shanxi(), 7, crate::play::seats(), 0);
        game.start();
        // 先真的打几张，牌河里才有东西可沉
        for _ in 0..12 {
            let Some(pending) = game.pending.clone() else {
                break;
            };
            let seat = pending.acting_seat();
            let action = match pending {
                majiang_core::engine::Pending::Turn { options, .. } => {
                    let tile = options
                        .forced
                        .or_else(|| from_counts(&game.players[seat].hand).first().copied());
                    match tile {
                        Some(t) => Action::discard(t),
                        None => break,
                    }
                }
                majiang_core::engine::Pending::Claim { .. } => Action::Pass,
            };
            if game.act(seat, action).is_err() {
                break;
            }
        }
        game.phase = Phase::Ended;
        // 用荒庄当"结果"：赢家侧按玩家（0 号）算，正好有弃牌可测
        game.result = Some(majiang_core::engine::RoundResult::Draw);
        let winner = 0usize;
        let want = game.players[0].discards.len();
        assert!(want > 0, "这一局没有弃牌，测不了");
        let probe = |prior_plaques: bool, cfg: Cfg| {
            let mut mem = SceneMemory::default();
            // 先摆一次基准，让 mem 记住"上一步是哪一面"
            let _ = layout(
                &game,
                0,
                3,
                None,
                &mut mem,
                Cfg {
                    view_plaques: prior_plaques,
                    ..Cfg::default()
                },
            );
            let ps = layout(&game, 0, 3, None, &mut mem, cfg);
            let discards: Vec<&Placement> = ps
                .iter()
                .filter(|p| {
                    p.role == Role::Discard
                        && matches!(p.key, PlaceKey::Discard { seat, .. } if seat == winner)
                })
                .collect();
            let s = discards
                .iter()
                .filter(|p| p.anims.iter().any(|a| matches!(a, Anim::Sink { .. })))
                .count();
            let r = discards
                .iter()
                .filter(|p| p.anims.iter().any(|a| matches!(a, Anim::Slide { .. })))
                .count();
            (s, r)
        };
        // 切到成就牌：赢家那侧的弃牌沉下去
        let (s, r) = probe(
            false,
            Cfg {
                settle_sink_discards: true,
                view_plaques: false,
                ..Cfg::default()
            },
        );
        assert!(
            s == want && r == 0,
            "该沉的时候没沉：sink={s} slide={r}（共 {want} 张）"
        );
        // 切回牌河：从台呢下面升上来
        let (s, r) = probe(
            true,
            Cfg {
                view_plaques: false,
                ..Cfg::default()
            },
        );
        assert!(
            s == 0 && r == want,
            "该升的时候没升：sink={s} slide={r}（共 {want} 张）"
        );
    }

    /// 打出一张：剩下的牌整排重排（要滑），这张进弃牌区（要飞过去）。
    #[test]
    fn 打一张以后整排重排() {
        let mut game = Game::new(Rules::shanxi(), 7, crate::play::seats(), 0);
        game.start();
        let mut mem = SceneMemory::default();
        let before = layout(&game, 0, 1, None, &mut mem, Cfg::default());
        // 第一次摆牌没有上一手，谁也不该滑（牌墙这时还没开始长：它挂在发牌那一帧）
        assert!(
            before
                .iter()
                .all(|p| !p.anims.iter().any(|a| matches!(a, Anim::Slide { .. }))),
            "第一次摆牌不该有滑动"
        );

        let drawn = game.players[0].last_drawn.expect("庄家起手多摸一张");
        game.act(0, Action::discard(drawn)).expect("打到手里");

        let after = layout(&game, 0, 1, None, &mut mem, Cfg::default());
        let slides = after
            .iter()
            .filter(|p| {
                p.role == Role::Hand && p.anims.iter().any(|a| matches!(a, Anim::Slide { .. }))
            })
            .count();
        assert!(slides > 0, "打完牌剩下的手牌是重新排的，要滑过去");
        let dropped = after.iter().find(|p| {
            p.role == Role::Discard
                && p.anims
                    .iter()
                    .any(|a| matches!(a, Anim::DiscardEntry { .. }))
        });
        assert!(dropped.is_some(), "刚打出的那张要从手牌右侧飞进弃牌区");
    }

    /// 牌墙的取法：一条线，队头先取；杠后补张从队尾取，不算进队头。
    #[test]
    fn 队头取走的张数() {
        let seats = crate::play::seats();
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

        let seats = crate::play::seats();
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

    #[test]
    fn 新碰的一组整组飞过来补杠只补一张() {
        use majiang_core::meld::Meld;

        let mut game = Game::new(Rules::shanxi(), 7, crate::play::seats(), 0);
        game.start();
        let mut t = crate::play::Table::new(game, false, false);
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
        let discard_at = scene::discard_pose(0, 0, 1).translation;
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
}
