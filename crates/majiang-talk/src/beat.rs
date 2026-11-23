//! 什么时候该说。
//!
//! 「节拍」不是引擎事件本身，是**值得说一句话的时刻**。两者的差别很大：
//! 一局 52 张牌、6 个节拍（实测，见 `examples/beat_probe`）—— 出牌不算，
//! 因为牌名已经有专属的念牌音，再让人说一遍就是复读机。
//!
//! 谁能当节拍，是有讲究的：
//!
//! - 碰/杠/报听/自摸：**自己**说（"这张我要了"）
//! - 胡别人的牌：胡的人得意，**点炮的人**也要说一句（JS 版叫 `lose`）
//! - 荒庄：没人胡，谁说话都行 —— 让庄家说（"荒了，重来"）
//!
//! 每一种都带优先级。三句同时到的时候只留一句，见 [`BeatKind::priority`]。

use majiang_core::engine::{Event, EventKind, KongKind};

/// 一个节拍是什么。顺序不重要，`priority` 才决定谁站住。
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum BeatKind {
    /// 碰了别人打出的牌
    Pong,
    /// 杠（明/暗/补）
    Kong,
    /// 报听
    Declare,
    /// 自摸
    WinSelf,
    /// 胡了别人的牌（牌是自己胡的）
    WinDeal,
    /// 点炮（牌是自己打出去的）
    DealIn,
    /// 荒庄
    DeadWall,
    /// **接话**：玩家说了句话，这个座位回一句（不来自引擎事件）
    Reply,
}

impl BeatKind {
    /// 提示词、日志、测试都用这个键。
    pub fn key(self) -> &'static str {
        match self {
            BeatKind::Pong => "pong",
            BeatKind::Kong => "kong",
            BeatKind::Declare => "declare",
            BeatKind::WinSelf => "zimo",
            BeatKind::WinDeal => "win",
            BeatKind::DealIn => "lose",
            BeatKind::DeadWall => "deadwall",
            BeatKind::Reply => "reply",
        }
    }

    /// 从键还原（清单、存档、环境变量都用键）。
    pub fn from_key(key: &str) -> Option<BeatKind> {
        [
            BeatKind::Pong,
            BeatKind::Kong,
            BeatKind::Declare,
            BeatKind::WinSelf,
            BeatKind::WinDeal,
            BeatKind::DealIn,
            BeatKind::DeadWall,
            BeatKind::Reply,
        ]
        .into_iter()
        .find(|k| k.key() == key)
    }

    /// 这局打完了吗 —— 局末的那几种可以说长句、可以慢慢来（结算有停顿）。
    pub fn late(self) -> bool {
        matches!(
            self,
            BeatKind::WinSelf | BeatKind::WinDeal | BeatKind::DeadWall | BeatKind::Reply
        )
    }

    /// 同一时刻只留优先级最高的那句。
    ///
    /// 胡 > 荒庄 > 杠 > 碰 > 报听 > 点炮：点炮那句听着最像补刀，
    /// 但在胡牌那句已经说了"谢谢"之后，再说一句就成二人转了。
    pub fn priority(self) -> u8 {
        match self {
            // 玩家开口了，AI 先回话：它比任何牌桌事件都优先
            BeatKind::Reply => 10,
            BeatKind::WinSelf => 9,
            BeatKind::WinDeal => 9,
            BeatKind::DeadWall => 8,
            BeatKind::Kong => 7,
            BeatKind::Pong => 6,
            BeatKind::Declare => 5,
            BeatKind::DealIn => 3,
        }
    }
}

/// 一个"想说一句"的时刻。
#[derive(Clone, Debug)]
pub struct Beat {
    /// 单调递增的序号。音频回来时用它判断"这句是不是已经过期了"。
    pub id: u32,
    pub kind: BeatKind,
    /// 谁来说
    pub seat: usize,
    /// 跟谁有关（被碰的那家、点炮的那家）
    pub target: Option<usize>,
    /// 牌（提示词里会写成"六筒"，模型不许自己编牌名）
    pub tile: Option<majiang_core::tile::Tile>,
    /// 杠的种类（明/暗/补）—— 暗杠最有戏
    pub kong: Option<&'static str>,
    /// 事件发生的时刻（秒，调用方的时钟）。过期判定靠它。
    pub at: f64,
    /// 这句最长几个字（局中 8、局末 11，见 `persona`）
    pub chars: usize,
}

