//! 听牌提示：报听之后在等哪几张、还剩几张。
//!
//! 真麻将靠记牌，电子版多数会给提示 —— 这里做成三档（`MJ3D_HINT`），默认只给
//! "已经报听了，在等什么"，想自己算的可以关掉。

use majiang_core::engine::Game;
use majiang_core::hand::winning_tiles;
use majiang_core::tile::Tile;

/// 提示档位。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Hint {
    /// 什么都不提示
    Off,
    /// 报听之后说清在等哪几张、还剩几张
    #[default]
    Tenpai,
    /// 再加上"打这张能听什么"（悬停即算）
    Full,
}

impl Hint {
    pub fn parse(raw: Option<&str>) -> Self {
        match raw.map(str::trim).unwrap_or("") {
            "" | "tenpai" | "1" => Hint::Tenpai,
            "off" | "0" | "none" => Hint::Off,
            "full" | "2" | "all" => Hint::Full,
            _ => Hint::Tenpai,
        }
    }

    pub fn at_least_tenpai(self) -> bool {
        matches!(self, Hint::Tenpai | Hint::Full)
    }
}

/// 打掉 `discard` 之后听什么：`(那张牌, 还剩几张)`。
///
/// 剩几张 = 4 − 明面上的（弃牌/副露）− 自己手里还留着的。看得见的信息，不算牌墙。
pub fn waits_after(game: &Game, seat: usize, discard: Tile) -> Vec<(Tile, usize)> {
    let p = &game.players[seat];
    if p.hand[discard.id()] == 0 {
        return Vec::new();
    }
    let mut hand = p.hand;
    hand[discard.id()] -= 1;
    let seen = game.seen_by();
    waits(game, seat, &hand)
        .into_iter()
        .map(|t| {
            let gone = seen[t.id()] as usize + p.hand[t.id()] as usize;
            (t, 4usize.saturating_sub(gone))
        })
        .collect()
}

/// 这手 3n+1 的牌在等什么 —— **只算按规矩真能胡的**。
///
/// `winning_tiles` 只看牌形，硬缺门（榆次）这种规矩不在牌形里：三门数牌都在
/// 也能报出一堆"等张"，可 `can_win_on` 对它们一律 false。以前提示就照着这个列表念，
/// 玩家看到"听二万、五万（余 8 张）"，报完听却永远胡不了。
fn waits(game: &Game, seat: usize, hand13: &majiang_core::tile::Counts) -> Vec<Tile> {
    let p = &game.players[seat];
    let seen = game.seen_by();
    let mut c = *hand13;
    winning_tiles(hand13, p.melds.len(), game.win_opts(), Some(&seen))
        .into_iter()
        .filter(|t| {
            c[t.id()] += 1;
            let ok = game.satisfies_win_rules(seat, &c);
            c[t.id()] -= 1;
            ok
        })
        .collect()
}

/// "3 筒 / 6 筒（余 5 张）"。
/// 这家人**现在这副手牌**在等什么（手牌已经锁死成 13 张时用）。
///
/// 为什么要它：`waits_after` 是"打掉某张之后听什么"，只在轮到自己出牌那一瞬有用。
/// 报听以后是**别人在打、你在等** —— 那段时间才是玩家最想看提示的时候，所以要有
/// 一个"就着现在的手牌算"的入口（用户 2026-11-20："听牌提示我好像从没见过"）。
pub fn waits_of(game: &Game, seat: usize) -> Vec<(Tile, usize)> {
    let p = &game.players[seat];
    let seen = game.seen_by();
    waits(game, seat, &p.hand)
        .into_iter()
        .map(|t| {
            let gone = seen[t.id()] as usize + p.hand[t.id()] as usize;
            (t, 4usize.saturating_sub(gone))
        })
        .collect()
}

pub fn describe(waits: &[(Tile, usize)]) -> String {
    if waits.is_empty() {
        return String::new();
    }
    let names: Vec<String> = waits.iter().map(|(t, _)| t.name().to_string()).collect();
    let left: usize = waits.iter().map(|(_, n)| *n).sum();
    format!("{}（余 {left} 张）", names.join(" / "))
}

#[cfg(test)]
mod tests {
    use super::*;
    use majiang_core::engine::{Game, Pending, Phase, SeatSpec, TurnOptions};
    use majiang_core::rules::Rules;
    use majiang_core::tile::{Counts, Tile};

    fn game_with(hand: &[u8]) -> Game {
        let seats: Vec<SeatSpec> = ["你", "下家", "对家", "上家"]
            .iter()
            .map(|n| SeatSpec::new(*n))
            .collect();
        let mut g = Game::new(Rules::shanxi(), 7, seats, 0);
        let mut counts: Counts = [0u8; 34];
        for &t in hand {
            counts[t as usize] += 1;
        }
        g.players[0].hand = counts;
        g.phase = Phase::Turn;
        g.pending = Some(Pending::Turn {
            seat: 0,
            drawn: None,
            after_pong: false,
            after_kong: false,
            options: TurnOptions::default(),
        });
        g
    }

    /// 条子 123 456 789 + 筒子 123 + 单张 5 筒 + 一张东风：
    /// 打东风就单吊 5 筒（自己手里一张，还剩三张）
    #[test]
    fn 打掉多余的那张能算出听什么() {
        let g = game_with(&[
            18, 19, 20, 21, 22, 23, 24, 25, 26, // 1-9 条
            9, 10, 11, // 1 2 3 筒
            13, // 5 筒
            27, // 东
        ]);
        let waits = waits_after(&g, 0, Tile::new(27));
        assert_eq!(waits.len(), 1, "只该等 5 筒：{waits:?}");
        assert_eq!(waits[0].0, Tile::new(13));
        assert_eq!(waits[0].1, 3, "四张里自己压着一张，还剩三张");
        assert!(describe(&waits).contains("余 3 张"));
    }

    /// 打不出去的牌（手里没有）不该算出东西来
    #[test]
    fn 手里没有的牌不算听() {
        let g = game_with(&[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 9, 27, 28]);
        assert!(waits_after(&g, 0, Tile::new(33)).is_empty());
    }

    /// 档位：默认给听牌提示，`off` 全关。
    #[test]
    fn 档位解析() {
        assert_eq!(Hint::parse(None), Hint::Tenpai);
        assert_eq!(Hint::parse(Some("off")), Hint::Off);
        assert_eq!(Hint::parse(Some("full")), Hint::Full);
        assert_eq!(Hint::parse(Some("乱写")), Hint::Tenpai);
        assert!(!Hint::Off.at_least_tenpai());
        assert!(Hint::Tenpai.at_least_tenpai());
    }
}
