//! 引擎得自己当裁判：动作进来要验，不能指望调用方（UI、AI、存档重放）已经验过。
//!
//! 这一组都是 2026-11-23 代码审查时发现的漏洞 —— 现有测试只跑"AI 给出的合法动作"
//! 和正面用例，正好覆盖不到"非法动作会不会被挡住"。

use majiang_core::engine::{Action, ClaimOptions, Game, Pending, Phase, RoundResult, SeatSpec};
use majiang_core::meld::{Meld, MeldKind};
use majiang_core::rules::Rules;
use majiang_core::tile::{Counts, Tile, to_counts};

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

fn blank_game(rules: Rules, seed: u32) -> Game {
    let mut g = Game::new(rules, seed, seats(), 0);
    g.start();
    for p in &mut g.players {
        p.hand = [0u8; 34];
        p.melds.clear();
        p.discards.clear();
        p.declared = false;
        p.locked.clear();
        p.last_drawn = None;
    }
    g
}

/// 整副牌的总张数（手牌 + 副露 + 弃牌 + 牌墙）。一局永远是 136。
fn total_tiles(g: &Game) -> usize {
    let mut n = g.wall.len();
    for p in &g.players {
        n += p.hand.iter().map(|&c| c as usize).sum::<usize>();
        n += p.discards.len();
        for m in &p.melds {
            n += m.kind.visible_tiles() as usize;
        }
    }
    n
}

// --- 胡牌要验 ----------------------------------------------------------

/// 牌已经成了、但没报听：山西规矩不报听不能胡，引擎**自己**得拒。
///
/// 审查时发现 `act(Win)` 一路走到 `win()`，完全不看 `turn_options`：
/// 手牌成型但没报听、甚至**根本不成牌**，只要调用方发一个 `Win` 就算胡，
/// `must_declare_tenpai`、缺门硬条件、胡牌形全被绕过。旧测试
/// 「不报听不能胡」只断言了 `can_self_win`/`win_undeclared` 两个谓词，
/// 没断言 `act(Win)` 会被拒 —— 所以测试一直是绿的。
#[test]
fn 不报听不能胡_引擎拒收() {
    let mut g = blank_game(Rules::shanxi(), 7);
    // 14 张、四组刻子 + 将，牌形是自摸胡，但 `declared = false`
    g.players[0].hand = counts(&[
        man(1),
        man(1),
        man(1),
        man(2),
        man(2),
        man(2),
        man(3),
        man(3),
        man(3),
        man(4),
        man(4),
        man(4),
        honor(5),
        honor(5),
    ]);
    g.players[0].last_drawn = Some(Tile::new(honor(5)));
    g.phase = Phase::Turn;
    g.pending = Some(Pending::Turn {
        seat: 0,
        drawn: g.players[0].last_drawn,
        after_pong: false,
        after_kong: false,
        options: g.turn_options(0),
    });

    let opts = g.turn_options(0);
    assert!(!opts.win, "没报听不该给「能自摸」");
    assert!(opts.win_undeclared, "牌成了但没报听：界面要说明原因");

    let err = g.act(0, Action::Win).expect_err("引擎该拒绝");
    assert!(
        format!("{err}").contains("报听") || format!("{err}").contains("不能"),
        "错误信息要说清为什么：{err}"
    );
    assert_eq!(g.phase, Phase::Turn, "被拒的动作不能改局面");
}

/// 连牌形都不对，更不能胡。
#[test]
fn 不成牌的自摸也拒收() {
    let mut g = blank_game(Rules::shanxi(), 7);
    g.players[0].hand = counts(&[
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
        honor(5),
    ]);
    g.players[0].last_drawn = Some(Tile::new(honor(5)));
    g.phase = Phase::Turn;
    g.pending = Some(Pending::Turn {
        seat: 0,
        drawn: g.players[0].last_drawn,
        after_pong: false,
        after_kong: false,
        options: g.turn_options(0),
    });

    assert!(
        g.act(0, Action::Win).is_err(),
        "这手牌根本不成牌，不该胡得出去"
    );
    assert_eq!(g.phase, Phase::Turn);
}

