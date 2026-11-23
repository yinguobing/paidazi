//! 算番与旧引擎逐条对照（M2 验收的一部分）。
//!
//! corpus 重放只比底分，番种明细错了也能过；这里用 `tools/gen-score-golden.mjs`
//! 从 JS 版生成的 120 手能胡的牌（覆盖四套预设、自摸/点炮、庄家、杠、杠上开花），
//! 逐条比对底分与番种明细。
//!
//! **两处故意的偏差**（fixture 里的 `amendments` 记着，2026-11-23 用户拍板按国标）：
//! 第 41、63 条旧引擎报了「夹张」，但那个等张同时也能拆成两面 ——
//! 听牌型有歧义时不算边张/嵌张的番，所以这两条去掉了 1 番（底分 6→4、8→6）。

use majiang_core::meld::{Meld, MeldKind};
use majiang_core::rules::Rules;
use majiang_core::score::{FanValue, score_win};
use majiang_core::tile::{Counts, TILE_TYPES, Tile};
use serde_json::Value;

fn counts_from(v: &Value) -> Counts {
    let arr = v.as_array().expect("counts 是数组");
    assert_eq!(arr.len(), TILE_TYPES);
    let mut c = [0u8; TILE_TYPES];
    for (i, n) in arr.iter().enumerate() {
        c[i] = n.as_u64().unwrap() as u8;
    }
    c
}

fn melds_from(v: &Value, seat: usize) -> Vec<Meld> {
    v.as_array()
        .expect("melds 是数组")
        .iter()
        .map(|m| {
            let kind = match m["type"].as_str().expect("副露有 type") {
                "pong" => MeldKind::Pong,
                "kong" => MeldKind::Kong,
                "ankong" => MeldKind::Ankong,
                "added" => MeldKind::Added,
                other => panic!("未知副露 {other}"),
            };
            Meld::new(kind, Tile::new(m["tile"].as_u64().unwrap() as u8), seat)
        })
        .collect()
}

#[test]
fn 算番与旧引擎逐条一致() {
    let raw = include_str!("fixtures/score-golden.json");
    let doc: Value = serde_json::from_str(raw).expect("fixture 是合法 JSON");
    let cases = doc["cases"].as_array().expect("有 cases");

    for (idx, case) in cases.iter().enumerate() {
        let rule_key = case["rule"].as_str().unwrap();
        let rules: Rules = Rules::preset(rule_key).unwrap_or_else(|| panic!("未知预设 {rule_key}"));
        let counts = counts_from(&case["counts"]);
        let seat = case["seat"].as_u64().unwrap() as usize;
        let melds = melds_from(&case["melds"], seat);
        let win_tile = Tile::new(case["winTile"].as_u64().unwrap() as u8);
        let got = score_win(
            &counts,
            &melds,
            Some(win_tile),
            case["selfDraw"].as_bool().unwrap(),
            seat,
            case["dealer"].as_u64().unwrap() as usize,
            // 旧引擎没有圈风：预设的 `house.circle_wind` 是 0，圈给什么都没影响
            0,
            case["afterKong"].as_bool().unwrap(),
            &rules,
        );

        let ctx = format!(
            "case #{idx} {} 副露{} 胡{}",
            rule_key,
            melds.len(),
            win_tile.name()
        );
        assert_eq!(
            got.base,
            case["expect"]["base"].as_i64().unwrap() as i32,
            "{ctx}: 底分"
        );

        let want: Vec<(String, String)> = case["expect"]["fan"]
            .as_array()
            .unwrap()
            .iter()
            .map(|f| {
                (
                    f["name"].as_str().unwrap().to_string(),
                    match &f["value"] {
                        Value::String(s) => s.clone(),
                        other => other.as_i64().unwrap().to_string(),
                    },
                )
            })
            .collect();
        let mine: Vec<(String, String)> = got
            .fan
            .iter()
            .map(|f| {
                (
                    f.name.to_string(),
                    match f.value {
                        FanValue::Points(n) => n.to_string(),
                        FanValue::Double => "×2".to_string(),
                    },
                )
            })
            .collect();
        assert_eq!(mine, want, "{ctx}: 番种明细");
    }

    eprintln!("算番对照：{} 手，底分与番种明细全部一致", cases.len());
}
