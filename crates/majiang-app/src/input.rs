//! 鼠标与键盘：拾取、悬停、单击出牌/报听。
//!
//! 规则判定只走引擎（`player_discard` / `player_declare`），这里只决定"点到了哪张、该不该响应"。

use bevy::prelude::*;
use bevy::window::PrimaryWindow;

use majiang_core::engine::{Action, Game, Pending};
use majiang_core::tile::Tile;

use crate::motion::InHand;
use crate::play::Table;
use crate::scene::{TILE_H, TILE_T, TILE_W, TileView};
use crate::tuning::tuning;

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

/// 这张牌能不能点、能不能悬停：**只有自己手里那张**。
///
/// 以前只看"座位 0 + 牌面朝上"，而那两条自己也打出去的弃牌全占了
/// （弃牌就是 `face_up(Some(seat))`）—— 结果鼠标压在自己弃牌上，牌会抬 4 mm；
/// 点下去 `click_outcome` 拿到的是"牌面值"，`do_discard` 只查"手里有没有这张"，
/// 于是从手里打出去一张。牌墙、副露、别人的手牌同理都不该能点。
///
/// `in_hand` 来自 `InHand` 组件：`sync_scene` 只给 `Role::Hand` 挂，弃牌/墙/副露都没有。
pub fn pickable(view: &TileView, in_hand: bool) -> bool {
    in_hand && view.seat == Some(0) && view.face_up
}

