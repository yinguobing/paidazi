//! 圈风刻。
//!
//! 本地规矩只认圈风：这一圈那张风牌成刻 +2 分，门风一概不算。
//! 旧引擎（JS 那套）没有风的概念，所以预设里 `house.circle_wind` 是 0 ——
//! 这些用例自己按"这桌玩圈风"打开（`rules.house`），验证"只跟圈有关、跟庄位无关"。

use majiang_core::engine::Action;
use majiang_core::meld::{Meld, MeldKind};
use majiang_core::rules::Rules;
use majiang_core::score::score_win;
use majiang_core::tile::{Counts, Tile, to_counts};

const fn man(n: u8) -> u8 {
    n - 1
}
const fn pin(n: u8) -> u8 {
    8 + n
}
/// 东南西北 = 27..30。
const fn wind(n: u8) -> u8 {
    26 + n
}

fn counts(ids: &[u8]) -> Counts {
    let tiles: Vec<Tile> = ids.iter().map(|&id| Tile::new(id)).collect();
    to_counts(&tiles)
}

/// 这桌玩圈风刻（2 分）的规则。
fn rules_with_circle_wind() -> Rules {
    let mut rules = Rules::shanxi();
    rules.house.circle_wind = 2;
    rules
}

/// 底分 + 番种名，方便断言。
fn score(
    counts: &Counts,
    melds: &[Meld],
    seat: usize,
    circle: usize,
    rules: &Rules,
) -> (i32, Vec<&'static str>) {
    let win = counts
        .iter()
        .enumerate()
        .find(|(_, n)| **n > 0)
        .map(|(id, _)| id)
        .unwrap_or(0) as u8;
    let r = score_win(
        counts,
        melds,
        Some(Tile::new(win.min(33))),
        true,
        seat,
        0,
        circle,
        false,
        rules,
    );
    (r.base, r.fan.iter().map(|f| f.name).collect())
}

/// 手里三张圈风也算刻。
#[test]
fn 手里三张圈风成刻() {
    // 东东东 + 123m 456m 123p + 99p（14 张）
    let hand = counts(&[
        wind(1),
        wind(1),
        wind(1),
        man(1),
        man(2),
        man(3),
        man(4),
        man(5),
        man(6),
        pin(1),
        pin(2),
        pin(3),
        pin(9),
        pin(9),
    ]);
    let rules = rules_with_circle_wind();

    // 东圈：算圈风刻
    let (base_east, names) = score(&hand, &[], 0, 0, &rules);
    assert!(names.contains(&"圈风刻"), "东圈应该有圈风刻：{names:?}");
    // 南圈：同一手牌不算（圈风换人了）
    let (base_south, names) = score(&hand, &[], 0, 1, &rules);
    assert!(!names.contains(&"圈风刻"), "南圈不该有圈风刻：{names:?}");
    // 自摸翻倍：2 分的圈风刻变成 4 分
    assert_eq!(
        base_east - base_south,
        4,
        "差的就是圈风刻那两分（自摸翻倍）"
    );
}

/// 碰出来的圈风也成刻；四张的杠一样算。
#[test]
fn 碰和杠都算圈风刻() {
    let rules = rules_with_circle_wind();
    // 碰东：手里 123m 456m 123p + 99p
    let hand = counts(&[
        man(1),
        man(2),
        man(3),
        man(4),
        man(5),
        man(6),
        pin(1),
        pin(2),
        pin(3),
        pin(9),
        pin(9),
    ]);
    for kind in [
        MeldKind::Pong,
        MeldKind::Kong,
        MeldKind::Ankong,
        MeldKind::Added,
    ] {
        let melds = [Meld::new(kind, Tile::new(wind(1)), 0)];
        let (_, names) = score(&hand, &melds, 0, 0, &rules);
        assert!(
            names.contains(&"圈风刻"),
            "{kind:?} 出来的圈风也得算：{names:?}"
        );
    }
}

/// 不是这一圈的风牌不成刻 —— 只认圈风，不认门风。
#[test]
fn 只认圈风不认别的风() {
    let rules = rules_with_circle_wind();
    // 南南南 + 123m 456m 123p + 99p
    let hand = counts(&[
        wind(2),
        wind(2),
        wind(2),
        man(1),
        man(2),
        man(3),
        man(4),
        man(5),
        man(6),
        pin(1),
        pin(2),
        pin(3),
        pin(9),
        pin(9),
    ]);
    // 东圈：南不是圈风，一分都不给（门风一概不算）
    let (_, names) = score(&hand, &[], 0, 0, &rules);
    assert!(!names.contains(&"圈风刻"), "东圈不该有圈风刻：{names:?}");
    // 南圈：同一手牌就成了圈风刻
    let (_, names) = score(&hand, &[], 0, 1, &rules);
    assert!(names.contains(&"圈风刻"), "南圈应该算：{names:?}");
}

