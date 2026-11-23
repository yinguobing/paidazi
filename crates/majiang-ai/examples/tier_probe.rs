//! 难度分档的量尺：0 号位用某一档、其余三家用 Normal，跑 N 局看牌力差。
//!
//!     cargo run --release -q -p majiang-ai --example tier_probe -- 500
//!
//! 输出每档的：0 号位胡牌率、自摸、放铳率、报听率、平均分。
//! 定档位、调旋钮之前先跑这个 —— 没有数字的"更难"只是感觉。
use majiang_ai::{Difficulty, Persona, choose_claim, choose_turn_action};
use majiang_core::engine::{Game, Pending, RoundResult, SeatSpec};
use majiang_core::rules::Rules;

struct Stat {
    games: u32,
    wins: u32,
    self_draws: u32,
    deal_ins: u32,
    declared: u32,
    score: i64,
}

/// `others=true`：0 号位固定用狐狸（当作"玩家"的代理），**另外三家**用这一档。
/// 这才是挑难度时该看的数：玩家自己不变，桌上三家变强变弱。
fn run(d0: Difficulty, others: bool, games: u64, other_persona: Option<Persona>) -> Stat {
    let mut s = Stat {
        games: 0,
        wins: 0,
        self_draws: 0,
        deal_ins: 0,
        declared: 0,
        score: 0,
    };
    for seed in 1..=games {
        let mixed = ((seed.wrapping_mul(2_654_435_761)) & 0xffff_ffff) as u32;
        let seats: Vec<SeatSpec> = ["A", "B", "C", "D"]
            .iter()
            .map(|n| SeatSpec::new(*n))
            .collect();
        let mut g = Game::new(Rules::shanxi(), mixed, seats, seed as usize % 4);
        g.start();
        let mut steps = 0;
        while let Some(pending) = g.pending.clone() {
            steps += 1;
            assert!(steps < 6000, "打不完");
            let seat = pending.acting_seat();
            let diff = if others {
                if seat == 0 { Difficulty::Fox } else { d0 }
            } else if seat == 0 {
                d0
            } else {
                Difficulty::Fox
            };
            let persona = match other_persona {
                Some(p) if seat != 0 => p,
                _ => Persona::Laochen,
            };
            let action = match pending {
                Pending::Turn { .. } => choose_turn_action(&g, seat, persona, diff),
                Pending::Claim { .. } => choose_claim(&g, seat, persona),
            };
            g.act(seat, action).expect("合法动作");
        }
        s.games += 1;
        s.score += g.players[0].score as i64;
        if g.players[0].declared {
            s.declared += 1;
        }
        if let Some(RoundResult::Win(w)) = &g.result {
            if w.seat == 0 {
                s.wins += 1;
                if w.self_draw {
                    s.self_draws += 1;
                }
            }
            if w.from == Some(0) {
                s.deal_ins += 1;
            }
        }
    }
    s
}

fn main() {
    let n: u64 = std::env::args()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .unwrap_or(400);
    println!("—— 0 号位用这一档、其余三家用狐狸 ——");
    for (label, d) in Difficulty::ALL.into_iter().map(|d| (d.label(), d)) {
        let s = run(d, false, n, None);
        println!(
            "{label:>4}: {} 局 · 0 号位胡 {:>3} 局（{:>4.1}%）· 自摸 {:>3} · 放铳 {:>3}（{:>4.1}%）· 报听 {:>3}（{:>4.1}%）· 平均分 {:>5.2}",
            s.games,
            s.wins,
            s.wins as f64 / s.games as f64 * 100.0,
            s.self_draws,
            s.deal_ins,
            s.deal_ins as f64 / s.games as f64 * 100.0,
            s.declared,
            s.declared as f64 / s.games as f64 * 100.0,
            s.score as f64 / s.games as f64
        );
    }
    println!("—— 三家用这一档、0 号位用狐狸（玩家视角）——");
    for (label, d) in Difficulty::ALL.into_iter().map(|d| (d.label(), d)) {
        let s = run(d, true, n, None);
        println!(
            "{label:>4}: {} 局 · 0 号位胡 {:>3} 局（{:>4.1}%）· 自摸 {:>3} · 放铳 {:>3}（{:>4.1}%）· 报听 {:>3}（{:>4.1}%）· 平均分 {:>5.2}",
            s.games,
            s.wins,
            s.wins as f64 / s.games as f64 * 100.0,
            s.self_draws,
            s.deal_ins,
            s.deal_ins as f64 / s.games as f64 * 100.0,
            s.declared,
            s.declared as f64 / s.games as f64 * 100.0,
            s.score as f64 / s.games as f64
        );
    }

    println!("—— 三家都换成某个性格（0 号位老陈、狐狸）——");
    for (label, p) in [
        ("老炮", Persona::Laopo),
        ("老陈", Persona::Laochen),
        ("苏苏", Persona::Susu),
    ] {
        let s = run(Difficulty::Fox, true, n, Some(p));
        println!(
            "{label:>4}: {} 局 · 0 号位胡 {:>3} 局（{:>4.1}%）· 放铳 {:>3}（{:>4.1}%）· 平均分 {:>5.2}",
            s.games,
            s.wins,
            s.wins as f64 / s.games as f64 * 100.0,
            s.deal_ins,
            s.deal_ins as f64 / s.games as f64 * 100.0,
            s.score as f64 / s.games as f64
        );
    }
}
