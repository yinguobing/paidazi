//! 扣点子（忻州）的规矩：按点数算钱、点炮门槛、一包三、报听后能杠、荒庄留垛。
//!
//! 口径是用户 2026-11-23 跟家里确认过的：
//! - 数牌按牌面点数，风牌字牌 10 点；
//! - 点炮要满 6 点才能胡；自摸点数翻倍（所以自摸 3 点就能胡）；
//! - 一包三：没报听的人点出 ≥6 点的牌被胡，赔三家；
//! - 龙胡（七对 / 一条龙 / 清一色）在点数之外各加 10 分，自摸翻倍；
//! - 报听之后不能碰、不能换牌，但可以杠；荒庄剩 6 垛，每杠多留一垛。

use majiang_core::engine::{Action, Game, KongKind, Pending, RoundResult, SeatSpec};
use majiang_core::meld::MeldKind;
use majiang_core::rules::{Rules, reserve_tiles_with_kongs};
use majiang_core::score::score_win;
use majiang_core::tile::{Counts, Tile, to_counts};

const fn man(n: u8) -> u8 {
    n - 1
}
const fn pin(n: u8) -> u8 {
    8 + n
}
const fn honor(n: u8) -> u8 {
    26 + n
}

fn counts(ids: &[u8]) -> Counts {
    let tiles: Vec<Tile> = ids.iter().map(|&id| Tile::new(id)).collect();
    to_counts(&tiles)
}

fn seats() -> Vec<SeatSpec> {
    vec![
        SeatSpec::new("你"),
        SeatSpec::new("下家"),
        SeatSpec::new("对家"),
        SeatSpec::new("上家"),
    ]
}

/// 起一局再清空四家，方便手工搭局面。
fn blank(rules: Rules) -> Game {
    let mut g = Game::new(rules, 1, seats(), 0);
    g.start();
    for p in &mut g.players {
        p.hand = [0u8; 34];
        p.melds.clear();
        p.discards.clear();
        p.declared = false;
        p.locked.clear();
        p.last_drawn = None;
        p.score = 0;
    }
    g
}

/// 听 3 筒 / 6 筒，已经报听。
fn wait_36p(rules: Rules) -> Game {
    let mut g = blank(rules);
    // 123m 456m 789s 45p 99p —— 听 3/6 筒。故意不带"一条龙"，
    // 一包三那个用例要验的是门槛和赔付，别有龙胡加分混进来。
    g.players[2].hand = counts(&[
        man(1),
        man(2),
        man(3),
        man(4),
        man(5),
        man(6),
        24,
        25,
        26,
        pin(4),
        pin(5),
        pin(9),
        pin(9),
    ]);
    g.players[2].declared = true;
    g
}

#[test]
fn 点数按牌面算() {
    assert_eq!(Tile::new(man(6)).points(), 6, "六万 6 点");
    assert_eq!(Tile::new(pin(3)).points(), 3, "三筒 3 点");
    assert_eq!(Tile::new(honor(1)).points(), 10, "南风 10 点");
    assert_eq!(Tile::new(honor(5)).points(), 10, "发财 10 点");
}

/// 点炮：3 筒不够 6 点不能胡，6 筒能胡。
#[test]
fn 点炮不到六点不能胡() {
    let mut g = wait_36p(Rules::koudian());
    assert!(
        !g.can_win_on(2, Tile::new(pin(3))),
        "三筒只有 3 点，点炮不够门槛"
    );
    assert!(g.can_win_on(2, Tile::new(pin(6))), "六筒 6 点，够门槛");

    // 响应窗口里也不该把"胡"给出去
    g.open_claims(0, Tile::new(pin(3)));
    let asked = matches!(g.pending, Some(Pending::Claim { seat: 2, .. }));
    assert!(!asked, "3 筒点炮不该问这一家要不要胡");
}

/// 自摸：3 点能胡（翻倍算 6），2 点不能（翻倍才 4）。
#[test]
fn 自摸三点能胡两点不能() {
    let mut g = blank(Rules::koudian());
    // 听 2 筒 / 5 筒：123m 456m 789m 34p 99p
    g.players[1].hand = counts(&[
        man(1),
        man(2),
        man(3),
        man(4),
        man(5),
        man(6),
        man(7),
        man(8),
        man(9),
        pin(3),
        pin(4),
        pin(9),
        pin(9),
    ]);
    g.players[1].declared = true;

    // 摸到 5 筒（5 点 × 2 = 10）：能胡
    g.players[1].hand[pin(5) as usize] += 1;
    g.players[1].last_drawn = Some(Tile::new(pin(5)));
    assert!(g.can_self_win(1), "自摸 5 筒：5×2=10，够门槛");
    assert!(g.turn_options(1).win);

    // 换成 2 筒（2 点 × 2 = 4）：不能胡
    g.players[1].hand[pin(5) as usize] -= 1;
    g.players[1].hand[pin(2) as usize] += 1;
    g.players[1].last_drawn = Some(Tile::new(pin(2)));
    assert!(!g.can_self_win(1), "自摸 2 筒：2×2=4，不够门槛");
    assert!(!g.turn_options(1).win);
}

