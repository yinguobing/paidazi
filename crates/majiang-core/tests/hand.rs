//! 旧仓库 `test/hand.test.mjs` 的 1:1 移植（M1 验收）。
//!
//! 用例名与顺序照抄，方便两边对照着看；断言的值一个都没改。

use majiang_core::hand::{
    Wait, WinOpts, analyze_wait, can_win_seven_pairs, can_win_standard, can_win_thirteen_orphans,
    evaluate_discard, is_tenpai, is_winning, shanten, shanten_standard, winning_tiles,
};
use majiang_core::tile::{Counts, Tile, full_wall, to_counts};

// --- 辅助：用短码写字牌 ------------------------------------------------
const fn man(n: u8) -> u8 {
    n - 1
}
const fn pin(n: u8) -> u8 {
    8 + n
}
const fn sou(n: u8) -> u8 {
    17 + n
}
const fn honor(n: u8) -> u8 {
    26 + n
}

fn hand(ids: &[u8]) -> Counts {
    let tiles: Vec<Tile> = ids.iter().map(|&id| Tile::new(id)).collect();
    to_counts(&tiles)
}

fn seven_pairs_only() -> WinOpts {
    WinOpts {
        seven_pairs: true,
        thirteen_orphans: false,
    }
}

// --- 牌墙 --------------------------------------------------------------
#[test]
fn 牌墙_136_张每种_4_张() {
    let wall = full_wall();
    assert_eq!(wall.len(), 136);
    let c = to_counts(&wall);
    for (i, &n) in c.iter().enumerate() {
        assert_eq!(n, 4, "牌 {} 张数不对", i);
    }
}

// --- 标准胡牌 ----------------------------------------------------------
#[test]
fn 标准胡牌_4_组面子加一对将() {
    let h = hand(&[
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
        pin(2),
        pin(3),
        sou(9),
        sou(9),
    ]);
    assert!(can_win_standard(&h, 0));
}

#[test]
fn 刻子加顺子混合也能胡() {
    let h = hand(&[
        man(1),
        man(1),
        man(1),
        pin(5),
        pin(6),
        pin(7),
        sou(2),
        sou(3),
        sou(4),
        honor(1),
        honor(1),
        honor(1),
        honor(5),
        honor(5),
    ]);
    assert!(can_win_standard(&h, 0));
}

#[test]
fn 差一张不算胡() {
    let h = hand(&[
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
        pin(2),
        pin(3),
        sou(9),
        sou(8),
    ]);
    assert!(!can_win_standard(&h, 0));
}

#[test]
fn 张数不对直接_false() {
    let h = hand(&[man(1), man(1), man(1), pin(5), pin(6), pin(7)]);
    assert!(!can_win_standard(&h, 0));
}

#[test]
fn 副露后手牌变少_胡牌判定按剩余组数算() {
    // 已碰两组，暗牌 8 张：两组面子 + 一对将
    let h = hand(&[
        man(1),
        man(2),
        man(3),
        pin(5),
        pin(6),
        pin(7),
        sou(9),
        sou(9),
    ]);
    assert!(can_win_standard(&h, 2));
    assert!(!can_win_standard(&h, 0)); // 当作门清算张数不够
}

// --- 七对 / 十三幺 -----------------------------------------------------
#[test]
fn 七对() {
    let h = hand(&[
        man(1),
        man(1),
        man(2),
        man(2),
        pin(3),
        pin(3),
        pin(4),
        pin(4),
        sou(5),
        sou(5),
        sou(6),
        sou(6),
        honor(1),
        honor(1),
    ]);
    assert!(can_win_seven_pairs(&h, 0));
    assert!(is_winning(&h, 0, seven_pairs_only()));
}

#[test]
fn 七对_四张算两对() {
    let h = hand(&[
        man(1),
        man(1),
        man(1),
        man(1),
        pin(3),
        pin(3),
        pin(4),
        pin(4),
        sou(5),
        sou(5),
        sou(6),
        sou(6),
        honor(1),
        honor(1),
    ]);
    assert!(can_win_seven_pairs(&h, 0));
}

#[test]
fn 七对_副露过就不算() {
    let h = hand(&[
        man(1),
        man(1),
        man(2),
        man(2),
        pin(3),
        pin(3),
        pin(4),
        pin(4),
        sou(5),
        sou(5),
        sou(6),
        sou(6),
        honor(1),
        honor(1),
    ]);
    assert!(!can_win_seven_pairs(&h, 1));
}

#[test]
fn 十三幺() {
    let h = hand(&[
        man(1),
        man(9),
        pin(1),
        pin(9),
        sou(1),
        sou(9),
        honor(1),
        honor(2),
        honor(3),
        honor(4),
        honor(5),
        honor(6),
        honor(7),
        honor(1),
    ]);
    assert!(can_win_thirteen_orphans(&h, 0));
    assert!(is_winning(
        &h,
        0,
        WinOpts {
            seven_pairs: false,
            thirteen_orphans: true
        }
    ));
}

