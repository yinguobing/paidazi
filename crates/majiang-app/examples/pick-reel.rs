//! 挑一局适合拍片的牌谱：碰、杠、胡都真发生，而且胡得早。
//!
//! 宣传片中段要拍"摸牌 → 碰 → 杠 → 胡"。可这三样都是稀疏事件
//! （11 局自播实测：碰 1.7 次/局、杠 0.64 次/局、胡 0.55 次/局，见 `closeup.rs`），
//! 现场碰运气拍不到 —— 引擎是确定性的（同种子同牌墙），所以先搜牌谱，
//! 再拿 `MJ3D_REPLAY` 把这一局重放出来拍。这样中段和结尾的胡是**同一局**，
//! 不是几段不相干的片段拼出来的。
//!
//! ```text
//! cargo run --release -p majiang-app --example pick-reel -- 600 footage/reel.json
//! ```
//!
//! 输出：按"胡之前打了几张牌"升序的候选表（越小越适合塞进一分钟），
//! 以及第一名写成的牌谱文件 —— 直接给 `MJ3D_REPLAY=` 就能放。

use std::fs;

use majiang_ai::{Difficulty, Persona, choose_claim, choose_turn_action};
use majiang_app::play::SEAT_NAMES;
use majiang_app::replay::Record;
use majiang_core::engine::{EventKind, Game, Pending, Phase, SeatSpec};
use majiang_core::rules::Rules;

/// 一局自播的成果。座位跟着 `SEAT_NAMES`：0 是玩家，1/2/3 是三位牌搭子。
struct Reel {
    seed: u32,
    ended: bool,
    /// 一共打出了几张牌
    discards: usize,
    /// 碰发生在"已经打出第几张"时
    pongs: Vec<usize>,
    kongs: Vec<usize>,
    winner: Option<usize>,
    self_draw: bool,
    record: Record,
}

/// 四家都按"老陈"打一整局（跟 `session.rs` 里那条测试同一套）。
fn play(seed: u32) -> Reel {
    let seats: Vec<SeatSpec> = SEAT_NAMES.iter().map(|n| SeatSpec::new(*n)).collect();
    let mut game = Game::new(Rules::shanxi(), seed, seats, 0);
    game.start();
    let mut record = Record::new(seed, 0, 0, "shanxi");
    let mut guard = 0;
    while let Some(pending) = game.pending.clone() {
        guard += 1;
        if guard > 6000 {
            break;
        }
        let seat = pending.acting_seat();
        let action = match pending {
            Pending::Turn { .. } => {
                choose_turn_action(&game, seat, Persona::Laochen, Difficulty::Fox)
            }
            Pending::Claim { .. } => choose_claim(&game, seat, Persona::Laochen),
        };
        // 报听那家"白给的一步"不要记：重放会自己补，记了就成打两遍。
        let forced = game.pending.as_ref().and_then(|p| p.forced()).is_some();
        if game.act(seat, action).is_err() {
            break;
        }
        if !forced {
            record.push(seat, action);
        }
    }

    let mut discards = 0;
    let (mut pongs, mut kongs) = (Vec::new(), Vec::new());
    let (mut winner, mut self_draw) = (None, false);
    for e in &game.log {
        match e.kind {
            EventKind::Discard => discards += 1,
            EventKind::Pong => pongs.push(discards),
            EventKind::Kong => kongs.push(discards),
            EventKind::Win => {
                winner = e.seat;
                self_draw = e.self_draw;
            }
            _ => {}
        }
    }
    record.hash = game.state_hash();
    Reel {
        seed,
        ended: matches!(game.phase, Phase::Ended),
        discards,
        pongs,
        kongs,
        winner,
        self_draw,
        record,
    }
}

fn line(r: &Reel) -> String {
    let who = r
        .winner
        .map(|w| {
            format!(
                "{}{}",
                SEAT_NAMES[w],
                if r.self_draw { "自摸" } else { "胡" }
            )
        })
        .unwrap_or_else(|| "荒庄".into());
    let pong_at: Vec<String> = r.pongs.iter().map(|n| n.to_string()).collect();
    let kong_at: Vec<String> = r.kongs.iter().map(|n| n.to_string()).collect();
    format!(
        "seed {:>6}  出牌 {:>3}  碰 {} 处[{}]  杠 {} 处[{}]  赢家 {}",
        r.seed,
        r.discards,
        r.pongs.len(),
        pong_at.join(","),
        r.kongs.len(),
        kong_at.join(","),
        who
    )
}

fn main() {
    let mut args = std::env::args().skip(1);
    let games: u32 = args.next().and_then(|s| s.parse().ok()).unwrap_or(200);
    let out = args.next().unwrap_or_else(|| "footage/reel.json".into());

    let reels: Vec<Reel> = (1..=games).map(play).collect();

    let ended = reels.iter().filter(|r| r.ended).count();
    let wins = reels.iter().filter(|r| r.winner.is_some()).count();
    let mut hits: Vec<&Reel> = reels
        .iter()
        .filter(|r| r.ended && r.winner.is_some() && !r.pongs.is_empty() && !r.kongs.is_empty())
        .collect();
    hits.sort_by_key(|r| r.discards);

    println!(
        "{} 局：打完 {}、分出胜负 {}、碰+杠+胡 三样齐的 {}",
        games,
        ended,
        wins,
        hits.len()
    );
    if hits.is_empty() {
        println!("一局都没凑齐 —— 放宽条件（只要求杠+胡，或者只要求碰+胡）再看。");
        return;
    }
    println!("\n按「胡之前打了几张」升序：");
    for r in hits.iter().take(12) {
        println!("  {}", line(r));
    }

    let best = hits[0];
    let text = serde_json::to_string_pretty(&best.record.to_json()).expect("牌谱要能序列化");
    if let Some(dir) = std::path::Path::new(&out).parent() {
        let _ = fs::create_dir_all(dir);
    }
    fs::write(&out, text).expect("写牌谱");
    println!("\n写成 {}（{} 步动作）", out, best.record.steps.len());
    println!("拍：MJ3D_REPLAY={out} MJ3D_AUTOSTART=1 ./target/release/paidazi");
}
