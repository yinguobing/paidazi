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
const TILE_STAGGER: f32 = 0.045;
/// 从上家换到下家的间隔
const SEAT_SLOT: f32 = 0.085;
/// 发牌这一段的总时长：**等于洗牌声的长度**（`assets/sfx/shuffle.ogg`，实测 2.000 s）。
///
/// 用户 2026-11-20："请将洗牌声赋予发牌动画，并调整发牌动画时间，使之与洗牌声音长度一致。"
/// 洗牌声从此不再是"换局那一段"的背景音，而是**发牌这 2 秒的声音**。
pub const DEAL_SECS: f32 = 2.0;

/// 一把抓完再等一口。
///
/// 这个数不是随手挑的：由 [`DEAL_SECS`] 反推 —— 13 轮 × 4 家，最后一家收尾，
/// 发牌那一段 = `15 × SEAT_SLOT + 3 × GROUP_PAUSE + FLY`。
/// 改了 `SEAT_SLOT` / `DEAL_SECS` 而忘了配合，`发牌正好是洗牌声那么长` 会拦下来。
const GROUP_PAUSE: f32 = (DEAL_SECS - FLY - 15.0 * SEAT_SLOT) / 3.0;
/// 一手牌抓完到下一手开始（四家各一把）
const GROUP_LEN: f32 = SEAT_SLOT * GROUP_SIZE as f32 + GROUP_PAUSE;
/// 一张牌从牌墙飞到手牌的**基准**时长（秒）。排程和音频等待用它当"一手有多长"，
/// 真正的飞行时长按距离算，见 `fly_secs`。
pub const FLY: f32 = 0.20;
/// 超近距离的飞行时长：牌就在手边，几乎不用飞
const FLY_NEAR: f32 = 0.14;
/// 每远一米多花多少秒
const FLY_PER_M: f32 = 0.16;
/// 飞行时长的下限/上限（秒，没缩放）
pub const FLY_MIN: f32 = 0.15;
pub const FLY_MAX: f32 = 0.30;

/// 一张牌从牌墙飞到手牌要多久：**跟距离有关**。
///
/// 用户："摸牌的动画时间是固定的？离得远近都是一样？实际上，离得远时间应该稍微长一点。"
///
/// 实测这张桌子的摸牌距离：最近 0.107 m（就在自己手边那一格），
/// 最远 0.872 m（对面），中位 0.579 m —— 差了八倍。用同一个 0.20 s，
/// 近的那张是在爬、远的那张是在瞬移。
///
/// 取 `0.14 + 0.16 × 距离`：0.107 m → 0.157 s，中位 → 0.233 s，0.872 m → 0.279 s。
/// 不是匀速（`0.23 × 距离` 会让远的那张飞 0.43 s，慢得像在飘），
/// 也不是等时 —— 手上的牌甩出去本来就有个"越远越快"的底子。
pub fn fly_secs(dist: f32) -> f32 {
    (FLY_NEAR + dist * FLY_PER_M).clamp(FLY_MIN, FLY_MAX)
}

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
    /// 发牌之前额外等多久（掷骰子用）。0 = 老行为，墙升完停一下直接发。
    pub lead_in: f32,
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
            lead_in: 0.0,
        }
    }

    /// 发牌前再等 `secs` 秒（骰子要在这段时间里抛完、停稳）。
    /// 直接把每张牌的出发时刻往后推，`total()` 自然跟着变长。
    pub fn with_lead_in(mut self, secs: f32) -> Self {
        if secs > 0.0 {
            for step in &mut self.steps {
                step.delay += secs;
            }
            self.lead_in = secs;
        }
        self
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
    // 庄家多一张：**跟着庄家自己最后一张一起来**，别单开一拍。
    //
    // 以前它排在"这一轮最后一家之后"（`round_delay(13, 4)` = 1.26 s）。而组与组之间
    // 正好隔 0.33 s，这一张落在 1.26 就等于开了新的一组 —— 眼睛看到的是
    // "13 张发完了，然后又单独飞进来一张"，像摸牌。
    // 用户："发牌发了13张，然后摸一张形成13+1的布局。实际上，可以一步到位发14张。"
    //
    // 现在紧跟在庄家第 13 张后面一个 `TILE_STAGGER`（30 ms），变成同一把里的一对：
    // 庄家的手牌 4-4-4-2 一口气填满，别的家还在一张一张补自己的第 13 张。
    if let Some(&tile) = wall_front.get(deal_count * 4) {
        let last_dealer = steps
            .iter()
            .filter(|s| s.seat == dealer)
            .map(|s| s.delay)
            .fold(0.0, f32::max);
        steps.push(DealStep {
            seat: dealer,
            source_index: deal_count * 4,
            tile,
            delay: last_dealer + TILE_STAGGER,
        });
    }
    steps
}