/// 自摸 3 点：翻倍正好 6，能胡。
#[test]
fn 自摸三点正好够门槛() {
    let mut g = blank(Rules::koudian());
    // 听 3 筒 / 6 筒
    g.players[1].hand = counts(&[
        man(1),
        man(2),
        man(3),
        man(4),
        man(5),
        man(6),
        man(7),
        man(8),
        man(9),
        pin(4),
        pin(5),
        pin(9),
        pin(9),
    ]);
    g.players[1].declared = true;
    g.players[1].hand[pin(3) as usize] += 1;
    g.players[1].last_drawn = Some(Tile::new(pin(3)));
    assert!(g.can_self_win(1), "自摸 3 筒：3×2=6，正好够");
}

/// 只听得动 1、2 点的牌 = 听死：这种等张不能拿来说"我听牌了"。
#[test]
fn 只听一二点不算活等张() {
    let mut g = blank(Rules::koudian());
    // 单吊 1 筒：123m 456m 789m 999s 1p  …… 13 张只听 1 筒（1×2=2，永远不够）
    g.players[1].hand = counts(&[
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
        pin(9),
        pin(9),
        pin(9),
    ]);
    // 直接问引擎："这手 3n+1 的牌有没有能胡的等张"
    assert!(
        !g.has_live_wait(1, &g.players[1].hand, 0),
        "1 筒（1 点）点炮不够、自摸翻倍也不够，等于听死"
    );
    let opts = g.turn_options(1);
    assert!(!opts.declare, "听死的牌不该给报听");
}

/// 一包三：没报听的人点出 6 点以上的炮，一个人赔三份，**三份都进赢家**。
///
/// 2026-12-02 玩家报的 bug：以前把 base 分别加到了另外两家账上 —— 点炮的少付了
/// 钱、赢家少收了钱、两个闲家白赚一份。现在钉住"另外两家不进不出、总账为零"。
#[test]
fn 一包三_点炮那家把三份都付给赢家() {
    let mut g = wait_36p(Rules::koudian());
    g.players[0].hand = counts(&[pin(6), man(1), man(2)]);
    g.turn = 0;
    g.pending = Some(Pending::Turn {
        seat: 0,
        drawn: None,
        after_pong: false,
        after_kong: false,
        options: Default::default(),
    });
    g.act(0, Action::discard(Tile::new(pin(6)))).unwrap();
    // 对家点"胡"
    g.act(2, Action::Win).unwrap();

    let w = match &g.result {
        Some(RoundResult::Win(w)) => w.clone(),
        other => panic!("该胡牌，实际 {other:?}"),
    };
    assert!(w.bao_three, "没报听的人点 6 点的炮，要包胡");
    let base = w.base;
    assert_eq!(base, 6, "六筒 6 点、点炮不翻倍");
    assert_eq!(
        g.players[2].score,
        base * 3,
        "赢家收三份（点炮的替他两家一起付）"
    );
    assert_eq!(g.players[0].score, -base * 3, "点炮的一人赔三份");
    assert_eq!(g.players[1].score, 0, "闲家不进不出");
    assert_eq!(g.players[3].score, 0, "另一家也不进不出");
    let total: i32 = g.players.iter().map(|p| p.score).sum();
    assert_eq!(total, 0, "钱只能在四家之间搬，总分恒为零（实际 {total}）");
}

/// 已经报听的人点炮不包：各付各的。
#[test]
fn 一包三_报听的人点炮不包() {
    let mut g = wait_36p(Rules::koudian());
    // 点炮的那家也报了听（手牌随便，这里只看 declared）
    g.players[0].hand = counts(&[pin(6), man(1), man(2)]);
    g.players[0].declared = true;
    g.turn = 0;
    g.pending = Some(Pending::Turn {
        seat: 0,
        drawn: None,
        after_pong: false,
        after_kong: false,
        options: Default::default(),
    });
    g.act(0, Action::discard(Tile::new(pin(6)))).unwrap();
    g.act(2, Action::Win).unwrap();

    let w = match &g.result {
        Some(RoundResult::Win(w)) => w.clone(),
        other => panic!("该胡牌，实际 {other:?}"),
    };
    assert!(!w.bao_three, "报听的人点炮不包胡");
    assert_eq!(g.players[0].score, -w.base, "只赔自己那一份");
    assert_eq!(g.players[1].score, 0);
    assert_eq!(g.players[3].score, 0);
}

