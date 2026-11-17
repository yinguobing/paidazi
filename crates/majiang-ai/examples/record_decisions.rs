//! 重新生成 `tests/fixtures/corpus_decisions.json`（我们自己在 corpus 局面上的答案）。
//!
//! corpus 的 563 步是从旧引擎导出的局面；动作序列仍然照旧施加，所以局面不变，
//! 只是"答案"从"JS 会怎么打"换成了"我们上次怎么打"。改 AI 之后跑一遍、提交，
//! 意图就留在提交里。

use majiang_ai::{Difficulty, Persona, Policy, choose_claim, choose_turn_action_with};
use majiang_core::engine::{Action, Game, Pending, SeatSpec};
use majiang_core::rules::Rules;
use majiang_core::tile::Tile;
use serde_json::Value;

fn parse_action(v: &Value) -> Action {
    use majiang_core::engine::KongKind;
    match v["type"].as_str().expect("动作有 type") {
        "discard" => Action::Discard {
            tile: Tile::new(v["tile"].as_u64().expect("有牌") as u8),
            declare: v["declare"].as_bool().unwrap_or(false),
        },
        "pong" => Action::Pong,
        "pass" => Action::Pass,
        "win" => Action::Win,
        "kong" => Action::Kong {
            tile: v["tile"].as_u64().map(|n| Tile::new(n as u8)),
            kind: v["kind"].as_str().map(|k| match k {
                "added" => KongKind::Added,
                "concealed" => KongKind::Concealed,
                _ => KongKind::Open,
            }),
        },
        other => panic!("未知动作: {other}"),
    }
}

fn brief(a: Action) -> String {
    match a {
        Action::Discard { tile, declare } => format!(
            "discard {} {}",
            tile.id(),
            if declare { "declare" } else { "" }
        ),
        Action::Kong { tile, kind } => format!(
            "kong {} {}",
            tile.map(|t| t.id().to_string()).unwrap_or_default(),
            kind.map(|k| k.as_str()).unwrap_or_default()
        ),
        other => format!("{other:?}"),
    }
}

fn main() {
    let policy = Policy::default();
    let raw = include_str!("../../../corpus/corpus.json");
    let doc: Value = serde_json::from_str(raw).expect("corpus 是 JSON");
    let games = doc["games"].as_array().expect("有 games");
    let mut out = Vec::new();

    for game in games {
        let id = game["id"].as_u64().unwrap();
        let seed = game["seed"].as_u64().unwrap() as u32;
        let rules = Rules::preset(game["rule"].as_str().unwrap()).unwrap();
        let seats: Vec<SeatSpec> = crate::SEATS.iter().map(|n| SeatSpec::new(*n)).collect();
        let mut g = Game::new(rules, seed, seats, 0);
        g.start();
        let mut decisions = Vec::new();
        for act in game["actions"].as_array().unwrap() {
            let seat = act["s"].as_u64().unwrap() as usize;
            while let Some(p) = g.pending.clone() {
                let Some(tile) = p.forced() else { break };
                let s = p.acting_seat();
                let a = if g.can_self_win(s) {
                    Action::Win
                } else {
                    Action::discard(tile)
                };
                g.act(s, a).expect("报听自动出牌");
            }
            let mine = match g.pending.clone().expect("有 pending") {
                Pending::Turn { .. } => choose_turn_action_with(
                    &g,
                    seat,
                    Persona::for_seat(seat),
                    Difficulty::Normal,
                    policy,
                ),
                Pending::Claim { .. } => choose_claim(&g, seat, Persona::for_seat(seat)),
            };
            decisions.push(brief(mine));
            g.act(seat, parse_action(&act["a"]))
                .expect("记录里的动作应当合法");
        }
        out.push(serde_json::json!({ "id": id, "decisions": decisions }));
    }

    let doc = serde_json::json!({
        "note": "我们自己在这 563 个 corpus 局面上的答案。改 AI 之后重跑 examples/record_decisions.rs 并提交。",
        "policy": {
            "declare_bonus": policy.declare_bonus,
            "declare_bonus_per_declared": policy.declare_bonus_per_declared,
        },
        "games": out,
    });
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/corpus_decisions.json"
    );
    std::fs::write(path, serde_json::to_string_pretty(&doc).unwrap() + "\n").expect("写基线");
    println!("{path}：{} 局", out.len());
}

const SEATS: [&str; 4] = ["你", "老炮", "苏苏", "老陈"];
