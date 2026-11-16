//! 出牌节奏：让三个 AI 看起来像在"想"，不像在跑脚本。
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
//! 这里的数都是"基准的倍数"，基准是 `MJ3D_AI_DELAY_MS`（默认 680 ms）。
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
    /// 相对基准的倍数。
    pub fn factor(self) -> f32 {
        match self {
            Kind::Discard => 1.00,
            Kind::DiscardFollowUp => 0.58,
            Kind::DiscardDeclare => 1.30,
            Kind::DeclaredAuto => 0.34,
            Kind::Kong => 1.15,
            Kind::Pass => 0.24,
            Kind::Pong => 0.75,
            Kind::WinClaim => 0.45,
            Kind::WinSelfDraw => 0.55,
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
pub fn tempo(seat: usize) -> f32 {
    match seat {
        1 => 0.85, // 老炮：几乎不怕放铳，出手也快
        2 => 0.95, // 苏苏：效率型，中规中矩
        3 => 1.15, // 老陈：极度在意安全牌，想得久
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

/// 一次决策要想多久（秒）。`base` 是出牌的基准时长（`MJ3D_AI_DELAY_MS`）。
pub fn delay(base: f32, kind: Kind, seat: usize, seq: u32) -> f32 {
    if base <= 0.0 {
        return 0.0; // 验收时 `MJ3D_AI_DELAY_MS=0` = 瞬发，别让抖动拖后腿
    }
    let h = hash(seq, seat as u32 + 1);
    // ±20% 的抖动：人手不会每次都一样快
    let jitter = 0.80 + 0.40 * ((h & 0xFFFF) as f32 / 65535.0);
    // 偶尔长考 / 偶尔秒打。只有"要想"的动作才给（不要牌的动作本来就快）
    let think = matches!(
        kind,
        Kind::Discard | Kind::DiscardFollowUp | Kind::DiscardDeclare | Kind::Kong
    );
    let habit = if !think {
        1.0
    } else {
        match (h >> 16) % 20 {
            0 | 1 => 1.9, // 10%：这手牌得想想
            2 => 2.6,     // 5%：长考
            3 => 0.55,    // 5%：早想好了，点出去
            _ => 1.0,
        }
    };
    let secs = base * kind.factor() * tempo(seat) * jitter * habit;
    secs.clamp(0.06, 3.2)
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
        // 顺序：pass < follow < discard < declare
        let f = |k: Kind| k.factor();
        assert!(f(pass) < f(follow));
        assert!(f(follow) < f(discard));
        assert!(f(discard) < f(declare));
        // 胡牌不犹豫
        assert!(f(classify(&Action::Win, &claim())) < 0.6);
        assert_eq!(classify(&Action::Win, &turn(false)), Kind::WinSelfDraw);
    }

    /// 报听的人这一步是被锁住的（只能打刚摸的那张）：比正常出牌快一档。
    #[test]
    fn 报听自动出牌最快() {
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
        assert!(kind.factor() < Kind::Discard.factor());
        // 但还是要比"不要牌"明显慢：看得见那张牌落在桌上
        assert!(kind.factor() > Kind::Pass.factor());
    }

    /// 延迟的范围：基准 0.68 时，大部分落在 0.3~1.6 s，最长不超过 3.2 s。
    #[test]
    fn 延迟落在合理区间() {
        let base = 0.68;
        let mut all = Vec::new();
        for seat in 1..4 {
            for seq in 0..200 {
                all.push(delay(base, Kind::Discard, seat, seq));
            }
        }
        let mean = all.iter().sum::<f32>() / all.len() as f32;
        let max = all.iter().cloned().fold(0.0f32, f32::max);
        let min = all.iter().cloned().fold(9.0f32, f32::min);
        assert!((0.5..=1.1).contains(&mean), "平均 {mean:.2}s 不像人");
        assert!(
            max <= 3.2 && max > 1.2,
            "最长 {max:.2}s 既不能爆也不能没有长考"
        );
        assert!(min >= 0.06, "最快 {min:.2}s 太快了");
        // 至少有几手明显比平均慢（长考不能是摆设）
        assert!(all.iter().filter(|d| **d > mean * 1.5).count() >= 5);
    }

    /// 同一局同一步永远是同一个数（截图/日志要能复现）。
    #[test]
    fn 延迟是确定的() {
        assert_eq!(
            delay(0.68, Kind::Discard, 2, 42),
            delay(0.68, Kind::Discard, 2, 42)
        );
        assert_ne!(
            delay(0.68, Kind::Discard, 2, 42),
            delay(0.68, Kind::Discard, 2, 43)
        );
    }

    /// 性格：老炮快、老陈慢；基准 0 时全体瞬发。
    #[test]
    fn 性格和关闸() {
        assert!(tempo(1) < tempo(2) && tempo(2) < tempo(3));
        for kind in [Kind::Discard, Kind::Pong, Kind::Pass] {
            assert_eq!(delay(0.0, kind, 1, 7), 0.0);
        }
    }
}
