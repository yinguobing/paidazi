//! 自播数值基线：100 局，关键计数逐项钉住。
//!
//! 比百分比严格 —— 这里比的是原始整数：少一局荒庄、少一次自摸都算分叉。
//! 2026-11-17 与 JS 脱钩之后，基线由我们自己的 `examples/selfplay_baseline.rs`
//! 生成：改 AI 或规则就重跑、提交，让"行为变了"留在提交里。
//!
//! PLAN §2 的牌力体检（荒庄率、报听放铳率）就是从这里长出来的。

use majiang_ai::{Difficulty, Persona, auto_play};
use majiang_core::engine::{Game, RoundResult, SeatSpec};
use majiang_core::rules::{Rules, is_quemen};
use serde_json::Value;

#[test]
fn 自播一百局与基线逐项一致() {
    check(include_str!("fixtures/selfplay-baseline.json"), "shanxi");
}

/// 扣点子（本作默认）另有一份基线：点数门槛、一包三这些规矩会把整局的行为带偏，
/// 拿番制那份基线当参照是不对的。
#[test]
fn 自播一百局与扣点子基线逐项一致() {
    check(
        include_str!("fixtures/selfplay-baseline-koudian.json"),
        "koudian",
    );
}

fn check(raw: &str, rule_key: &str) {
    let want: Value = serde_json::from_str(raw).expect("基线是合法 JSON");
    let games = want["games"].as_u64().expect("有局数") as usize;

    let mut draws = 0usize;
    let mut wins = 0usize;
    let mut self_draws = 0usize;
    let mut quemen = 0usize;
    let mut qinglong = 0usize;
    let mut base_sum = 0i32;
    let mut declared_seats = 0usize;
    let mut declared_won = 0usize;
    let mut declared_dealt_in = 0usize;
    let mut events = 0usize;

    for seed in 1..=games as u64 {
        let mixed = ((seed.wrapping_mul(2_654_435_761)) & 0xffff_ffff) as u32;
        let seats = ["A", "B", "C", "D"]
            .iter()
            .map(|n| SeatSpec::new(*n))
            .collect();
        let rules = Rules::preset(rule_key).unwrap_or_else(|| panic!("不认识 {rule_key}"));
        let mut g = Game::new(rules, mixed, seats, 0);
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
    assert_eq!(
        got, want,
        "自播统计与基线不一致：重跑 examples/selfplay_baseline.rs"
    );
}