/// 牌墙升起：每张牌上升的时长，以及相邻两张的错开量。
///
/// 用户 2026-11-20："能不能适当放缓牌墙升起和发牌的时间，顺便在升起和发牌中间
/// 适当停顿一下？这个游戏的节奏不需要那么快。"
pub const WALL_RISE_DUR: f32 = 0.36;
/// 整座墙长完的时刻（发牌在这一刻之后再等 `DEAL_GAP`）。
pub const WALL_RISE: f32 = 0.852;
/// 相邻两格的错开量：整圈 136 格平分 `WALL_RISE - WALL_RISE_DUR`。
///
/// 以前按"剩下 83 张"算（82 × 6 ms），于是墙是**从发完牌后第一张要摸的位置**
/// 开始长的 —— 前面被发掉的 53 格早就以"发牌覆盖层"的样子摆在桌上了，看起来
/// 就是"该位置前的牌墙直接出现，只有半圈在长"（用户 2026-11-20 报的）。
/// 现在按牌墙格位（0..135）算：从庄家这一段起，整圈一口气长出来。
pub const WALL_RISE_STAGGER: f32 =
    (WALL_RISE - WALL_RISE_DUR) / (crate::scene::WALL_TOTAL as f32 - 1.0);
/// 墙长完到第一张发牌之间**停一下**：让人看清"墙摆好了"，再开始发。
pub const DEAL_GAP: f32 = 0.28;

/// 第 `round` 轮里第 `k` 家的出发时刻（`k` = 4 表示这一轮发完之后）。
pub fn round_delay(round: usize, k: usize) -> f32 {
    let group = round / GROUP_SIZE;
    let within = round % GROUP_SIZE;
    WALL_RISE
        + DEAL_GAP
        + group as f32 * GROUP_LEN
        + k as f32 * SEAT_SLOT
        + within as f32 * TILE_STAGGER
}

#[cfg(test)]
mod tests {
    use super::*;
    use majiang_core::engine::Game;
    use majiang_core::rules::Rules;

    fn fresh_game(seed: u32) -> Game {
        let seats = crate::play::seats();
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

    /// 每家每轮正好一张，四家轮流；庄家的第 14 张跟着他自己那一把来。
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

        // 庄家的第 14 张紧跟他自己的第 13 张（30 ms），不是"全场最后一张"。
        // 用户报的就是这个：单开一拍看着像"发完 13 张之后又摸了一张"。
        let last_dealer = plan
            .steps
            .iter()
            .filter(|s| s.seat == dealer)
            .take(deal_count)
            .map(|s| s.delay)
            .fold(0.0, f32::max);
        assert!(
            (extra.delay - (last_dealer + TILE_STAGGER)).abs() < 1e-6,
            "庄家第 14 张应当紧跟自己的第 13 张（{last_dealer:.3} + {TILE_STAGGER:.3}），实际 {:.3}",
            extra.delay
        );
        // 而且它不再是全场最后一张 —— 别家的第 13 张还在它后面
        assert!(
            plan.steps[deal_count * 4 - 1].delay > extra.delay,
            "第 4 家的第 13 张排在庄家第 14 张后面，说明两者在同一把里连着走"
        );
    }

