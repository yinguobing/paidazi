//! 一次动作只推进一步。
//!
//! 引擎以前会在 `set_turn` 里替报听的人摸打，甚至替他和牌：四家都报听时，
//! 一次 `act()` 能把小半局跑完。界面上只能看到"一顿，然后直接终局"——
//! 用户报的"四个人都听牌时动画断断续续，念牌却正常"就是从这里来的。
//!
//! 现在报听的人也要停一步（`Pending::Turn.forced`），所以任何一次动作的日志增长
//! 都有上限：报听一条 + 弃牌一条 + 下一家摸牌一条。这条测试就是那把尺子 ——
//! 哪天有人又图省事把自动出牌塞回引擎，这里会立刻红。

use majiang_ai::{Difficulty, Persona, choose_claim, choose_turn_action};
use majiang_core::engine::{Game, Pending, SeatSpec};
use majiang_core::rules::Rules;

/// 一步最多能冒几条事件：报听（Declare）+ 打牌（Discard）+ 摸牌（Draw）。
const MAX_EVENTS_PER_ACT: usize = 3;

#[test]
fn 一次动作最多推进一步() {
    let mut worst = 0usize;
    let mut declared_games = 0usize;
    let mut steps = 0usize;

    for seed in 1..=40u64 {
        let mixed = ((seed.wrapping_mul(2_654_435_761)) & 0xffff_ffff) as u32;
        let seats = ["A", "B", "C", "D"]
            .iter()
            .map(|n| SeatSpec::new(*n))
            .collect();
        let mut g = Game::new(Rules::shanxi(), mixed, seats, 0);
        g.start();

        let mut guards = 0;
        while let Some(pending) = g.pending.clone() {
            guards += 1;
            assert!(guards < 5000, "seed {seed} 打不完，像是死循环");
            let seat = pending.acting_seat();
            let persona = Persona::for_seat(seat);
            let action = match pending {
                Pending::Turn { .. } => choose_turn_action(&g, seat, persona, Difficulty::Normal),
                Pending::Claim { .. } => choose_claim(&g, seat, persona),
            };
            let before = g.log.len();
            let events = g
                .act(seat, action)
                .unwrap_or_else(|e| panic!("seed {seed} 座位{seat} {action:?} 失败: {e}"));
            let grew = g.log.len() - before;
            assert_eq!(grew, events.len(), "返回的事件和日志增长不一致");
            worst = worst.max(grew);
            assert!(
                grew <= MAX_EVENTS_PER_ACT,
                "seed {seed} 座位{seat} {action:?} 一次冒了 {grew} 条事件：\
                 引擎又开始替别人连打了（动画只能同一刻全演）"
            );
            steps += 1;
        }

        // 真正走过"四家都报听"的局要留下证据：不然这条测试可能一辈子没测到那情形
        if g.players.iter().filter(|p| p.declared).count() >= 3 {
            declared_games += 1;
        }
    }

    eprintln!(
        "一步一动作：40 局 / {steps} 步，单步最多 {worst} 条事件；\
         四家里至少三家报听的局 {declared_games} 个"
    );
}
