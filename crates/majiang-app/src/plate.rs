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
    mut frame_glow: Local<[f32; 4]>,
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
    // 庄家的圆角框：**静态**（不呼吸、不变色），只表示"这家坐庄"。
    // 换庄时淡入淡出 0.25 s，别"啪"一下。
    //
    // 为什么把庄家从金色改成框：方位字同时要表达"谁坐庄"和"轮到谁"，
    // 两条都靠颜色，庄家是且轮到他时金色会被白色整个盖掉。拆成两条通道之后
    // 两个语义可以同时成立：里面亮着（轮到他）+ 外面框着（他是庄）。
    if let Some(plates) = plates.as_ref() {
        for (seat, handle) in plates.frames.iter().enumerate() {
            let target = wind_frame_alpha(
                seat == dealer,
                crate::tuning::tuning().wind_frame,
            );
            frame_glow[seat] += (target - frame_glow[seat]) * (1.0 - (-8.0 * dt).exp());
            if let Some(mut mat) = materials.get_mut(handle) {
                mat.base_color = Color::srgba(1.0, 0.96, 0.88, frame_glow[seat]);
            }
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

/// 某一块方位字上那个"庄家框"该有多不透明。
///
/// 框只回答"这家坐庄"，**不随时间变化**（呼吸是"轮到谁"的特权）；
/// `MJ3D_WIND_FRAME_OFF=1` 退回旧的"庄家金色"，用来做对照截图。
pub fn wind_frame_alpha(is_dealer: bool, enabled: bool) -> f32 {
    if enabled && is_dealer {
        WIND_FRAME_ALPHA
    } else {
        0.0
    }
}

/// 庄家那个圆角框的不透明度。0.5 是量出来的：低于 0.35 在 55° 俯角、一米距离下
/// 只剩 1~2 px 的线、动起来会闪；高于 0.7 又会把"轮到谁"的发光压下去。
pub const WIND_FRAME_ALPHA: f32 = 0.5;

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

#[cfg(test)]
mod frame_tests {
    use super::*;

    /// 框 = 庄家（静态）。不能呼吸、不能变色 —— 那是"轮到谁"的通道。
    #[test]
    fn 框只标庄家() {
        assert_eq!(wind_frame_alpha(true, true), WIND_FRAME_ALPHA);
        assert_eq!(wind_frame_alpha(false, true), 0.0, "不坐庄就没有框");
        assert_eq!(wind_frame_alpha(true, false), 0.0, "MJ3D_WIND_FRAME_OFF 关掉");
        // 太淡看不见（线只有 1~2 px），太浓会把"轮到谁"的发光压下去
        assert!(
            (0.35..=0.7).contains(&WIND_FRAME_ALPHA),
            "框的不透明度 {WIND_FRAME_ALPHA} 超出可用范围"
        );
    }
}