impl Beat {
    /// 造一个节拍。`chars` 由调用方按 [`Persona::chars`] 填。
    pub fn new(kind: BeatKind, seat: usize, at: f64, chars: usize) -> Self {
        Beat {
            id: 0,
            kind,
            seat,
            target: None,
            tile: None,
            kong: None,
            at,
            chars,
        }
    }
}

/// 从一批引擎事件里挑出节拍。
///
/// `dealer` 只有荒庄用得上（让庄家开口）。`next_id` 由调用方给 ——
/// 序号必须在整个进程里单调，跨局也不能回绕，否则旧音频会被当成新的。
///
/// **不看的**：`Draw`（摸牌）、`Discard`（除非它带着报听）、`Pass`、`RobKongWindow`。
pub fn from_events(
    events: &[Event],
    dealer: usize,
    at: f64,
    chars: impl Fn(BeatKind) -> usize,
    next_id: &mut impl FnMut() -> u32,
) -> Vec<Beat> {
    let mut out = Vec::new();
    for ev in events {
        let Some(seat) = ev.seat else { continue };
        let mut push = |mut b: Beat| {
            b.at = at;
            b.id = next_id();
            out.push(b);
        };
        match ev.kind {
            EventKind::Pong => {
                let mut b = Beat::new(BeatKind::Pong, seat, at, chars(BeatKind::Pong));
                b.target = ev.from;
                b.tile = ev.tile;
                push(b);
            }
            EventKind::Kong => {
                let mut b = Beat::new(BeatKind::Kong, seat, at, chars(BeatKind::Kong));
                b.tile = ev.tile;
                b.kong = ev.kong_kind.map(kong_name);
                b.target = ev.from;
                push(b);
            }
            // 报听本身是一条事件，紧随其后的出牌不另算节拍
            EventKind::Declare => {
                push(Beat::new(
                    BeatKind::Declare,
                    seat,
                    at,
                    chars(BeatKind::Declare),
                ));
            }
            EventKind::Win => {
                let mut b = Beat::new(
                    if ev.self_draw {
                        BeatKind::WinSelf
                    } else {
                        BeatKind::WinDeal
                    },
                    seat,
                    at,
                    chars(if ev.self_draw {
                        BeatKind::WinSelf
                    } else {
                        BeatKind::WinDeal
                    }),
                );
                b.tile = ev.tile;
                b.target = ev.from;
                push(b);
                // 点炮的人补一句。优先级低，节流一开就轮不到它 —— 这样是对的：
                // 胡牌那句才是主角。
                if let Some(from) = ev.from {
                    let mut lose = Beat::new(BeatKind::DealIn, from, at, chars(BeatKind::DealIn));
                    lose.target = Some(seat);
                    lose.tile = ev.tile;
                    push(lose);
                }
            }
            EventKind::End if ev.reason == Some("荒庄") => {
                push(Beat::new(
                    BeatKind::DeadWall,
                    dealer,
                    at,
                    chars(BeatKind::DeadWall),
                ));
            }
            _ => {}
        }
    }
    out
}

fn kong_name(kind: KongKind) -> &'static str {
    match kind {
        KongKind::Open => "明杠",
        KongKind::Concealed => "暗杠",
        KongKind::Added => "补杠",
    }
}

