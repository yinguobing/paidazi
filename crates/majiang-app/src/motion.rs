//! 桌上的动作：入场、让位、摸牌、弃牌落下、碰杠飞牌、和牌庆祝。
//!
//! 分工是 `layout` 算"牌该在哪"，这里算"它怎么从上一处到下一处"。
//! 时间一律用秒（还没乘 `MJ3D_ANIM_SCALE`），最后在 `apply_anim` 里统一乘一次。

use bevy::prelude::*;

use majiang_core::engine::{Pending, Phase, RoundResult};
use majiang_core::tile::Tile;

use crate::audio::{AudioClock, draw_wait};
use crate::deal;
use crate::layout;
use crate::play::Table;
use crate::scene::{self, TileAssets, TileSpec, TileView, spawn_tile};
use crate::tuning::tuning;
use bevy::light::NotShadowCaster;

/// `MJ3D_FLIGHT_SCALE`：**只放慢"牌怎么飞"**，不动 AI 的节奏、也不动别的动画。
///
/// 宣传片第三镜要跟着一张牌从手牌飞到桌面，可这个飞行只有零点几秒，60fps 下
/// 三四十帧就完了。`MJ3D_ANIM_SCALE` 不管这个（它管发牌和收桌的步长），
/// 改了会连牌局一起变慢。默认 1；写 0、负数、乱码都当 1。
///
/// 这个开关有三处读点（入场动画的时钟、跟拍算停留、弃牌停住的换算），
/// 解析规则收在这里，别在各自的系统里再抄一遍 —— 抄出来的副本会慢慢长出
/// 不一样的校验（2026-12-02 盘点：`cine` 那一份就漏了 `>0` 的过滤）。
pub(crate) fn flight_scale() -> f32 {
    std::env::var("MJ3D_FLIGHT_SCALE")
        .ok()
        .and_then(|v| v.trim().parse::<f32>().ok())
        .filter(|v| *v > 0.0)
        .unwrap_or(1.0)
}

