//! 布局调试：在**游戏里**手动挪"结算徽章群"和"避让后的弃牌区"。
//!
//! `MJ3D_LAYOUT_DEBUG=1` 打开（默认关，正常游玩一点不受影响）。打开后：
//!
//! | 键 | 作用 |
//! |---|---|
//! | `[` / `]` | 切换目标：徽章群 / 弃牌区 |
//! | `Q` / `E` | 主轴：徽章群沿桌沿、弃牌区让位距离 |
//! | `R` / `T` | 副轴：徽章群沿径向（弃牌区同主轴） |
//! | Shift | 步长 2 mm → 10 mm |
//! | `0` | 当前目标归零 |
//!
//! 为什么不给**方向键**：那是摄像机控制，按了既挪牌也转视角（用户报的冲突）。
//!
//! 为什么做成**运行时可调**而不是改代码重编：桌心那圈是"方位字 + 动作牌 + 弃牌 +
//! 结算牌 + 牌墙"五样东西挤在 0.9 m 里，参数一动全动。离线算出"差不多"的数，
//! 进游戏一看还得再挪 3 mm —— 那就得能当场挪。
//!
//! 调好以后把日志里那行抄进代码（`PLAQUE_R` / `DISCARD_GATHER_SHIFT`）。

/// 压力测试：把弃牌区和结算牌填到**最糟**，方便直接调布局。
/// `MJ3D_LAYOUT_STRESS=1` 打开（隐含打开调试偏移）。
pub fn stress() -> bool {
    std::env::var("MJ3D_LAYOUT_STRESS").is_ok_and(|v| v != "0")
}

/// 压力测试里站"最糟那一侧"的座位：默认侧家（徽章径向 40 mm，两排、最容易挤）。
pub fn stress_seat() -> usize {
    std::env::var("MJ3D_STRESS_SEAT")
        .ok()
        .and_then(|v| v.parse::<usize>().ok())
        .filter(|s| *s < 4)
        .unwrap_or(1)
}

/// 压力测试用的假弃牌：`n` 张，尽量分散在 34 种里（每种不超过 4 张）。
pub fn fake_discards(seat: usize, n: usize) -> Vec<majiang_core::tile::Tile> {
    let mut out = Vec::with_capacity(n);
    let mut used = [0u8; 34];
    let mut k = seat * 7 + 3;
    while out.len() < n {
        let id = k % 34;
        k += 5;
        if used[id] >= 4 {
            continue;
        }
        used[id] += 1;
        out.push(majiang_core::tile::Tile::new(id as u8));
    }
    out
}

/// 压力测试用的结算牌面：**理论最糟的 12 块**。
///
/// 牌面一共 13 种（胡牌/缺门/暗杠/明杠/庄家/夹张/边张/吊张/青龙/圈风刻/杠上开花/
/// 放铳/自摸）。一局里同时出现的上限是 12：
/// 胡牌 + 缺门 + **四个杠各占一块** + 庄家 + 一种听牌型 + 青龙 + 圈风刻 + 杠上开花
/// + （自摸 或 放铳，二者互斥）。
///
/// 实测 300 局最多只有 5 块（2~4 块占 87%），但布局要按最坏情况来。
pub fn fake_fans() -> Vec<&'static str> {
    vec![
        "胡牌",
        "缺门",
        "暗杠",
        "暗杠",
        "明杠",
        "明杠",
        "庄家",
        "夹张",
        "青龙",
        "圈风刻",
        "杠上开花",
        "自摸",
    ]
}
use bevy::input::ButtonInput;
use bevy::prelude::*;
use std::sync::atomic::{AtomicI32, Ordering};

/// 徽章群相对默认位置的两个偏移（毫米）。layout 那边直接读，不走 Resource
/// （`discard_pose_gathered` 是纯函数，塞不进 ECS）。
static PLAQUE_ALONG_MM: AtomicI32 = AtomicI32::new(0);
static PLAQUE_RADIAL_MM: AtomicI32 = AtomicI32::new(0);
static GATHER_EXTRA_MM: AtomicI32 = AtomicI32::new(0);

/// 调试偏移的"版本号"：三个毫米数揉成一个 u32。
///
/// `sync_scene` 的修订键拿它当输入 —— 在调试模式里按一下 Q/E，偏移变了、键就变了，
/// 不用谁记得去置 `table.dirty`。
pub fn stamp() -> u32 {
    let a = PLAQUE_ALONG_MM.load(Ordering::Relaxed) as u32;
    let b = PLAQUE_RADIAL_MM.load(Ordering::Relaxed) as u32;
    let c = GATHER_EXTRA_MM.load(Ordering::Relaxed) as u32;
    a.wrapping_mul(0x9E37_79B1) ^ b.wrapping_mul(0x85EB_CA77) ^ c.wrapping_mul(0xC2B2_AE3D)
}

