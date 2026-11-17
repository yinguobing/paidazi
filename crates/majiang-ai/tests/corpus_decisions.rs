//! 决策回归基线：拿 corpus 里 12 局的 563 个局面，把 AI 的答案逐个钉住。
//!
//! corpus 的动作序列仍按原样施加（所以局面不变），但"答案"是我们自己的：
//! 2026-11-17 与 JS 脱钩之后，报听门槛和危险度都改过，旧答案不再是标准。
//! 现在这份基线由 `examples/record_decisions.rs` 生成 —— 改 AI 就重跑、提交，
//! 让"决策变了"留在提交里。
//!
//! 563 个局面覆盖四个预设、三种性格、碰/杠/报听/胡；AI 没有随机数，是逐位比对。

use majiang_ai::{Difficulty, Persona, Policy, choose_claim, choose_turn_action_with};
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
        SeatSpec::new("你"),
        SeatSpec::new("老炮"),
        SeatSpec::new("苏苏"),
        SeatSpec::new("老陈"),
    ]
}

#[test]
fn ai_在_corpus_的每一步都与基线一致() {
    let raw = include_str!("../../../corpus/corpus.json");
    let doc: Value = serde_json::from_str(raw).expect("corpus 是合法 JSON");
    let games = doc["games"].as_array().expect("有 games");
    let baseline_raw = include_str!("fixtures/corpus_decisions.json");
    let baseline: Value = serde_json::from_str(baseline_raw).expect("基线是合法 JSON");
    let policy = Policy::default();
    assert_eq!(
        baseline["policy"]["declare_bonus"].as_i64().unwrap() as i32,
        policy.declare_bonus,
        "基线的报听门槛跟当前 Policy 不一致：重跑 examples/record_decisions.rs"
    );
    assert_eq!(
        baseline["policy"]["declare_bonus_per_declared"]
            .as_i64()
            .unwrap() as i32,
        policy.declare_bonus_per_declared
    );

    let mut decisions = 0usize;
    for (game, base) in games
        .iter()
        .zip(baseline["games"].as_array().expect("基线的局"))
    {
        let id = game["id"].as_u64().unwrap();
        assert_eq!(base["id"].as_u64().unwrap(), id, "基线的局号对不上");
        let want: &Vec<Value> = base["decisions"].as_array().expect("决策列表");
        assert_eq!(want.len(), game["actions"].as_array().unwrap().len());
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
                Pending::Turn { .. } => {
                    choose_turn_action_with(&g, seat, persona, Difficulty::Normal, policy)
                }
                Pending::Claim { .. } => choose_claim(&g, seat, persona),
            };
            let theirs = parse_action(&act["a"]);
            assert_eq!(
                brief(mine),
                want[i].as_str().unwrap(),
                "#{id} 第 {i} 手（{} 座位{seat}）决策跟基线不一致：我方 {mine:?}",
                g.pending.as_ref().map(|p| p.kind_str()).unwrap_or("-")
            );
            decisions += 1;

            // 用记录里的动作推进，保证下一步的局面对得上
            g.act(seat, theirs).expect("记录里的动作应当合法");
        }
    }

    eprintln!("AI 决策基线：12 局 / {decisions} 个决策，全部一致");
}

/// 报听的人自己的回合：引擎不再替他摸打，这里按旧引擎的做法打完（每一步都是一张牌）。
fn play_declared(g: &mut Game, stop_before: usize) {
    while let Some(pending) = g.pending.clone() {
        let Some(tile) = pending.forced() else {
            return;
        };
        let seat = pending.acting_seat();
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
