//! 青龙（一条龙）：**必须真能拆出 123 + 456 + 789**，光"1–9 每张都有"不算。
//!
//! 2026-11-23 用户拍板按国标这条改。以前 `has_qinglong` 只查"每张至少有一张"，
//! 于是 `111m 234m 567m 789m 99p` 也算青龙 —— 那 9 张里的 1 全在 111 那块刻子里。
//! 这条分支以前**一个测试都没有**（`score-golden.json` 120 手算番样本里 0 个青龙），
//! 所以改错了也没人拦得住。

use majiang_core::meld::{Meld, MeldKind};
use majiang_core::rules::Rules;
use majiang_core::score::score_win;
use majiang_core::tile::{Counts, Tile, to_counts};

const fn man(n: u8) -> u8 {
    n - 1
}
const fn pin(n: u8) -> u8 {
    8 + n
}

fn counts(ids: &[u8]) -> Counts {
    let tiles: Vec<Tile> = ids.iter().map(|&id| Tile::new(id)).collect();
    to_counts(&tiles)
}

fn fan_names(counts: &Counts, melds: &[Meld]) -> Vec<&'static str> {
    let rules = Rules::shanxi();
    score_win(counts, melds, None, false, 0, 0, 0, false, &rules)
        .fan
        .iter()
        .map(|f| f.name)
        .collect()
}

/// 正例：123m 456m 789m + 111p + 99p，三副顺子真的在牌里。
#[test]
fn 真能拆出三副顺子才算青龙() {
    let hand = counts(&[
        man(1),
        man(2),
        man(3),
        man(4),
        man(5),
        man(6),
        man(7),
        man(8),
        man(9),
        pin(1),
        pin(1),
        pin(1),
        pin(9),
        pin(9),
    ]);
    assert!(
        fan_names(&hand, &[]).contains(&"青龙"),
        "123m456m789m111p99p 该算青龙"
    );
}

/// 反例（用户那副实体牌里最容易撞上的形状）：`111m 234m 567m 789m 99p`。
///
/// 1–9 每张都有，但 1 全在 111 里，拆不出 123 —— 以前算青龙 +5 番，
/// 现在不算。
#[test]
fn 一都在刻子里不算青龙() {
    let hand = counts(&[
        man(1),
        man(1),
        man(1),
        man(2),
        man(3),
        man(4),
        man(5),
        man(6),
        man(7),
        man(8),
        man(9),
        pin(9),
        pin(9),
        pin(2),
    ]);
    let names = fan_names(&hand, &[]);
    assert!(
        !names.contains(&"青龙"),
        "拆不出 123，不该算青龙：{names:?}"
    );
}

/// 副露碰在 123 的位子上不算数：顺子得在暗牌里凑（这套规矩没有吃）。
///
/// 手里 234m 567m 789m 99p（11 张）+ 碰了 111m —— 龙还是缺 123。
#[test]
fn 碰掉的刻子补不上缺的顺子() {
    let hand = counts(&[
        man(2),
        man(3),
        man(4),
        man(5),
        man(6),
        man(7),
        man(8),
        man(9),
        pin(9),
        pin(9),
        pin(2),
    ]);
    let melds = vec![Meld::new(MeldKind::Pong, Tile::new(man(1)), 0)];
    let names = fan_names(&hand, &melds);
    assert!(!names.contains(&"青龙"), "副露那个碰补不上 123：{names:?}");
}

/// 带副露的正例：碰了一筒，暗牌里 123m456m789m + 99p —— 龙在暗牌里，算。
#[test]
fn 副露之外暗牌里有整条龙也算() {
    let hand = counts(&[
        man(1),
        man(2),
        man(3),
        man(4),
        man(5),
        man(6),
        man(7),
        man(8),
        man(9),
        pin(9),
        pin(9),
    ]);
    let melds = vec![Meld::new(MeldKind::Pong, Tile::new(pin(1)), 0)];
    let names = fan_names(&hand, &melds);
    assert!(names.contains(&"青龙"), "暗牌里有整条龙：{names:?}");
}