/// `MJ3D_DISCARD_HOLD`：弃牌起飞前先在手牌位子上停多久，**真实秒**。
///
/// 注意单位：`Appear` 的 `delay` 走的是被 [`flight_scale`] 拉慢过的时钟，
/// 所以想"真停 2 秒"得在那边乘回去（`delay = hold * flight_scale`）；
/// 而算镜头停留时用的是真实秒，不乘。默认 0；写 0、负数、乱码都当 0。
pub(crate) fn discard_hold_secs() -> f32 {
    std::env::var("MJ3D_DISCARD_HOLD")
        .ok()
        .and_then(|v| v.trim().parse::<f32>().ok())
        .filter(|v| *v > 0.0)
        .unwrap_or(0.0)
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

/// 沉进台呢：结算换内容时，旧的那一组从静止位往下走（用户 2026-11-20 定的统一动作）。
#[derive(Component)]
pub struct Sink {
    delay: f32,
    dur: f32,
    elapsed: f32,
}

/// 沉多深（米）：比牌厚大一点，沉完就看不见了
const SINK_DEPTH: f32 = 0.060;

// --- 换局收桌 ---------------------------------------------------------

/// 收桌的时长全在 `timeline` 里（沉 / 涟漪 / 空档，合起来 0.75 s）。
use crate::timeline::{COLLECT_GAP, COLLECT_RIPPLE, COLLECT_SINK};
/// 涟漪归一用的半径：桌心到最外一圈（牌墙）的距离。
const RETIRE_RADIUS: f32 = 0.45;

/// 收桌要沉的牌：**不含飞行体**（它多半在半空，跟着沉就成了半空里往下掉）。
type TableTilesQuery<'w, 's> =
    Query<'w, 's, (Entity, &'static Transform), (With<TileView>, Without<Flyer>)>;

/// 正在收桌的牌：已经挂上 `Sink`，沉完由 `finish_round_change` 一起删。
#[derive(Component)]
pub struct Retiring;

/// 收桌的总时长：沉 + 涟漪 + 空档（再乘动画倍率）。
pub fn retire_total(scale: f32) -> f32 {
    (COLLECT_SINK + COLLECT_RIPPLE + COLLECT_GAP) * scale
}

/// 这一次换局要不要演收桌：**换了一代 + 玩家坐在桌边 + 桌上还有牌**。
pub fn retire_wanted(seen: Option<u32>, scene: u32, at_table: bool, has_tiles: bool) -> bool {
    seen.is_some_and(|s| s != scene) && at_table && has_tiles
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
    /// 先站住不动多久（秒，已缩放）：等上家那张弃牌落地、等摸牌入场
    delay: f32,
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
/// `dur` 有值就覆盖默认滑动时长（牌墙入场要慢）。
fn slide_with_dur(from: Vec3, to: Vec3, arc: f32, delay: f32, dur: Option<f32>) -> Option<Slide> {
    ((from - to).length() > 1e-4).then(|| Slide {
        from,
        arc,
        delay,
        dur: dur.unwrap_or_else(|| tuning().slide_dur()),
        elapsed: 0.0,
    })
}

/// 重建的"修订键"：布局的全部输入 —— 除了每帧都在变的时钟（`now` / `draw_pause`）。
///
/// 以前要不要重建只靠 `table.dirty` 一位，散在 8 个文件 12 处手动置位；
/// 谁忘了写，谁的功能就"没反应"（切成就牌不隐藏弃牌就是这么来的）。
/// 现在这里把输入揉成一个键，变了就重建 —— 忘记置位不再会坏事。
/// `table.dirty` 保留为"手动兜底"（调试、以后可能有的外部触发）。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct RebuildKey {
    scene: u32,
    log: usize,
    phase: u8,
    result: u8,
    hand_layer: bool,
    pieces: bool,
    plaques: bool,
    sink: bool,
    hide: Option<usize>,
    /// 调试偏移（`debug_layout` 那三个毫米数）的版本
    stamp: u32,
}

/// 从「这一帧的全部布局输入」算重建键（纯函数，好测）。
fn rebuild_key(table: &Table, gate: &crate::flow::BoardGate, hand_layer: bool) -> RebuildKey {
    RebuildKey {
        scene: table.scene,
        log: table.game.log.len(),
        phase: phase_code(table.game.phase),
        result: result_code(table.game.result.as_ref()),
        hand_layer,
        pieces: gate.pieces,
        plaques: gate.plaques,
        sink: gate.sink,
        hide: gate.hide,
        stamp: crate::debug_layout::stamp(),
    }
}

fn phase_code(phase: majiang_core::engine::Phase) -> u8 {
    use majiang_core::engine::Phase;
    match phase {
        Phase::Idle => 0,
        Phase::Turn => 1,
        Phase::Claim => 2,
        Phase::Ended => 3,
    }
}

fn result_code(result: Option<&majiang_core::engine::RoundResult>) -> u8 {
    use majiang_core::engine::RoundResult;
    match result {
        None => 0,
        Some(RoundResult::Win(_)) => 1,
        Some(RoundResult::Draw) => 2,
    }
}

/// 引擎状态一变就把桌上的牌重摆一遍。
///
/// 桌上该有哪些牌是 `layout::layout()` 算出来的（纯函数，能单测）；这里只做两件事：
/// 把旧牌全收掉、把新布局落地成实体（挂上各自的动画）。以前这两件事搅在一个
/// 351 行的函数里，加一条动画就要在里头找位置。
#[allow(clippy::too_many_arguments)] // Bevy 系统参数多几个很正常
pub fn sync_scene(
    mut commands: Commands,
    // 门禁：这一帧能不能重建、牌该不该可见、结算看哪一面（唯一来源，见 `flow.rs`）
    gate: Res<crate::flow::BoardGate>,
    mut table: ResMut<Table>,
    time: Res<Time>,
    clock: Res<AudioClock>,
    assets: Res<TileAssets>,
    // 现在桌上还站着的牌 + 上一轮那支箭头（全部收掉重摆）
    existing: RebuildableQuery,
    // 场景记忆：上一手每张牌摆在哪、哪些动画已经演过。动画的连续性全靠它
    mut mem: Local<layout::SceneMemory>,
    // 只在 MJ3D_TRACE 时用：把动画是第几帧开始的打出来，好知道该截第几帧
    frames: Option<Res<crate::FpsMeter>>,
    // 上一次重建时日志有多长：一次涨太多 = 这一手跑了一串动作（都报听时会这样）
    mut shown_log: Local<usize>,
    // 只用来诊断："这次重建收掉了哪些还没演完的牌"（见下面的 `打断`）
    flying: EntryAnimsQuery,
    // 顶视时要把手牌从"屏幕下方那一层"切回"桌上那一排"（见下）
    rig: Option<Res<crate::scene::CameraRig>>,
    // 上一次用的手牌层开关
    mut layer_now: Local<Option<bool>>,
    // 上一次重建时的修订键（见 `RebuildKey`）
    mut key_now: Local<Option<RebuildKey>>,
    // 这一局两声响的绝对时刻（发牌的洗牌声、墙升起那一声），`audio` 负责排期
    mut round_sound: Option<ResMut<crate::audio::RoundSoundAt>>,
    // 桌面自己的过渡时间轴（第一局/重开一将在这里起"发牌"那一段）
    mut flow: Option<ResMut<crate::flow::Flow>>,
) {
    // **换局收桌**：旧的一桌正在往台呢下面沉，这时候重建就是把它当场删掉、
    // 桌面瞬间变空（用户 2026-11-20 报的"瞬间切换"）。门禁在这一段把 `rebuild`
    // 关掉，等 `finish_round_change` 把沉降收完、催了 `dirty` 再重建。
    if !gate.rebuild {
        return;
    }
    // **顶视时手牌切回桌面上那一排**：手牌层是单独的正交相机、压在最前面，
    // 顶视时它会把近端桌沿和玩家自己的名牌整个盖住（用户 2026-11-18 要看全桌）。
    // 切回世界里的手牌之后，整张桌子（含四块名牌）都在画面里。
    //
    // 换的时机是 `PEEK_FLIP`：那一刻手牌层那排已经滑出画面下沿、桌面上那排还在
    // 近端桌沿外面 —— 两边都不在画面里，换投影就看不见（见 `scene::peek_exit`）。
    let peeking = rig
        .as_ref()
        .is_some_and(|r| r.peek_t >= crate::scene::PEEK_FLIP);
    // 一局结束也切回桌面：四家摊牌，自己那手要能躺在桌上看（见 `layout.rs` 的 `reveal`）
    let ended = table.game.phase == majiang_core::engine::Phase::Ended;
    let want_layer = tuning().hand_layer && !peeking && !ended;
    if *layer_now != Some(want_layer) {
        *layer_now = Some(want_layer);
        // 布局只在 dirty 时重建，所以状态一变就得手动催一次
        table.dirty = true;
        if tuning().trace {
            info!(
                "手牌层 → {}（peek_t={:.2}，滑动量 {:.1} mm）",
                if want_layer { "屏幕下方" } else { "桌面" },
                rig.as_ref().map(|r| r.peek_t).unwrap_or(0.0),
                (-crate::scene::peek_hand_shift(rig.as_ref().map(|r| r.peek_t).unwrap_or(0.0)))
                    .y
                    .abs()
                    * 1000.0
            );
        }
    }
    // 该不该重建：修订键变了，或者有人手动置了脏位。
    //
    // 键里**不放 `deal`**：发牌计划在重建时被取走，放进去会让下一帧又"变一次"，
    // 白白多重建一遍、还可能把发牌动画打断。
    let key = rebuild_key(&table, &gate, want_layer);
    let key_changed = *key_now != Some(key);
    if !key_changed && !table.dirty {
        return;
    }
    if tuning().trace {
        if key_changed && !table.dirty && key_now.is_some() {
            info!("重建：修订键变了（没有代码置脏位 —— 键兜住了）");
        }
        if !key_changed && table.dirty {
            info!("重建：置了脏位但键没变（多余的）");
        }
    }
    *key_now = Some(key);
    table.dirty = false;
    let frame_no = frames.as_ref().map(|f| f.total_frames()).unwrap_or(0);
    // 开局发牌的计划只演一次（重建时取走；之后普通摸牌走"刚摸到的"那条路）
    let deal = table.deal.take();
    // 发牌那 2 秒配洗牌声（`deal::DEAL_SECS` 就是洗牌声的长度）：声音从第一张出发
    // 那一刻起响 —— 牌墙升起 + 停顿之后。收桌和墙升起不配洗牌声（用户 2026-11-20）。
    if deal.is_some()
        && gate.pieces
        && let Some(at) = round_sound.as_mut()
    {
        // 洗牌声要等到**真正开始发牌**那一刻：中间还夹着掷骰子（`lead_in`）。
        // 以前只算 WALL_RISE + DEAL_GAP，骰子一加进来，洗牌声就和骰子落地声撞在一起。
        let lead_in = deal.as_ref().map(|d| d.lead_in).unwrap_or(0.0);
        at.shuffle = Some(
            time.elapsed_secs()
                + (crate::deal::WALL_RISE + crate::deal::DEAL_GAP + lead_in) * anim_scale(),
        );
        // 牌墙升起就在**现在**：收桌演完才放行重建（`gate.rebuild`），所以这次重建
        // 的第一帧就是墙开始往上长的那一帧。
        at.wall_rise = Some(time.elapsed_secs());
    }
    // 第一局/重开一将：没有"收桌"那一段（`finish_round_change` 不会替我们起发牌），
    // 发牌的门禁从这一次重建起算。
    if let Some(plan) = deal.as_ref()
        && let Some(flow) = flow.as_mut()
        && flow.stage() != crate::flow::Stage::Dealing
    {
        flow.play(crate::flow::Stage::Dealing, crate::play::dealing_secs(plan));
    }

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
        // 动画"接着演"要用同一个时钟（`Appear.elapsed` 也是按 delta 累加的）
        now: time.elapsed_secs(),
        // 手牌层：正交相机单独一层，不跟桌面同一套透视（默认开，`MJ3D_HAND_LAYER=0` 可退回）
        hand_layer: want_layer,
        // 上家打牌落地以后，下家才摸牌（引擎是一步做完的，这里补节奏）。
        // 传**没缩放**的秒：`apply_anim` 会统一乘动画倍率。
        // 另外要等**声音落定**：念牌还没念完，下一家不该摸牌（用户："我牌还没念完他就动了"）
        draw_pause: draw_wait(&clock, time.elapsed_secs()),
        // 菜单**离场那 0.9 s** 先把牌墙收起来：入席（Play）那一刻它再从台呢下面
        // 长出来。菜单静置时照常显示（那时桌上摆的是存档那一局，不该空着）。
        show_pieces: gate.pieces,
        // 结算视图：当前看哪一面 + 牌河是不是正在沉下去 + 赢家那侧的弃牌要不要藏
        view_plaques: gate.plaques,
        settle_sink_discards: gate.sink,
        hide_discards: gate.hide,
    };
    // 顶视过渡里手牌层整排正在往外滑：这一帧重建出来的牌得**出生就在滑到的位置**，
    // 不然它会闪一帧原位（`scene::peek_hand_exit` 下一帧才补上）。
    let peek_shift = rig
        .as_ref()
        .map(|r| crate::scene::peek_hand_shift(r.peek_t))
        .unwrap_or(Vec3::ZERO);
    let placements = layout::layout(
        &table.game,
        table.series.round_no,
        table.scene,
        deal.as_ref(),
        &mut mem,
        cfg,
    );

    // 重建会把还没演完的牌一起收掉：入场（飞/升/翻）和滑动都会被新出的牌顶掉，
    // 新牌要么从头再演一遍，要么因为"这张已经演过"直接摆到位 —— 后者就是"瞬移"。
    // 这里只负责把这件事喊出来，好知道它到底多久发生一次、打断的是哪一种动作。
    let interrupted: Vec<String> = existing
        .iter()
        .filter_map(|e| {
            let (appear, slide, fall, view) = flying.get(e).ok()?;
            let (kind, span, elapsed) = unfinished(appear, slide, fall)?;
            Some(format!(
                "{:?}/{} {kind} {span:.2}s 剩 {:.2}s",
                view.and_then(|v| v.seat),
                view.map(|v| v.tile.id()).unwrap_or(0),
                span - elapsed
            ))
        })
        .collect();
    if tuning().trace && !interrupted.is_empty() {
        info!(
            "重建打断了 {} 张还没演完的牌：{}",
            interrupted.len(),
            interrupted.join("、")
        );
    }

    // 旧牌全收掉：136 张重建一次只要几毫秒，这样屏幕和引擎永远不会不一致
    for entity in &existing {
        commands.entity(entity).despawn();
    }

    // 落地
    let mut counts = [0usize; 6];
    let mut stats = AnimStats::default();
    for p in &placements {
        let entity = spawn_tile(&mut commands, &assets, p.tile, p.pose, p.spec);
        // **有入场动画的牌，出生就站在动画的起点上**。否则这一帧的 Transform 还是
        // 终位（动画组件要到下一帧才被 `animate_entry` 用上），牌会先在终位闪一下
        // 再"消失、升起"——用户 2026-11-20 看到的牌墙残影。
        if let Some(from) = entry_start(p) {
            commands.entity(entity).insert(Transform {
                translation: from,
                ..p.pose
            });
        }
        if p.spec.layer == crate::scene::Layer::HandOverlay && peek_shift != Vec3::ZERO {
            commands.entity(entity).insert(crate::scene::Pose {
                shift: peek_shift,
                ..Default::default()
            });
        }
        match p.role {
            layout::Role::Hand => {
                counts[0] += 1;
                commands.entity(entity).insert(InHand);
            }
            // 副露落地时什么标记都不挂：能不能点由 `InHand` 决定（副露没有 `InHand`）
            layout::Role::Meld => counts[1] += 1,
            layout::Role::Discard => counts[2] += 1,
            layout::Role::Wall => counts[3] += 1,
            layout::Role::DealOverlay => counts[4] += 1,
            // 等着被摸走的那张：算在墙上（它确实还躺在墙上）
            layout::Role::WallKeep => counts[5] += 1,
        }
        // 最新那张弃牌旁边放一支箭头（牌本身不动、不改色）
        if p.spec.marked
            && let layout::PlaceKey::Discard { seat, .. } = p.key
        {
            scene::spawn_discard_marker(&mut commands, &assets, entity, seat, p.pose.translation);
            if tuning().trace {
                info!("最新弃牌箭头：{:?}", p.key);
            }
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

/// 这张牌"入场动画"的起点（没有入场动画就返回 `None`）。
///
/// 只认会**挪位置**的入场：`Slide`（牌墙升起、弃牌升起、手牌让位）、
/// `Fall`（一局结束摊牌倒下）。生成实体时先把它摆到起点，动画组件晚一帧生效
/// 也不会先在终位闪一下。
fn entry_start(p: &layout::Placement) -> Option<Vec3> {
    p.anims.iter().find_map(|a| match a {
        layout::Anim::Slide { from, .. } => Some(*from),
        layout::Anim::Fall { from, .. } => Some(from.translation),
        _ => None,
    })
}

/// 换局的第一帧：把这一桌交给"下沉"，**这一帧不重建**。
///
/// 重建是 `sync_scene` 的事，它一跑就会把旧牌全删。所以这里先立个牌子
/// （`flow::Flow` 的 `Collecting` 段），`sync_scene` 看到就让路，等
/// `finish_round_change` 把沉降收完再放行。
#[allow(clippy::too_many_arguments)]
pub fn begin_round_change(
    mut commands: Commands,
    state: Option<Res<State<crate::AppState>>>,
    mut flow: ResMut<crate::flow::Flow>,
    table: Res<Table>,
    tiles: TableTilesQuery,
    flyers: Query<Entity, With<Flyer>>,
    mut plaques: Query<(Entity, &Transform, &mut crate::settle::Laying), Without<Retiring>>,
    markers: Query<Entity, With<DiscardMarker>>,
) {
    let at_table = state
        .as_ref()
        .is_some_and(|s| *s.get() == crate::AppState::Play);
    let Some(seen) = flow.seen_scene else {
        // 第一帧只记账：启动时桌上摆的是存档那一局，没有"上一局"可收
        flow.seen_scene = Some(table.scene);
        return;
    };
    if seen == table.scene {
        return;
    }
    // 代次变了就记下来 —— 就算这次不演（在菜单里、桌上没牌），也不能留到下一帧再演
    flow.seen_scene = Some(table.scene);
    if flow.busy() || !retire_wanted(Some(seen), table.scene, at_table, !tiles.is_empty()) {
        return;
    }
    let scale = anim_scale();
    let total = retire_total(scale);
    // 一条时间轴：收桌演 0.75 s。演完 `finish_round_change` 接手重建、把发牌那段接上。
    flow.play(crate::flow::Stage::Collecting, total);
    // 最新弃牌旁边那支箭头是个提示，不是牌：跟着沉会浮在半空，直接收掉
    for e in &markers {
        commands.entity(e).despawn();
    }
    // 飞行体是"替身牌"，此刻多半在半空：让它跟着沉就成了半空里一张牌往下掉，直接收掉
    for e in &flyers {
        commands.entity(e).despawn();
    }
    // 成就牌跟牌一起沉（它自己那套 `Laying` 已经在演，这里把它扳到"沉"）
    for (e, tf, mut laying) in &mut plaques {
        laying.sink_from(tf.translation.y, scale);
        commands.entity(e).insert(Retiring);
    }
    // 牌：离桌心越远越晚沉一点点，看着像整桌被"吸"下去
    for (e, tf) in &tiles {
        let r = Vec2::new(tf.translation.x, tf.translation.z).length();
        let delay = COLLECT_RIPPLE * scale * (r / RETIRE_RADIUS).clamp(0.0, 1.0);
        commands.entity(e).insert((
            Retiring,
            Sink {
                delay,
                dur: COLLECT_SINK * scale,
                elapsed: 0.0,
            },
        ));
    }
    if tuning().trace {
        info!(
            "收桌：{} 张牌 + {} 块成就牌沉下去（连同空档 {total:.2}s）",
            tiles.iter().count(),
            plaques.iter().count()
        );
    }
}

/// 沉到底了：旧牌真的删掉，并且催一次重建 —— 新牌墙从台呢下面升起来。
pub fn finish_round_change(
    mut commands: Commands,
    mut flow: ResMut<crate::flow::Flow>,
    mut table: ResMut<Table>,
    retiring: Query<Entity, With<Retiring>>,
) {
    if flow.take_finished() != Some(crate::flow::Stage::Collecting) {
        return;
    }
    let swept = retiring.iter().count();
    for e in &retiring {
        commands.entity(e).despawn();
    }
    table.dirty = true;
    // 重建就在这一帧；发牌的门禁从这一刻起算（墙升起 + 停顿 + 飞牌 + 余量）。
    if let Some(plan) = table.deal.as_ref() {
        flow.play(crate::flow::Stage::Dealing, crate::play::dealing_secs(plan));
    }
    if tuning().trace {
        info!("收桌完毕：删掉 {swept} 张，重建新一局");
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
            layout::Anim::Fly {
                src,
                delay,
                dur,
                elapsed,
                resumed,
            } => {
                stats.entry += 1;
                let offset = src.translation - p.pose.translation;
                if tuning().trace {
                    info!(
                        "飞行 {:.2} m → {:.3}s{}（{:?}）",
                        offset.length(),
                        dur,
                        resume_note(*resumed, *elapsed, *delay, *dur),
                        p.key
                    );
                }
                commands.entity(entity).insert(Appear {
                    arc: flight_arc(offset),
                    offset,
                    from_rot: Some(src.rotation),
                    delay: delay * scale,
                    // 飞多快看距离（`deal::fly_secs`）：手边那一格比对面那一格短四成
                    dur: dur * scale,
                    // 被打断过就接着演：`elapsed` 是已经演掉的实时秒数
                    elapsed: *elapsed,
                    hold_visible: false,
                });
            }
            layout::Anim::Rise {
                from,
                to,
                delay,
                dur,
                elapsed,
                resumed,
            } => {
                stats.entry += 1;
                if tuning().trace {
                    info!(
                        "飞行体 {:.2} m → {:.3}s{}（{:?}）",
                        (from.translation - to).length(),
                        dur,
                        resume_note(*resumed, *elapsed, *delay, *dur),
                        p.key
                    );
                }
                // 飞行体跟普通牌一个待遇：重建会把桌上所有牌收掉，它也一样。
                // 所以打断之后**必须重放一个**（以前它是"重建不收的独立实体"，只能
                // 靠 `resumed` 跳过重放 —— 于是它的生死没人管，见 `spawn_flyer`）。
                spawn_flyer(
                    commands,
                    assets,
                    p.tile,
                    *from,
                    *to,
                    delay * scale,
                    dur * scale,
                    *elapsed,
                );
                // 等世界上那张飞完，再从画面下方升上来
                commands.entity(entity).insert(Appear {
                    offset: HAND_ENTRY_OFFSET,
                    from_rot: None,
                    arc: 0.0,
                    delay: (delay + dur) * scale,
                    dur: 0.22 * scale,
                    elapsed: *elapsed,
                    hold_visible: false,
                });
            }
            layout::Anim::Sink { delay, dur } => {
                stats.slides[0] += 1;
                commands.entity(entity).insert(Sink {
                    delay: delay * scale,
                    dur: dur * scale,
                    elapsed: 0.0,
                });
            }
            layout::Anim::Slide {
                from,
                arc,
                delay,
                dur,
            } => {
                if let Some(slide) = slide_with_dur(
                    *from,
                    p.pose.translation,
                    *arc,
                    *delay * scale,
                    dur.map(|d| d * scale),
                ) {
                    if let Some(seat) = p.spec.seat {
                        stats.slides[seat] += 1;
                    }
                    if *arc > 0.0 {
                        stats.hops += 1;
                    }
                    commands.entity(entity).insert(slide);
                }
            }
            layout::Anim::Fall { from, delay } => {
                commands.entity(entity).insert(Fall {
                    from_pos: from.translation,
                    from_rot: from.rotation,
                    delay: delay * scale,
                    dur: 0.30 * scale,
                    elapsed: 0.0,
                });
            }
            layout::Anim::Highlight => {
                commands.entity(entity).insert(Highlight { elapsed: 0.0 });
            }
            layout::Anim::DiscardEntry {
                from,
                from_rot,
                arc,
            } => {
                // 一条抛物线：起点在打牌那家的手里（人类玩家是桌子右下方），
                // 越过牌墙落进弃牌行。竖直速度最大的一刻正好是落地那一刻 ——
                // 不用再叠一个"落下"组件，也就不会出现"抬着 5 cm 悬在半空"。
                // `MJ3D_DISCARD_HOLD=<秒>`：牌**先在手牌位子上停住**，再飞。
                //
                // 为什么要有：宣传片要从"一张牌静静躺在手里"开始拍，然后跟它飞出去。
                // 可弃牌是"引擎决定要打哪张"之后才诞生的，那时候它已经离手了 ——
                // 镜头永远慢一步。所以让飞牌在手牌位置先停住 N 秒（这期间它**可见**，
                // 看上去就是那张牌还在手里），镜头趁机锁上去，停完再飞。
                // 单位是**真实秒**：`Appear` 的 `elapsed` 走的是被 `MJ3D_FLIGHT_SCALE`
                // 拉慢过的时钟，所以这里要乘回去 —— 不然 `HOLD=2` 配 `FLIGHT_SCALE=0.12`
                // 会变成真的停 16 秒。
                let scale = flight_scale();
                // 真实秒 → 被拉慢过的时钟（见 `discard_hold_secs` 的注释）
                let hold = discard_hold_secs() * scale;
                commands.entity(entity).insert(Appear {
                    offset: from.translation - p.pose.translation,
                    from_rot: *from_rot,
                    arc: *arc,
                    delay: hold,
                    dur: layout::DISCARD_FLY * scale,
                    elapsed: 0.0,
                    hold_visible: hold > 0.0,
                });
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
                    hold_visible: false,
                });
            }
            layout::Anim::FlyLeg { from, to, delay } => {
                // 飞行体飞多快也看距离 —— 跟"摸牌那张"用同一个曲线
                let dur = deal::fly_secs((*to - from.translation).length());
                spawn_flyer(
                    commands,
                    assets,
                    p.tile,
                    *from,
                    *to,
                    delay * scale,
                    dur * scale,
                    0.0,
                );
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
                    hold_visible: false,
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
                    hold_visible: false,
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
    /// 从哪儿开始倒（立着的那一版位姿）
    from_pos: Vec3,
    from_rot: Quat,
    /// 这一张什么时候开始倒（摊牌是一张接一张）
    delay: f32,
    dur: f32,
    elapsed: f32,
}

/// 倒下动画在进度 `k` 处：位置和朝向都在"立着"和"躺平"之间插值。
///
/// 起点和终点都是已知位姿（`hand_pose` → `hand_reveal_pose`），所以不对朝向做任何反解。
/// 位置抬一条小弧，免得中途蹭到桌面。
pub fn fall_pose(from: Vec3, to: Vec3, from_rot: Quat, to_rot: Quat, k: f32) -> (Vec3, Quat) {
    let k = k.clamp(0.0, 1.0);
    let ease = 1.0 - (1.0 - k) * (1.0 - k);
    let lift = (std::f32::consts::PI * k).sin() * 0.004;
    (
        from.lerp(to, ease) + Vec3::Y * lift,
        from_rot.slerp(to_rot, ease),
    )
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

/// 最新弃牌旁边的箭头（两根杆）。重建时跟牌一起收掉 —— 别留给下一帧。
///
/// `tile` = 它指着的那张牌：牌还在飞的时候箭头不露脸（见 `sync_marker_visibility`）。
#[derive(Component)]
pub struct DiscardMarker {
    pub tile: Entity,
}

/// 牌是不是还在演入场动画（没落地）。
///
/// `Appear` 演完也不会摘（没人摘），所以"演没演完"只能看时间。
pub fn still_flying(appear: &Appear) -> bool {
    appear.elapsed < appear.delay + appear.dur
}

/// 这一帧还没演完的是哪一种动作：`(名字, 全程, 已演)`。
///
/// 入场、滑动、倒下各活各的组件，重建又是一律删实体 —— 所以"打断"不只发生在
/// 飞着的牌上，**手牌补位的滑动**同样会被掐断。挑剩下时间最长的那条报出来，
/// 那才是眼睛能看见的一下。
fn unfinished(
    appear: Option<&Appear>,
    slide: Option<&Slide>,
    fall: Option<&Fall>,
) -> Option<(&'static str, f32, f32)> {
    let mut out: Option<(&'static str, f32, f32)> = None;
    let mut take = |name: &'static str, span: f32, elapsed: f32| {
        if elapsed < span && out.is_none_or(|(_, s, e)| span - elapsed > s - e) {
            out = Some((name, span, elapsed));
        }
    };
    if let Some(a) = appear.filter(|a| still_flying(a)) {
        take("入场", a.delay + a.dur, a.elapsed);
    }
    if let Some(s) = slide {
        take("滑动", s.delay + s.dur, s.elapsed);
    }
    if let Some(f) = fall {
        take("倒下", f.delay + f.dur, f.elapsed);
    }
    out
}

/// 箭头跟着"牌落地"露出来。
///
/// 用户："应该在弃牌落地后再显示标记" —— 牌还在半空翻着，旁边先摆一支箭头，
/// 看着像"标记提前跑出来了"。这里直接问那张牌自己的 `Appear`，不另抄一份时长。
pub fn sync_marker_visibility(
    tiles: Query<&Appear>,
    mut markers: Query<(&DiscardMarker, &mut Visibility)>,
) {
    for (marker, mut visibility) in &mut markers {
        // 没有 `Appear` = 这次重建没演入场动画（牌已经在桌上），那就立刻露出来
        let flying = tiles.get(marker.tile).is_ok_and(still_flying);
        let want = if flying {
            Visibility::Hidden
        } else {
            Visibility::Inherited
        };
        if *visibility != want {
            *visibility = want;
        }
    }
}

/// 重建时要收掉的东西：桌上所有的牌 + 最新弃牌那支箭头。
type RebuildableQuery<'w, 's> = Query<'w, 's, Entity, Or<(With<TileView>, With<DiscardMarker>)>>;

/// 滑动是不是还没演完（跟 `Appear` 一样，演完也不摘组件，只能看时间）。
fn still_sliding(slide: &Slide) -> bool {
    slide.elapsed < slide.delay + slide.dur
}

/// 打牌那一家这一手演完了没有 —— 没演完就不许碰/杠/胡/过。
///
/// 引擎在"打牌"那一步就把响应窗口开了（`open_claims`），而 AI 的响应下限只有
/// 0.35 s（`pacing::min_think`）。可打牌牵连的动画比它长：那张牌飞进牌河要
/// `DISCARD_FLY`（0.26 s），打牌那家 13 张手牌的补位还要 0.26 s 延迟 + 0.26 s
/// 滑动。重建又是"全删重摆"，所以碰一落子，补位演到一半就被删掉重摆，整排牌
/// 直接跳到终点（用户 2026-11-30："弃牌动画会被打断，例如碰，杠，听"）。
///
/// 判据不抄常数，直接问牌身上的动画：最新那张弃牌的 `Appear` 还在飞、
/// 或者打牌那家手里还有 `Slide` 在滑，就算没落定。
///
/// 问不到东西（没有弃牌、箭头被收掉）就算落定 —— 宁可早一拍，
/// 也别把响应窗口钉死。
pub fn claim_gate(
    mut table: ResMut<Table>,
    markers: Query<&DiscardMarker>,
    tiles: Query<(&TileView, Option<&Appear>, Option<&Slide>)>,
    mut last: Local<Option<bool>>,
) {
    let Some((seat, _)) = table.game.last_discard else {
        table.claims_ready = true;
        *last = Some(true);
        return;
    };
    // 最新那张弃牌自己还在飞？（`DiscardMarker` 指着它，见 `sync_marker_visibility`）
    let landing = markers.iter().any(|m| {
        tiles
            .get(m.tile)
            .is_ok_and(|(_, appear, _)| appear.is_some_and(still_flying))
    });
    // 打牌那家手里还在补位？
    let tidying = tiles
        .iter()
        .any(|(view, _, slide)| view.seat == Some(seat) && slide.is_some_and(still_sliding));
    let ready = !(landing || tidying);
    if tuning().trace && *last != Some(ready) {
        info!(
            "响应闸：{}（打牌那家 座位{seat} 的牌{}落定）",
            if ready { "开" } else { "关" },
            if ready { "已" } else { "还没" }
        );
    }
    *last = Some(ready);
    table.claims_ready = ready;
}

/// 诊断用：一张牌身上可能挂着的三种"还在动"的动画（都没有 = 静止）。
type EntryAnimsQuery<'w, 's> = Query<
    'w,
    's,
    (
        Option<&'static Appear>,
        Option<&'static Slide>,
        Option<&'static Fall>,
        Option<&'static TileView>,
    ),
>;

/// 诊断用：断过再接上的动画在日志里标出来（`MJ3D_TRACE` 时）
fn resume_note(resumed: bool, elapsed: f32, delay: f32, dur: f32) -> String {
    if resumed {
        format!("（接着演：等{delay:.2} 已飞{elapsed:.2} 全程{dur:.2}）")
    } else {
        String::new()
    }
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
    /// 等 `delay` 的这段时间里**要不要露着**。
    ///
    /// 默认是藏的（`delay` 就是"还没轮到"）。只有弃牌的"先停两秒再飞"
    /// （`MJ3D_DISCARD_HOLD`）要露着 —— 那两秒它就是那张静静躺在手里的牌。
    pub hold_visible: bool,
    pub dur: f32,
    pub elapsed: f32,
}

impl Appear {
    /// 轮到它没有：没轮到就藏着。
    ///
    /// **生成实体时也要用这个值**：命令要到这一帧末尾才落到世界上，而 `animate_entry`
    /// 在牌桌链里排在重建**后面**，所以生成那一帧的世界里还没有这个实体 —— 谁生成谁
    /// 负责把"露还是藏"算对，不能先让它露着等下一帧再藏（2026-11-20 的牌墙残影：
    /// 十几张飞行体在牌墙格位上站了一帧）。
    pub fn visibility(&self) -> Visibility {
        if self.elapsed < self.delay && !self.hold_visible {
            Visibility::Hidden
        } else {
            Visibility::Inherited
        }
    }
}

/// 飞牌该抬多高：按水平距离给，短距离不拱、远距离抬起来越过牌墙。
///
/// 牌墙高两张牌（`2 * TILE_T`），拱高至少要比它高出一截才不穿墙；
/// 横穿牌桌的那种长距离再高一点，看着像"扔过去"。
pub(crate) fn flight_arc(offset: Vec3) -> f32 {
    let horizontal = Vec3::new(offset.x, 0.0, offset.z).length();
    (0.045 + horizontal * 0.16).clamp(0.045, 0.18)
}

/// 生成"玩家摸牌第一段"里的那张飞行体（世界里从牌墙飞向手牌区的那一段）。
///
/// 为什么要它：手牌层是独立的正交相机 + 独立图层，世界坐标过不去。所以"从牌墙
/// 飞过来"只能在世界里演一张**替身牌**，飞到手牌区就收掉；手牌层再从画面下方升起。
///
/// 它**跟普通牌用同一套入场动画**（`Appear` + `animate_entry` + `appear_pos_arc`），
/// 只是多挂一个 `Flyer` 标记（飞完由 `despawn_landed_flyers` 收掉）。
///
/// 以前这里自己实现了一遍 `Ghost`：自己的 `elapsed`/`delay`、自己的抛物线、自己的
/// 可见性规则、自己的生死。规则写在两处，就漏了"生成那一帧要藏着" —— 开局时十几张
/// 飞行体在牌墙格位上排一帧（用户 2026-11-20 的残影）。现在可见性、延迟、曲线全归
/// `Appear`，生成这一刻只要把**位置**摆对、把**可见性**按同一条规则算出来。
///
/// `delay` 让发牌时十几张牌错开发车（摸牌自己用的时候就是 0）；`elapsed` 是重建
/// 打断后接着演已经飞掉的那段秒数（0 = 从头飞）。
#[allow(clippy::too_many_arguments)]
fn spawn_flyer(
    commands: &mut Commands,
    assets: &TileAssets,
    tile: Tile,
    src: Transform,
    to: Vec3,
    delay: f32,
    dur: f32,
    elapsed: f32,
) -> Entity {
    let offset = src.translation - to;
    let arc = flight_arc(offset);
    let appear = Appear {
        offset,
        from_rot: Some(src.rotation),
        arc,
        delay,
        dur,
        elapsed,
        hold_visible: false,
    };
    // 静止位（`TileView::base`）是**落点**：入场动画从 `base + offset` 飞过来
    let entity = spawn_tile(
        commands,
        assets,
        tile,
        Transform::from_translation(to).with_rotation(src.rotation),
        TileSpec::wall(),
    );
    // 出生就摆在这一刻该在的位置（打断接续时是半空，不是起点），
    // 可见性也用同一条规则：没轮到就藏着。
    let k = ((elapsed - delay).max(0.0) / dur).clamp(0.0, 1.0);
    let at = appear_pos_arc(to, offset, arc, k);
    commands.entity(entity).insert((
        appear.visibility(),
        Transform::from_translation(at).with_rotation(src.rotation),
        appear,
        Flyer,
    ));
    entity
}

/// 飞行体的标记：世界里飞的那一段替身牌（见 `spawn_flyer`）。飞完就收掉。
#[derive(Component)]
pub struct Flyer;

/// 飞行体落地就收 —— 它只是给手牌层演"飞过来"的那一段。
///
/// 落点在画面外（手牌行下面 / 被手牌盖住），所以不用淡出，直接删。
pub fn despawn_landed_flyers(
    mut commands: Commands,
    flyers: Query<(Entity, &Appear), With<Flyer>>,
) {
    for (entity, appear) in &flyers {
        if appear.elapsed >= appear.delay + appear.dur {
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
        Option<&'static mut Sink>,
    ),
>;

/// 临时诊断：每秒打一次"还在动画里的牌"（`MJ3D_TRACE` 时挂上）。
pub fn debug_anims(
    time: Res<Time>,
    tiles: Query<(&TileView, Option<&Appear>, &crate::scene::Pose)>,
    mut acc: Local<f32>,
) {
    *acc += time.delta_secs();
    if *acc < 1.0 {
        return;
    }
    *acc = 0.0;
    for (view, appear, pose) in &tiles {
        // 只报"还没演完"的：演完了组件还挂着（没人摘），每秒刷一遍没意义。
        // 一直打印 = 动画卡住了，那就是 bug —— 这行日志就是给这种时候留的。
        let running = appear.is_some_and(|a| a.elapsed < a.delay + a.dur);
        if !running {
            continue;
        }
        let n = view.base_rot * Vec3::Z;
        info!(
            "anim seat={:?} tile={} normal=({:.2},{:.2},{:.2}) appear={:?} pos.y={:.3} lift={:.4} base.y={:.3}",
            view.seat,
            view.tile.id(),
            n.x,
            n.y,
            n.z,
            appear.map(|a| a.elapsed),
            pose.pos.map(|p| p.y).unwrap_or(0.0),
            pose.lift,
            view.base.y
        );
    }
}

/// 入场/落位：把"这张牌从哪儿来"算进 `Pose`。
///
/// 只认四条路：`Appear`（从牌墙飞过来、从画面下方升上来）、`Slide`（手牌让位/重排）、
/// `Fall`（一局结束摊牌倒下）、`Sink`（沉进台呢）。抬牌和缩放归 `animate_lift`
/// —— 两条路各写 `Pose` 的不同字段，最后由 `apply_pose` 合成一次，谁也压不掉谁。
///
/// **写 `pose.pos` 的顺序就是优先级**（后写的赢）：
/// `Fall < Appear < Slide < Sink`。沉降必须最后 —— 换局收桌时牌身上还挂着没演完的
/// `Slide`/`Fall`/`Appear`，它们都在往"静止位"上写位置。这条由
/// `沉的优先级高于滑动` 钉住，加新动画时先想清楚该排在哪。
pub fn animate_entry(time: Res<Time>, mut tiles: TileEntryQuery) {
    // `MJ3D_FLIGHT_SCALE`：**只放慢"牌怎么飞"**，不动 AI 的节奏、也不动别的动画。
    //
    // 为什么单独一个开关：宣传片的第三镜要跟着一张牌从手牌飞到桌面，可这个飞行
    // 只有零点几秒，60fps 下三四十帧就完了 —— 跟拍的时候镜头还没稳住，牌已经落了。
    // `MJ3D_ANIM_SCALE` 不是干这个用的（它管发牌和收桌的步长），改了会连牌局一起变慢。
    // 这里只把"入场动画的时钟"调慢：0.15 就是放慢到 1/6.7。
    let scale = flight_scale();
    let dt = time.delta_secs() * scale;
    for (view, mut pose, mut visibility, appear, fall, slide, sink) in &mut tiles {
        // 摊牌：一张接一张绕底边倒下
        if let Some(mut fall) = fall {
            fall.elapsed += dt;
            let t = (fall.elapsed - fall.delay).max(0.0);
            let (pos, rot) = fall_pose(
                fall.from_pos,
                view.base,
                fall.from_rot,
                view.base_rot,
                t / fall.dur,
            );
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
            let want = appear.visibility();
            if *visibility != want {
                *visibility = want;
            }
            let t = (appear.elapsed - appear.delay).max(0.0);
            // 时长为 0（`MJ3D_ANIM_SCALE=0` / `MJ3D_SLIDE_MS=0`）时 `0/0 = NaN`：
            // `f32::clamp` 对 NaN 原样返回，NaN 一路写进 Transform 以后这一整段
            // 延迟内牌都是不可见的。0 就是"立刻到终点"。
            let k = if appear.dur > 0.0 {
                t / appear.dur
            } else {
                1.0
            };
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
            // 还没轮到它：先钉在起点不动（让位得等摸牌入场，别抢在上家弃牌前面）
            let t = (slide.elapsed - slide.delay).max(0.0);
            let k = if slide.dur > 0.0 { t / slide.dur } else { 1.0 };
            let pos = slide_pos(slide.from, view.base, k, slide.arc);
            if pose.pos != Some(pos) {
                pose.pos = Some(pos);
            }
        }
        // 沉进台呢：往下走，最后停在台呢下面。
        // **放最后**：换局收桌时牌身上可能还挂着没演完的 `Slide`/`Fall`/`Appear`，
        // 那些都在往"静止位"上写位置 —— 谁最后写谁说了算，沉降必须是最后一个。
        if let Some(mut sink) = sink {
            sink.elapsed += dt;
            let k = ((sink.elapsed - sink.delay).max(0.0) / sink.dur).clamp(0.0, 1.0);
            let ease = k * k * (3.0 - 2.0 * k);
            let pos = view.base - Vec3::Y * (SINK_DEPTH * ease);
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
        Option<&'static mut Highlight>,
        Has<InHand>,
    ),
>;

/// 悬停/报听提示该把这张牌抬起多少。
///
/// 前提只有一条：**它得在自己手里**（`InHand`）。以前只看"座位 0 + 牌面朝上"，
/// 而自己的弃牌两条都占，于是鼠标压在自己弃牌上会抬 4 mm、报听模式下还会抬 6 mm
/// —— 同牌面的弃牌跟着动，看着就像"牌自己浮起来了"。
pub fn hover_lift(view: &TileView, in_hand: bool, hovered: bool, declare_tiles: &[Tile]) -> f32 {
    if !in_hand || view.seat != Some(0) || !view.face_up {
        return 0.0;
    }
    if hovered {
        0.004
    } else if declare_tiles.contains(&view.tile) {
        0.006
    } else {
        0.0
    }
}

/// 抬牌：悬停 4 mm；报听模式下把"点了就能报听"的牌抬 6 mm；顺带推落下和高亮。
///
/// 只写 `Pose.lift` / `Pose.scale` —— 位置和朝向归 `animate_entry`。
pub fn animate_lift(table: Res<Table>, time: Res<Time>, mut tiles: TileLiftQuery) {
    // 报听模式：抬"点了就能报听"的牌。
    // 选杠模式：抬"能杠的那几组"—— 玩家要看见哪几张能点（以前只有一颗「杠」按钮，
    // 永远替玩家选了第一组，他连有哪些组都不知道）。
    let (declare_tiles, kong_tiles): (Vec<Tile>, Vec<Tile>) = match &table.game.pending {
        Some(Pending::Turn {
            seat: 0, options, ..
        }) => {
            if table.kong_mode {
                (Vec::new(), options.kong.iter().map(|k| k.tile).collect())
            } else if table.declare_mode {
                (options.declare_tiles.clone(), Vec::new())
            } else {
                (Vec::new(), Vec::new())
            }
        }
        _ => (Vec::new(), Vec::new()),
    };
    let dt = time.delta_secs();
    for (entity, view, mut pose, highlight, in_hand) in &mut tiles {
        let mut lift = hover_lift(view, in_hand, table.hover == Some(entity), &declare_tiles);
        if kong_tiles.contains(&view.tile) {
            lift = lift.max(0.006); // 跟报听候选同一个高度：抬起来就是"可以点"
        }
        let mut scale = Vec3::ONE;
        if let Some(mut highlight) = highlight {
            // 胡的那张：抬起来、一跳一跳。抬 2 cm 是"离开牌列"的意思，
            // 再配一点缩放脉动，一眼能看出胡的是哪张
            highlight.elapsed += dt;
            let pulse = (highlight.elapsed * 4.0).sin();
            lift += 0.020 + 0.006 * pulse;
            scale = Vec3::splat(1.0 + 0.05 * pulse.max(0.0));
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

#[cfg(test)]
mod marker_tests {
    use super::*;

    /// 悬停/报听提示只认**自己手里**的牌。
    ///
    /// 以前这里只看"座位 0 + 牌面朝上"，自己的弃牌两条都满足 ——
    /// 鼠标压上去抬 4 mm，报听模式下同牌面的弃牌还会抬 6 mm。
    #[test]
    fn 弃牌不跟着悬停和报听提示抬() {
        use majiang_core::tile::Tile;
        let view = |seat: Option<usize>, face_up: bool| TileView {
            tile: Tile::new(5),
            face_up,
            seat,
            base: Vec3::ZERO,
            base_rot: Quat::IDENTITY,
        };
        let hint = [Tile::new(5)];

        // 自己手里：悬停 4 mm，报听候选 6 mm
        assert!((hover_lift(&view(Some(0), true), true, true, &[]) - 0.004).abs() < 1e-6);
        assert!((hover_lift(&view(Some(0), true), true, false, &hint) - 0.006).abs() < 1e-6);
        // 自己的弃牌：悬停和报听提示都不抬（牌面值恰好也在候选里）
        assert_eq!(hover_lift(&view(Some(0), true), false, true, &hint), 0.0);
        assert_eq!(hover_lift(&view(Some(0), true), false, false, &hint), 0.0);
        // 牌墙 / 别人手牌 / 副露：一律不抬
        assert_eq!(hover_lift(&view(None, false), false, true, &[]), 0.0);
        assert_eq!(hover_lift(&view(Some(1), true), true, true, &[]), 0.0);
    }

    /// "打断"诊断要认得三种动画：飞/升（`Appear`）、补位（`Slide`）、摊牌（`Fall`）。
    ///
    /// 只盯 `Appear` 的话，"碰/杠把手牌补位那一排滑断"在日志里根本不出现 ——
    /// 而那才是眼睛能看见的一下。实测：碰在 0.35 s 落子，打牌那家 13 张手牌
    /// 正在演 0.52 s 的补位滑动，剩 0.16 s 被删掉重摆（牌直接跳到位）。
    #[test]
    fn 打断诊断认得滑动和倒下() {
        let appear = |elapsed: f32| Appear {
            offset: Vec3::ZERO,
            from_rot: None,
            arc: 0.0,
            delay: 0.0,
            dur: 0.26,
            elapsed,
            hold_visible: false,
        };
        let slide = |elapsed: f32| Slide {
            from: Vec3::ZERO,
            arc: 0.0,
            delay: 0.26,
            dur: 0.26,
            elapsed,
        };
        // 飞着的牌：全程 0.26 s
        let (kind, span, elapsed) = unfinished(Some(&appear(0.16)), None, None).unwrap();
        assert_eq!(kind, "入场");
        assert!((span - 0.26).abs() < 1e-6);
        assert!((elapsed - 0.16).abs() < 1e-6);
        // 补位滑动（0.26 + 0.26 = 0.52 s）比飞行长：挑剩下最多的那条报
        let (kind, span, _) = unfinished(Some(&appear(0.16)), Some(&slide(0.35)), None).unwrap();
        assert_eq!(kind, "滑动");
        assert!((span - 0.52).abs() < 1e-6);
        // 演完的都不算
        assert!(unfinished(Some(&appear(0.30)), Some(&slide(0.60)), None).is_none());
        // 摊牌倒下也算（一局结束那一下）
        let fall = Fall {
            from_pos: Vec3::ZERO,
            from_rot: Quat::IDENTITY,
            delay: 0.0,
            dur: 0.30,
            elapsed: 0.10,
        };
        let (kind, span, _) = unfinished(None, None, Some(&fall)).unwrap();
        assert_eq!(kind, "倒下");
        assert!((span - 0.30).abs() < 1e-6);
    }

    /// 打牌那一家还没演完 → 响应闸关着；牌落地、手牌补完位 → 闸开。
    #[test]
    fn 响应等打牌那一家演完() {
        use bevy::ecs::system::RunSystemOnce;
        use majiang_core::engine::Game;
        use majiang_core::rules::Rules;

        let game = Game::new(Rules::shanxi(), 7, crate::play::seats(), 0);
        let mut table = Table::new(game, false, false);
        // 座位 2 刚打出一张，响应窗口开着
        table.game.last_discard = Some((2, Tile::new(0)));
        let mut world = World::new();
        world.insert_resource(table);

        let view = || TileView {
            tile: Tile::new(0),
            face_up: true,
            seat: Some(2),
            base: Vec3::ZERO,
            base_rot: Quat::IDENTITY,
        };
        // 最新那张弃牌还在飞
        let discard = world
            .spawn((
                view(),
                Appear {
                    offset: Vec3::ZERO,
                    from_rot: None,
                    arc: 0.0,
                    delay: 0.0,
                    dur: layout::DISCARD_FLY,
                    elapsed: 0.10,
                    hold_visible: false,
                },
            ))
            .id();
        world.spawn(DiscardMarker { tile: discard });
        world.run_system_once(claim_gate).unwrap();
        assert!(
            !world.resource::<Table>().claims_ready,
            "牌还在飞，不该放行碰/杠"
        );

        // 落地了：全程 0.26 s
        world.get_mut::<Appear>(discard).unwrap().elapsed = layout::DISCARD_FLY;
        world.run_system_once(claim_gate).unwrap();
        assert!(
            world.resource::<Table>().claims_ready,
            "牌落地了就该放行（后面没有别的动画）"
        );

        // 打牌那家还在补位：0.26 s 延迟 + 0.26 s 滑动
        let hand = world
            .spawn((
                view(),
                Slide {
                    from: Vec3::ZERO,
                    arc: 0.0,
                    delay: layout::DISCARD_FLY,
                    dur: HAND_SLIDE_MS / 1000.0,
                    elapsed: 0.10,
                },
            ))
            .id();
        world.run_system_once(claim_gate).unwrap();
        assert!(
            !world.resource::<Table>().claims_ready,
            "手牌补位没滑完，不该放行碰/杠"
        );

        // 补完位
        world.get_mut::<Slide>(hand).unwrap().elapsed = 0.60;
        world.run_system_once(claim_gate).unwrap();
        assert!(world.resource::<Table>().claims_ready, "演完了就该放行");
    }

    /// 牌还在飞 → 箭头藏着；牌落地 → 箭头露出来。
    #[test]
    fn 箭头等弃牌落地才出现() {
        let mut app = App::new();
        app.add_systems(Update, sync_marker_visibility);

        let tile = app
            .world_mut()
            .spawn(Appear {
                offset: Vec3::ZERO,
                from_rot: None,
                arc: 0.1,
                delay: 0.0,
                dur: 0.26,
                elapsed: 0.0,
                hold_visible: false,
            })
            .id();
        let marker = app
            .world_mut()
            .spawn((DiscardMarker { tile }, Visibility::Hidden))
            .id();

        app.update();
        assert_eq!(
            *app.world().get::<Visibility>(marker).unwrap(),
            Visibility::Hidden,
            "牌还在半空飞着，箭头不该提前露出来"
        );

        // 飞完了（`Appear` 演完不会自己摘，靠时间判断）
        app.world_mut().get_mut::<Appear>(tile).unwrap().elapsed = 0.30;
        app.update();
        assert_eq!(
            *app.world().get::<Visibility>(marker).unwrap(),
            Visibility::Inherited,
            "牌落地了，箭头该出现"
        );

        // 这次重建根本没演入场动画（牌早就在桌上）：立刻露出来
        let settled = app.world_mut().spawn_empty().id();
        let quick = app
            .world_mut()
            .spawn((DiscardMarker { tile: settled }, Visibility::Hidden))
            .id();
        app.update();
        assert_eq!(
            *app.world().get::<Visibility>(quick).unwrap(),
            Visibility::Inherited,
            "没有入场动画的牌，箭头不该等"
        );
    }
}

#[cfg(test)]
mod round_change_tests {
    use super::*;
    use bevy::ecs::system::RunSystemOnce;
    use majiang_core::engine::Game;
    use majiang_core::rules::Rules;

    fn game() -> Game {
        Game::new(Rules::shanxi(), 7, crate::play::seats(), 0)
    }

    /// 收桌只在"换了一代 + 玩家坐在桌边 + 桌上真有牌"时演。
    #[test]
    fn 收桌的三个条件() {
        // 第一帧：桌上摆的是存档那一局，没有"上一局"可收
        assert!(!retire_wanted(None, 3, true, true));
        // 菜单里：桌子本来就被 `show_pieces` 收着，镜头还在动
        assert!(!retire_wanted(Some(2), 3, false, true));
        // 空桌（刚开局 / 菜单离场已经把牌收走了）：没东西可收
        assert!(!retire_wanted(Some(2), 3, true, false));
        // 代次没变：不是换局
        assert!(!retire_wanted(Some(3), 3, true, true));
        // 桌边换局：收
        assert!(retire_wanted(Some(2), 3, true, true));
    }

    /// 收桌的总时长要落在洗牌声里：桌面空着那一下是"牌被收进去洗"。
    #[test]
    fn 收桌时长落在洗牌声里() {
        let total = retire_total(1.0);
        assert!((total - 0.75).abs() < 1e-6, "收桌 {total}s");
        // `assets/sfx/shuffle.ogg` 正好 2.000 s（ffprobe 量过）：短于它，声音才不会断在半截
        assert!(total < 2.0, "比洗牌声还长就接不上了");
        // 动画倍率统一缩放（截图/测试用 `MJ3D_ANIM_SCALE`）
        assert!((retire_total(2.0) - 1.50).abs() < 1e-6);
    }

    /// 时间轴：到点才算演完，`finished` 只留一帧。
    #[test]
    fn 收桌到点才结束() {
        use crate::flow::{Flow, Stage};
        let mut f = Flow::default();
        f.play(Stage::Collecting, 0.75);
        assert!(f.busy());
        f.advance_by(0.30);
        assert_eq!(f.stage(), Stage::Collecting, "中途不该结束");
        assert_eq!(f.take_finished(), None);
        f.advance_by(0.46);
        assert_eq!(f.take_finished(), Some(Stage::Collecting), "到点该报完成");
        assert!(!f.busy());
        assert_eq!(f.take_finished(), None, "只报一次");
    }

    /// 换局第一帧：牌挂上下沉，箭头当场收掉，重建先停手。
    #[test]
    fn 换局先让牌沉下去() {
        let mut world = World::new();
        let mut table = Table::new(game(), false, false);
        table.scene = 9;
        world.insert_resource(table);
        world.insert_resource(crate::flow::Flow::with_seen(8));
        world.insert_resource(State::<crate::AppState>::new(crate::AppState::Play));

        // 一张已经停稳的牌（身上还挂着换面时留下的 `Slide`）
        let tile = world
            .spawn((
                TileView {
                    tile: Tile::new(0),
                    face_up: true,
                    seat: Some(0),
                    base: Vec3::new(0.2, 0.02, 0.0),
                    base_rot: Quat::IDENTITY,
                },
                Transform::from_xyz(0.2, 0.02, 0.0),
                Slide {
                    from: Vec3::ZERO,
                    arc: 0.0,
                    delay: 0.0,
                    dur: 0.2,
                    elapsed: 0.2,
                },
            ))
            .id();
        let marker = world.spawn(DiscardMarker { tile }).id();

        world.run_system_once(begin_round_change).unwrap();

        let flow = world.resource::<crate::flow::Flow>();
        assert_eq!(
            flow.stage(),
            crate::flow::Stage::Collecting,
            "换局该开始收桌"
        );
        assert_eq!(
            flow.seen_scene,
            Some(9),
            "新代次要记下来，不能下一帧再演一遍"
        );

        let sink = world.get::<Sink>(tile).expect("牌该挂上下沉");
        let scale = anim_scale();
        assert!(
            (sink.dur - COLLECT_SINK * scale).abs() < 1e-6,
            "沉的时长 {}",
            sink.dur
        );
        // 离桌心 0.2 m：涟漪按半径归一，桌心先沉、外圈稍晚
        let want = COLLECT_RIPPLE * scale * (0.2 / RETIRE_RADIUS);
        assert!(
            (sink.delay - want).abs() < 1e-6,
            "涟漪延迟 {}（该 {want}）",
            sink.delay
        );
        assert!(
            world.get::<Retiring>(tile).is_some(),
            "牌要打上「正在收」的标记"
        );
        assert!(
            world.get::<DiscardMarker>(marker).is_none(),
            "最新弃牌那支箭头是提示不是牌，跟着沉会浮在半空"
        );
    }

    /// 入场动画的牌，生成实体时就该站在起点（不然会在终位闪一帧再"消失、升起"）。
    ///
    /// 用户 2026-11-20："牌墙默认是在桌面上加载的，然后动画要播放了，它们瞬间消失。"
    #[test]
    fn 入场动画的牌出生就在起点() {
        use crate::deal::DealPlan;
        use crate::layout::{self, Cfg, Role, SceneMemory};
        let mut game = game();
        let plan = DealPlan::for_game(&game);
        game.start();
        let mut mem = SceneMemory::default();
        let ps = layout::layout(&game, 0, 1, Some(&plan), &mut mem, Cfg::default());
        let walls: Vec<_> = ps.iter().filter(|p| p.role == Role::Wall).collect();
        assert!(!walls.is_empty(), "新一局该有牌墙");
        for p in walls {
            let start = entry_start(p).expect("牌墙的升起动画要有起点");
            assert!(
                p.pose.translation.y - start.y > 0.05,
                "牌墙出生时就该在台呢下面（终位 {:.3}，起点 {:.3}）",
                p.pose.translation.y,
                start.y
            );
        }
        // 反过来：没有入场动画的牌不该被挪
        let still = ps.iter().find(|p| p.anims.is_empty());
        if let Some(p) = still {
            assert!(entry_start(p).is_none());
        }
    }

    /// 飞行体出生时就得是"轮到没有"的那个可见性。
    ///
    /// 实测（用户 2026-11-20 的牌墙残影）：开局那次重建里，玩家自己那手牌要飞的
    /// 14 张全在牌墙的格位上**露着**一帧 —— 因为"没轮到就藏起来"只写在逐帧推进的
    /// `animate_entry` 里，生成那一帧轮不到它。屏幕上看到的正是"牌墙先在桌上摆好、
    /// 动画一开始就瞬间消失"。
    ///
    /// 现在规则只有 `Appear::visibility` 一处，生成实体的 `spawn_flyer` 也调它。
    #[test]
    fn 飞行体出生就按轮没轮到藏好() {
        let mut appear = Appear {
            offset: Vec3::ZERO,
            from_rot: None,
            arc: 0.1,
            delay: 0.5,
            dur: 0.2,
            elapsed: 0.0,
            hold_visible: false,
        };
        assert_eq!(
            appear.visibility(),
            Visibility::Hidden,
            "还没轮到起飞：出生就不能露头"
        );
        appear.elapsed = 0.4;
        assert_eq!(appear.visibility(), Visibility::Hidden, "差一点也还是藏着");
        appear.elapsed = 0.5001;
        assert_eq!(appear.visibility(), Visibility::Inherited, "轮到了才露头");
        // 不等就飞的（打牌时那张弃牌）：出生就该是露着的
        appear.delay = 0.0;
        appear.elapsed = 0.0;
        assert_eq!(appear.visibility(), Visibility::Inherited);
    }

    /// 飞行体被打断后**从半空接着飞**，不是从起点重来。
    ///
    /// 以前幽灵是"重建不收的独立实体"，所以只能靠 `resumed` 跳过重放；现在它跟普通牌
    /// 一样归重建管（`sync_scene` 会把它一起收掉），所以每次重建都要放一个 —— 位置得
    /// 按"已经飞了多少秒"算，否则每次重建都从牌墙那头重新起飞。
    #[test]
    fn 飞行体打断后从半空接着飞() {
        let to = Vec3::new(0.1, 0.05, -0.1);
        let from = to + Vec3::new(0.6, 0.0, 0.5);
        let offset = from - to;
        let arc = flight_arc(offset);
        let (delay, dur) = (0.2f32, 0.4f32);

        // 刚出生：还在起点（牌墙上那一格）
        let k = ((0.0 - delay).max(0.0) / dur).clamp(0.0, 1.0);
        assert!((appear_pos_arc(to, offset, arc, k) - from).length() < 1e-6);

        // 飞了一半被打断：重新放出来的那个应该在半空，离落点比起点近
        let elapsed = delay + dur * 0.5;
        let k = ((elapsed - delay) / dur).clamp(0.0, 1.0);
        let mid = appear_pos_arc(to, offset, arc, k);
        let to_start = (mid - from).length();
        let to_end = (mid - to).length();
        assert!(to_end < to_start, "接续的位置该在起点和落点之间");
        assert!(
            mid.y > from.y.max(to.y) + 0.01,
            "半空里应该在拱顶附近（y={:.3}，起点 {:.3}）",
            mid.y,
            from.y
        );
    }

    /// 同一张牌身上挂着两个动画时，**沉降赢**：写 `pose.pos` 的顺序就是优先级。
    ///
    /// 换局收桌时牌身上可能还挂着换视图留下的 `Slide`，它也会写 `pose.pos`；
    /// 以前沉降写在前面，结果被滑动盖掉，牌沉到一半又弹回原位。
    #[test]
    fn 沉的优先级高于滑动() {
        let mut world = World::new();
        world.insert_resource(Time::<()>::default());
        let base = Vec3::new(0.1, 0.02, 0.3);
        let tile = world
            .spawn((
                TileView {
                    tile: Tile::new(0),
                    face_up: true,
                    seat: Some(0),
                    base,
                    base_rot: Quat::IDENTITY,
                },
                crate::scene::Pose::default(),
                Visibility::Inherited,
                Transform::from_translation(base),
                // 滑动：从 0.3 m 外滑回原位，已经演完
                Slide {
                    from: base + Vec3::X * 0.3,
                    arc: 0.0,
                    delay: 0.0,
                    dur: 0.2,
                    elapsed: 0.2,
                },
                // 沉降：已经沉到底
                Sink {
                    delay: 0.0,
                    dur: 0.2,
                    elapsed: 0.2,
                },
            ))
            .id();
        world
            .resource_mut::<Time>()
            .advance_by(std::time::Duration::from_secs_f32(1.0 / 60.0));
        world.run_system_once(animate_entry).unwrap();
        let pose = world.get::<crate::scene::Pose>(tile).unwrap();
        let pos = pose.pos.expect("两个动画总得有一个写位置");
        assert!(
            pos.y < base.y - 0.05,
            "沉降被滑动盖掉了：pos={pos:?}，base={base:?}"
        );
    }

    /// 重建键要盯住布局的全部输入：没人置脏位也得能发现"该重摆了"。
    ///
    /// 以前只靠 `table.dirty` 一位，`table.dirty = true` 散在 8 个文件 12 处；
    /// 漏一处就是"功能没反应"（切成就牌不隐藏弃牌那次）。
    #[test]
    fn 重建键盯得住布局输入() {
        let gate = crate::flow::BoardGate::open();
        let table = Table::new(game(), false, false);
        let base = rebuild_key(&table, &gate, true);
        assert_eq!(base, rebuild_key(&table, &gate, true), "同一个局面键要一样");

        // 引擎动了（日志长一条）—— 即使没人置 dirty，键也得变
        let mut t = Table::new(game(), false, false);
        t.game.log.push(majiang_core::engine::Event {
            kind: majiang_core::engine::EventKind::Draw,
            seat: Some(0),
            tile: None,
            self_draw: false,
            replacement: false,
            kong_kind: None,
            from: None,
            reason: None,
        });
        assert_ne!(base, rebuild_key(&t, &gate, true), "日志变了键没变");

        // 换一局（代次）
        let mut t = Table::new(game(), false, false);
        t.scene += 1;
        assert_ne!(base, rebuild_key(&t, &gate, true), "换了代次键没变");

        // 结算视图（看成就牌时赢家那侧弃牌要藏）
        let mut g = crate::flow::BoardGate::open();
        g.plaques = true;
        g.hide = Some(0);
        assert_ne!(base, rebuild_key(&table, &g, true), "换了视图键没变");

        // 手牌层（正交相机那一层，坐标系都不一样）
        assert_ne!(base, rebuild_key(&table, &gate, false), "换了手牌层键没变");

        // 离场那 0.9 s（不摆牌）
        let mut g = crate::flow::BoardGate::open();
        g.pieces = false;
        assert_ne!(base, rebuild_key(&table, &g, true), "离场键没变");
    }

    /// 菜单里换局不收桌：镜头在动、桌子本来就收着，再沉一遍只是挡镜头。
    #[test]
    fn 菜单里换局不收桌() {
        let mut world = World::new();
        let mut table = Table::new(game(), false, false);
        table.scene = 9;
        world.insert_resource(table);
        world.insert_resource(crate::flow::Flow::with_seen(8));
        world.insert_resource(State::<crate::AppState>::new(crate::AppState::Menu));
        let tile = world
            .spawn((
                TileView {
                    tile: Tile::new(0),
                    face_up: true,
                    seat: Some(0),
                    base: Vec3::ZERO,
                    base_rot: Quat::IDENTITY,
                },
                Transform::default(),
            ))
            .id();

        world.run_system_once(begin_round_change).unwrap();

        assert!(
            !world.resource::<crate::flow::Flow>().busy(),
            "菜单里不该收桌"
        );
        assert!(world.get::<Sink>(tile).is_none());
        assert_eq!(
            world.resource::<crate::flow::Flow>().seen_scene,
            Some(9),
            "代次照样要记账（进牌局时不能再补演一遍）"
        );
    }

    /// 沉完才删牌、才催重建：早一帧就是"牌凭空消失"，晚一帧就是空桌停太久。
    #[test]
    fn 沉完才删牌并催重建() {
        let mut world = World::new();
        let mut table = Table::new(game(), false, false);
        table.dirty = false;
        world.insert_resource(table);
        world.insert_resource(Time::<()>::default());
        let mut flow = crate::flow::Flow::default();
        flow.play(crate::flow::Stage::Collecting, 0.60);
        world.insert_resource(flow);
        let tile = world.spawn(Retiring).id();

        // 时间轴推 0.30 s：还没演完，`finished` 是空的
        world.resource_mut::<crate::flow::Flow>().advance_by(0.30);
        world.run_system_once(finish_round_change).unwrap();
        assert!(
            world.get::<Retiring>(tile).is_some(),
            "才沉到一半就删，等于瞬移"
        );
        assert!(!world.resource::<Table>().dirty);

        world.resource_mut::<crate::flow::Flow>().advance_by(0.31);
        world.run_system_once(finish_round_change).unwrap();
        assert!(world.get::<Retiring>(tile).is_none(), "沉完了才删");
        assert!(
            world.resource::<Table>().dirty,
            "删完要催重建：新墙从台呢下面升起来"
        );
        assert!(!world.resource::<crate::flow::Flow>().busy());
    }
}
