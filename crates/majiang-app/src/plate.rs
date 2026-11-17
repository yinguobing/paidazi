//! 桌边的名牌：方位字、"庄家/报听/该谁了"的亮度和颜色。

use bevy::prelude::*;

use crate::play::Table;
use crate::scene::TileAssets;

/// 桌面上的两块信息：桌心四个方位字（谁坐庄、轮到谁）+ 边栏三块座位名牌。
///
/// 面片和材质在场景搭建时就摆好了，这里只改**颜色/透明度**：
/// 不新建材质、不换网格，牌局中途不会临时编译管线。
///
/// 三层含义只有颜色不同：印字（很淡）< 庄家（金）< 轮到谁（亮 + 呼吸）。
pub fn sync_table_labels(
    table: Option<Res<Table>>,
    assets: Option<Res<TileAssets>>,
    plates: Option<Res<crate::mechanism::PlateAssets>>,
    time: Res<Time>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut glow: Local<[f32; 4]>,
    mut seen: Local<SeenPending>,
) {
    let (Some(table), Some(assets)) = (table, assets) else {
        return;
    };
    let dealer = table.game.dealer;
    let turn = turn_seat(table.game.pending.as_ref());

    // 轮到谁，谁亮起来：亮度先平滑追过去（别一换人就"啪"一下），追到位再叠呼吸。
    //
    // **`None` 时不动**：有人要碰/杠/胡的时候 `Pending` 是 `Claim`，那"被问的人"
    // 不是"轮到的人"。以前直接取 `pending.seat()`，于是上家一弃牌、能碰的下家就
    // 先亮一下，等他过了再亮回真正该亮的那家 —— 用户报的"南风先亮、然后我的东风亮"。
    let dt = time.delta_secs();
    let breathe = 0.72 + 0.28 * (time.elapsed_secs() * 3.2).sin().abs();
    // `MJ3D_TRACE`：只在"等谁"变了的时候打一行，好复盘"高亮为什么跳"。
    if crate::tuning::tuning().trace {
        let now = (
            table.game.log.len(),
            table.game.pending.as_ref().map(|p| (p.kind_str(), p.seat())),
        );
        if *seen != Some(now) {
            *seen = Some(now);
            match now.1 {
                Some(("turn", seat)) => info!("亮灯 → 座位{seat}（轮到他）"),
                Some((_, seat)) => info!("亮灯不动：座位{seat} 只是被问要不要碰/杠/胡"),
                None => info!("亮灯不动：没有待办"),
            }
        }
    }
    if let Some(turn) = turn {
        for seat in 0..4 {
            let target = if seat == turn { 1.0 } else { 0.0 };
            glow[seat] += (target - glow[seat]) * (1.0 - (-12.0 * dt).exp());
        }
    }

    // 桌心方位字：东南西北一直印在那儿，轮到谁最亮。
    // **庄家不再染金色** —— 那是形状通道的事（圆角框），见下面的 `frames`。
    for (seat, handle) in assets.wind_materials.iter().enumerate() {
        if let Some(mut mat) = materials.get_mut(handle) {
            let gold = dealer_gold(seat, dealer, crate::tuning::tuning().wind_frame);
            mat.base_color = wind_tint(gold, glow[seat], breathe);
        }
    }
    // 庄家的圆角框：**静态**（不呼吸、不变色），只表示"这家坐庄"。
    // 换庄时淡入淡出 0.25 s，别"啪"一下。
    //
    // 为什么把庄家从金色改成框：方位字同时要表达"谁坐庄"和"轮到谁"，
    // 两条都靠颜色，庄家是且轮到他时金色会被白色整个盖掉。拆成两条通道之后
    // 两个语义可以同时成立：里面亮着（轮到他）+ 外面框着（他是庄）。
    if let Some(plates) = plates.as_ref() {
        for (seat, handle) in plates.frames.iter().enumerate() {
            let alpha = wind_frame_alpha(
                seat == dealer,
                crate::tuning::tuning().wind_frame,
                glow[seat],
                breathe,
            );
            if let Some(mut mat) = materials.get_mut(handle) {
                mat.base_color = Color::srgba(1.0, 0.96, 0.88, alpha);
            }
        }
    }

    // 边栏名牌：暗金底色常亮，庄家那家亮一档
    for (i, handle) in assets.seat_plate_materials.iter().enumerate() {
        let seat = i + 1;
        if let Some(mut mat) = materials.get_mut(handle) {
            let declared = table.game.players[seat].declared;
            // 庄家标在桌心的框上（`MJ3D_WIND_FRAME_OFF=1` 时退回旧样：名牌也用金色）
            let gold = dealer_gold(seat, dealer, crate::tuning::tuning().wind_frame);
            mat.base_color = nameplate_tint(gold, declared, glow[seat], breathe);
        }
    }
}