/// 番值关着（旧引擎那套）就一分不加。
#[test]
fn 关掉圈风就照旧算() {
    let rules = rules_with_circle_wind();
    let hand = counts(&[
        wind(1),
        wind(1),
        wind(1),
        man(1),
        man(2),
        man(3),
        man(4),
        man(5),
        man(6),
        pin(1),
        pin(2),
        pin(3),
        pin(9),
        pin(9),
    ]);
    let (on, _) = score(&hand, &[], 0, 0, &rules);
    let mut off = rules.clone();
    off.house.circle_wind = 0;
    let (base, names) = score(&hand, &[], 0, 0, &off);
    assert!(!names.contains(&"圈风刻"), "{names:?}");
    assert_eq!(on - base, 4, "差的就是关掉的那两分（自摸翻倍）");
}

/// 客户端就是这么拼规则的：预设 + 本机规矩。
/// 这条钉住"预设本身不算、盖一下才不算跑偏"。
#[test]
fn 预设加本机规矩才算圈风() {
    let preset = Rules::preset("shanxi").unwrap();
    assert_eq!(preset.house.circle_wind, 0, "预设必须跟旧引擎一致");
    let hand = counts(&[
        wind(1),
        wind(1),
        wind(1),
        man(1),
        man(2),
        man(3),
        man(4),
        man(5),
        man(6),
        pin(1),
        pin(2),
        pin(3),
        pin(9),
        pin(9),
    ]);
    let (plain, names) = score(&hand, &[], 0, 0, &preset);
    assert!(!names.contains(&"圈风刻"), "{names:?}");
    let house = preset.with_circle_wind(2);
    let (scored, names) = score(&hand, &[], 0, 0, &house);
    assert!(names.contains(&"圈风刻"), "{names:?}");
    assert_eq!(scored - plain, 4, "自摸翻倍：+2 分 → +4 底分");
}

/// 端到端：一局里东圈胡了带东刻的牌，`WinResult` 里能看到这笔分。
#[test]
fn 引擎会把圈记进算番() {
    use majiang_core::engine::{Game, Pending, Phase, SeatSpec};

    let seats = vec![
        SeatSpec::new("你"),
        SeatSpec::new("下家"),
        SeatSpec::new("对家"),
        SeatSpec::new("上家"),
    ];
    // 手里：东东东 + 123m 456m 123p + 99p，摸到 9p 自摸
    let hand = counts(&[
        wind(1),
        wind(1),
        wind(1),
        man(1),
        man(2),
        man(3),
        man(4),
        man(5),
        man(6),
        pin(1),
        pin(2),
        pin(3),
        pin(9),
    ]);
    let run = |circle: usize| {
        let mut g = Game::new(rules_with_circle_wind(), 1, seats.clone(), 0);
        g.circle = circle;
        g.players[0].hand = hand;
        g.players[0].hand[pin(9) as usize] += 1;
        g.players[0].last_drawn = Some(Tile::new(pin(9)));
        // 山西规矩：不报听不能胡。这条测试以前靠的是"引擎不校验 Win"那个漏洞 ——
        // 2026-11-23 把裁判补上以后，得老老实实先报听。
        g.players[0].declared = true;
        g.phase = Phase::Turn;
        g.turn = 0;
        g.pending = Some(Pending::Turn {
            seat: 0,
            drawn: Some(Tile::new(pin(9))),
            after_pong: false,
            after_kong: false,
            options: g.turn_options(0),
        });
        g.act(0, Action::Win).expect("应该能自摸");
        match g.result {
            Some(majiang_core::engine::RoundResult::Win(w)) => {
                (w.base, w.fan.iter().map(|f| f.name).collect::<Vec<_>>())
            }
            other => panic!("应该胡了：{other:?}"),
        }
    };

    let (base_east, fan_east) = run(0);
    let (base_south, fan_south) = run(1);
    assert!(fan_east.contains(&"圈风刻"), "{fan_east:?}");
    assert!(!fan_south.contains(&"圈风刻"), "{fan_south:?}");
    assert_eq!(base_east - base_south, 4, "自摸翻倍：2 分变 4 分");
}
