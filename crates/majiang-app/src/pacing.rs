//! 出牌节奏：**声音是拍子，犹豫是例外。**
//!
//! 2026-11-23 用户把这件事说清楚了："当前的节奏是机械编程+时常抖动，这不符合
//! 真实牌局的样子。当我们引入了牌局响应式的语音后，语音时长本身反过来决定了
//! 出牌的节奏。我们要做的是，确定好触发语音的时机。"
//!
//! 所以这个模块只剩两件事：
//!
//! 1. **分类**（[`classify`]）：这一手是出牌、碰、报听还是不要牌。
//! 2. **犹豫**（[`hesitation`]）：少数手会停一下想一想 —— 报听、杠、碰更常停，
//!    不要牌几乎不停。**它不是"每个动作睡 N 毫秒再抖一下"**，那种定时器配上
//!    一两秒的台词就显得到处都在赶（桌子每 1.5 秒动一次，人却还在说话）。
//!
//! 真正的节拍由 `driver` 从声音里读：上一句牌名/台词放完 + 一口气的呼吸，
//! 才轮到下一手。安静的一巡快，有人开口的一巡慢 —— 这才是牌桌。
//!
//! 以前每个 AI 动作之间是同一个定时器（450 ms，`MJ3D_AI_DELAY_MS`），
//! 不管做什么都是这个数 —— 一局下来像节拍器。人不是这样：
//!
//! - **不要牌的动作最快**（看一眼就知道没兴趣），要牌/成牌会顿一下
//! - **刚碰完打牌快**（牌已经想好了），摸完牌慢（要看新摸的这张）
//! - **报听最慢**（在算张数），杠也慢
//! - **每人手速不同**：老炮急、老陈稳（跟他的 `risk_weight` 一个道理）
//! - **偶尔长考、偶尔秒打**：同一手重复十次才不假
//!
//! 这里的数都是"基准的倍数"，基准是 `MJ3D_AI_DELAY_MS`（默认 1000 ms）。
//!
//! 2026-11-23 加说话之后又调了一轮：**基准还是 1 秒，但三家的差距拉大了**，
//! 抖动也从 ±20% 放到 0.6~1.55。以前"碰"和"出牌"之间只差 0.5 秒，
//! 一句两三秒的台词压上去就显得到处都在赶 —— 用户的原话是
//! "当前的固定节奏机械且加入可变语音后显得太快"。
//! 所有随机都是**确定性**的：同一局同一步，延迟永远一样，截图和日志才对得上。

use majiang_core::engine::{Action, Pending};

/// 一次决策的"类型"，只影响节奏，不影响下什么。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// 摸完牌出牌（要看一眼新牌，正常思考）
    Discard,
    /// 碰/杠之后出牌：牌早就想好了，快
    DiscardFollowUp,
    /// 报听那一张（在算张数）
    DiscardDeclare,
    /// 报听的人摸完就打：手牌锁死，没有可想的，只比"不要牌"慢一点 ——
    /// 快不是目的，别让四家都报听的时候桌上像卡住了。
    DeclaredAuto,
    /// 手里开杠
    Kong,
    /// 不要：看一眼就没兴趣，最快
    Pass,
    /// 碰别人的牌
    Pong,
    /// 胡别人的牌（看到就胡，不犹豫）
    WinClaim,
    /// 自摸
    WinSelfDraw,
}

impl Kind {
    /// 这一手"停下来想一想"的概率。
    ///
    /// 报听要算张数、杠要看牌尾，碰要权衡拆不拆搭子 —— 这些确实会停；
    /// 报听之后被锁死的那一手、以及"不要"这种一眼就好的动作，几乎不停。
    pub fn hesitation_chance(self) -> f32 {
        match self {
            // 2026-11-24：用户觉得"摸牌即打、没过脑子"。普通出牌的停顿概率
            // 从 28% 提到 40% —— 每五手有两手真的停一下（再高就成定时器了）。
            Kind::Discard => 0.40,
            Kind::DiscardFollowUp => 0.18,
            Kind::DiscardDeclare => 0.60,
            Kind::DeclaredAuto => 0.05,
            Kind::Kong => 0.50,
            Kind::Pass => 0.12,
            Kind::Pong => 0.45,
            Kind::WinClaim => 0.35,
            Kind::WinSelfDraw => 0.25,
        }
    }
}

