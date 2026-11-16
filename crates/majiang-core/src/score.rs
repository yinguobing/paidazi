//! 算番。从引擎里拆出来，因为这里是全项目最容易改动的部分 ——
//! 各地番值不一样，改这里不用碰状态机。

use crate::hand::analyze_wait;
use crate::meld::{Meld, MeldKind};
use crate::rules::{Quemen, Rules};
use crate::tile::{Counts, Tile};

/// 番项的分值。自摸不是加分而是最后翻倍，所以单列一档。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FanValue {
    Points(i32),
    Double,
}

/// 一项番。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fan {
    pub name: &'static str,
    pub value: FanValue,
}

impl Fan {
    fn points(name: &'static str, value: i32) -> Self {
        Fan {
            name,
            value: FanValue::Points(value),
        }
    }
}

/// 算番结果：底分 + 番种明细。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScoreResult {
    pub base: i32,
    pub fan: Vec<Fan>,
}

/// 手牌 + 副露合并成 34 长度计数，用来查一条龙这种跨副露的番种。
fn combined_counts(counts: &Counts, melds: &[Meld]) -> Counts {
    let mut c = *counts;
    for m in melds {
        c[m.tile.id()] += m.kind.visible_tiles();
    }
    c
}

/// 同花色 123456789 齐了就是一条龙（青龙）。
pub fn has_qinglong(counts: &Counts, melds: &[Meld]) -> bool {
    let c = combined_counts(counts, melds);
    for base in [0, 9, 18] {
        if (0..9).all(|i| c[base + i] >= 1) {
            return true;
        }
    }
    false
}

/// 算番。
///
/// 番值来自 `rules.fan`，改配置就换地方规矩：
///   quemen 缺门 / kong_open 明杠 / kong_closed 暗杠 / dealer 庄家
///   deal_in 放铳 / wait 夹张边张吊张 / qinglong 青龙 / kong_flower 杠上开花
///
/// 圈风刻不在 `fan` 里 —— 旧引擎没有风，它属于本机规矩（`rules.house.circle_wind`）。
/// `circle` 是这一局打的圈：0=东 1=南 2=西 3=北。
#[allow(clippy::too_many_arguments)]
pub fn score_win(
    counts: &Counts,
    melds: &[Meld],
    win_tile: Option<Tile>,
    self_draw: bool,
    seat: usize,
    dealer: usize,
    circle: usize,
    after_kong: bool,
    rules: &Rules,
) -> ScoreResult {
    let cfg = rules.fan;
    let mut fan = Vec::new();
    let mut base = 1;
    fan.push(Fan::points("胡牌", 1));

    // 缺门：只看数牌三门，字牌不算一门
    if matches!(rules.quemen, Quemen::Hard | Quemen::Bonus)
        && crate::rules::is_quemen(counts, melds)
    {
        base += cfg.quemen;
        fan.push(Fan::points("缺门", cfg.quemen));
    }

    // 杠
    for m in melds {
        if m.kind == crate::meld::MeldKind::Ankong {
            base += cfg.kong_closed;
            fan.push(Fan::points("暗杠", cfg.kong_closed));
        } else if m.kind.is_kong() {
            base += cfg.kong_open;
            fan.push(Fan::points("明杠", cfg.kong_open));
        }
    }

    // 庄家
    if seat == dealer {
        base += cfg.dealer;
        fan.push(Fan::points("庄家", cfg.dealer));
    }

    // 听牌型：夹张 / 边张 / 吊张
    if let Some(tile) = win_tile {
        let opts = crate::hand::WinOpts {
            seven_pairs: rules.seven_pairs,
            thirteen_orphans: rules.thirteen_orphans,
        };
        if let Some(w) = analyze_wait(counts, tile, melds.len(), opts)
            && cfg.wait > 0
        {
            base += cfg.wait;
            fan.push(Fan::points(w.label(), cfg.wait));
        }
    }

    // 青龙（一条龙）
    if has_qinglong(counts, melds) && cfg.qinglong > 0 {
        base += cfg.qinglong;
        fan.push(Fan::points("青龙", cfg.qinglong));
    }

    // 圈风刻：本圈那张风牌成刻。碰、杠（明/暗/补）、手里三张都算。
    //
    // 只认圈风 —— 本机规矩不做门风（桌上的东南西北是固定方位，不跟庄位转），
    // 所以这里既没有门风刻，也没有"双风刻"的叠加。
    let circle_wind = rules.house.circle_wind;
    if circle_wind > 0 {
        let wind = crate::tile::wind_tile(circle);
        let in_hand = counts[wind.id()] >= 3;
        let melded = melds
            .iter()
            .any(|m| m.tile.id() == wind.id() && (m.kind == MeldKind::Pong || m.kind.is_kong()));
        if in_hand || melded {
            base += circle_wind;
            fan.push(Fan::points("圈风刻", circle_wind));
        }
    }

    // 杠上开花
    if after_kong && cfg.kong_flower > 0 {
        base += cfg.kong_flower;
        fan.push(Fan::points("杠上开花", cfg.kong_flower));
    }

    // 放铳
    if !self_draw && cfg.deal_in > 0 {
        base += cfg.deal_in;
        fan.push(Fan::points("放铳", cfg.deal_in));
    }

    // 自摸翻倍（杠分和庄家分一起翻，跟本地规矩一致：自摸所得分加倍）
    if self_draw {
        base *= 2;
        fan.push(Fan {
            name: "自摸",
            value: FanValue::Double,
        });
    }

    ScoreResult { base, fan }
}