#[test]
fn 十三幺_缺一种就不是() {
    let h = hand(&[
        man(1),
        man(9),
        pin(1),
        pin(9),
        sou(1),
        sou(9),
        honor(1),
        honor(2),
        honor(3),
        honor(4),
        honor(5),
        honor(6),
        honor(1),
        honor(1),
    ]);
    assert!(!can_win_thirteen_orphans(&h, 0));
}

#[test]
fn 七对和十三幺默认关闭时不认() {
    let h = hand(&[
        man(1),
        man(1),
        man(2),
        man(2),
        pin(3),
        pin(3),
        pin(4),
        pin(4),
        sou(5),
        sou(5),
        sou(6),
        sou(6),
        honor(1),
        honor(1),
    ]);
    assert!(!is_winning(&h, 0, WinOpts::default()));
    assert!(is_winning(&h, 0, seven_pairs_only()));
}

// --- 听牌 --------------------------------------------------------------
#[test]
fn 听牌_单钓将() {
    let h = hand(&[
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
        pin(2),
        pin(3),
        sou(9),
    ]);
    assert_eq!(
        winning_tiles(&h, 0, WinOpts::default(), None),
        vec![Tile::new(sou(9))]
    );
    assert!(is_tenpai(&h, 0, WinOpts::default(), None));
}

#[test]
fn 听牌_两面听两张() {
    // 123m 456m 789m 123p 99s 打掉一张后 23p 听 1p/4p
    let h = hand(&[
        man(1),
        man(2),
        man(3),
        man(4),
        man(5),
        man(6),
        man(7),
        man(8),
        man(9),
        pin(2),
        pin(3),
        sou(9),
        sou(9),
    ]);
    let mut waits = winning_tiles(&h, 0, WinOpts::default(), None);
    waits.sort();
    assert_eq!(waits, vec![Tile::new(pin(1)), Tile::new(pin(4))]);
}

#[test]
fn 听牌_已绝张的牌不算听() {
    let h = hand(&[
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
        pin(2),
        pin(3),
        sou(9),
    ]);
    let seen = hand(&[sou(9), sou(9), sou(9), sou(9)]);
    assert!(winning_tiles(&h, 0, WinOpts::default(), Some(&seen)).is_empty());
    assert!(!is_tenpai(&h, 0, WinOpts::default(), Some(&seen)));
}

/// 手里 3 张 + 场上 1 张 = 四张全露，那门牌是**绝张**，不该还报在听牌里。
///
/// 踩过：`winning_tiles` 的过滤是"`seen[t] >= 4` 或 `c[t] >= 4`"两个独立判断，
/// 相加满 4 的情况漏掉了 —— 手里 3 张 5 万、场上已经打过 1 张 5 万，
/// 提示照样写"听五万"。`effective_tiles` 用的正是相加，两处口径不一致。
#[test]
fn 听牌_手里三张加上场上一张也是绝张() {
    // 手里三张 5 万，等 5 万 / 6 万 / 9 条
    let h = hand(&[
        man(5),
        man(5),
        man(5),
        man(4),
        man(6),
        pin(1),
        pin(2),
        pin(3),
        sou(7),
        sou(8),
        sou(9),
        sou(9),
        sou(9),
    ]);
    // 场上已经有一张 5 万：四张全在明面上了
    let seen = hand(&[man(5)]);
    let mut waits = winning_tiles(&h, 0, WinOpts::default(), Some(&seen));
    waits.sort();
    assert!(
        !waits.contains(&Tile::new(man(5))),
        "5 万已经绝张，不该在听牌里：{waits:?}"
    );
    assert!(!waits.is_empty(), "还有别的等张：{waits:?}");
}

#[test]
fn 没听牌() {
    let h = hand(&[
        man(1),
        man(4),
        man(7),
        pin(1),
        pin(4),
        pin(7),
        sou(1),
        sou(4),
        sou(7),
        honor(1),
        honor(2),
        honor(3),
        honor(4),
    ]);
    assert!(winning_tiles(&h, 0, WinOpts::default(), None).is_empty());
    assert!(!is_tenpai(&h, 0, WinOpts::default(), None));
}

// --- 向听数 ------------------------------------------------------------
#[test]
fn 向听_听牌为_0() {
    let h = hand(&[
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
        pin(2),
        pin(3),
        sou(9),
    ]);
    assert_eq!(shanten_standard(&h, 0), 0);
}

#[test]
fn 向听_全散牌上限_8() {
    let h = hand(&[
        man(1),
        man(4),
        man(7),
        pin(1),
        pin(4),
        pin(7),
        sou(1),
        sou(4),
        sou(7),
        honor(1),
        honor(2),
        honor(3),
        honor(4),
    ]);
    assert_eq!(shanten_standard(&h, 0), 8);
}

#[test]
fn 向听_缺将时多算一步() {
    // 3 组面子 + 两个搭子，但没有对子 -> 1 向听
    let h = hand(&[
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
        pin(2),
        sou(4),
        sou(5),
    ]);
    assert_eq!(shanten_standard(&h, 0), 1);
}

#[test]
fn 向听_3_组面子加一对将加一个搭子是听牌() {
    let h = hand(&[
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
        sou(4),
        sou(5),
    ]);
    assert_eq!(shanten_standard(&h, 0), 0);
}

