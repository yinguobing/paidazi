//! 桌面上的"节拍"：**所有跨模块的时长都从这里取**。
//!
//! 以前这些数散在四个文件里：`menu` 的离场 0.9 s、`motion` 的收桌 0.75 s（由三个常数相加）、
//! `settle` 的换视图 0.5 s + 升起 0.34 s、`deal` 的墙升 0.85 s + 停顿 0.28 s + 发牌。
//! 每加一段过渡就要在别处手抄一个数（收桌那次就把发牌计时器手工 +0.75 s，两处常量
//! 各写一遍）。现在只在这里写一遍，谁要时长就引这里。
//!
//! 发牌内部那套节拍（一把四张、换手、飞行时长）留在 `deal.rs` —— 它跟发牌顺序
//! 绑在一起，抽出来反而要跨模块传参。这里只汇总"一整局看起来是什么节奏"。

/// 菜单 → 牌局：**先把菜单文字淡掉**，再推镜头。
///
/// 用户 2026-11-20："视角切换动画需要在菜单消隐后开始 —— 菜单文字始终在壁画背景下呈现。"
/// 以前两件事同时演：文字一边淡、镜头一边推，字就飘在动起来的画面上。
pub const MENU_FADE: f32 = 0.40;
/// 镜头从菜单机位推到牌局坐姿。
pub const MENU_LEAVE: f32 = 0.9;

/// 换局收桌：牌往下沉。
pub const COLLECT_SINK: f32 = 0.55;
/// 由桌心向外的一圈涟漪（最外圈比桌心晚这么多开始沉）。
pub const COLLECT_RIPPLE: f32 = 0.05;
/// 沉完到新墙开始长之间的空档：桌面空着，洗牌声正响。
pub const COLLECT_GAP: f32 = 0.15;
/// 收桌一共多久。**要短于洗牌声 2.000 s**（`assets/sfx/shuffle.ogg`）。
pub const COLLECT: f32 = COLLECT_SINK + COLLECT_RIPPLE + COLLECT_GAP;

/// 结算换内容：旧的那一组沉下去。
pub const SETTLE_SINK: f32 = 0.50;
/// 沉完停一下再翻面。
pub const SETTLE_GAP: f32 = 0.15;
/// 成就牌升起 / 沉下的时长。
pub const PLAQUE_RISE_SECS: f32 = 0.34;
pub const PLAQUE_SINK_SECS: f32 = 0.45;

/// 一整局的节奏（秒，不含 `MJ3D_ANIM_SCALE`），日志用。
///
/// `DealPlan::total()` 里**已经含**墙升起和那一下停顿（`round_delay` 从
/// `WALL_RISE + DEAL_GAP` 起算），所以这里把发牌那段减掉，四段加起来才是真的总时长。
pub fn round_beat(deal: &crate::deal::DealPlan) -> Vec<(&'static str, f32)> {
    // 发牌段要减掉掷骰子的 `lead_in`，否则日志里"发牌"会把骰子那 2 秒也算进去
    let dealing =
        (deal.total() - crate::deal::WALL_RISE - crate::deal::DEAL_GAP - deal.lead_in).max(0.0);
    let mut beat = vec![
        ("收桌", COLLECT),
        ("墙升起", crate::deal::WALL_RISE),
        ("停一下", crate::deal::DEAL_GAP),
    ];
    if deal.lead_in > 0.0 {
        beat.push(("掷骰子", deal.lead_in));
    }
    beat.push(("发牌", dealing));
    beat
}

// 编译期就盯住两条硬约束：收桌要在洗牌声里，换视图要沉得够久。
const _: () = assert!(COLLECT < 2.0);
const _: () = assert!(SETTLE_SINK >= PLAQUE_SINK_SECS);

#[cfg(test)]
mod tests {
    use super::*;

    /// 收桌要落在洗牌声里：桌面空着的那一下是"牌被收进去洗"。
    /// 上限（< 2.000 s，`shuffle.ogg` 的实测时长）由上面的 `const _` 在编译期盯住。
    #[test]
    fn 收桌恰好是沉加涟漪加空档() {
        assert!((COLLECT - 0.75).abs() < 1e-6, "收桌 {COLLECT}s");
    }
}
