//! 重新生成 `tests/fixtures/selfplay-baseline.json`。
//!
//! 只在**有意**改变 AI 或规则之后跑：跑完把文件一起提交，让"基线变了"这件事
//! 留在提交里，而不是被人悄悄改掉。
//!
//!     cargo run -q --release -p majiang-ai --example selfplay_baseline            # 番制山西
//!     cargo run -q --release -p majiang-ai --example selfplay_baseline -- koudian # 扣点子（默认）

use majiang_ai::{Difficulty, Persona, auto_play};
use majiang_core::engine::{Game, RoundResult, SeatSpec};
use majiang_core::rules::{Rules, is_quemen};

fn main() {
    let rule_key = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "shanxi".to_string());
    let rules = Rules::preset(&rule_key).unwrap_or_else(|| panic!("不认识的规矩 {rule_key}"));
    let games = 100usize;
    let mut draws = 0;
    let mut wins = 0;
    let mut self_draws = 0;
    let mut quemen = 0;
    let mut qinglong = 0;
    let mut base_sum = 0i32;
    let mut declared_seats = 0;
    let mut declared_won = 0;
    let mut declared_dealt_in = 0;
    let mut events = 0;

    for seed in 1..=games as u64 {
        let mixed = ((seed.wrapping_mul(2_654_435_761)) & 0xffff_ffff) as u32;
        let seats: Vec<SeatSpec> = ["A", "B", "C", "D"]
            .iter()
            .map(|n| SeatSpec::new(*n))
            .collect();
        let mut g = Game::new(rules.clone(), mixed, seats, 0);
        auto_play(&mut g, &|_| Persona::Laochen, Difficulty::Fox, 5000).expect("自播不应卡死");
        events += g.log.len();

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
                    declared_dealt_in += 1;
                }
                let p = &g.players[w.seat];
                if is_quemen(&p.hand, &p.melds) {
                    quemen += 1;
                }
                for f in &w.fan {
                    if f.name == "青龙" {
                        qinglong += 1;
                    }
                }
            }
        }
    }

    let got = serde_json::json!({
        "rule": rule_key,
        "note": "自播 100 局的整数计数基线。改 AI/规则之后重跑 examples/selfplay_baseline.rs 并提交。",
        "games": games,
        "draws": draws,
        "wins": wins,
        "selfDraws": self_draws,
        "quemen": quemen,
        "qinglong": qinglong,
        "baseSum": base_sum,
        "declaredSeats": declared_seats,
        "declaredWon": declared_won,
        "declaredDealtIn": declared_dealt_in,
        "events": events,
    });
    let file = if rule_key == "shanxi" {
        "selfplay-baseline.json"
    } else {
        "selfplay-baseline-koudian.json"
    };
    let path = format!("{}/tests/fixtures/{file}", env!("CARGO_MANIFEST_DIR"));
    let path = path.as_str();
    std::fs::write(path, serde_json::to_string_pretty(&got).unwrap() + "\n").expect("写基线");
    println!("{path}\n{got}");
}