/// 诊断用：上一次看到的 `(日志长度, 待办类型, 座位)`（`MJ3D_TRACE` 时打日志）。
type SeenPending = Option<(usize, Option<(&'static str, usize)>)>;

/// 该亮起来的是哪一家 —— 只有"真的轮到他出牌"才算。
///
/// `Claim` 是"有人要碰/杠/胡，正在问他要不要"，不是回合。把它当成回合的话，
/// 上家弃牌、能碰的下家会先亮，等他过了再亮回真正轮到的那家（用户报过）。
pub fn turn_seat(pending: Option<&majiang_core::engine::Pending>) -> Option<usize> {
    match pending {
        Some(majiang_core::engine::Pending::Turn { seat, .. }) => Some(*seat),
        _ => None,
    }
}

/// 某一块方位字上那个"庄家框"该有多不透明。
///
/// **跟着字的亮度走**（用户 2026-11-17）：用和方位字完全同一个 `t`
/// （轮到谁 × 呼吸），所以字亮起来框也亮、字淡下去框也淡 —— 框和字是同一个"印章"。
/// 固定 0.5 的问题是：字只有 0.10 的时候框是醒目的 0.5（一个亮框套着个几乎看不见的字），
/// 字亮到 0.95 时框反而不动了。
///
/// 形状仍然是"庄家"的通道：框亮起来只是说明"庄家正在思考"，不会和其他三家混淆。
pub fn wind_frame_alpha(is_dealer: bool, enabled: bool, active: f32, breathe: f32) -> f32 {
    if !enabled || !is_dealer {
        return 0.0;
    }
    let t = (active * breathe).clamp(0.0, 1.0);
    WIND_FRAME_REST + (WIND_FRAME_LIT - WIND_FRAME_REST) * t
}

/// 庄家框的两端：安静时 0.30（55° 俯角、一米距离下刚好读得出来），
/// 轮到他时跟字一起亮到 0.82。
pub const WIND_FRAME_REST: f32 = 0.30;
pub const WIND_FRAME_LIT: f32 = 0.82;

/// 桌心方位字的颜色：印字（很淡）< 轮到谁（亮 + 呼吸）。
///
/// `gold` 只在对照模式（`MJ3D_WIND_FRAME_OFF=1`）为真 —— 正常模式下"谁坐庄"
/// 由**形状**（外面那个圆角框）表示，不再占用颜色：两条语义各走一条通道。
pub fn wind_tint(gold: bool, active: f32, breathe: f32) -> Color {
    let t = (active * breathe).clamp(0.0, 1.0);
    let base = Color::srgba(0.86, 0.84, 0.76, 0.10);
    let dealer = Color::srgba(0.98, 0.82, 0.46, 0.55);
    let lit = Color::srgba(1.0, 0.97, 0.88, 0.85);
    let from = if gold { dealer } else { base };
    from.mix(&lit, t)
}

/// 这个位置要不要用旧的"庄家金"（方位字和名牌共用同一条规则）。
///
/// 正常模式（`wind_frame = true`）**永远不用** —— 庄家只由桌心方位字外面那个
/// 圆角框表示，颜色通道留给"轮到谁"。只有对照模式（`MJ3D_WIND_FRAME_OFF=1`，
/// 回到旧方案）才把金色还给庄家那一家。
pub fn dealer_gold(seat: usize, dealer: usize, wind_frame: bool) -> bool {
    seat == dealer && !wind_frame
}

/// 名牌的亮度：平时就很清楚；报听换成暖红金；轮到谁再亮一点 + 呼吸。
///
/// **这里不再标庄家**（用户 2026-11-17 定）：庄家只由桌心那四个方位字的圆角框表示。
/// 理由：名牌离得远、字号小，再叠一个"庄"的编码只会糊；而玩家判断谁是庄，
/// 看的是桌心那块，不是这张小牌子。
pub fn nameplate_tint(dealer_gold: bool, declared: bool, active: f32, breathe: f32) -> Color {
    let t = (active * breathe).clamp(0.0, 1.0);
    let base = Color::srgba(0.90, 0.88, 0.80, 0.60);
    // 旧的"庄家金"：只在 `MJ3D_WIND_FRAME_OFF=1` 的对照模式下还会走到
    let dealer = Color::srgba(0.98, 0.84, 0.52, 0.80);
    // 报听：暖红金 —— 报听是这一桌最要紧的信息，比"谁在动"更值得一个颜色
    let declared_tint = Color::srgba(1.0, 0.70, 0.45, 0.88);
    let lit = Color::srgba(1.0, 0.97, 0.88, 0.95);
    let from = if dealer_gold {
        dealer
    } else if declared {
        declared_tint
    } else {
        base
    };
    from.mix(&lit, t)
}

#[cfg(test)]
mod frame_tests {
    use super::*;

    /// 框跟着字的亮度走：**同一个 `t` 驱动两者**。
    #[test]
    fn 框跟字的亮度走() {
        assert_eq!(wind_frame_alpha(false, true, 1.0, 1.0), 0.0, "不坐庄就没有框");
        assert_eq!(wind_frame_alpha(true, false, 1.0, 1.0), 0.0, "关掉框的模式");

        // 安静时：框还在（否则"谁坐庄"就读不出来了），但比字亮起来时淡得多
        let rest = wind_frame_alpha(true, true, 0.0, 1.0);
        let lit = wind_frame_alpha(true, true, 1.0, 1.0);
        assert!((rest - WIND_FRAME_REST).abs() < 1e-6);
        assert!((lit - WIND_FRAME_LIT).abs() < 1e-6);
        assert!(
            (0.25..=0.4).contains(&rest),
            "安静时的框 {rest} 读不出来"
        );
        assert!(
            (0.7..=0.95).contains(&lit),
            "轮到他时的框 {lit} 和字不匹配"
        );

        // 单调：字越亮框越亮（同一个 t，别一个走一个不走）
        let mut last = -1.0;
        for i in 0..=20 {
            let t = i as f32 / 20.0;
            let a = wind_frame_alpha(true, true, t, 1.0);
            assert!(a >= last - 1e-6, "框必须跟着字一起变亮：{a} < {last}");
            last = a;
        }

        // 呼吸也一起：t 里带 breathe，框自然跟着呼吸
        let bright = wind_frame_alpha(true, true, 1.0, 1.0);
        let dim = wind_frame_alpha(true, true, 1.0, 0.72);
        assert!(dim < bright, "呼吸低谷时框也该暗一点：{dim} vs {bright}");
    }
}

#[cfg(test)]
mod nameplate_tests {
    use super::*;

    fn rgb(c: Color) -> [f32; 3] {
        let s = c.to_srgba();
        [s.red, s.green, s.blue]
    }

    /// 庄家不再由名牌的颜色表示（用户 2026-11-17 定：庄家只在桌心用框标）。
    #[test]
    fn 名牌不再用金色标庄家() {
        // 正常模式：谁坐庄都不影响名牌颜色
        for dealer in 0..4 {
            for seat in 0..4 {
                assert!(
                    !dealer_gold(seat, dealer, true),
                    "座位{seat}/庄家{dealer}：正常模式下不该再有庄家金"
                );
            }
        }
        // 只有对照模式（关掉框）才把金色还给庄家那一家
        assert!(dealer_gold(2, 2, false));
        assert!(!dealer_gold(3, 2, false));

        let normal = rgb(nameplate_tint(false, false, 0.0, 1.0));
        let declared = rgb(nameplate_tint(false, true, 0.0, 1.0));
        let old_dealer = rgb(nameplate_tint(true, false, 0.0, 1.0));

        // 不报听时，庄家与闲家的名牌**同色**
        let again = rgb(nameplate_tint(false, false, 0.0, 1.0));
        assert_eq!(normal, again);
        // 报听仍然是一个独立的颜色（暖红金）
        assert_ne!(normal, declared, "报听要能一眼看出来");
        // 旧的庄家金只在对照模式（dealer_gold）里出现，颜色和这两个都不同
        assert_ne!(old_dealer, normal);
        assert_ne!(old_dealer, declared);
    }
}

#[cfg(test)]
mod turn_tests {
    use super::*;
    use majiang_core::engine::{ClaimOptions, Pending, TurnOptions};
    use majiang_core::tile::Tile;

    fn turn(seat: usize) -> Pending {
        Pending::Turn {
            seat,
            drawn: None,
            after_pong: false,
            after_kong: false,
            options: TurnOptions::default(),
        }
    }

    fn claim(seat: usize, from: usize) -> Pending {
        Pending::Claim {
            seat,
            from,
            tile: Tile::new(3),
            rob_kong: false,
            options: ClaimOptions {
                win: false,
                pong: true,
                kong: false,
            },
        }
    }

    /// 只有"真的轮到他"才亮。碰/杠/胡的询问窗不换高亮 —— 用户报的
    /// "上家弃牌后，下家的南风先亮、然后才轮到我的东风"就是把这个当成回合了。
    #[test]
    fn 询问窗不算轮到他() {
        assert_eq!(turn_seat(Some(&turn(2))), Some(2));
        assert_eq!(turn_seat(None), None);
        // 南（座位1）要被问"要不要碰"，牌是东（座位0）打的：高亮不该先跳过去
        assert_eq!(
            turn_seat(Some(&claim(1, 0))),
            None,
            "询问窗不是回合，不能抢高亮"
        );
        // 询问窗里被问的正好是刚打完牌那家（自摸杠之类）也不该算回合
        assert_eq!(turn_seat(Some(&claim(0, 0))), None);
    }
}
