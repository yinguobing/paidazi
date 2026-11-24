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

/// 按"这一手有多难"算停顿：**难就多停，一眼就好就快打**。
///
/// `conf` 是 `majiang_ai::turn_confidence` 给的分差（0 = 两个选择差不多，1 = 很果断）。
/// 以前这里是随机数（40% 概率停一下），用户 2026-11-24："人类打牌会犹豫、停顿、
/// 纠结 —— 这种节奏里的停顿往往伴随了与牌局相关的语言。" 随机停顿没法承载任何意义，
/// 决策难度可以。
pub fn hesitation_from_decision(base: f32, kind: Kind, conf: f64) -> f32 {
    // 只有"出牌"要在这里表达犹豫；碰/杠/报听本来就该快（规则驱动）
    let weight = match kind {
        Kind::Discard => 1.0,
        Kind::DiscardFollowUp => 0.6,
        Kind::DiscardDeclare => 0.4,
        _ => 0.0,
    };
    if weight == 0.0 || base <= 0.0 {
        return 0.0;
    }
    // 用户 2026-11-24："整体舒缓了，但停顿的差异还不明显。"
    // 把曲线拉陡：果断 → 0.18 倍（几乎立刻走），最难 → 2.0 倍（真的在算）。
    // 用 t^2.2 而不是 t²：中段更平，两头差别更开。
    let t = (1.0 - conf.clamp(0.0, 1.0)) as f32;
    let factor = (0.18 + 1.82 * t.powf(2.2)).min(2.0);
    let out = base * factor * weight;
    // 下限：一眼就好的手也得有个"看牌"的最低时长。
    // 低于半拍会跟掉帧夹过的 delta 打架（一帧卡 0.25s 就把牌打出去了）。
    if weight >= 1.0 {
        out.max(base * 0.5)
    } else {
        out
    }
}

/// 任何动作的最低"想"的时长。
///
/// 掉帧那一帧的 delta 被夹到 0.25 s，如果设定的等待比它还短，一帧卡顿就会把牌打出去
/// （`play::tests::掉帧不会吃掉ai的思考时间` 抓的就是这个）。所以每条路都要有个下限：
/// 出牌半拍、碰/杠/胡 0.35 秒、被锁死的自动出牌不用等。
pub fn min_think(kind: Kind) -> f32 {
    match kind {
        Kind::Discard | Kind::DiscardFollowUp | Kind::DiscardDeclare => 0.5,
        Kind::Pong | Kind::Kong | Kind::Pass | Kind::WinClaim | Kind::WinSelfDraw => 0.35,
        Kind::DeclaredAuto => 0.0,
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

/// 桌子喘一口气的时间（秒）：上一句说完到下一手动手之间的空隙。
///
/// 0.20 是照着人接话的间隔定的 —— 再短就成了连珠炮，再长像卡了。
pub const BREATH: f32 = 0.20;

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

    /// 决策越难（分差越小），停得越久；一眼就好的手几乎不停。
    #[test]
    fn 难的手才停() {
        let base = 1.0;
        let easy = hesitation_from_decision(base, Kind::Discard, 1.0);
        let mid = hesitation_from_decision(base, Kind::Discard, 0.5);
        let hard = hesitation_from_decision(base, Kind::Discard, 0.0);
        assert!(easy < mid && mid < hard, "{easy} < {mid} < {hard}");
        assert!(easy <= 0.6, "一眼就好的手不该停 {easy}s");
        assert!(
            (1.9..=2.1).contains(&hard),
            "最难的 {hard}s —— 要拉得开，也别磨蹭"
        );
        // 规则驱动的动作（碰/杠/报听）不靠这个犹豫
        assert_eq!(hesitation_from_decision(base, Kind::Pong, 0.0), 0.0);
        assert_eq!(hesitation_from_decision(base, Kind::DeclaredAuto, 0.0), 0.0);
    }

    /// 停顿由决策难度决定，但**整体不该变成磨蹭**：
    /// 分差中等的手停半拍左右，最难的手也不该超过一次基准的 1.2 倍。
    #[test]
    fn 犹豫是偶发的() {
        let base = 1.0;
        let mut sum = 0.0;
        let mut max = 0.0f32;
        for conf in 0..=20 {
            let c = conf as f64 / 20.0;
            let d = hesitation_from_decision(base, Kind::Discard, c);
            sum += d;
            max = max.max(d);
        }
        let mean = sum / 21.0;
        assert!(mean < 1.3, "平均每手摊到 {mean:.2}s —— 这就又变成定时器了");
        assert!(max <= 2.1, "最难也只有 {max:.2}s");
        // 最果断的那一档落在地上限：0.5s
        assert!((0.45..=0.55).contains(&hesitation_from_decision(base, Kind::Discard, 1.0)));
    }

    /// 同一个分差永远是同一个时长（截图/日志要能复现）。
    #[test]
    fn 犹豫是确定的() {
        assert_eq!(
            hesitation_from_decision(1.0, Kind::Discard, 0.4),
            hesitation_from_decision(1.0, Kind::Discard, 0.4)
        );
        let a: Vec<f32> = (0..20)
            .map(|i| hesitation_from_decision(1.0, Kind::Discard, i as f64 / 20.0))
            .collect();
        assert!(a.windows(2).any(|w| (w[0] - w[1]).abs() > 1e-6));
    }

    /// 性格：老炮快、老陈慢；基准 0 时全体瞬发。
    #[test]
    fn 性格和关闸() {
        assert!(tempo(1) < tempo(2) && tempo(2) < tempo(3));
        for kind in [Kind::Discard, Kind::Pong, Kind::Pass] {
            assert_eq!(hesitation_from_decision(0.0, kind, 0.3), 0.0);
        }
        // 同一手难度下，老陈靠 `tempo` 停得比老炮久（driver 里 base 会乘这个系数）
        assert!(tempo(3) > tempo(1) * 1.4, "老陈该比老炮慢一截");
    }
}
