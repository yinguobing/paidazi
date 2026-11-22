//! 骰子定开牌位置（忻州）：同种子同骰子必然同一副牌，切牌只是旋转，庄家仍然先摸。
use majiang_core::dice::Dice;
use majiang_core::engine::{Game, SeatSpec};
use majiang_core::rules::Rules;

fn seats() -> Vec<SeatSpec> {
    ["你", "老炮", "苏苏", "老陈"]
        .iter()
        .map(|n| SeatSpec::new(*n))
        .collect()
}

#[test]
fn 同种子同骰子手牌一样() {
    let d = Dice::new(3, 4);
    let a = Game::with_dice(Rules::shanxi(), 7, seats(), 0, Some(d));
    let b = Game::with_dice(Rules::shanxi(), 7, seats(), 0, Some(d));
    assert_eq!(a.wall, b.wall);
    for i in 0..4 {
        assert_eq!(a.players[i].hand, b.players[i].hand);
    }
}

#[test]
fn 不同骰子开出不同的牌() {
    let a = Game::with_dice(Rules::shanxi(), 7, seats(), 0, Some(Dice::new(1, 1)));
    let b = Game::with_dice(Rules::shanxi(), 7, seats(), 0, Some(Dice::new(6, 6)));
    assert_ne!(a.wall, b.wall, "不同点数应该切在不同位置");
    assert_eq!(a.wall.len(), b.wall.len());
}

#[test]
fn 切牌只是旋转牌墙() {
    let plain = Game::new(Rules::shanxi(), 7, seats(), 0);
    let d = Dice::new(4, 5); // 9 点 = 自手
    let cut = d.cut(0);
    let with = Game::with_dice(Rules::shanxi(), 7, seats(), 0, Some(d));
    let want: Vec<_> = plain
        .wall
        .iter()
        .cycle()
        .skip(cut)
        .take(plain.wall.len())
        .cloned()
        .collect();
    assert_eq!(with.wall.iter().cloned().collect::<Vec<_>>(), want);
    assert_eq!(with.dice, Some(d));
    assert_eq!(plain.dice, None);
}

#[test]
fn 摸牌还是庄家先() {
    let mut g = Game::with_dice(Rules::shanxi(), 3, seats(), 2, Some(Dice::new(2, 3)));
    g.start();
    assert_eq!(g.players[2].hand.iter().map(|n| *n as u32).sum::<u32>(), 14);
    for i in [0usize, 1, 3] {
        assert_eq!(g.players[i].hand.iter().map(|n| *n as u32).sum::<u32>(), 13);
    }
}