/// 光标下的自己的手牌。
pub fn pick_own_hand(
    windows: &Query<&Window, With<PrimaryWindow>>,
    // 加载阶段的探针相机也在这张表里：它渲的是一张 16x16 的小图，射线打不中东西
    cameras: &Query<(&Camera, &GlobalTransform), Without<crate::boot::WarmProbeCamera>>,
    tiles: &Query<(Entity, &TileView, Has<InHand>)>,
) -> Option<Entity> {
    let window = windows.single().ok()?;
    let cursor = window.cursor_position()?;

    // 手牌是正交相机那一层，主相机的射线打不到它 —— 两台相机的射线都要试
    let mut best: Option<(f32, Entity)> = None;
    for (camera, camera_tf) in cameras {
        let Ok(ray) = camera.viewport_to_world(camera_tf, cursor) else {
            continue;
        };
        for (entity, view, in_hand) in tiles {
            if !pickable(view, in_hand) {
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
    tiles: Query<(Entity, &TileView, Has<InHand>)>,
    gate: Res<crate::flow::BoardGate>,
    mut table: ResMut<Table>,
) {
    // 门禁说现在不能动手（发牌、收桌、离场）：不接受拾取，也别留着上一帧的悬停，
    // 不然那张牌会一直抬着 4 mm
    if !gate.input {
        table.hover = None;
        table.hover_tile = None;
        return;
    }
    table.hover = pick_own_hand(&windows, &cameras, &tiles);
    // 提示要用"悬停的是哪张牌"：实体每帧都在变，牌面不会
    table.hover_tile = table
        .hover
        .and_then(|e| tiles.get(e).ok())
        .map(|(_, v, _)| v.tile);
}

/// 点自己的手牌 = 直接打出（单击，不再两步）。
///
/// 报听要点牌，所以做成一个模式：先按「报听」，下一次点牌就是用那张报听，
/// 这时牌会提前抬起来提示哪几张可行；点错牌就取消模式，不会误打。
pub fn click_select(
    mouse: Res<ButtonInput<MouseButton>>,
    windows: Query<&Window, With<PrimaryWindow>>,
    layout: Res<crate::ui::BarLayout>,
    tiles: Query<(&TileView, Has<InHand>)>,
    gate: Res<crate::flow::BoardGate>,
    mut table: ResMut<Table>,
) {
    // 报听模式只在"轮到自己、还没出牌"时有意义；回合过去就自动关掉，
    // 免得下一轮点牌莫名变成报听
    if table.declare_mode && !matches!(table.game.pending, Some(Pending::Turn { seat: 0, .. })) {
        table.declare_mode = false;
    }
    if table.kong_mode && !matches!(table.game.pending, Some(Pending::Turn { seat: 0, .. })) {
        table.kong_mode = false;
    }
    if !mouse.just_pressed(MouseButton::Left) {
        return;
    }
    // 发牌/收桌/离场：这时候点下去等于瞎打一张
    if !gate.input {
        return;
    }
    // 点在按钮上就交给按钮处理，别同时又去点牌
    if crate::ui::cursor_on_bar(&windows, &layout) {
        return;
    }
    let Some(entity) = table.hover else {
        return;
    };
    let Ok((view, in_hand)) = tiles.get(entity) else {
        return;
    };
    // 只认自己的手牌（牌墙、弃牌、副露、别人手牌都不响应）
    if !pickable(view, in_hand) {
        return;
    }
    match click_outcome(&table, view.seat, view.face_up, view.tile) {
        ClickOutcome::Ignore => {}
        ClickOutcome::DeclareRefused(tile) => {
            warn!("{} 打出去不听牌，报听已取消", tile.name());
            table.declare_mode = false;
        }
        ClickOutcome::Kong(tile) => {
            table.kong_mode = false;
            match player_kong(&mut table.game, tile) {
                Ok(action) => {
                    table.record.push(0, action);
                    table.dirty = true;
                    table.hover = None;
                }
                Err(err) => warn!("杠失败：{err}"),
            }
        }
        ClickOutcome::KongRefused(tile) => {
            warn!("{} 不能杠，选杠已取消", tile.name());
            table.kong_mode = false;
        }
        ClickOutcome::Declare(tile) => match player_declare(&mut table.game, tile) {
            Ok(()) => {
                table.record.push(0, Action::declare(tile));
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
                table.record.push(0, Action::discard(tile));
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
    /// 选杠模式下点了某一组：杠它
    Kong(Tile),
    /// 选杠模式下点了杠不了的牌：取消模式，不打出
    KongRefused(Tile),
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
    // 选杠模式：抬手让玩家点的那一步。点中的牌在杠选项里就杠它，点别的就取消
    // （**不打出** —— 报听模式那条"点错了不打出去"的道理一样：手滑不该丢牌）。
    if table.kong_mode {
        if options.kong.iter().any(|k| k.tile == tile) {
            return ClickOutcome::Kong(tile);
        }
        return ClickOutcome::KongRefused(tile);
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

/// 选杠：把 `tile` 那一组杠出去（暗杠/补杠由引擎的选项决定，界面不猜）。
pub fn player_kong(game: &mut Game, tile: Tile) -> Result<Action, String> {
    if !matches!(game.pending, Some(Pending::Turn { seat: 0, .. })) {
        return Err("还没轮到你".into());
    }
    let opt = game
        .turn_options(0)
        .kong
        .into_iter()
        .find(|k| k.tile == tile)
        .ok_or_else(|| format!("{} 杠不了", tile.name()))?;
    let action = Action::Kong {
        tile: Some(opt.tile),
        kind: Some(opt.kind),
    };
    game.act(0, action).map(|_| action).map_err(|e| e.0)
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
pub fn demo_select(mut table: ResMut<Table>, tiles: Query<(Entity, &TileView, Has<InHand>)>) {
    if !tuning().demo_select || table.hover.is_some() {
        return;
    }
    if !matches!(table.game.pending, Some(Pending::Turn { seat: 0, .. })) {
        return;
    }
    let mut own: Vec<Entity> = tiles
        .iter()
        .filter(|(_, view, in_hand)| pickable(view, *in_hand))
        .map(|(entity, _, _)| entity)
        .collect();
    own.sort();
    if let Some(entity) = own.get(4) {
        table.hover = Some(*entity);
    }
}

/// web/触屏：把手指事件翻译成"光标 + 鼠标左键"。
///
/// `pick_own_hand` / `click_select` 都是按 `Window::cursor_position()` +
/// `ButtonInput<MouseButton>` 写的（桌面那一套）。移动端浏览器给的是 touch 事件，
/// winit 不会替我们合成鼠标 —— 所以这里补一层：手指按下就把软件光标挪过去并按左键，
/// 抬起就松开。桌面不受影响（这一段只在 wasm 编译）。
#[cfg(target_arch = "wasm32")]
pub fn touch_as_pointer(
    mut windows: Query<&mut Window, With<PrimaryWindow>>,
    mut mouse: ResMut<ButtonInput<MouseButton>>,
    touches: Res<Touches>,
    time: Res<Time>,
    mut touch_mode: Local<bool>,
    mut last_pos: Local<Option<Vec2>>,
    mut css_age: Local<f32>,
    mut css_size: Local<Vec2>,
) {
    // 只有在真的收到过触摸事件之后才接管鼠标状态。否则在 PC 上（也是 wasm）这段
    // 会把真实的左键每帧松开，点击就废了 —— 2026-12-05 用户报"只能选中第一张"。
    if touches.iter().next().is_none() && !*touch_mode {
        return;
    }
    *touch_mode = true;
    let Ok(mut window) = windows.single_mut() else {
        return;
    };
    // 先看有没有正在按着的手指（多点触控只认第一根）。没有的话什么都别做 ——
    // 下面那几步（查 DOM、写光标）在每帧都跑的话，按住手指就会明显掉帧。
    let Some(touch) = touches.iter().next() else {
        if mouse.pressed(MouseButton::Left) {
            mouse.release(MouseButton::Left);
        }
        return;
    };
    // 触摸坐标是**页面 CSS 像素**，Bevy 的窗口逻辑尺寸可能是 CSS÷dpr（手机上是常态）。
    // 不折算就直接喂给相机，射线会偏到天知道哪里去（2026-12-05：手机上点牌没反应）。
    //
    // DOM 尺寸一秒最多查两次：`getElementById` + 两次 `clientWidth` 在手机上不便宜，
    // 而画布尺寸只有转屏时才会变。
    *css_age += time.delta_secs();
    if *css_age > 0.5 {
        *css_age = 0.0;
        let (w, h) = crate::web_canvas_css_size();
        *css_size = Vec2::new(w, h);
    }
    let (css_w, css_h) = (css_size.x, css_size.y);
    let (kx, ky) = (
        if css_w > 0.0 {
            window.width() / css_w
        } else {
            1.0
        },
        if css_h > 0.0 {
            window.height() / css_h
        } else {
            1.0
        },
    );
    let p = touch.position();
    let target = Vec2::new(p.x * kx, p.y * ky);
    // **位置没变就别写**：`set_cursor_position` 会走 bevy_winit 去设系统光标，
    // web 上它不支持，每次都打一条 ERROR。按住不动的时候一秒打十几条，
    // 控制台刷屏 + 主线程被拖住，听起来就是"按着手指声音就一卡一卡"（2026-12-05）。
    if last_pos.is_none_or(|last| last.distance_squared(target) > 0.25) {
        *last_pos = Some(target);
        window.set_cursor_position(Some(target));
    }
    if !mouse.pressed(MouseButton::Left) {
        mouse.press(MouseButton::Left);
    }
}
