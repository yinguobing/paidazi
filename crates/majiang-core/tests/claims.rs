//! 响应窗口、碰杠、报听、立四、抢杠、杠上开花 —— 旧仓库
//! `test/claims.test.mjs` 与 `test/game.test.mjs`、`test/score.test.mjs` 里
//! 那几条手工搭牌局的用例，逐条搬过来。
//!
//! 这些路径 corpus 重放不一定走到（12 局全是对局自然结束），所以必须单独钉住：
//! 抢杠窗口开不开、报听的人还能不能碰、补杠的牌能不能被人胡走。

use std::collections::VecDeque;

use majiang_core::engine::{Action, Game, Pending, Phase, RoundResult, SeatSpec};
use majiang_core::meld::Meld;
use majiang_core::meld::MeldKind;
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

/// 起一局然后把四家的牌都清空，方便手工搭局面（旧版 `blankGame`）。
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

// --- 响应优先级 --------------------------------------------------------

fn priority_setup() -> Game {
    let mut g = blank_game(Rules::shanxi(), 1);

    // 下家（1）手里两张 5 万，能碰
    g.players[1].hand = counts(&[
        man(5),
        man(5),
        man(1),
        man(2),
        man(3),
        man(7),
        man(8),
        man(9),
        pin(1),
        pin(2),
        sou(3),
        sou(4),
        sou(5),
    ]);

    // 对家（2）13 张听 5 万 / 8 万，且已报听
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

#[test]
fn 响应优先级_胡排在碰前面() {
    let mut g = priority_setup();
    g.open_claims(0, Tile::new(man(5)));

    match &g.pending {
        Some(Pending::Claim { seat, options, .. }) => {
            assert_eq!(*seat, 2, "先问能胡的那家");
            assert!(options.win, "该家应该能胡");
        }
        other => panic!("应该是响应阶段，实际 {other:?}"),
    }
}

#[test]
fn 响应优先级_能胡的不胡轮到能碰的() {
    let mut g = priority_setup();
    g.open_claims(0, Tile::new(man(5)));
    g.act(2, Action::Pass).unwrap();

    match &g.pending {
        Some(Pending::Claim { seat, options, .. }) => {
            assert_eq!(*seat, 1, "下一个问能碰的");
            assert!(options.pong);
            assert!(!options.win);
        }
        other => panic!("应该是响应阶段，实际 {other:?}"),
    }
}

#[test]
fn 碰_手牌扣两张副露加一组轮到碰的人出牌() {
    let mut g = blank_game(Rules::shanxi(), 1);
    g.players[1].hand = counts(&[
        man(5),
        man(5),
        man(1),
        man(2),
        man(3),
        man(7),
        man(8),
        man(9),
        pin(1),
        pin(2),
        sou(3),
        sou(4),
        sou(5),
    ]);
    g.open_claims(0, Tile::new(man(5)));
    g.act(1, Action::Pong).unwrap();

    assert_eq!(g.players[1].melds.len(), 1);
    assert_eq!(g.players[1].melds[0].kind, MeldKind::Pong);
    assert_eq!(g.players[1].hand[man(5) as usize], 0);
    assert_eq!(g.turn, 1, "碰完直接由他出牌");
    match &g.pending {
        Some(Pending::Turn { seat, .. }) => assert_eq!(*seat, 1),
        other => panic!("应该是自己的回合，实际 {other:?}"),
    }
}

#[test]
fn 报听之后不能碰牌() {
    let mut g = blank_game(Rules::shanxi(), 1);
    g.players[1].hand = counts(&[
        man(5),
        man(5),
        man(1),
        man(2),
        man(3),
        man(7),
        man(8),
        man(9),
        pin(1),
        pin(2),
        sou(3),
        sou(4),
        sou(5),
    ]);
    g.players[1].declared = true; // 已报听，手里两张 5 万也不能再碰
    g.open_claims(0, Tile::new(man(5)));

    assert!(
        !matches!(g.pending, Some(Pending::Claim { seat: 1, .. })),
        "报听的人不该出现在响应队列里"
    );
}

// --- 报听 --------------------------------------------------------------

fn declare_setup() -> Game {
    let mut g = blank_game(Rules::shanxi(), 1);
    let seat = 0;
    // 14 张：123m 456m 789m 12p 99s + 北风。打北风就听 3 筒
    g.players[seat].hand = counts(&[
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
        honor(4),
    ]);
    g
}

#[test]
fn 报听_打出一张后听牌才允许() {
    let mut g = declare_setup();
    let seat = 0;
    assert!(
        g.declare_candidates(seat).contains(&Tile::new(honor(4))),
        "北风应该可以报听"
    );

    let options = g.turn_options(seat);
    g.phase = Phase::Turn;
    g.turn = seat;
    g.pending = Some(Pending::Turn {
        seat,
        drawn: Some(Tile::new(honor(4))),
        after_pong: false,
        after_kong: false,
        options,
    });
    g.act(seat, Action::declare(Tile::new(honor(4)))).unwrap();

    assert!(g.players[seat].declared);
    // 报听时打出的那张就在弃牌堆里（引擎不再另存一份 declared_tile）
    assert_eq!(g.players[seat].discards.last(), Some(&Tile::new(honor(4))));
}

#[test]
fn 报听_不听牌的牌不能拿来报听() {
    let mut g = declare_setup();
    let seat = 0;
    let options = g.turn_options(seat);
    g.phase = Phase::Turn;
    g.pending = Some(Pending::Turn {
        seat,
        drawn: Some(Tile::new(honor(4))),
        after_pong: false,
        after_kong: false,
        options,
    });

    // 打 9 条就散了，不能报听
    let err = g
        .act(seat, Action::declare(Tile::new(sou(9))))
        .expect_err("不听牌的牌不能报听");
    assert!(err.0.contains("报听"), "错误信息要说得明白：{}", err);
    assert!(!g.players[seat].declared);
}

#[test]
fn 报听的人自摸也只差一步动作() {
    let mut g = blank_game(Rules::shanxi(), 3);
    let p = &mut g.players[0];
    p.hand = counts(&[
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
    p.declared = true;

    // 把牌墙换成全是 9 条，必然自摸
    g.wall = VecDeque::from(vec![Tile::new(sou(9)); 40]);
    g.phase = Phase::Turn;
    g.set_turn(0, false);

    // 报听之后引擎不再替他打：停在"只能打刚摸的那张"的一步上，自摸要自己按。
    // 这就是现在动画能一张一张演的原因 —— 一次动作只推进一张牌。
    let pending = g.pending.clone().expect("报听之后也要停下来等一步");
    assert_eq!(
        pending.forced(),
        Some(Tile::new(sou(9))),
        "能打的只有刚摸的那张"
    );
    g.act(0, Action::Win).expect("自摸");
    assert_eq!(g.phase, Phase::Ended);
    match &g.result {
        Some(RoundResult::Win(w)) => {
            assert!(w.self_draw);
            assert_eq!(w.seat, 0);
        }
        other => panic!("应该自摸胡了，实际 {other:?}"),
    }
}

/// 报听之后不能杠，也不能打别的牌 —— 锁死的那一张是引擎级约束，不只是界面提示。
#[test]
fn 报听之后只能打刚摸的那张() {
    let mut g = blank_game(Rules::shanxi(), 5);
    let p = &mut g.players[0];
    p.hand = counts(&[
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
    p.declared = true;

    g.wall = VecDeque::from(vec![Tile::new(sou(9)); 40]);
    g.phase = Phase::Turn;
    g.set_turn(0, false);

    let forced = Tile::new(sou(9));
    assert_eq!(g.forced_discard(0), Some(forced), "能打的只有刚摸的那张");
    assert!(
        g.act(0, Action::discard(Tile::new(pin(1)))).is_err(),
        "报听之后打别的牌必须被拦下"
    );
    assert!(
        g.act(0, Action::declare(Tile::new(pin(1)))).is_err(),
        "已经报过听，不能再报"
    );
    g.act(0, Action::discard(forced)).expect("打刚摸的那张");
    assert_eq!(g.last_discard.map(|(s, _)| s), Some(0));
}

// --- 立四 / 缺门硬条件 -------------------------------------------------

#[test]
fn 立四_起手锁四张听牌前不能打() {
    let mut g = Game::new(Rules::taiyuan(), 5, seats(), 0);
    g.start();
    for p in &g.players {
        assert_eq!(p.locked.len(), 4, "每家锁 4 张");
    }

    let seat = g.pending.as_ref().expect("开局有 pending").acting_seat();
    let locked_tile = g.players[seat].locked[0];
    let err = g
        .act(seat, Action::discard(locked_tile))
        .expect_err("立牌不能打");
    assert!(err.0.contains("立牌"), "错误信息要说得明白：{}", err);
}

#[test]
fn 榆次_缺门是硬条件() {
    let mut g = Game::new(Rules::yuci(), 3, seats(), 0);
    g.start();
    let seat = 0;
    // 三门齐全的胡牌形：123m 456m 123p 123s + 东东
    let mut hand = [0u8; 34];
    hand[0] = 1;
    hand[1] = 1;
    hand[2] = 1;
    hand[3] = 1;
    hand[4] = 1;
    hand[5] = 1;
    hand[9] = 1;
    hand[10] = 1;
    hand[11] = 1;
    hand[18] = 1;
    hand[19] = 1;
    hand[20] = 1;
    hand[27] = 2;
    assert!(!g.satisfies_win_rules(seat, &hand), "三门齐全，榆次不能胡");

    // 把条子换成万子，变成缺筒
    hand[18] = 0;
    hand[19] = 0;
    hand[20] = 0;
    hand[6] = 1;
    hand[7] = 1;
    hand[8] = 1;
    assert!(g.satisfies_win_rules(seat, &hand), "缺筒了，可以胡");
}

#[test]
fn 不报听不能胡但界面要知道你成牌了() {
    let mut g = blank_game(Rules::shanxi(), 7);
    let seat = 0;
    g.players[seat].hand = counts(&[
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
    assert!(!g.can_self_win(seat), "没报听不能胡");

    let options = g.turn_options(seat);
    assert!(
        options.win_undeclared,
        "牌已经成了，只是没报听 —— 界面要能说明原因"
    );
}

// --- 抢杠 / 杠上开花 ---------------------------------------------------

fn rob_kong_setup() -> Game {
    let mut g = blank_game(Rules::shanxi(), 1);

    // 下家（1）碰过 5 万，手里还有一张 5 万，准备补杠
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

    // 对家（2）已报听，13 张等 5 万 / 8 万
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

#[test]
fn 抢杠_补杠的牌能被别人胡走() {
    let mut g = rob_kong_setup();
    g.added_kong(1, Tile::new(man(5))).unwrap();

    match &g.pending {
        Some(Pending::Claim {
            seat,
            rob_kong,
            options,
            ..
        }) => {
            assert_eq!(*seat, 2);
            assert!(*rob_kong, "应该开出抢杠窗口");
            assert!(options.win);
        }
        other => panic!("应该是抢杠响应，实际 {other:?}"),
    }

    g.act(2, Action::Win).unwrap();
    match &g.result {
        Some(RoundResult::Win(w)) => {
            assert_eq!(w.seat, 2);
            assert_eq!(w.from, Some(1), "放铳的是补杠那家");
        }
        other => panic!("应该胡了，实际 {other:?}"),
    }
}

#[test]
fn 抢杠_没人抢就正常补杠并补牌() {
    let mut g = rob_kong_setup();
    // 把能抢的那家拆掉
    g.players[2].hand = counts(&[
        man(2),
        man(2),
        man(2),
        man(4),
        man(5),
        man(6),
        pin(1),
        pin(2),
        pin(3),
        sou(1),
        sou(2),
        sou(3),
        sou(4),
    ]);
    g.players[2].declared = false;

    let before = g.wall.len();
    g.added_kong(1, Tile::new(man(5))).unwrap();

    assert_eq!(g.players[1].melds[0].kind, MeldKind::Added);
    assert_eq!(g.wall.len(), before - 1, "应该从牌尾补一张");
    match &g.pending {
        Some(Pending::Turn { seat, .. }) => assert_eq!(*seat, 1),
        other => panic!("应该是补杠那家的回合，实际 {other:?}"),
    }
}

#[test]
fn 杠上开花_暗杠补的牌正好自摸() {
    // 用长治：报听才能胡的规矩下，报听的人和"还能杠"是矛盾的（锁死的手牌不能杠），
    // 这条测试要的是补牌自摸那条路，所以挑一个不要求报听的预设。
    let mut g = blank_game(Rules::changzhi(), 1);
    let seat = 0;
    // 手里：东东东东 + 123m 456m 78m + 99p（14 张）
    g.players[seat].hand = counts(&[
        honor(1),
        honor(1),
        honor(1),
        honor(1),
        man(1),
        man(2),
        man(3),
        man(4),
        man(5),
        man(6),
        man(7),
        man(8),
        pin(9),
        pin(9),
    ]);
    // 牌尾放一张 9 万（补牌就自摸）
    let mut wall: VecDeque<Tile> = g.wall.iter().copied().take(40).collect();
    wall.push_back(Tile::new(man(9)));
    g.wall = wall;

    let options = g.turn_options(seat);
    g.phase = Phase::Turn;
    g.turn = seat;
    g.pending = Some(Pending::Turn {
        seat,
        drawn: None,
        after_pong: false,
        after_kong: false,
        options,
    });

    g.act(
        seat,
        Action::Kong {
            tile: Some(Tile::new(honor(1))),
            kind: Some(majiang_core::engine::KongKind::Concealed),
        },
    )
    .unwrap();

    // 补牌之后停在"能胡"的那一步（`after_kong` 也记在这一步里）
    assert!(g.turn_options(seat).win, "补牌就应该能自摸");
    g.act(seat, Action::Win).unwrap();

    match &g.result {
        Some(RoundResult::Win(w)) => {
            assert!(w.self_draw);
            assert!(w.after_kong, "应该记成杠上开花");
            assert!(
                w.fan.iter().any(|f| f.name == "杠上开花"),
                "番种里应该有杠上开花：{:?}",
                w.fan
            );
        }
        other => panic!("应该自摸胡了，实际 {other:?}"),
    }
}

/// 开局庄家多摸的那张要记成"刚摸到的"。
///
/// 界面靠它把多出来的那张单独摆到最右边（不再靠抬高 3 mm 区分）；
/// 天胡也要靠它拿到自摸的牌 —— 以前这里是 None，`Action::Win` 会直接报错。
#[test]
fn 开局庄家多摸的那张算刚摸到的() {
    let game = {
        let seats = vec![
            SeatSpec::new("庄"),
            SeatSpec::new("南"),
            SeatSpec::new("西"),
            SeatSpec::new("北"),
        ];
        let mut g = Game::new(Rules::shanxi(), 5, seats, 0);
        g.start();
        g
    };
    let drawn = game.players[0]
        .last_drawn
        .expect("庄家开局那张没记成刚摸到的");
    // 三家里只有庄家有 14 张，其余 13 张
    assert_eq!(game.players[0].hand_size(), 14);
    assert_eq!(game.players[1].hand_size(), 13);
    // pending 里带出来的也是这张
    match game.pending {
        Some(Pending::Turn {
            seat: 0,
            drawn: Some(d),
            ..
        }) => assert_eq!(d, drawn),
        other => panic!("开局应该轮到庄家出牌：{other:?}"),
    }
    // 其余三家没有"刚摸到的"
    assert!(game.players[1].last_drawn.is_none());
}

/// `acting_seat`（该谁动手）和 `turn_seat`（回合在谁身上）是两件事。
///
/// 界面曾经只有一个 `seat()`，把两者混用：上家一弃牌、能碰的下家就先亮了，
/// 等他"过"了才亮回真正轮到的那家（docs/PLAN.md 26）。这里把语义钉住。
#[test]
fn 询问窗没有回合() {
    // 开局：轮到庄家，他既是"该动手的人"也是"回合"
    let mut g = Game::new(Rules::shanxi(), 7, seats(), 0);
    g.start();
    let p = g.pending.as_ref().expect("开局有 pending");
    assert_eq!(p.acting_seat(), 0);
    assert_eq!(p.turn_seat(), Some(0));

    // 手搭一个"东打一张、南能碰"的局面：这时候南是 acting_seat，但没有回合
    g.players[0].hand = counts(&[man(1)]);
    g.players[1].hand = counts(&[man(1), man(1), pin(3), pin(4)]);
    g.turn = 0;
    g.set_turn(0, true);
    g.act(0, Action::discard(Tile::new(man(1))))
        .expect("打出去");

    let p = g.pending.as_ref().expect("应该开询问窗");
    match p {
        Pending::Claim { seat, from, .. } => {
            assert_eq!(*seat, 1, "被问的是下家");
            assert_eq!(*from, 0, "牌是东打的");
        }
        Pending::Turn { .. } => panic!("南能碰，应该开询问窗"),
    }
    assert_eq!(p.acting_seat(), 1, "该动手的是被问的那家");
    assert_eq!(p.turn_seat(), None, "询问窗不属于任何人的回合");

    // 他碰了：回合这才落到他身上
    g.act(1, Action::Pong).expect("碰");
    let p = g.pending.as_ref().expect("碰完轮到他出牌");
    assert_eq!(p.acting_seat(), 1);
    assert_eq!(p.turn_seat(), Some(1), "碰完回合就是他的");
}

// --- 荒庄：牌墙尾部留多少 ------------------------------------------------

/// 荒庄时牌墙**必须还留着 16 张**（8 墩）没摸。
///
/// 用户 2026-11-18："可摸的牌数量在山西麻将里有要求，每一局结束时，必须保留
/// 牌墙尾部的 16 张牌。"这条从"规则数字"一路验到"桌面上真的剩 16 张"：
/// 跑十二副牌，一家都不报听（谁也不能胡）→ 必然荒庄 → 数剩下的墙牌。
#[test]
fn 荒庄时牌墙还留着十六张() {
    for seed in 1..=12u32 {
        let mut g = Game::new(Rules::shanxi(), seed, seats(), 0);
        g.start();
        let mut guard = 0;
        while g.phase != Phase::Ended && guard < 4000 {
            guard += 1;
            let Some(pending) = g.pending.clone() else {
                break;
            };
            let seat = pending.acting_seat();
            let action = match &pending {
                Pending::Turn { .. } => {
                    Action::discard(majiang_core::tile::from_counts(&g.players[seat].hand)[0])
                }
                Pending::Claim { .. } => Action::Pass,
            };
            let _ = g.act(seat, action);
        }
        assert!(
            matches!(g.result, Some(RoundResult::Draw)),
            "种子 {seed}：没报听谁都不能胡，该打到荒庄，实际 {:?}",
            g.result
        );
        assert_eq!(g.wall_remain(), 16, "种子 {seed}：荒庄时牌墙该剩 16 张");
        assert_eq!(g.drawable(), 0, "种子 {seed}：一张也不能再摸了");
    }
}

/// **有杠的局也一样**：荒庄还是只剩 16 张。
///
/// 用户 2026-11-18 后来又定："无论有没有杠都只留 16 张。"
/// 旧实现有一条"每开一个杠多留 1 墩"，杠从牌尾补牌、又多留 2 张，
/// 有杠的局面荒庄时桌上会剩 16 + 2×杠数 张。那条已经去掉（`Rules::reserve_dun`
/// 就只是 8 墩），这条测试守着它别再回来。
#[test]
fn 有杠的局荒庄也只剩十六张() {
    // 手搭一副带暗杠的局面：座位 0 手里四张东
    let mut g = blank_game(Rules::shanxi(), 3);
    let seat = 0;
    g.players[seat].hand = counts(&[
        honor(1),
        honor(1),
        honor(1),
        honor(1),
        man(1),
        man(2),
        man(3),
        man(4),
        man(5),
        man(6),
        pin(1),
        pin(2),
        pin(3),
        pin(4),
    ]);
    g.phase = Phase::Turn;
    g.turn = seat;
    let options = g.turn_options(seat);
    g.pending = Some(Pending::Turn {
        seat,
        drawn: None,
        after_pong: false,
        after_kong: false,
        options,
    });
    g.act(
        seat,
        Action::Kong {
            tile: Some(Tile::new(honor(1))),
            kind: Some(majiang_core::engine::KongKind::Concealed),
        },
    )
    .expect("暗杠");
    assert_eq!(g.kong_count_total(), 1, "得真的杠了一个，不然这条测试白跑");

    // 剩下的一路打空：不碰不胡，必然荒庄
    let mut guard = 0;
    while g.phase != Phase::Ended && guard < 4000 {
        guard += 1;
        let Some(pending) = g.pending.clone() else {
            break;
        };
        let seat = pending.acting_seat();
        let action = match &pending {
            Pending::Turn { .. } => {
                let hand = majiang_core::tile::from_counts(&g.players[seat].hand);
                let Some(tile) = hand.first().copied() else {
                    break;
                };
                Action::discard(tile)
            }
            Pending::Claim { .. } => Action::Pass,
        };
        let _ = g.act(seat, action);
    }
    assert!(
        matches!(g.result, Some(RoundResult::Draw)),
        "该打到荒庄，实际 {:?}",
        g.result
    );
    assert_eq!(g.kong_count_total(), 1);
    assert_eq!(g.wall_remain(), 16, "有杠的局荒庄也只剩 16 张");
    assert_eq!(g.drawable(), 0);
}