/// 点炮也一样：响应窗口里 `options.win = false` 的座位发 `Win` 要被拒。
#[test]
fn 响应窗口里不能胡也得拒收() {
    let mut g = blank_game(Rules::shanxi(), 7);
    // 座位 1 手里一对 5 万 + 11 张杂牌，绝不可能胡
    g.players[1].hand = counts(&[
        man(5),
        man(5),
        man(1),
        man(4),
        man(7),
        pin(2),
        pin(5),
        pin(8),
        sou(3),
        sou(6),
        sou(9),
        honor(1),
        honor(3),
    ]);
    g.phase = Phase::Claim;
    g.pending = Some(Pending::Claim {
        seat: 1,
        from: 0,
        tile: Tile::new(man(5)),
        rob_kong: false,
        options: ClaimOptions {
            win: false,
            pong: true,
            kong: false,
        },
    });

    assert!(g.act(1, Action::Win).is_err(), "不成牌的响应窗口不能胡");
    assert_eq!(g.phase, Phase::Claim, "被拒的动作不能改局面");
}

// --- 牌张守恒：抢杠胡别凭空多一张 ---------------------------------------

fn rob_kong_setup() -> Game {
    let mut g = blank_game(Rules::shanxi(), 1);
    // 下家（1）碰过 5 万，手里还有一张，准备补杠
    g.players[1].melds = vec![Meld::new(MeldKind::Pong, Tile::new(man(5)), 0)];
    g.players[1].hand = counts(&[
        man(5),
        man(1),
        man(2),
        man(3),
        pin(1),
        pin(2),
        pin(3),
        sou(1),
        sou(2),
    ]);
    // 对家（2）报听，13 张等 5 万 / 8 万
    g.players[2].hand = counts(&[
        man(2),
        man(3),
        man(4),
        man(2),
        man(3),
        man(4),
        man(2),
        man(3),
        man(4),
        man(6),
        man(7),
        pin(8),
        pin(8),
    ]);
    g.players[2].declared = true;
    g
}

/// 抢杠胡：那张牌在补杠那家的**手里**（杠还没生效），赢家拿走之后，
/// 补杠那家手里该少一张、桌上总数还是 136。
///
/// 踩过：`win()` 只会从放铳那家的**弃牌堆**里扣，抢杠时那张牌不在那儿 ——
/// 扣了个寂寞。于是赢家手里有一张、补杠那家手里还有一张，一局从 136 涨到 137、
/// 同一种牌桌上有五张。旧测试只查 `w.seat`/`w.from`，张数从来没数过。
#[test]
fn 抢杠胡不凭空多一张牌() {
    let mut g = rob_kong_setup();
    // 手工搭的局面不是从整副牌里扣出来的（`blank_game` 直接清空手牌），
    // 所以这里验的是**守恒**：动作前后总数不变。
    let before = total_tiles(&g);

    g.added_kong(1, Tile::new(man(5))).unwrap();
    assert_eq!(total_tiles(&g), before, "开抢杠窗口本身不动牌");

    g.act(2, Action::Win).unwrap();

    assert_eq!(
        total_tiles(&g),
        before,
        "抢杠胡之后张数守恒（多出来一张 = 同一种牌桌上有五张）"
    );
    assert_eq!(
        g.players[1].hand[man(5) as usize],
        0,
        "补杠那家手里的那张 5 万应该被胡走了"
    );
    match &g.result {
        Some(RoundResult::Win(w)) => {
            assert_eq!(w.seat, 2);
            assert_eq!(w.from, Some(1));
            let five = man(5) as usize;
            let in_hand = w.hand.iter().filter(|t| t.id() == five).count();
            assert!(
                in_hand <= 4,
                "赢家的胡牌形里 5 万有 {in_hand} 张 —— 整副牌只有 4 张"
            );
        }
        other => panic!("应该胡了，实际 {other:?}"),
    }
}

// --- 牌尾保留区：不能开杠吃进去 -----------------------------------------

