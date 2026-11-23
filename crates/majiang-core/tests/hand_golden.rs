//! 与旧引擎的"手牌分析"逐条对照（M1 验收的加强版）。
//!
//! 数据由 `tools/gen-hand-golden.mjs` 从 JS 版生成：200 手牌，包含成型牌、差一张的牌、
//! 随机牌、带副露的牌，并覆盖"场上已见牌"和不认七对/十三幺的配置。
//!
//! 这里改了规则实现，这个测试会立刻指出是哪一手、哪个量对不上。
//!
//! **向听数只保证"不比旧引擎差"**（2026-11-23 用户拍板"以牌理为准"）：
//! 旧引擎的向听算法**没有嵌张搭子**（`c[i]`+`c[i+2]`），`123m456m789m55p 1s3s`
//! 这种已经是听牌的牌被算成 1 向听。补上这一条以后，凡是靠嵌张能少一向的手牌，
//! 我们都会比旧引擎低 1 —— 这是**改对了**，不是回归。所以 `shanten*` 与
//! `discards[].shanten` 改成断言 `ours <= theirs`；`winningTiles` / `isWinning` /
//! `waits` 这些纯牌形的量仍然逐条对齐。各自差多少记在 `min(旧, 新)` 的统计里。
//!
//! **已知的一处故意不一致**（2026-11-23 用户拍板按国标）：第 31 条
//! `123345m 23444488s` 胡三万时，旧引擎报「边张」，我们报 `None`（两面，不算番）——
//! 这张牌既是 12 等 3 的边张，也是 45 等 3 的两面，有歧义就不吃边/嵌张的番。
//! fixture 里那一格已经改成 `null`，别按旧引擎改回去。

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
    // 旧引擎缺嵌张搭子，这些手牌的向听我们更低（改对了）
    let mut better = 0usize;
    // 旧引擎看不出来、我们现在多认出来的打牌评估（同一个道理：改对了）
    let mut discard_richer = 0usize;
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

        // 向听：我们只可能**更低**（旧引擎缺嵌张搭子）。低多少要有个数，
        // 差太多说明算法整体跑偏了，不只是"多认出一种搭子"。
        let old_std = expect["shantenStandard"].as_i64().unwrap() as i32;
        let our_std = shanten_standard(&counts, mc);
        assert!(
            our_std <= old_std,
            "{ctx}: shanten_standard 变差了：我们 {our_std}，旧引擎 {old_std}"
        );
        assert!(
            our_std >= old_std - 4,
            "{ctx}: 比旧引擎低得太多（{our_std} vs {old_std}）—— 算法可能算错了"
        );
        if our_std < old_std {
            better += 1;
        }
        let old_sh = expect["shanten"].as_i64().unwrap() as i32;
        let our_sh = shanten(&counts, mc, opts);
        assert!(
            our_sh <= old_sh,
            "{ctx}: shanten 变差了：我们 {our_sh}，旧引擎 {old_sh}"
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
            // 每一条都算"验过一次"；下面有些量因为"我们比旧引擎认得更多"而没法逐字节比，
            // 那是**覆盖面**的问题，不是没验 —— 所以计数放在这里。
            discard_checks += 1;
            let old_shanten = d["shanten"].as_i64().unwrap() as i32;
            assert!(
                got.shanten <= old_shanten,
                "{ctx}: 打 {} 的向听变差了：我们 {}，旧引擎 {old_shanten}",
                tile,
                got.shanten
            );
            // 向听对不上就是"嵌张搭子"那一类：听张/有效牌都是它推出来的，不再逐条比
            if got.shanten != old_shanten {
                discard_richer += 1;
                continue;
            }
            assert_eq!(
                got.waits,
                tiles_from(&d["waits"]),
                "{ctx}: 打 {} 的听张",
                tile
            );
            // 有效牌：旧引擎是它的**子集**（又多认出嵌张那一类）。
            // 旧的找到的我们必须也都找到 —— 少了就是退步。
            let old_eff = tiles_from(&d["effective"]);
            for t in &old_eff {
                assert!(
                    got.effective.contains(t),
                    "{ctx}: 打 {} 的 {} 以前算有效牌，现在不算了",
                    tile,
                    t.name()
                );
            }
            let old_uke = d["ukeire"].as_i64().unwrap() as i32;
            assert!(
                got.ukeire >= old_uke,
                "{ctx}: 打 {} 的有效张数变少：{} < {old_uke}",
                tile,
                got.ukeire
            );
            if got.ukeire != old_uke {
                discard_richer += 1;
                continue; // 多认出来的那些，逐条比就没意义了
            }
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
    // 逐字节对齐的那部分不能只剩几条：差分太多就说明"改对了"这个说法站不住
    assert!(
        discard_checks - discard_richer > 300,
        "能跟旧引擎逐条对上的评估太少了：{}",
        discard_checks - discard_richer
    );
    eprintln!(
        "手牌分析对照：{checked} 手牌 / {discard_checks} 次打牌评估         （{better} 手的向听更低、{discard_richer} 次评估多认出嵌张 —— 旧引擎缺这条）"
    );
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
