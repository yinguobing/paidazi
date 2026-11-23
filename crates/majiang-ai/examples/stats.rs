//! 牌力体检：跑 N 局四 AI 自播，量荒庄率、报听率、番种分布。
//!
//! 旧仓库 `tools/stats.mjs` 的对应物，口径逐个照抄：
//! 同一个 seed 序列（`seed * 2654435761 mod 2^32`）、同样的默认规则（山西）、
//! 同样四个座位都按"老陈"打（`autoPlay` 的默认性格就是老陈 —— 这点容易看漏）。
//!
//! ```text
//! cargo run -p majiang-ai --example stats -- 400
//! cargo run -p majiang-ai --example stats -- 400 rotation   # 三个性格轮换
//! ```

use std::collections::BTreeMap;

use majiang_ai::{Difficulty, Persona, choose_claim, choose_turn_action};
use majiang_core::engine::{EventKind, Game, Pending, RoundResult, SeatSpec};
use majiang_core::hand::shanten;
use majiang_core::rules::is_quemen;
use majiang_core::tile::Counts;

/// 16 张：庄 14 张起手 + 之后摸 15 张，等于"牌局过了一轮半"。
const TARGET_DRAWS: usize = 16;

fn main() {
    let n: usize = std::env::args()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .unwrap_or(400);
    let rotation = std::env::args().nth(2).as_deref() == Some("rotation");
    // 第三个别参数可以指定规矩：`stats 400 rotation koudian`。
    // 默认跟游戏一致（扣点子）；要跟旧数字对照就传 `shanxi`。
    let rule_key = std::env::args()
        .nth(3)
        .unwrap_or_else(|| "koudian".to_string());
    let rules = majiang_core::rules::Rules::preset(&rule_key)
        .unwrap_or_else(|| panic!("不认识的规矩 {rule_key}"));
    // 第四个别参数可以改缺门：`stats 200 x koudian hard`
    let rules = match std::env::args().nth(4).as_deref() {
        Some("hard") => rules.with_quemen(majiang_core::rules::Quemen::Hard),
        Some("bonus") => rules.with_quemen(majiang_core::rules::Quemen::Bonus),
        Some("off") | None => rules,
        Some(other) => panic!("缺门只认 off/hard/bonus，不是 {other}"),
    };

    let seats = || {
        ["A", "B", "C", "D"]
            .iter()
            .map(|n| SeatSpec::new(*n))
            .collect::<Vec<_>>()
    };
    let persona_of: fn(usize) -> Persona = if rotation {
        Persona::for_seat
    } else {
        |_| Persona::Laochen
    };

    let mut draws = 0usize;
    let mut wins = 0usize;
    let mut self_draws = 0usize;
    let mut quemen = 0usize;
    let mut qinglong = 0usize;
    let mut kong_flower = 0usize;
    let mut waits: BTreeMap<&'static str, usize> = BTreeMap::new();
    let mut base_sum = 0i32;
    let mut declared = 0usize;
    let mut declared_won = 0usize;
    let mut declared_dealt_in = 0usize;
    // 未报听者点炮：这才是危险度建模真正能影响的那一半（报听者锁死，没得选）
    let mut undeclared_dealt_in = 0usize;
    let mut events = 0usize;
    let mut draw_shanten: BTreeMap<i32, usize> = BTreeMap::new();
    let mut sampled16 = 0usize;
    let mut tenpai16 = 0usize;

    for seed in 1..=n as u64 {
        let mixed = ((seed.wrapping_mul(2_654_435_761)) & 0xffff_ffff) as u32;
        let mut g = Game::new(rules.clone(), mixed, seats(), 0);
        g.start();
        events += g.log.len();

        // 庄家起手就是 14 张，但开局那次没发 draw 事件，这里补记一次。
        let mut draw_counts = [0usize; 4];
        draw_counts[g.dealer] = 1;

        let mut steps = 0;
        while let Some(pending) = g.pending.clone() {
            if steps > 5000 {
                panic!("牌局没有终止");
            }
            steps += 1;
            let seat = pending.acting_seat();
            let persona = persona_of(seat);
            let action = match pending {
                Pending::Turn { .. } => choose_turn_action(&g, seat, persona, Difficulty::Fox),
                Pending::Claim { .. } => choose_claim(&g, seat, persona),
            };
            let batch = g.act(seat, action).expect("合法动作");
            events += batch.len();

            // 数每个座位摸了多少张，并在第 16 张之后看牌形
            for (i, ev) in batch.iter().enumerate() {
                if ev.kind != EventKind::Draw {
                    continue;
                }
                let s = ev.seat.expect("draw 有座位");
                draw_counts[s] += 1;
                if draw_counts[s] != TARGET_DRAWS {
                    continue;
                }
                if let Some(hand) = hand_after_draw(&g, &batch, i, s) {
                    sampled16 += 1;
                    let p = &g.players[s];
                    if shanten(&hand, p.melds.len(), g.win_opts()) <= 0 {
                        tenpai16 += 1;
                    }
                }
            }
        }

        let declared_seats: Vec<usize> = g
            .players
            .iter()
            .filter(|p| p.declared)
            .map(|p| p.seat)
            .collect();
        declared += declared_seats.len();

        match &g.result {
            Some(RoundResult::Draw) | None => {
                draws += 1;
                for p in &g.players {
                    let sh = shanten(&p.hand, p.melds.len(), g.win_opts());
                    *draw_shanten.entry(sh).or_default() += 1;
                }
            }
            Some(RoundResult::Win(w)) => {
                wins += 1;
                base_sum += w.base;
                if w.self_draw {
                    self_draws += 1;
                }
                if declared_seats.contains(&w.seat) {
                    declared_won += 1;
                }
                if let Some(from) = w.from {
                    if declared_seats.contains(&from) {
                        declared_dealt_in += 1;
                    } else {
                        undeclared_dealt_in += 1;
                    }
                }
                let p = &g.players[w.seat];
                if is_quemen(&p.hand, &p.melds) {
                    quemen += 1;
                }
                for f in &w.fan {
                    match f.name {
                        "青龙" => qinglong += 1,
                        "杠上开花" => kong_flower += 1,
                        "吊张" | "边张" | "夹张" => *waits.entry(f.name).or_default() += 1,
                        _ => {}
                    }
                }
            }
        }
    }

    let pct = |a: usize, b: usize| {
        if b == 0 {
            "—".to_string()
        } else {
            format!("{:.1}%", a as f64 / b as f64 * 100.0)
        }
    };

    println!(
        "样本：{n} 局，平均 {:.0} 个事件/局\n",
        events as f64 / n as f64
    );
    println!("荒庄率        {}   ({}/{})", pct(draws, n), draws, n);
    println!(
        "自摸占胡牌    {}   ({}/{})",
        pct(self_draws, wins),
        self_draws,
        wins
    );
    if wins > 0 {
        println!("平均底分      {:.1}", base_sum as f64 / wins as f64);
    }
    println!();
    println!(
        "缺门率        {}   ← 软条件，低说明 AI 根本没在追缺门",
        pct(quemen, wins)
    );
    println!("青龙出现      {}", pct(qinglong, wins));
    println!("杠上开花      {}", pct(kong_flower, wins));
    println!();
    println!("报听人次/局   {:.2}", declared as f64 / n as f64);
    println!(
        "报听后胡牌    {}   ← 应该接近 100%",
        pct(declared_won, wins)
    );
    println!(
        "报听后点炮    {}   ← 报听即锁死，降不到 0；看趋势",
        pct(declared_dealt_in, wins)
    );
    println!(
        "未报听点炮    {}   ← 危险度建模真正能动的那一半",
        pct(undeclared_dealt_in, wins)
    );
    println!();
    println!(
        "摸 16 张听牌  {}   ({}/{})  ← PLAN §2 的 45% 基线",
        pct(tenpai16, sampled16),
        tenpai16,
        sampled16
    );
    if !draw_shanten.is_empty() {
        let total: usize = draw_shanten.values().sum();
        let parts: Vec<String> = draw_shanten
            .iter()
            .map(|(k, v)| format!("{k}向听 {}", pct(*v, total)))
            .collect();
        println!("荒庄时向听    {}", parts.join("  "));
    }
    if !waits.is_empty() {
        let total: usize = waits.values().sum();
        let parts: Vec<String> = waits
            .iter()
            .map(|(k, v)| format!("{k} {}", pct(*v, total)))
            .collect();
        println!("听牌型分布    {}", parts.join("  "));
    }
}