    /// 发牌那一段正好是洗牌声的长度：声音和动画同起同落。
    ///
    /// 用户 2026-11-20 的原话："调整发牌动画时间，使之与洗牌声音长度一致。"
    /// 这条同时盯住两头：发牌计划算出来的时长，和资产清单里洗牌声的实测时长。
    #[test]
    fn 发牌正好是洗牌声那么长() {
        for seed in [1, 7, 12345] {
            let plan = DealPlan::for_game(&fresh_game(seed));
            let span = plan.total() - WALL_RISE - DEAL_GAP;
            assert!(
                (span - DEAL_SECS).abs() < 1e-3,
                "发牌 {span:.3}s，洗牌声 {DEAL_SECS:.3}s"
            );
        }
        let clip = crate::audio_durations::seconds("sfx/shuffle.ogg").expect("清单里要有 shuffle");
        assert!(
            (clip - DEAL_SECS).abs() < 1e-3,
            "洗牌声实测 {clip:.3}s，发牌按 {DEAL_SECS:.3}s 排的"
        );
    }

    /// 摸牌飞多久看距离：远的那张更久，但别久到像在飘。
    #[test]
    fn 飞得远就飞得久() {
        // 实测这张桌子的三个样本：手边那一格、中位、对面那一格
        let near = fly_secs(0.107);
        let mid = fly_secs(0.579);
        let far = fly_secs(0.872);
        assert!(near < mid && mid < far, "{near:.3} < {mid:.3} < {far:.3}");
        assert!(
            (near - 0.157).abs() < 0.005,
            "手边那一格 0.157s，实际 {near:.3}"
        );
        assert!((mid - 0.233).abs() < 0.005, "中位 0.233s，实际 {mid:.3}");
        assert!((far - 0.279).abs() < 0.005, "对面 0.279s，实际 {far:.3}");
        // 远的那张比近的那张长四成以上 —— 短到看不出来就等于没改
        assert!(far / near > 1.4, "远近差别太小：{:.2} 倍", far / near);
        // 但也不是匀速：匀速会让对面那张要 0.43 s
        assert!(far < 0.32, "远的那张不许超过 0.32s，实际 {far:.3}");
        // 夹紧
        assert_eq!(fly_secs(0.0), FLY_MIN);
        assert_eq!(fly_secs(99.0), FLY_MAX);
    }

    /// 庄家自己的 14 张：4-4-4-2 四把连续填满，最后两张之间只有一个 `TILE_STAGGER`。
    ///
    /// 这条防线针对"发完 13 张之后又单飞一张"——那会在最后多出一个组间隔（0.33 s），
    /// 看起来就是"发牌结束了，然后摸了一张"。
    #[test]
    fn 庄家四把拿满十四张() {
        let game = fresh_game(5);
        let plan = DealPlan::for_game(&game);
        let dealer = game.dealer;
        let mut mine: Vec<f32> = plan
            .steps
            .iter()
            .filter(|s| s.seat == dealer)
            .map(|s| s.delay)
            .collect();
        mine.sort_by(f32::total_cmp);
        assert_eq!(mine.len(), game.rules.deal_count as usize + 1);

        let gaps: Vec<f32> = mine.windows(2).map(|w| w[1] - w[0]).collect();
        let biggest = gaps.iter().copied().fold(0.0, f32::max);
        assert!(
            (gaps[gaps.len() - 1] - TILE_STAGGER).abs() < 1e-6,
            "庄家第 13 张到第 14 张只有一个发牌间隔，实际 {:.3}s",
            gaps[gaps.len() - 1]
        );
        assert!(
            gaps[gaps.len() - 1] < biggest * 0.5,
            "第 14 张不能另起一把：最后两张隔 {:.3}s，而把与把之间是 {biggest:.3}s",
            gaps[gaps.len() - 1]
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
        // 用户 2026-11-20 要求放慢：墙升起 0.85 + 停顿 0.28 + 发牌 ~1.8 + 飞行 0.2 ≈ 3.1s
        assert!(
            (2.5..3.6).contains(&total),
            "整场（墙升+发牌）应当三秒上下，实际 {total:.2}s"
        );
        // 第一张不是立刻出发：先让牌墙长出来，**再停一下**（`DEAL_GAP`），然后才发牌
        let first = plan.steps.iter().map(|s| s.delay).fold(f32::MAX, f32::min);
        let want = WALL_RISE + DEAL_GAP;
        assert!(
            (first - want).abs() < 1e-6,
            "第一张应当在墙长完+停顿之后出发（{first:.3}s，期望 {want:.3}s）"
        );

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