/// 牌墙只剩保留的 16 张时，不该还开得出杠 —— 补牌要从牌尾拿，一拿就把
/// 「荒庄必须剩 16 张」这条规矩吃掉了。
///
/// 踩过：`kong_replacement` 只判 `wall.is_empty()`，不判 `drawable()`；
/// `turn_options` 也不看牌尾还剩多少，照样给出杠选项。随机合法动作跑 2000 局
/// 山西，有 6 局荒庄只剩 15 张。
#[test]
fn 牌尾只剩保留区时不能开杠() {
    let mut g = blank_game(Rules::shanxi(), 5);
    // 座位 0 手里四张东（可暗杠）
    g.players[0].hand = counts(&[
        honor(1),
        honor(1),
        honor(1),
        honor(1),
        man(1),
        man(2),
        man(3),
        pin(1),
        pin(2),
        pin(3),
        sou(1),
        sou(2),
        sou(3),
        man(5),
    ]);
    // 牌墙只剩保留区那 16 张
    let reserve = majiang_core::rules::reserve_tiles(&Rules::shanxi());
    while g.wall.len() > reserve {
        g.wall.pop_front();
    }
    g.phase = Phase::Turn;
    g.pending = Some(Pending::Turn {
        seat: 0,
        drawn: g.players[0].last_drawn,
        after_pong: false,
        after_kong: false,
        options: g.turn_options(0),
    });

    assert_eq!(g.drawable(), 0, "一张都摸不得了");
    let opts = g.turn_options(0);
    assert!(
        opts.kong.is_empty(),
        "牌尾只剩保留区，不该再给杠选项：{:?}",
        opts.kong
    );
    assert!(
        g.act(
            0,
            Action::Kong {
                tile: Some(Tile::new(honor(1))),
                kind: Some(majiang_core::engine::KongKind::Concealed),
            }
        )
        .is_err(),
        "硬要杠也得被拒"
    );
    assert_eq!(g.wall_remain(), reserve, "不能被杠吃掉一张保留的张");
}

// --- 榆次硬缺门：报听只报真能胡的听 ---------------------------------------

/// 牌形上听、但按硬缺门永远胡不了的听，**不该出现在报听选项里**。
///
/// 踩过：`declare_candidates` 只看牌形（`winning_tiles`），硬缺门不在牌形里。
/// 榆次自播 200 局有 421 次报听，其中 194 次的等张 `can_win_on` 全是 false ——
/// 报完手牌锁死，摸到什么都不能胡，这一局直接废掉。
///
/// 引擎的**合法性**判据（`declare_candidates`）没动：老牌谱里的报听还得能重放
/// （corpus #3 第 36 手就是这种）。改的是 `turn_options` 给界面和 AI 看的那份。
#[test]
fn 硬缺门下不报死听() {
    let mut g = blank_game(Rules::yuci(), 11);
    // 三门数牌都在（万 3 张、筒 9 张、条 2 张）：硬缺门一条都不满足
    // 14 张：34m + 2233444 56p + 77s + 一张 9 万（打掉它就"牌形上听"）
    g.players[0].hand = counts(&[
        man(3),
        man(4),
        man(9),
        pin(2),
        pin(2),
        pin(3),
        pin(3),
        pin(4),
        pin(4),
        pin(4),
        pin(5),
        pin(6),
        sou(7),
        sou(7),
    ]);
    g.players[0].last_drawn = Some(Tile::new(man(9)));
    g.phase = Phase::Turn;
    g.pending = Some(Pending::Turn {
        seat: 0,
        drawn: Some(Tile::new(man(9))),
        after_pong: false,
        after_kong: false,
        options: g.turn_options(0),
    });

    // 牌形上：打掉 9 万就听二万/五万（`winning_tiles` 认）
    assert!(
        !g.declare_candidates(0).is_empty(),
        "牌形上是有听的（老引擎就是照这个报的）"
    );
    // 但那些听全都胡不了：给玩家看的列表必须是空的
    let opts = g.turn_options(0);
    assert!(
        opts.declare_tiles.is_empty(),
        "三门数牌都在，报听等于自杀，不该给这个选项：{:?}",
        opts.declare_tiles
    );
    // 真能胡的牌还在的时候，照旧给
    g.players[0].hand = counts(&[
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
        pin(9),
        pin(9),
    ]);
    // 全筒全万已经缺条一门：硬缺门满足
    let opts = g.turn_options(0);
    assert!(
        !opts.declare_tiles.is_empty() || opts.win || opts.win_undeclared,
        "缺门满足时该给报听/胡：{opts:?}"
    );
}