/// 第 `i` 个事件是 `seat` 的第 16 次摸牌时，他手上那 14 张的样子。
///
/// 报听的人摸完立刻自动打牌，手牌已经少了一张 —— 把打出去的那张加回来才是
/// "摸完之后、还没打"的牌形。
fn hand_after_draw(
    g: &Game,
    batch: &[majiang_core::engine::Event],
    i: usize,
    seat: usize,
) -> Option<Counts> {
    let mut hand = g.players[seat].hand;
    let after = batch.get(i + 1..).unwrap_or(&[]);
    if let Some(ev) = after.iter().find(|e| e.seat == Some(seat)) {
        if ev.kind == EventKind::Discard
            && let Some(t) = ev.tile
        {
            hand[t.id()] += 1;
        }
        if ev.kind == EventKind::Win || ev.kind == EventKind::Kong {
            return None; // 已经被这一手改变了牌形，不参与统计
        }
    }
    // 摸牌之后手上必然是 3n+2 张；不是就说明中间还发生了别的事
    if g.players[seat]
        .hand
        .iter()
        .map(|&n| n as usize)
        .sum::<usize>()
        % 3
        != 2
        && hand.iter().map(|&n| n as usize).sum::<usize>() % 3 != 2
    {
        return None;
    }
    Some(hand)
}
