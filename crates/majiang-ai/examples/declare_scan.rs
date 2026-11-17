//! 报听门槛扫描：同一批种子，换 `Policy`，量"报得早"到底划算不划算。
//!
//! 报听之后手牌锁死（山西规矩），摸什么打什么 —— 所以早报听等于把自己钉在放铳位上。
//! 指标看四联：
//! - 荒庄率（报得太保守，牌墙摸完都没人胡）
//! - 放铳率（胡的局里，有多少是报听的人放铳）
//! - 报听后胡牌（应该接近 100%，否则报听就是纯亏）
//! - 局均步数（牌局是不是被拖长）

use majiang_ai::{Difficulty, Persona, Policy, choose_claim, choose_turn_action_with};
use majiang_core::engine::{Game, Pending, RoundResult, SeatSpec};
use majiang_core::rules::{Rules, is_quemen};

fn main() {
    let games: usize = std::env::args()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .unwrap_or(300);
    // 默认四家老陈（跟历史基线可比）；`--mix` 用 app 里的座位性格轮换
    let mix = std::env::args().any(|a| a == "--mix");

    println!(
        "{:>4} {:>4} | {:>7} {:>7} {:>7} {:>7} {:>7} {:>7} {:>7}",
        "base", "多人", "荒庄", "放铳", "报后胡", "报听/局", "底分", "步数", "自摸"
    );
    for bonus in [0, 1, 2] {
        for per in [0, 1, 2] {
            let policy = Policy {
                declare_bonus: bonus,
                declare_bonus_per_declared: per,
            };
            let (draws, wins, declared, declared_won, dealt_in, base_sum, steps, self_draws) =
                run(games, policy, mix);
            let pct = |a: usize, b: usize| {
                if b == 0 {
                    "-".to_string()
                } else {
                    format!("{:.1}%", 100.0 * a as f64 / b as f64)
                }
            };
            println!(
                "{:>4} {:>4} | {:>7} {:>7} {:>7} {:>7} {:>7.1} {:>7.1} {:>7}",
                bonus,
                per,
                pct(draws, games),
                pct(dealt_in, wins),
                pct(declared_won, wins),
                declared as f64 / games as f64,
                if wins == 0 {
                    0.0
                } else {
                    base_sum as f64 / wins as f64
                },
                steps as f64 / games as f64,
                pct(self_draws, wins),
            );
        }
    }
}

#[allow(clippy::type_complexity)]
fn run(
    games: usize,
    policy: Policy,
    mix: bool,
) -> (usize, usize, usize, usize, usize, i32, usize, usize) {
    let mut draws = 0;
    let mut wins = 0;
    let mut declared_seats = 0;
    let mut declared_won = 0;
    let mut dealt_in = 0;
    let mut base_sum = 0i32;
    let mut steps = 0usize;
    let mut self_draws = 0usize;

    for seed in 1..=games as u64 {
        let mixed = ((seed.wrapping_mul(2_654_435_761)) & 0xffff_ffff) as u32;
        let seats: Vec<SeatSpec> = ["A", "B", "C", "D"]
            .iter()
            .map(|n| SeatSpec::new(*n))
            .collect();
        let mut g = Game::new(Rules::shanxi(), mixed, seats, 0);
        g.start();
        let mut guard = 0;
        while let Some(pending) = g.pending.clone() {
            guard += 1;
            assert!(guard < 5000, "seed {seed} 卡住了");
            let seat = pending.acting_seat();
            let persona = if mix {
                Persona::for_seat(seat)
            } else {
                Persona::Laochen
            };
            let action = match pending {
                Pending::Turn { .. } => {
                    choose_turn_action_with(&g, seat, persona, Difficulty::Normal, policy)
                }
                Pending::Claim { .. } => choose_claim(&g, seat, persona),
            };
            g.act(seat, action).expect("动作应当合法");
        }
        steps += g.log.len();

        let declared: Vec<usize> = g
            .players
            .iter()
            .filter(|p| p.declared)
            .map(|p| p.seat)
            .collect();
        declared_seats += declared.len();
        match &g.result {
            Some(RoundResult::Draw) | None => draws += 1,
            Some(RoundResult::Win(w)) => {
                wins += 1;
                base_sum += w.base;
                if w.self_draw {
                    self_draws += 1;
                }
                if declared.contains(&w.seat) {
                    declared_won += 1;
                }
                if let Some(from) = w.from
                    && declared.contains(&from)
                {
                    dealt_in += 1;
                }
                let p = &g.players[w.seat];
                let _ = is_quemen(&p.hand, &p.melds);
            }
        }
    }
    (
        draws,
        wins,
        declared_seats,
        declared_won,
        dealt_in,
        base_sum,
        steps,
        self_draws,
    )
}
