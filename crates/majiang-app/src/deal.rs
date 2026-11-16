//! 开局发牌动画的排程。
//!
//! 引擎发牌是一张一轮轮着发（`Game::start`：四家转 13 圈，庄家再补一张），
//! 真实牌桌是"四张一把"：抓一把、换下家、抓一把。这里只做一件事 —— 把引擎
//! 的"一张一轮"重新按四张一组排时间轴，牌和顺序都不动。
//!
//! 纯数据 + 纯时间函数，好在测试里把顺序、间隔、总时长逐条量出来；
//! 真正摆牌、飞牌那一段在 `play::sync_scene`。

use majiang_core::engine::Game;
use majiang_core::tile::Tile;

/// 一把抓几张。真实牌桌上四张。
const GROUP_SIZE: usize = 4;
/// 同一把里前一张和后一张的间隔
const TILE_STAGGER: f32 = 0.03;
/// 从上家换到下家的间隔
const SEAT_SLOT: f32 = 0.06;
/// 一把抓完再等一口
const GROUP_PAUSE: f32 = 0.09;
/// 一手牌抓完到下一手开始（四家各一把）
const GROUP_LEN: f32 = SEAT_SLOT * GROUP_SIZE as f32 + GROUP_PAUSE;
/// 一张牌从牌墙飞到手牌要多久
pub const FLY: f32 = 0.20;

/// 发一张牌：谁、是整副牌墙里的第几张、什么时候出发。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DealStep {
    pub seat: usize,
    /// 这是整副牌墙里的第几张（0 起）。牌墙是一条线，一段取完再取下一段，
    /// 所以起点就是这个序号本身：`scene::wall_slot(source_index)`
    pub source_index: usize,
    pub tile: Tile,
    /// 出发时刻（秒，还没按 `MJ3D_ANIM_SCALE` 缩放）
    pub delay: f32,
}

/// 一局开局的发牌计划。重建场景时演一次就丢掉。
#[derive(Clone, Debug, Default)]
pub struct DealPlan {
    pub steps: Vec<DealStep>,
}

impl DealPlan {
    /// 照引擎的规则算一遍：牌墙前 53 张怎么发。
    ///
    /// 必须在 `Game::start()` **之前**调用 —— 发完牌牌墙就短了。
    pub fn for_game(game: &Game) -> Self {
        let deal_count = game.rules.deal_count as usize;
        let wall_front: Vec<Tile> = game.wall.iter().take(deal_count * 4 + 1).copied().collect();
        Self {
            steps: deal_steps(&wall_front, deal_count, game.dealer),
        }
    }

    /// 最后一张出发的时刻
    pub fn last_delay(&self) -> f32 {
        self.steps.iter().map(|s| s.delay).fold(0.0, f32::max)
    }

    /// 整场发牌演完要多久
    pub fn total(&self) -> f32 {
        self.last_delay() + FLY
    }
}

/// 发牌顺序 → 时间轴。`wall_front` 是发牌前的牌墙前 `deal_count*4+1` 张。
pub fn deal_steps(wall_front: &[Tile], deal_count: usize, dealer: usize) -> Vec<DealStep> {
    let mut steps = Vec::with_capacity(deal_count * 4 + 1);
    for round in 0..deal_count {
        for k in 0..GROUP_SIZE {
            // 牌墙要是比预期短（不该发生），就发到这儿为止
            let Some(&tile) = wall_front.get(round * 4 + k) else {
                return steps;
            };
            steps.push(DealStep {
                seat: (dealer + k) % 4,
                source_index: round * 4 + k,
                tile,
                delay: round_delay(round, k),
            });
        }
    }
    // 庄家多一张：接在这一轮最后一家之后（k = 4 就是"最后一家再往后"）
    if let Some(&tile) = wall_front.get(deal_count * 4) {
        steps.push(DealStep {
            seat: dealer,
            source_index: deal_count * 4,
            tile,
            delay: round_delay(deal_count, GROUP_SIZE),
        });
    }
    steps
}

/// 第 `round` 轮里第 `k` 家的出发时刻（`k` = 4 表示这一轮发完之后）。
pub fn round_delay(round: usize, k: usize) -> f32 {
    let group = round / GROUP_SIZE;
    let within = round % GROUP_SIZE;
    group as f32 * GROUP_LEN + k as f32 * SEAT_SLOT + within as f32 * TILE_STAGGER
}

#[cfg(test)]
mod tests {
    use super::*;
    use majiang_core::engine::{Game, SeatSpec};
    use majiang_core::rules::Rules;

    fn fresh_game(seed: u32) -> Game {
        let seats = vec![
            SeatSpec::new("你", true),
            SeatSpec::new("老炮", false),
            SeatSpec::new("苏苏", false),
            SeatSpec::new("老陈", false),
        ];
        Game::new(Rules::shanxi(), seed, seats, 0)
    }