#[test]
fn 向听_副露后按剩余组数算() {
    // 碰了两组，暗牌 7 张（= (4-2)*3+1）。一组面子 + 一对将 + 两张孤张 -> 1 向听
    let h = hand(&[man(1), man(2), man(3), pin(1), pin(1), sou(4), honor(1)]);
    assert_eq!(shanten_standard(&h, 2), 1);
}

#[test]
fn 向听_副露后已经听牌为_0() {
    // 三组面子（其中两组副露）+ 一对将 + 一个搭子 -> 听牌
    let h = hand(&[man(1), man(2), man(3), pin(1), pin(2), sou(9), sou(9)]);
    assert_eq!(shanten_standard(&h, 2), 0);
}

#[test]
fn 综合向听_七对比普通形更近时采用七对() {
    let h = hand(&[
        man(1),
        man(1),
        man(3),
        man(3),
        pin(2),
        pin(2),
        pin(5),
        pin(5),
        sou(1),
        sou(1),
        sou(7),
        sou(7),
        honor(1),
    ]);
    // 6 对 + 单张 = 七对听牌
    assert_eq!(shanten(&h, 0, seven_pairs_only()), 0);
}

// --- 打牌评估 ----------------------------------------------------------
#[test]
fn evaluate_discard_打出孤张后听牌() {
    // 14 张：123m 456m 789m 12p 99s + 5z，打掉 5z 后听 3p
    let h = hand(&[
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
        pin(2),
        sou(9),
        sou(9),
        honor(5),
    ]);
    let r = evaluate_discard(&h, Tile::new(honor(5)), 0, WinOpts::default(), None, true);
    assert_eq!(r.shanten, 0);
    assert_eq!(r.waits, vec![Tile::new(pin(3))]);
    assert_eq!(r.ukeire, 4); // 四张 3 筒都在墙上
}

#[test]
fn evaluate_discard_有效张数扣除场上已见的牌() {
    let h = hand(&[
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
        pin(2),
        sou(9),
        sou(9),
        honor(5),
    ]);
    let seen = hand(&[pin(3), pin(3), pin(3), pin(3)]);
    let r = evaluate_discard(
        &h,
        Tile::new(honor(5)),
        0,
        WinOpts::default(),
        Some(&seen),
        true,
    );
    assert_eq!(r.ukeire, 0); // 四张 3 筒全见过了，已绝张
}

#[test]
fn evaluate_discard_打错一张就散架() {
    // 同样的牌，打掉 9s 而不是孤张 5z，就丢了听牌
    let h = hand(&[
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
        pin(2),
        sou(9),
        sou(9),
        honor(5),
    ]);
    let good = evaluate_discard(&h, Tile::new(honor(5)), 0, WinOpts::default(), None, true);
    let bad = evaluate_discard(&h, Tile::new(sou(9)), 0, WinOpts::default(), None, true);
    assert!(
        bad.shanten > good.shanten,
        "打 9 条向听应更差：{} vs {}",
        bad.shanten,
        good.shanten
    );
}

// --- 听牌型（旧仓库是算番测试里带的，这里一起验） ----------------------
#[test]
fn 听牌型_吊张() {
    // 123m 456m 789m 123p 99s 胡 9s 单钓
    let h = hand(&[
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
        pin(2),
        pin(3),
        sou(9),
        sou(9),
    ]);
    assert_eq!(
        analyze_wait(&h, Tile::new(sou(9)), 0, WinOpts::default()),
        Some(Wait::Pung)
    );
}

#[test]
fn 听牌型_边张() {
    // 123m 456m 789m 12p 99s 胡 3p 是边张
    let h = hand(&[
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
        pin(2),
        pin(3),
        sou(9),
        sou(9),
    ]);
    assert_eq!(
        analyze_wait(&h, Tile::new(pin(3)), 0, WinOpts::default()),
        Some(Wait::Edge)
    );
}

#[test]
fn 听牌型_夹张() {
    // 123m 456m 789m 24p 99s 胡 3p 是嵌张（2p3p4p 里胡中间那张）
    let h = hand(&[
        man(1),
        man(2),
        man(3),
        man(4),
        man(5),
        man(6),
        man(7),
        man(8),
        man(9),
        pin(2),
        pin(3),
        pin(4),
        sou(9),
        sou(9),
    ]);
    assert_eq!(
        analyze_wait(&h, Tile::new(pin(3)), 0, WinOpts::default()),
        Some(Wait::Closed)
    );
}

#[test]
fn 听牌型_两面不算番() {
    // 123m 456m 789m 23p 99s 胡 4p 是两面
    let h = hand(&[
        man(1),
        man(2),
        man(3),
        man(4),
        man(5),
        man(6),
        man(7),
        man(8),
        man(9),
        pin(2),
        pin(3),
        pin(4),
        sou(9),
        sou(9),
    ]);
    assert_eq!(
        analyze_wait(&h, Tile::new(pin(4)), 0, WinOpts::default()),
        None
    );
}