/// 这个动作属于哪一类。纯函数，能直接测。
pub fn classify(action: &Action, pending: &Pending) -> Kind {
    match action {
        Action::Pass => Kind::Pass,
        Action::Pong => Kind::Pong,
        Action::Win => {
            // 自摸是轮到自己时胡，点炮是响应别人的弃牌
            match pending {
                Pending::Turn { .. } => Kind::WinSelfDraw,
                Pending::Claim { .. } => Kind::WinClaim,
            }
        }
        Action::Kong { .. } => match pending {
            // 响应别人的牌开杠 —— 跟碰一个节奏
            Pending::Claim { .. } => Kind::Pong,
            Pending::Turn { .. } => Kind::Kong,
        },
        Action::Discard { declare, .. } => {
            if *declare {
                return Kind::DiscardDeclare;
            }
            // 报听的人这一手没有选择（`forced` = 刚摸的那张），
            // 不该按"想一张牌"的节奏走，否则四家都报听时一串动作会拖成慢镜头。
            if pending.forced().is_some() {
                return Kind::DeclaredAuto;
            }
            match pending {
                // 碰/杠之后手上已经少了一张，出牌不用再想
                Pending::Turn {
                    after_pong,
                    after_kong,
                    ..
                } if *after_pong || *after_kong => Kind::DiscardFollowUp,
                _ => Kind::Discard,
            }
        }
    }
}

/// 每个座位的手速（性格的一部分：老炮急、老陈稳）。
///
/// 口径跟 JS 版 `THINK_BASE`（老炮 850 / 苏苏 1200 / 老陈 1700 ms）一致，
/// 换算到 1 秒基准就是 0.78 / 1.06 / 1.45 —— 老陈几乎是老炮的两倍。
pub fn tempo(seat: usize) -> f32 {
    match seat {
        1 => 0.78, // 老炮：几乎不怕放铳，出手也快
        2 => 1.06, // 苏苏：效率型，中规中矩
        3 => 1.45, // 老陈：极度在意安全牌，想得久
        _ => 1.0,  // 你自己（自播时也走这条路）
    }
}

/// 确定性伪随机：同一组输入永远同一个数。
fn hash(a: u32, b: u32) -> u32 {
    let mut x = a.wrapping_mul(0x9E37_79B9) ^ b.wrapping_mul(0x85EB_CA6B);
    x ^= x >> 15;
    x = x.wrapping_mul(0x2545_F491);
    x ^= x >> 13;
    x
}

/// 桌子喘一口气的时间（秒）：上一句说完到下一手动手之间的空隙。
///
/// 0.20 是照着人接话的间隔定的 —— 再短就成了连珠炮，再长像卡了。
pub const BREATH: f32 = 0.20;

/// 这一手会不会停一下、停多久（秒）。
///
/// `base` 是玩家在设置里调的那个"出牌速度"（秒）。它现在只影响**犹豫的长度**，
/// 不再影响每一手的固定延迟 —— 那是"声音拍子"的活儿，见 `driver::ai_driver`。
///
/// `base <= 0` = 验收脚本要瞬发（`MJ3D_AI_DELAY_MS=0` / `MJ3D_FAST`），一律 0。
pub fn hesitation(base: f32, kind: Kind, seat: usize, seq: u32) -> f32 {
    if base <= 0.0 {
        return 0.0;
    }
    let h = hash(seq, seat as u32 + 1);
    let roll = (h & 0xFFFF) as f32 / 65535.0;
    if roll >= kind.hesitation_chance() {
        return 0.0;
    }
    let think = base * tempo(seat);
    // 想多久：0.35~1.4 倍基准；8% 的长考跳到 1.8~3.2 倍（"这手牌得算算"）
    let r = ((h >> 9) & 0xFFFF) as f32 / 65535.0;
    let len = if r > 0.92 {
        1.8 + 1.4 * (((h >> 17) & 0x3FF) as f32 / 1023.0)
    } else {
        0.35 + 1.05 * r
    };
    think * len
}

#[cfg(test)]
mod tests {
    use super::*;
    use majiang_core::engine::{ClaimOptions, Pending, TurnOptions};
    use majiang_core::tile::Tile;

    fn turn(after_pong: bool) -> Pending {
        Pending::Turn {
            seat: 1,
            drawn: Some(Tile::new(0)),
            after_pong,
            after_kong: false,
            options: TurnOptions::default(),
        }
    }

    fn claim() -> Pending {
        Pending::Claim {
            seat: 1,
            from: 0,
            tile: Tile::new(0),
            rob_kong: false,
            options: ClaimOptions {
                win: false,
                pong: true,
                kong: false,
            },
        }
    }

