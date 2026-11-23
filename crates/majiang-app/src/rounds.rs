//! 多局状态：庄位、圈、一将打几局。
//!
//! **这块是规则，不是表现。** `play.rs` 只管一局怎么打（摸、打、碰、杠、胡），
//! "这一局完了下一局怎么开"归这里 —— 以前它和建局、ECS 粘在一起，
//! 想单独验证"连庄算不算坐满一个庄位"就得起一张桌子。
//!
//! 为什么不进 core：core 只管一局（摸、打、碰、杠、胡、算分），"一将怎么走"
//! 是坐在桌边的人关心的事。放 app 还有个好处：core 的回归基线（corpus 逐手重放）
//! 不会被多局逻辑污染。
//!
//! 规则，一句话一条：
//!
//! - 一圈 = 四个庄位各坐一次（东家 → 南家 → 西家 → 北家），**连庄不消耗庄位**
//! - 庄家胡（自摸、点炮、抢杠）连庄；别家胡下庄；**荒庄连庄**
//! - 四个庄位坐满进下一圈（东 → 南 → 西 → 北），北圈坐完 = **一将打完**

use majiang_core::engine::RoundResult;

/// 一将里跨局的那点状态。
///
/// 本局的分在 `game.players[i].score`，这里只放"之前几局攒下的" + 走到哪儿了。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Series {
    /// 第几局（从 0 数）。连庄也 +1 —— 它只用来换洗牌种子和写"第 N 局"，
    /// 不是"坐了几个庄位"（那个是 `zhuang_done`）。
    pub round_no: u32,
    /// 本圈已经坐满的庄位数（0..=3）。连庄不推进。
    pub zhuang_done: usize,
    /// 一将（四圈）打完了：结算面板只显示总分，按钮换成"再来一将"
    pub match_over: bool,
    /// 之前几局的累计分（跨局）
    pub carry: [i32; 4],
}

/// 下一局怎么开。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NextRound {
    pub dealer: usize,
    pub circle: usize,
}

impl Series {
    /// 一将总账：之前几局 + 本局。`round(i)` 给第 i 家的本局分。
    pub fn totals(&self, round: impl Fn(usize) -> i32) -> [i32; 4] {
        std::array::from_fn(|i| self.carry[i] + round(i))
    }

    /// 一局打完：本局分记进累计，推进庄位/圈。返回下一局怎么开（`None` = 一将打完）。
    ///
    /// 纯逻辑：不建牌局、不碰 ECS，`play::next_round` 拿结果去开局。
    pub fn finish_round(
        &mut self,
        result: Option<&RoundResult>,
        dealer: usize,
        circle: usize,
        round: impl Fn(usize) -> i32,
    ) -> Option<NextRound> {
        // 一将已经打完了：再点"下一局"也不该往前走（分数更不该再加一遍）
        if self.match_over {
            return None;
        }
        let keep = keep_dealer(result, dealer);
        let (next_dealer, zhuang_done, next_circle) =
            advance(dealer, self.zhuang_done, circle, keep);
        self.carry = self.totals(round);
        self.zhuang_done = zhuang_done;
        match next_circle {
            Some(circle) => {
                self.round_no += 1;
                Some(NextRound {
                    dealer: next_dealer,
                    circle,
                })
            }
            None => {
                self.match_over = true;
                None
            }
        }
    }

    /// 一将打完以后重开：分数清零、回东圈、东家坐庄。
    pub fn reset(&mut self) {
        *self = Series::default();
    }
}

/// 这一局的庄家连庄吗？庄家胡（含抢杠）和荒庄都连庄，别家胡就下庄。
pub fn keep_dealer(result: Option<&RoundResult>, dealer: usize) -> bool {
    match result {
        Some(RoundResult::Win(w)) => w.seat == dealer,
        _ => true,
    }
}