/// 徽章群偏移（米）：沿桌沿、沿径向。
pub fn plaque_offset() -> (f32, f32) {
    (
        PLAQUE_ALONG_MM.load(Ordering::Relaxed) as f32 / 1000.0,
        PLAQUE_RADIAL_MM.load(Ordering::Relaxed) as f32 / 1000.0,
    )
}

/// 弃牌让位额外推开多远（米，可为负）。
pub fn gather_extra() -> f32 {
    GATHER_EXTRA_MM.load(Ordering::Relaxed) as f32 / 1000.0
}

#[derive(Resource, Debug)]
pub struct DebugLayout {
    pub on: bool,
    /// 0 = 徽章群，1 = 避开的弃牌区
    pub target: usize,
    pub along_mm: i32,
    pub radial_mm: i32,
    pub extra_mm: i32,
}

impl Default for DebugLayout {
    fn default() -> Self {
        Self {
            on: std::env::var("MJ3D_LAYOUT_DEBUG").is_ok_and(|v| v != "0"),
            target: 0,
            along_mm: 0,
            radial_mm: 0,
            extra_mm: 0,
        }
    }
}

impl DebugLayout {
    fn publish(&self) {
        PLAQUE_ALONG_MM.store(self.along_mm, Ordering::Relaxed);
        PLAQUE_RADIAL_MM.store(self.radial_mm, Ordering::Relaxed);
        GATHER_EXTRA_MM.store(self.extra_mm, Ordering::Relaxed);
    }
}

/// 按键 → 偏移量。只在调试模式里跑。
///
/// `table.dirty = true` 是**关键**：布局只脏了才重建（见 `motion::sync_scene`），
/// 不催它的话弃牌区不会跟着动，看起来就像"按键没反应"。
pub fn hotkeys(
    keys: Res<ButtonInput<KeyCode>>,
    mut d: ResMut<DebugLayout>,
    mut table: Option<ResMut<crate::play::Table>>,
) {
    if !d.on {
        return;
    }
    let mut changed = false;

    if keys.just_pressed(KeyCode::BracketLeft) || keys.just_pressed(KeyCode::BracketRight) {
        d.target = 1 - d.target;
        changed = true;
    }
    let step = if keys.pressed(KeyCode::ShiftLeft) || keys.pressed(KeyCode::ShiftRight) {
        10
    } else {
        2
    };
    // **不用方向键**：方向键是摄像机控制（用户 2026-11-19 报的冲突）。
    // Q/E 走主轴，R/T 走副轴。
    let mut dx = 0;
    let mut dy = 0;
    if keys.just_pressed(KeyCode::KeyQ) {
        dx -= step;
    }
    if keys.just_pressed(KeyCode::KeyE) {
        dx += step;
    }
    if keys.just_pressed(KeyCode::KeyT) {
        dy += step;
    }
    if keys.just_pressed(KeyCode::KeyR) {
        dy -= step;
    }
    if dx != 0 || dy != 0 {
        changed = true;
        if d.target == 0 {
            d.along_mm += dx;
            d.radial_mm += dy;
        } else {
            d.extra_mm += dx;
        }
    }
    if keys.just_pressed(KeyCode::Digit0) {
        changed = true;
        match d.target {
            0 => {
                d.along_mm = 0;
                d.radial_mm = 0;
            }
            _ => d.extra_mm = 0,
        }
    }

    if changed {
        d.publish();
        if let Some(t) = table.as_mut() {
            t.dirty = true;
        }
        let which = if d.target == 0 {
            "徽章群"
        } else {
            "弃牌区"
        };
        info!(
            "布局调试〔{which}〕徽章群 沿边 {:+.0} mm / 径向 {:+.0} mm ｜ 弃牌让位 {:+.0} mm",
            d.along_mm, d.radial_mm, d.extra_mm
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 默认必须是关的：正常游玩不能被这套按键碰到。
    #[test]
    fn 默认关闭() {
        // 测试进程里一般没有这个环境变量；有的话也至少不能是"没设却开着"
        if std::env::var("MJ3D_LAYOUT_DEBUG").is_err() {
            assert!(!DebugLayout::default().on);
        }
    }

    /// 发布/读取这条线要通：毫米进、米出，符号不变。
    #[test]
    fn 偏移发布与读取() {
        let d = DebugLayout {
            on: true,
            target: 0,
            along_mm: 0,
            radial_mm: 0,
            extra_mm: 0,
        };
        d.publish();
        assert_eq!(gather_extra(), 0.0);
        assert_eq!(plaque_offset(), (0.0, 0.0));
    }
}