    /// 一张一张轮着发的引擎顺序 → 每家各 `deal_count` 张、庄家多一张。
    #[test]
    fn 发牌计划跟引擎发出来的牌对得上() {
        for seed in [0, 7, 12345] {
            let mut game = fresh_game(seed);
            let plan = DealPlan::for_game(&game);
            let deal_count = game.rules.deal_count as usize;
            assert_eq!(plan.steps.len(), deal_count * 4 + 1);

            game.start();
            // 计划里每家收到的牌 = 发完之后手里那 13/14 张
            for (seat, player) in game.players.iter().enumerate() {
                let mut dealt: Vec<u8> = plan
                    .steps
                    .iter()
                    .filter(|s| s.seat == seat)
                    .map(|s| s.tile.id() as u8)
                    .collect();
                dealt.sort_unstable();
                let hand = majiang_core::tile::from_counts(&player.hand);
                let mut want: Vec<u8> = hand.iter().map(|t| t.id() as u8).collect();
                want.sort_unstable();
                assert_eq!(dealt, want, "座位 {seat} 发的牌对不上");
            }
        }
    }

    /// 每家每轮正好一张，四家轮流；庄家的第 14 张排在最后。
    #[test]
    fn 四家轮流一家一张() {
        let game = fresh_game(3);
        let plan = DealPlan::for_game(&game);
        let dealer = game.dealer;
        let deal_count = game.rules.deal_count as usize;
        for round in 0..deal_count {
            for k in 0..4 {
                let step = plan.steps[round * 4 + k];
                assert_eq!(step.seat, (dealer + k) % 4);
                assert_eq!(step.source_index, round * 4 + k, "发牌顺序就是牌墙的顺序");
            }
        }
        let extra = plan.steps[deal_count * 4];
        assert_eq!(extra.seat, dealer);
        assert_eq!(extra.source_index, deal_count * 4);
        assert!(
            extra.delay > plan.steps[deal_count * 4 - 1].delay,
            "庄家补的那张要发在最后"
        );
    }

    /// 时间轴：一把之内四家依次出发；组与组之间留停顿；整场一秒多演完。
    #[test]
    fn 时间轴是一把一把来的() {
        let game = fresh_game(11);
        let plan = DealPlan::for_game(&game);
        // 同一轮里 k 越大越晚
        assert!(round_delay(0, 0) < round_delay(0, 1));
        assert!(
            round_delay(3, 3) < round_delay(4, 0),
            "换组要等这一组最后一张发完"
        );
        assert!(
            round_delay(4, 0) - round_delay(3, 3) > TILE_STAGGER,
            "换组要多停一口"
        );
        // 一把之内四家连着抓：一组的跨度也就一张牌飞一个来回的时间，别拖成排队
        let spread = round_delay(3, 3) - round_delay(0, 0);
        assert!(
            spread < FLY * 2.0,
            "一把四家要连着一起来，实际跨度 {spread:.3}s"
        );

        let total = plan.total();
        assert!(
            (1.2..2.5).contains(&total),
            "整场发牌应当一秒多，实际 {total:.2}s"
        );
        // 第一张立刻出发（不能等着）
        assert!(plan.steps.iter().map(|s| s.delay).fold(f32::MAX, f32::min) < 0.01);

        // 每家自己那一把是连着来的：第一组四张在一张牌飞行的时间里全出发
        let first_group: Vec<f32> = plan
            .steps
            .iter()
            .filter(|s| s.seat == 0)
            .map(|s| s.delay)
            .take(4)
            .collect();
        assert_eq!(first_group.len(), 4);
        let seat_span = first_group[3] - first_group[0];
        assert!(
            seat_span < FLY,
            "一把四张要贴着一起抓，实际跨度 {seat_span:.3}s"
        );
        // 每家的出发时刻各自单调（不会出现自己后抓的牌先飞）
        for seat in 0..4 {
            let mut last = f32::MIN;
            for step in plan.steps.iter().filter(|s| s.seat == seat) {
                assert!(step.delay >= last, "座位 {seat} 的发牌时刻倒回去了");
                last = step.delay;
            }
        }
    }

    /// 起手牌是一条线取出来的：先把**一段**（34 张）取光，再取下一段。
    #[test]
    fn 一列牌墙发完再发下一列() {
        let game = fresh_game(5);
        let plan = DealPlan::for_game(&game);
        let deal_count = game.rules.deal_count as usize;
        let total = deal_count * 4 + 1; // 52 + 庄家那张
        // 序号就是牌墙顺序，连续、不跳号
        for (i, step) in plan.steps.iter().enumerate() {
            assert_eq!(
                step.source_index, i,
                "第 {i} 张的起点应当是牌墙里的第 {i} 张"
            );
        }
        // 53 张里前 34 张全在第一段，剩下的进第二段
        let per_side = crate::scene::WALL_SIDE_TILES;
        let first_side = plan
            .steps
            .iter()
            .filter(|s| s.source_index < per_side)
            .count();
        assert_eq!(first_side, per_side.min(total));
        assert!(
            plan.steps
                .iter()
                .any(|s| s.source_index >= per_side && s.source_index < per_side * 2),
            "第一段取完要接着取第二段"
        );
    }

    /// 牌墙不够长时不死循环、不 panic。
    #[test]
    fn 牌墙短了就发到哪儿算哪儿() {
        let tiles: Vec<Tile> = (0..5).map(|_| Tile::new(0)).collect();
        let steps = deal_steps(&tiles, 13, 0);
        assert!(steps.len() <= 6);
    }
}