/// 一局结束后庄位怎么走：`(庄家, 本圈坐完的庄位数, 下一圈)`。
///
/// `circle` 是这一局打的圈（0=东 … 3=北）。四个庄位坐满返回 `None` —— 一将打完。
pub fn advance(
    dealer: usize,
    zhuang_done: usize,
    circle: usize,
    keep: bool,
) -> (usize, usize, Option<usize>) {
    if keep {
        return (dealer, zhuang_done, Some(circle));
    }
    let dealer = (dealer + 1) % 4;
    let done = zhuang_done + 1;
    if done < 4 {
        return (dealer, done, Some(circle));
    }
    let next = circle + 1;
    if next < 4 {
        (dealer, 0, Some(next))
    } else {
        (dealer, 0, None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use majiang_core::engine::WinResult;
    use majiang_core::tile::Tile;

    /// 造一个"某家胡了"的结果（只关心座位，别的字段随便填）。
    fn win_by(seat: usize) -> Option<RoundResult> {
        Some(RoundResult::Win(WinResult {
            seat,
            self_draw: true,
            from: None,
            tile: Tile::new(0),
            hand: vec![Tile::new(0)],
            melds: Vec::new(),
            after_kong: false,
            base: 4,
            fan: Vec::new(),
            bao_three: false,
        }))
    }

    /// 一圈 = 四个庄位；连庄不消耗庄位；北圈坐满 = 一将打完。
    #[test]
    fn 四个庄位一圈连庄不算坐满() {
        // 东家坐庄，东家连庄三次：还在东圈第一个庄位
        let (dealer, done, circle) = advance(0, 0, 0, true);
        assert_eq!((dealer, done, circle), (0, 0, Some(0)));
        // 别家胡：下庄，坐满一个庄位
        assert_eq!(advance(0, 0, 0, false), (1, 1, Some(0)));
        // 一路坐满四个庄位：进南圈，庄位从头算
        assert_eq!(advance(3, 3, 0, false), (0, 0, Some(1)));
        // 北圈坐满：没有下一圈 = 一将打完
        assert_eq!(advance(3, 3, 3, false), (0, 0, None));
    }

    /// 一局打完把分记进累计，`round_no` 跟着涨（连庄也涨）。
    #[test]
    fn 一局打完记分并推进() {
        let mut s = Series::default();
        let next = s.finish_round(win_by(1).as_ref(), 0, 0, |i| (i as i32 + 1) * 10);
        assert_eq!(
            next,
            Some(NextRound {
                dealer: 1,
                circle: 0
            })
        );
        assert_eq!(s.round_no, 1);
        assert_eq!(s.zhuang_done, 1);
        assert_eq!(s.carry, [10, 20, 30, 40]);
        assert!(!s.match_over);
        // 连庄：庄位不推进，但局数照涨
        let mut s = Series::default();
        s.finish_round(win_by(0).as_ref(), 0, 0, |_| 1);
        assert_eq!(s.zhuang_done, 0);
        assert_eq!(s.round_no, 1);
        assert_eq!(s.carry, [1; 4]);
    }

    /// 北圈坐满：一将打完，分进累计，不再开下一局。
    #[test]
    fn 北圈打完一将结束() {
        let mut s = Series {
            round_no: 11,
            zhuang_done: 3,
            ..Series::default()
        };
        let next = s.finish_round(win_by(2).as_ref(), 3, 3, |_| 5);
        assert_eq!(next, None);
        assert!(s.match_over);
        assert_eq!(s.carry, [5; 4]);
        assert_eq!(s.round_no, 11, "一将打完以后局数不再自己涨");
        // 打完了再点"下一局"不会又往前走一局，分也不会再加一遍
        assert_eq!(s.finish_round(None, 0, 3, |_| 1), None);
        assert_eq!(s.carry, [5; 4]);
    }

    /// 一将总账 = 之前几局 + 本局；重开一将清零。
    #[test]
    fn 总分和重开() {
        let s = Series {
            carry: [10, -4, 6, 0],
            ..Series::default()
        };
        assert_eq!(s.totals(|i| i as i32), [10, -3, 8, 3]);
        let mut s = s;
        s.reset();
        assert_eq!(s, Series::default());
        assert_eq!(s.totals(|_| 0), [0; 4]);
    }

    /// 打满一整将：16 局起（连庄会多），每局四家分数**零和**，一将总分也零和。
    ///
    /// 这是把引擎 + 多局状态 + AI 串起来跑的唯一一条端到端测试。分数是这套规矩里
    /// 最容易悄悄算错的东西（自摸三家付、点炮一家付、杠上开花加番、荒庄不动分），
    /// 而"四家加起来不为零"不会在单局测试里露出来。
    #[test]
    fn 打满一整将四家零和() {
        use majiang_ai::{Difficulty, Persona, auto_play};
        use majiang_core::engine::{Game, SeatSpec};
        use majiang_core::rules::Rules;

        let mut series = Series::default();
        let mut dealer = 0usize;
        let mut circle = 0usize;
        let mut rounds = 0usize;

        loop {
            let seed = (series.round_no + 1).wrapping_mul(2_654_435_761);
            let seats: Vec<SeatSpec> = crate::play::SEAT_NAMES
                .iter()
                .map(|name| SeatSpec::new(*name))
                .collect();
            let mut g = Game::new(Rules::shanxi(), seed, seats, dealer);
            g.circle = circle;
            auto_play(&mut g, &|_| Persona::Laochen, Difficulty::Fox, 5000).expect("自播不该卡住");

            let scores: Vec<i32> = g.players.iter().map(|p| p.score).collect();
            assert_eq!(
                scores.iter().sum::<i32>(),
                0,
                "第 {} 局分数不零和：{scores:?}",
                series.round_no + 1
            );

            let next = series.finish_round(g.result.as_ref(), dealer, circle, |i| scores[i]);
            rounds += 1;
            assert!(rounds < 200, "一将打不完，像是有死循环");
            match next {
                Some(n) => {
                    dealer = n.dealer;
                    circle = n.circle;
                }
                None => break,
            }
        }

        assert!(series.match_over, "应该打满四圈");
        assert!(rounds >= 16, "一将至少 16 局，实际 {rounds}");
        let totals = series.totals(|_| 0);
        assert_eq!(totals.iter().sum::<i32>(), 0, "一将总分不零和：{totals:?}");
    }

    /// 荒庄也算"这一局完了"，庄家连庄（不打牌的人没胡，庄位不转）。
    #[test]
    fn 荒庄连庄() {
        assert!(keep_dealer(Some(&RoundResult::Draw), 2));
        assert!(keep_dealer(None, 2));
        assert!(keep_dealer(win_by(2).as_ref(), 2));
        assert!(!keep_dealer(win_by(3).as_ref(), 2));
    }
}