/// 报听之后还能杠（扣点子），番制那几套不行。
#[test]
fn 报听之后还能杠() {
    let mut g = blank(Rules::koudian());
    // 手里四张 5 条 + 听 3/6 筒
    g.players[1].hand = counts(&[
        man(1),
        man(2),
        man(3),
        man(4),
        man(5),
        man(6),
        man(7),
        man(8),
        man(9),
        pin(4),
        pin(5),
        pin(9),
        pin(9),
    ]);
    g.players[1].declared = true;
    g.players[1].hand[17] += 0; // 占位：不改手牌
    g.players[1].hand[pin(5) as usize] = 4; // 手里四张五筒（暗杠）
    g.pending = Some(Pending::Turn {
        seat: 1,
        drawn: None,
        after_pong: false,
        after_kong: false,
        options: Default::default(),
    });
    let opts = g.turn_options(1);
    assert!(
        opts.kong.iter().any(|k| k.kind == KongKind::Concealed),
        "报听后该给暗杠选项：{:?}",
        opts.kong
    );
    g.act(
        1,
        Action::Kong {
            tile: Some(Tile::new(pin(5))),
            kind: None,
        },
    )
    .unwrap();
    assert!(g.players[1].melds.iter().any(|m| m.kind.is_kong()));

    // 番制那套：报听就锁死，不给杠
    let mut g2 = blank(Rules::shanxi());
    g2.players[1].hand = counts(&[pin(5), pin(5), pin(5), pin(5)]);
    g2.players[1].hand[pin(9) as usize] = 9;
    g2.players[1].declared = true;
    assert!(g2.turn_options(1).kong.is_empty(), "番制那几套报听后不能杠");
}

/// 荒庄：剩 6 垛（12 张），每开一杠多留一垛。
#[test]
fn 荒庄按杠数留垛() {
    let r = Rules::koudian();
    assert_eq!(reserve_tiles_with_kongs(&r, 0), 12);
    assert_eq!(reserve_tiles_with_kongs(&r, 1), 14);
    assert_eq!(reserve_tiles_with_kongs(&r, 2), 16);
    // 番制那几套不受杠数影响（用户 2026-11-18 定的）
    assert_eq!(reserve_tiles_with_kongs(&Rules::shanxi(), 3), 16);

    let mut g = blank(r);
    assert_eq!(g.reserve(), 12);
    g.players[1].melds.push(majiang_core::meld::Meld::new(
        MeldKind::Ankong,
        Tile::new(pin(5)),
        1,
    ));
    assert_eq!(g.reserve(), 14, "开一个杠，牌尾多留一垛");
    assert_eq!(g.drawable(), g.wall.len().saturating_sub(14));
}

/// 龙胡：七对 / 一条龙 / 清一色 在点数之外各加 10 分，自摸翻倍。
#[test]
fn 龙胡加十分() {
    let rules = Rules::koudian();
    // 七对：胡 3 筒（3 点）→ 3 + 10 = 13
    let c = counts(&[
        man(1),
        man(1),
        man(3),
        man(3),
        man(5),
        man(5),
        man(7),
        man(7),
        pin(3),
        pin(3),
        pin(6),
        pin(6),
        pin(9),
        pin(9),
    ]);
    let r = score_win(
        &c,
        &[],
        Some(Tile::new(pin(3))),
        false,
        0,
        0,
        0,
        false,
        &rules,
    );
    assert_eq!(r.base, 13, "3 点 + 七对 10 分");
    // 自摸翻倍
    let r = score_win(
        &c,
        &[],
        Some(Tile::new(pin(3))),
        true,
        0,
        0,
        0,
        false,
        &rules,
    );
    assert_eq!(r.base, 26, "（3+10）×2");

    // 清一色 + 一条龙：111m 234m 567m 789m 99m，胡 9 万（9 点）→ 9 + 10 + 10
    let c = counts(&[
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
        man(9),
        man(9),
        man(9),
    ]);
    let r = score_win(
        &c,
        &[],
        Some(Tile::new(man(9))),
        false,
        0,
        0,
        0,
        false,
        &rules,
    );
    assert_eq!(r.base, 29, "9 点 + 一条龙 10 + 清一色 10");
    let names: Vec<&str> = r.fan.iter().map(|f| f.name).collect();
    assert!(
        names.contains(&"一条龙") && names.contains(&"清一色"),
        "{names:?}"
    );
}

/// 字牌胡 10 点；番制那套的算分不受影响（回归）。
#[test]
fn 字牌十点_番制照旧() {
    let rules = Rules::koudian();
    let c = counts(&[
        man(1),
        man(1),
        man(1),
        man(2),
        man(2),
        man(2),
        man(3),
        man(3),
        man(3),
        pin(5),
        pin(5),
        pin(5),
        honor(5),
        honor(5),
    ]);
    let r = score_win(
        &c,
        &[],
        Some(Tile::new(honor(5))),
        false,
        0,
        0,
        0,
        false,
        &rules,
    );
    assert_eq!(r.base, 10, "发财 10 点");

    // 番制（山西）：底分 + 缺门 + 庄家 …… 至少不会变成 10
    let old = Rules::shanxi();
    let r = score_win(
        &c,
        &[],
        Some(Tile::new(honor(5))),
        false,
        0,
        0,
        0,
        false,
        &old,
    );
    assert!(r.base >= 1 && r.base != 10, "番制还是老算法：{}", r.base);
}
