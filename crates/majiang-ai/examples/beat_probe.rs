//! 「牌搭子说话」的节拍密度探针：一局里到底有多少个值得说一句的时刻。
//!
//! 回答的是产品问题，不是规矩问题：一局 52 张牌里，碰/杠/报听/胡/荒庄加起来
//! 有几个？平均隔多久一个？默认密度「少（一局 3 句）」定得对不对，靠这个数。
//!
//! ```text
//! cargo run --release -p majiang-ai --example beat_probe -- 200
//! ```
//!
//! 口径与 `stats` 一致：扣点子、三性格轮换（`Persona::for_seat`）、Fox 难度、
//! 种子 `seed * 2654435761 mod 2^32`。出牌不算节拍 —— 一局 52 张，说了就是复读机。
//! 数字进了 `docs/TALK.md` §4.2。

use majiang_ai::{Difficulty, Persona, choose_claim, choose_turn_action};
use majiang_core::engine::{EventKind, Game, Pending, SeatSpec};
use majiang_core::rules::Rules;

fn main() {
    let n: usize = std::env::args()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .unwrap_or(200);
    let mut pong = 0usize;
    let mut kong = 0usize;
    let mut declare = 0usize;
    let mut win = 0usize;
    let mut zimo = 0usize;
    let mut dead = 0usize;
    let mut discs = 0usize;

    for seed in 1..=n as u64 {
        let mixed = ((seed.wrapping_mul(2_654_435_761)) & 0xffff_ffff) as u32;
        let seats: Vec<SeatSpec> = ["A", "B", "C", "D"]
            .iter()
            .map(|s| SeatSpec::new(*s))
            .collect();
        let mut g = Game::new(Rules::koudian(), mixed, seats, 0);
        g.start();
        let mut steps = 0;
        while let Some(pending) = g.pending.clone() {
            if steps > 5000 {
                panic!("牌局没有终止");
            }
            steps += 1;
            let seat = pending.acting_seat();
            let action = match pending {
                Pending::Turn { .. } => {
                    choose_turn_action(&g, seat, Persona::for_seat(seat), Difficulty::Fox)
                }
                Pending::Claim { .. } => choose_claim(&g, seat, Persona::for_seat(seat)),
            };
            let batch = g.act(seat, action).expect("合法动作");
            for ev in &batch {
                match ev.kind {
                    EventKind::Pong => pong += 1,
                    EventKind::Kong => kong += 1,
                    EventKind::Declare => declare += 1,
                    EventKind::Discard => discs += 1,
                    EventKind::Win => {
                        win += 1;
                        if ev.self_draw {
                            zimo += 1;
                        }
                    }
                    EventKind::End if ev.reason == Some("荒庄") => dead += 1,
                    _ => {}
                }
            }
        }
    }
    let f = n as f32;
    println!("局数 {n}");
    println!(
        "每局 出牌 {:.1}  碰 {:.2}  杠 {:.2}  报听 {:.2}  胡 {:.2}（自摸 {:.2}）  荒庄 {:.2}",
        discs as f32 / f,
        pong as f32 / f,
        kong as f32 / f,
        declare as f32 / f,
        win as f32 / f,
        zimo as f32 / f,
        dead as f32 / f
    );
    let beats = pong + kong + declare + win + dead;
    println!("节拍合计 {:.2} 个/局（不含出牌）", beats as f32 / f);
}
