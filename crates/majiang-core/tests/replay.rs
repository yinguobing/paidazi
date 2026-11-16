//! M3 验收：把 `corpus/corpus.json` 里的 12 局逐手重放，每一步的牌局指纹都必须对上。
//!
//! 这是整套移植里最值钱的一道闸：旧引擎把"谁做了什么 + 这一步之后的整个牌局 SHA256"
//! 记了下来。这里照着动作序列施加，每步之后算同样的指纹。任何一步分叉，测试直接指出
//! 第几局、第几手、什么动作、期望值 vs 实际值。
//!
//! 指纹与旧引擎 `export-corpus.mjs` 的 `stateHash` 逐字节一致 —— 覆盖牌墙张数、
//! 四家手牌计数、副露、弃牌、报听状态，加上最近 8 个事件。
//!
//! **和旧引擎分家的地方只有一处**：报听的人出牌。旧引擎在 `set_turn` 里替他摸打，
//! 一次 `act()` 能连着走好几家；现在引擎把这一步交回来（`Pending::Turn.forced`），
//! 上层一张一张演。牌局状态序列没有变 —— 所以这里替它把那几步白给的动作补上，
//! 补完以后指纹仍然逐字节对得上。这也是这次"脱钩"没把标准答案弄丢的原因：
//! 拆的是**节奏**，不是**规则**。

use majiang_core::engine::{Action, Game, KongKind, RoundResult, SeatSpec};
use majiang_core::rules::Rules;
use majiang_core::tile::Tile;
use serde_json::Value;

fn action_from(v: &Value) -> Action {
    let ty = v["type"].as_str().expect("动作有 type");
    match ty {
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
fn 重放_corpus_十二局逐手指纹一致() {
    let raw = include_str!("../../../corpus/corpus.json");
    let doc: Value = serde_json::from_str(raw).expect("corpus 是合法 JSON");
    let games = doc["games"].as_array().expect("有 games");
    assert_eq!(games.len(), 12, "corpus 应该是 12 局");

    let mut total_steps = 0usize;
    for game in games {
        let id = game["id"].as_u64().unwrap();
        let seed = game["seed"].as_u64().unwrap() as u32;
        let rule_key = game["rule"].as_str().unwrap();
        let rules = Rules::preset(rule_key).unwrap_or_else(|| panic!("#{id} 未知规则 {rule_key}"));

        let mut g = Game::new(rules, seed, seats(), 0);
        g.start();

        let actions = game["actions"].as_array().unwrap();
        let steps = game["steps"].as_array().unwrap();
        assert_eq!(
            actions.len(),
            steps.len(),
            "#{id} actions 与 steps 数量不一致"
        );

        for (i, (act, step)) in actions.iter().zip(steps.iter()).enumerate() {
            let seat = act["s"].as_u64().unwrap() as usize;
            // 上一步的尾巴：报听的人自己该打的那几张，替引擎走完
            play_declared(&mut g, Some(seat), &format!("#{id} 第 {i} 手之前"));
            let action = action_from(&act["a"]);
            g.act(seat, action)
                .unwrap_or_else(|e| panic!("#{id} 第 {i} 手 座位{seat} {action:?} 执行失败: {e}"));
            // 这一步的尾巴：旧引擎在同一次 act 里替报听的人打完的牌
            let next = actions.get(i + 1).and_then(|a| a["s"].as_u64());
            play_declared(
                &mut g,
                next.map(|n| n as usize),
                &format!("#{id} 第 {i} 手之后"),
            );
            let got = g.state_hash();
            let want = step.as_str().unwrap();
            assert_eq!(
                got,
                want,
                "#{id} 第 {i} 手 座位{seat} {action:?} 之后指纹分叉（手牌 {})",
                describe_hands(&g)
            );
            total_steps += 1;
        }

        // 结局与分数也要对上 —— 指纹不覆盖终局结果，这里单独比。
        let want_result = &game["result"];
        match (&g.result, want_result["type"].as_str()) {
            (Some(RoundResult::Win(w)), Some("win")) => {
                assert_eq!(
                    w.seat,
                    want_result["seat"].as_u64().unwrap() as usize,
                    "#{id} 胡牌座位"
                );
                assert_eq!(
                    w.base,
                    want_result["base"].as_i64().unwrap() as i32,
                    "#{id} 底分"
                );
            }
            (Some(RoundResult::Draw), Some("draw")) => {}
            (got, want) => panic!("#{id} 结局不一致: {got:?} vs {want:?}"),
        }

        let scores: Vec<i32> = g.players.iter().map(|p| p.score).collect();
        let want_scores: Vec<i32> = game["finalScores"]
            .as_array()
            .unwrap()
            .iter()
            .map(|n| n.as_i64().unwrap() as i32)
            .collect();
        assert_eq!(scores, want_scores, "#{id} 最终分数");
    }

    eprintln!("corpus 重放：12 局 / {total_steps} 手，指纹全部一致");
}

/// 报听的人到了自己的回合：引擎不再替他出牌，这里按旧引擎的做法替他打完。
///
/// `stop_before` 是"下一个真实动作属于谁" —— 走到那一家就停，免得抢在记录前面动手。
fn play_declared(g: &mut Game, stop_before: Option<usize>, stage: &str) {
    while let Some(pending) = g.pending.clone() {
        let Some(tile) = pending.forced() else {
            return;
        };
        let seat = pending.seat();
        if stop_before == Some(seat) {
            return;
        }
        let action = if g.can_self_win(seat) {
            Action::Win
        } else {
            Action::discard(tile)
        };
        g.act(seat, action)
            .unwrap_or_else(|e| panic!("{stage}：座位{seat} 报听自动出牌失败: {e}"));
    }
}

fn describe_hands(g: &Game) -> String {
    g.players
        .iter()
        .map(|p| {
            format!(
                "{}={} 副露{} 弃牌{} 听{}",
                p.seat,
                majiang_core::tile::counts_to_string(&p.hand),
                p.melds.len(),
                p.discards.len(),
                if p.declared { "是" } else { "否" }
            )
        })
        .collect::<Vec<_>>()
        .join(" | ")
}
