//! 牌堆守恒：整副牌 **34 种 × 4 张 = 136**，任何时刻都不能多出来。
//!
//! 为什么值得单独测：区域张数（弃牌 20/家、副露 4 组、手牌 14…）这些上限
//! 只有在"牌堆守得住"的前提下才有意义。牌从牌墙 → 手牌 → 弃牌/副露，每一步
//! 都只是**搬家**。用户提过两次"数量不对"，所以把这条做成不变量。

use majiang_ai::{Difficulty, Persona, choose_claim, choose_turn_action};
use majiang_core::engine::{Game, Pending, SeatSpec};
use majiang_core::rules::Rules;
use majiang_core::tile::{Counts, TILE_TYPES, Tile};

/// 盘点桌面上的所有牌：牌墙 + 手牌 + 副露 + 弃牌。
fn tally(game: &Game) -> Counts {
    let mut c = [0u8; TILE_TYPES];
    for &t in &game.wall {
        c[t.id()] += 1;
    }
    for p in &game.players {
        for (id, &n) in p.hand.iter().enumerate() {
            c[id] += n;
        }
        for m in &p.melds {
            c[m.tile.id()] += m.kind.visible_tiles();
        }
        for &d in &p.discards {
            c[d.id()] += 1;
        }
    }
    c
}

fn total(c: &Counts) -> usize {
    c.iter().map(|&n| n as usize).sum()
}

fn new_game(seed: u32) -> Game {
    let seats = ["A", "B", "C", "D"]
        .iter()
        .map(|n| SeatSpec::new(*n))
        .collect();
    let mut g = Game::new(Rules::shanxi(), seed, seats, (seed as usize) % 4);
    g.start();
    g
}

/// 打一整局，每一步都验：同一种牌不超过 4 张、总数不超过 136。
#[test]
fn 整副牌守恒_每种不超过四张() {
    let mut games = 0;
    for seed in 1..=12u32 {
        let mut g = new_game(seed.wrapping_mul(2_654_435_761));
        let mut steps = 0;
        while let Some(pending) = g.pending.clone() {
            assert!(steps < 5000, "seed {seed} 打不完，像是死循环");
            let seat = pending.acting_seat();
            let persona = Persona::for_seat(seat);
            let action = match pending {
                Pending::Turn { .. } => choose_turn_action(&g, seat, persona, Difficulty::Normal),
                Pending::Claim { .. } => choose_claim(&g, seat, persona),
            };
            g.act(seat, action)
                .unwrap_or_else(|e| panic!("seed {seed} 座位{seat} {action:?} 失败: {e}"));

            let c = tally(&g);
            for (id, &n) in c.iter().enumerate() {
                assert!(
                    n <= 4,
                    "seed {seed} 第 {steps} 步：{} 出现了 {n} 张（整副牌只有 4 张）",
                    Tile::new(id as u8).name()
                );
            }
            let t = total(&c);
            assert!(
                t <= 136,
                "seed {seed} 第 {steps} 步：桌上盘出 {t} 张，比整副牌还多"
            );
            steps += 1;
        }
        games += 1;
    }
    assert_eq!(games, 12);
}

/// 开局那一刻：四家 13 张 + 庄家已摸的那张（53）+ 牌墙 83 = 136，每种恰好 4 张。
#[test]
fn 开局四家各十三张_牌墙八十三张() {
    for seed in 1..=8u32 {
        let g = new_game(seed.wrapping_mul(1_103_515_245));
        let hands: usize = g.players.iter().map(|p| p.hand_size()).sum();
        // 发完 13 张，庄家立刻摸一张 —— 所以是 53 / 83，不是 52 / 84
        assert_eq!(hands, 53, "seed {seed} 起手应该 4 × 13 + 庄家摸的 1");
        assert_eq!(g.wall.len(), 83, "seed {seed} 牌墙应该 136 - 53 = 83");
        let c = tally(&g);
        assert_eq!(total(&c), 136, "seed {seed} 开局总数");
        for (id, &n) in c.iter().enumerate() {
            assert_eq!(
                n,
                4,
                "seed {seed} 开局 {} 不是 4 张",
                Tile::new(id as u8).name()
            );
        }
    }
}
