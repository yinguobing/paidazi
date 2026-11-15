//! 与旧引擎的"手牌分析"逐条对照（M1 验收的加强版）。
//!
//! 数据由 `tools/gen-hand-golden.mjs` 从 JS 版生成：200 手牌，包含成型牌、差一张的牌、
//! 随机牌、带副露的牌，并覆盖"场上已见牌"和不认七对/十三幺的配置。
//!
//! 这里改了规则实现，这个测试会立刻指出是哪一手、哪个量对不上。

use majiang_core::hand::{
    WinOpts, analyze_wait, can_win_standard, evaluate_discard, is_winning, shanten,
    shanten_standard, winning_tiles,
};
use majiang_core::tile::{Counts, TILE_TYPES, Tile, counts_to_string};
use serde_json::Value;

fn counts_from(v: &Value) -> Counts {
    let arr = v.as_array().expect("counts 是数组");
    assert_eq!(arr.len(), TILE_TYPES, "counts 长度不对");
    let mut c = [0u8; TILE_TYPES];
    for (i, n) in arr.iter().enumerate() {
        c[i] = n.as_u64().expect("counts 元素是整数") as u8;
    }
    c
}

fn tiles_from(v: &Value) -> Vec<Tile> {
    v.as_array()
        .expect("牌列表是数组")
        .iter()
        .map(|n| Tile::new(n.as_u64().expect("牌 id 是整数") as u8))
        .collect()
}

fn opts_from(v: &Value) -> WinOpts {
    WinOpts {
        seven_pairs: v["sevenPairs"].as_bool().unwrap_or(false),
        thirteen_orphans: v["thirteenOrphans"].as_bool().unwrap_or(false),
    }
}

#[test]
fn 手牌分析与旧引擎逐条一致() {
    let raw = include_str!("fixtures/hand-golden.json");
    let doc: Value = serde_json::from_str(raw).expect("fixture 是合法 JSON");
    let cases = doc["cases"].as_array().expect("有 cases");

    let mut checked = 0usize;
    let mut discard_checks = 0usize;
    for (idx, case) in cases.iter().enumerate() {
        let counts = counts_from(&case["counts"]);
        let mc = case["mc"].as_u64().expect("mc 是整数") as usize;
        let opts = opts_from(&case["opts"]);
        let seen = if case["seen"].is_null() {
            None
        } else {
            Some(counts_from(&case["seen"]))
        };
        let ctx = format!("case #{idx} mc={mc} hand={}", counts_to_string(&counts));
        let expect = &case["expect"];

        assert_eq!(
            shanten_standard(&counts, mc),
            expect["shantenStandard"].as_i64().unwrap() as i32,
            "{ctx}: shanten_standard"
        );
        assert_eq!(
            shanten(&counts, mc, opts),
            expect["shanten"].as_i64().unwrap() as i32,
            "{ctx}: shanten"
        );
        assert_eq!(
            winning_tiles(&counts, mc, opts, seen.as_ref()),
            tiles_from(&expect["winningTiles"]),
            "{ctx}: winning_tiles"
        );
        assert_eq!(
            is_winning(&counts, mc, opts),
            expect["isWinning"].as_bool().unwrap(),
            "{ctx}: is_winning"
        );

        for d in expect["discards"].as_array().expect("discards 是数组") {
            let tile = Tile::new(d["tile"].as_u64().unwrap() as u8);
            let got = evaluate_discard(&counts, tile, mc, opts, seen.as_ref(), true);
            assert_eq!(
                got.shanten,
                d["shanten"].as_i64().unwrap() as i32,
                "{ctx}: 打 {} 的向听",
                tile
            );
            assert_eq!(
                got.waits,
                tiles_from(&d["waits"]),
                "{ctx}: 打 {} 的听张",
                tile
            );
            assert_eq!(
                got.effective,
                tiles_from(&d["effective"]),
                "{ctx}: 打 {} 的有效牌",
                tile
            );
            assert_eq!(
                got.ukeire,
                d["ukeire"].as_i64().unwrap() as i32,
                "{ctx}: 打 {} 的有效张数",
                tile
            );
            discard_checks += 1;
        }

        for w in expect["waits"].as_array().expect("waits 是数组") {
            let tile = Tile::new(w["tile"].as_u64().unwrap() as u8);
            let want = w["wait"].as_str();
            let got = analyze_wait(&counts, tile, mc, opts).map(|x| x.label());
            assert_eq!(got, want, "{ctx}: 胡 {} 的听牌型", tile);
        }

        checked += 1;
    }

    assert!(checked > 150, "对照样本太少了：{checked}");
    assert!(discard_checks > 500, "打牌评估样本太少了：{discard_checks}");
    eprintln!("手牌分析对照：{checked} 手牌 / {discard_checks} 次打牌评估，全部一致");
}

/// 顺带把"标准形判定"单独再压一遍：随机 14 张能不能胡，跟 JS 的 canWinStandard 对齐。
///
/// 这条走的是另一条路径（不经过七对/十三幺），所以单独留一份数据没必要 ——
/// 上面 fixture 里的 isWinning 已经覆盖。这里只是给 `can_win_standard` 一个直接的回归位。
#[test]
fn 标准形判定的形状约束() {
    let mut c = [0u8; TILE_TYPES];
    c[0] = 4; // 四张一样，没有将
    assert!(!can_win_standard(&c, 0));
    let mut c = [0u8; TILE_TYPES];
    c[0] = 2;
    c[1] = 3;
    c[2] = 3;
    c[3] = 3;
    c[4] = 3;
    // 将 + 四个刻子 = 4 组面子 + 1 对将，成立
    assert!(can_win_standard(&c, 0));
}