/// 说出这句话的人是谁 —— 报听/碰/杠里的"人"就是座位。
impl Beat {
    pub fn long(&self) -> bool {
        self.kind.late()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use majiang_core::tile::Tile;

    fn chars(_k: BeatKind) -> usize {
        8
    }

    /// 一个自增的号，测试里够用
    fn ids() -> impl FnMut() -> u32 {
        let mut n = 0;
        move || {
            n += 1;
            n
        }
    }

    fn ev(kind: EventKind, seat: usize) -> Event {
        Event {
            kind,
            seat: Some(seat),
            tile: Some(Tile::new(5)),
            self_draw: false,
            replacement: false,
            kong_kind: None,
            from: None,
            reason: None,
        }
    }

    #[test]
    fn 碰会说一句() {
        let mut e = ev(EventKind::Pong, 2);
        e.from = Some(1);
        e.tile = Some(Tile::new(14)); // 六筒
        let mut next = ids();
        let beats = from_events(&[e], 0, 1.0, chars, &mut next);
        assert_eq!(beats.len(), 1);
        assert_eq!(beats[0].kind, BeatKind::Pong);
        assert_eq!(beats[0].seat, 2);
        assert_eq!(beats[0].target, Some(1));
        assert_eq!(beats[0].tile.unwrap().name(), "六筒");
    }

    /// 出牌是全局最多的事件（一局 52 张），它要是不算节拍，这条测试就守得住"不变成播客"。
    #[test]
    fn 出牌永远不算节拍() {
        let d = ev(EventKind::Discard, 1);
        let draw = ev(EventKind::Draw, 1);
        let pass = ev(EventKind::Pass, 2);
        let mut next = ids();
        assert!(from_events(&[d, draw, pass], 0, 1.0, chars, &mut next).is_empty());
    }

    #[test]
    fn 荒庄算节拍_让庄家说() {
        let mut e = ev(EventKind::End, 3);
        e.reason = Some("荒庄");
        let mut next = ids();
        let beats = from_events(&[e], 2, 1.0, chars, &mut next);
        assert_eq!(beats.len(), 1);
        assert_eq!(beats[0].kind, BeatKind::DeadWall);
        assert_eq!(beats[0].seat, 2, "荒庄让庄家开口");
        assert!(beats[0].long(), "荒庄是局末，可以说长句");
    }

    /// 自摸和点炮是两种说法：一个是"我胡了"，一个是"你点的"。
    #[test]
    fn 自摸和点炮分开说() {
        let mut zimo = ev(EventKind::Win, 1);
        zimo.self_draw = true;
        let mut next = ids();
        let beats = from_events(&[zimo], 0, 1.0, chars, &mut next);
        assert_eq!(beats[0].kind, BeatKind::WinSelf);

        let mut dianpao = ev(EventKind::Win, 1);
        dianpao.self_draw = false;
        dianpao.from = Some(3);
        let mut next = ids();
        let beats = from_events(&[dianpao], 0, 1.0, chars, &mut next);
        assert_eq!(beats.len(), 2, "胡的人一句、点炮的人一句");
        assert_eq!(beats[0].kind, BeatKind::WinDeal);
        assert_eq!(beats[0].seat, 1);
        assert_eq!(beats[1].kind, BeatKind::DealIn);
        assert_eq!(beats[1].seat, 3, "点炮的人开口");
        assert_eq!(beats[1].target, Some(1));
        // 补刀那句优先级必须低，不然它会把"胡了"挤掉
        assert!(beats[1].kind.priority() < beats[0].kind.priority());
    }

    #[test]
    fn 杠分得出明暗补() {
        for (kind, want) in [
            (KongKind::Open, "明杠"),
            (KongKind::Concealed, "暗杠"),
            (KongKind::Added, "补杠"),
        ] {
            let mut e = ev(EventKind::Kong, 2);
            e.kong_kind = Some(kind);
            let mut next = ids();
            let beats = from_events(&[e], 0, 1.0, chars, &mut next);
            assert_eq!(beats[0].kong, Some(want));
        }
    }

    /// 报听那一手引擎连着发两条（报听 + 出牌），只能算一个节拍。
    #[test]
    fn 报听只算一次() {
        let mut declare = ev(EventKind::Declare, 1);
        declare.tile = None;
        let discard = ev(EventKind::Discard, 1);
        let mut next = ids();
        let beats = from_events(&[declare, discard], 0, 1.0, chars, &mut next);
        assert_eq!(beats.len(), 1);
        assert_eq!(beats[0].kind, BeatKind::Declare);
    }

    /// 序号必须单调，音频回来才知道新旧。
    #[test]
    fn 号是单调的() {
        let mut next = ids();
        let e = ev(EventKind::Pong, 1);
        let a = from_events(std::slice::from_ref(&e), 0, 1.0, chars, &mut next);
        let b = from_events(&[e], 0, 2.0, chars, &mut next);
        assert!(b[0].id > a[0].id);
    }
}
