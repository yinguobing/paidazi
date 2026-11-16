//! M4 验收：拿 corpus 里 12 局的每一个决策对答案。
//!
//! corpus 的每一步都记了"当时谁做了什么" —— 那些动作是 JS 版 AI 想出来的。
//! 这里让 Rust 版 AI 在同一个局面上重新想一遍，必须给出同一个动作。
//! 563 个决策、四个预设、三种性格、碰/杠/报听/胡全都在里面。
//!
//! 旧版 AI 没有随机数，所以这是逐位比对，不是"差不多"。

use majiang_ai::{Difficulty, Persona, choose_claim, choose_turn_action};
use majiang_core::engine::{Action, Game, KongKind, Pending, SeatSpec};
use majiang_core::rules::Rules;
use majiang_core::tile::Tile;
use serde_json::Value;

fn parse_action(v: &Value) -> Action {
    match v["type"].as_str().expect("动作有 type") {
        "discard" => Action::Discard {
            tile: Tile::new(v["tile"].as_u64().expect("discard 有牌") as u8),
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

fn seats() -> Vec<SeatSpec> {
    vec![
        SeatSpec::new("你", false),
        SeatSpec::new("老炮", false),
        SeatSpec::new("苏苏", false),
        SeatSpec::new("老陈", false),
    ]
}

#[test]
fn ai_在_corpus_的每一步都做出同一个决策() {
    let raw = include_str!("../../../corpus/corpus.json");
    let doc: Value = serde_json::from_str(raw).expect("corpus 是合法 JSON");
    let games = doc["games"].as_array().expect("有 games");

    let mut decisions = 0usize;
    for game in games {
        let id = game["id"].as_u64().unwrap();
        let seed = game["seed"].as_u64().unwrap() as u32;
        let rules = Rules::preset(game["rule"].as_str().unwrap()).unwrap();

        let mut g = Game::new(rules, seed, seats(), 0);
        g.start();

        for (i, act) in game["actions"].as_array().unwrap().iter().enumerate() {
            let seat = act["s"].as_u64().unwrap() as usize;
            // 报听的人到了自己回合：引擎现在把这步交回来（`forced`），
            // 这里替它走完，好让 pending 停在记录里的那一家上。
            play_declared(&mut g, seat);
            let persona = Persona::for_seat(seat);
            let mine = match g.pending.clone().expect("有 pending") {
                Pending::Turn { .. } => choose_turn_action(&g, seat, persona, Difficulty::Normal),
                Pending::Claim { .. } => choose_claim(&g, seat, persona),
            };
            let theirs = parse_action(&act["a"]);
            assert_eq!(
                brief(mine),
                brief(theirs),
                "#{id} 第 {i} 手（{} 座位{seat}）AI 决策不一致：我方 {mine:?} / JS {theirs:?}",
                g.pending.as_ref().map(|p| p.kind_str()).unwrap_or("-")
            );
            decisions += 1;

            // 用记录里的动作推进，保证下一步的局面对得上
            g.act(seat, theirs).expect("记录里的动作应当合法");
        }
    }

    eprintln!("AI 决策对照：12 局 / {decisions} 个决策，与 JS 版完全一致");
}

/// 报听的人自己的回合：引擎不再替他摸打，这里按旧引擎的做法打完（每一步都是一张牌）。
fn play_declared(g: &mut Game, stop_before: usize) {
    while let Some(pending) = g.pending.clone() {
        let Some(tile) = pending.forced() else {
            return;
        };
        let seat = pending.seat();
        if seat == stop_before {
            return;
        }
        let action = if g.can_self_win(seat) {
            Action::Win
        } else {
            Action::discard(tile)
        };
        g.act(seat, action).expect("报听自动出牌不该失败");
    }
}

/// 只比有意义的字段：claim 的杠不带牌，字面量不该影响判定。
fn brief(a: Action) -> String {
    match a {
        Action::Discard { tile, declare } => {
            format!(
                "discard {} {}",
                tile.id(),
                if declare { "declare" } else { "" }
            )
        }
        Action::Kong { tile, kind } => format!(
            "kong {} {}",
            tile.map(|t| t.id().to_string()).unwrap_or_default(),
            kind.map(|k| k.as_str()).unwrap_or_default()
        ),
        other => format!("{other:?}"),
    }
}
