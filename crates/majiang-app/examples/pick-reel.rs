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
use majiang_core::dice::Dice;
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

/// 四家按**游戏里的身份**打一整局。骰子也要照游戏里掷的那一颗来
/// （骰子定开牌位置 = 切墙张数，切了几张就是另一副牌）。
///
/// 以前这里给四家都用老陈，图省事 —— 但那样搜出来的牌谱跟游戏里实际会打出来的
/// 是两局牌：`driver::ai_driver` 是 `Persona::for_seat(seat)`，座位不同性格不同，
/// 出牌就不同。要拿这个种子去拍片，就得照游戏的口径来。
fn play(seed: u32, dice: Dice) -> Reel {
    let seats: Vec<SeatSpec> = SEAT_NAMES.iter().map(|n| SeatSpec::new(*n)).collect();
    let mut game = Game::with_dice(Rules::shanxi(), seed, seats, 0, Some(dice));
    game.start();
    let mut record = Record::new(seed, 0, 0, "shanxi");
    record.dice = Some(dice);
    let mut guard = 0;
    while let Some(pending) = game.pending.clone() {
        guard += 1;
        if guard > 6000 {
            break;
        }
        let seat = pending.acting_seat();
        // 按**游戏里的身份**算：`driver::ai_driver` 用的是 `Persona::for_seat(seat)`。
        // 四个座位都用老陈的话，搜出来的牌谱是另一局牌，种子拿去拍片对不上。
        let action = match pending {
            Pending::Turn { .. } => {
                choose_turn_action(&game, seat, Persona::for_seat(seat), Difficulty::Fox)
            }
            Pending::Claim { .. } => choose_claim(&game, seat, Persona::for_seat(seat)),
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
    // 骰子：`2,3` 这样给。不掷骰子（切 0 张）跟游戏里对不上 —— 游戏每局都掷。
    let dice = match args.next() {
        Some(spec) => {
            let (a, b) = spec.split_once(',').expect("骰子写成 2,3");
            Dice::new(
                a.trim().parse().expect("骰子点数"),
                b.trim().parse().expect("骰子点数"),
            )
        }
        None => Dice::new(2, 3),
    };

    let reels: Vec<Reel> = (1..=games).map(|s| play(s, dice)).collect();

    let ended = reels.iter().filter(|r| r.ended).count();
    let wins = reels.iter().filter(|r| r.winner.is_some()).count();
    let mut hits: Vec<&Reel> = reels
        .iter()
        .filter(|r| r.ended && r.winner.is_some() && !r.pongs.is_empty() && !r.kongs.is_empty())
        .collect();
    hits.sort_by_key(|r| r.discards);

    println!(
        "{} 局（骰子 {} + {}）：打完 {}、分出胜负 {}、碰+杠+胡 三样齐的 {}",
        games,
        dice.a,
        dice.b,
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