    /// 动作分档：不要牌最快、报听最慢。
    #[test]
    fn 动作分档() {
        let pass = classify(&Action::Pass, &claim());
        let pong = classify(&Action::Pong, &claim());
        let discard = classify(
            &Action::Discard {
                tile: Tile::new(0),
                declare: false,
            },
            &turn(false),
        );
        let declare = classify(
            &Action::Discard {
                tile: Tile::new(0),
                declare: true,
            },
            &turn(false),
        );
        let follow = classify(
            &Action::Discard {
                tile: Tile::new(0),
                declare: false,
            },
            &turn(true),
        );
        assert_eq!(pass, Kind::Pass);
        assert_eq!(pong, Kind::Pong);
        assert_eq!(discard, Kind::Discard);
        assert_eq!(declare, Kind::DiscardDeclare);
        assert_eq!(follow, Kind::DiscardFollowUp);
        // 停下来的概率：不要 < 普通出牌 < 碰 < 报听
        let c = Kind::hesitation_chance;
        assert!(c(pass) < c(discard));
        assert!(c(discard) < c(pong));
        assert!(c(pong) < c(declare));
        assert_eq!(classify(&Action::Win, &turn(false)), Kind::WinSelfDraw);
    }

    /// 报听的人这一步是被锁住的（只能打刚摸的那张）：几乎不停。
    #[test]
    fn 报听自动出牌几乎不停() {
        let forced = Pending::Turn {
            seat: 1,
            drawn: Some(Tile::new(3)),
            after_pong: false,
            after_kong: false,
            options: TurnOptions {
                discard: true,
                forced: Some(Tile::new(3)),
                ..Default::default()
            },
        };
        let kind = classify(&Action::discard(Tile::new(3)), &forced);
        assert_eq!(kind, Kind::DeclaredAuto);
        assert!(kind.hesitation_chance() < Kind::Discard.hesitation_chance());
    }

    /// 犹豫必须是**少数手**：大多数手不该停（停下来是声音说完之后的呼吸，
    /// 不是每手睡一会儿）。平均每手摊到的犹豫时间要远小于一次基准。
    #[test]
    fn 犹豫是偶发的() {
        let base = 1.0;
        let mut all = Vec::new();
        for seat in 1..4 {
            for seq in 0..500 {
                all.push(hesitation(base, Kind::Discard, seat, seq));
            }
        }
        let stopped = all.iter().filter(|d| **d > 0.0).count();
        let frac = stopped as f32 / all.len() as f32;
        let mean = all.iter().sum::<f32>() / all.len() as f32;
        assert!(
            (0.15..=0.45).contains(&frac),
            "停下来的比例 {frac:.2} 不像人（太少是机械，太多是磨蹭）"
        );
        assert!(
            mean < 0.45,
            "平均每手摊到 {mean:.2}s 的犹豫 —— 这就又变成定时器了"
        );
        let max = all.iter().cloned().fold(0.0f32, f32::max);
        assert!(max > 1.2, "最长只有 {max:.2}s，长考成了摆设");
        // 报听/杠这类要算牌的，停下来的比例明显更高
        let declare_stops = (0..500)
            .filter(|seq| hesitation(base, Kind::DiscardDeclare, 2, *seq) > 0.0)
            .count();
        assert!(declare_stops > stopped / 3);
    }

    /// 同一局同一步永远是同一个数（截图/日志要能复现）。
    #[test]
    fn 犹豫是确定的() {
        assert_eq!(
            hesitation(1.0, Kind::Discard, 2, 42),
            hesitation(1.0, Kind::Discard, 2, 42)
        );
        // 种子变了结果会变（不保证每一对都不同，换个位置再看）
        let a: Vec<f32> = (0..20)
            .map(|s| hesitation(1.0, Kind::Discard, 2, s))
            .collect();
        assert!(a.windows(2).any(|w| (w[0] - w[1]).abs() > 1e-6));
    }

    /// 性格：老炮快、老陈慢；基准 0 时全体瞬发。
    #[test]
    fn 性格和关闸() {
        assert!(tempo(1) < tempo(2) && tempo(2) < tempo(3));
        for kind in [Kind::Discard, Kind::Pong, Kind::Pass] {
            assert_eq!(hesitation(0.0, kind, 1, 7), 0.0);
        }
        // 同一个种子里，老陈停得比老炮久
        let laopo: f32 = (0..200).map(|s| hesitation(1.0, Kind::Discard, 1, s)).sum();
        let laochen: f32 = (0..200).map(|s| hesitation(1.0, Kind::Discard, 3, s)).sum();
        assert!(
            laochen > laopo * 1.4,
            "老陈 {laochen:.1} vs 老炮 {laopo:.1}"
        );
    }
}
