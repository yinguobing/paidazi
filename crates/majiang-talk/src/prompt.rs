//! 提示词：把"这一手"讲清楚，然后让它只说一句。
//!
//! 三条纪律，都在这里落地：
//!
//! 1. **只喂桌上看得见的东西**。[`Facts`] 里**没有手牌**这个字段 —— 不是忘了加，
//!    是故意不给：模型手里一旦有手牌，就会开始"你这张该打"或者泄露听口。
//!    类型上没有的东西，提示词里就不会出现（有测试守着）。
//! 2. **牌名由事件给**。模型只许引用[`Beat::tile`]那一个名字，不许自己编 ——
//!    "六筒"写成"六条"当场就露馅。
//! 3. **动作要说对**。模型最容易犯的错是把"碰"当成"打牌"，于是碰完说
//!    "这张谁要谁拿"（他明明已经拿走了）。所以每类节拍带一条
//!    [`action_rule`]，用大白话说明"你现在在干什么"。

use crate::beat::{Beat, BeatKind};
use crate::persona::Persona;

/// 一个座位在这张桌子上的公开状态。**没有手牌**，故意的。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SeatFact {
    pub name: &'static str,
    /// 报听了没有（公开信息：报听要亮出来）
    pub declared: bool,
    /// 碰/杠了几副（公开信息：亮在桌上）
    pub melds: usize,
    /// 这一将的累计分（公开：计分板挂在墙上）
    pub score: i32,
}

/// 这一巡的牌桌状态。全是能看见的东西。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Facts {
    /// 第几局（一将里的局数）
    pub round: u32,
    /// 圈名，例如"东圈"
    pub circle: &'static str,
    /// 庄家座位
    pub dealer: usize,
    /// 牌墙还剩几张
    pub wall: usize,
    pub seats: [SeatFact; 4],
}

/// 拼好的两条消息。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Messages {
    pub system: String,
    pub user: String,
}

/// 扣点子的要点，压缩成三行 —— 模型只需要知道"为什么这手值得说"，
/// 不需要会算番。
const RULES: &str =
    "规矩（山西扣点子）：不能吃，只能碰和杠。必须报听才能胡，报听之后手牌锁死，摸什么打什么。
点炮要满六点才能胡，自摸翻倍、三点就能胡。没报听的人点炮要一包三，一个人赔三家。
龙胡（七对/一条龙/清一色）加十分。";

/// 每个动作到底在干什么。模型很容易把"碰"当成"打牌"。
fn action_rule(kind: BeatKind) -> &'static str {
    match kind {
        BeatKind::Pong => {
            "你刚把别人打出的牌碰了下来，亮成一组刻子。这不是你在打牌，\
             绝对不要说\"谁要谁拿\"\"这张不要了\"\"留着没用\"这类出牌的话。"
        }
        BeatKind::Kong => "你刚杠了，会多摸一张补牌。这不是你在打牌，不要说出牌的话。",
        BeatKind::Declare => "你刚报听，手牌已经锁死，只能摸什么打什么。",
        BeatKind::WinSelf => "你自摸了，这一局你赢了，可以得意。",
        BeatKind::WinDeal => "你胡了别人打出的牌，可以刺一下放铳的那家。",
        BeatKind::DealIn => "你打的那张牌被人胡了，你输了这一局，可以懊恼，也可以嘴硬。",
        BeatKind::DeadWall => "牌墙摸完了，谁都没胡，这一局荒庄。",
        BeatKind::Reply => "玩家刚跟你说话，你要接一句。",
    }
}

fn keyi(kind: BeatKind) -> &'static str {
    kind.key()
}

/// 这一手发生了什么（给模型看的那一行）。
fn happened(p: &Persona, b: &Beat, f: &Facts) -> String {
    let who = |seat: Option<usize>| -> String {
        seat.and_then(|s| f.seats.get(s))
            .map(|s| s.name.to_string())
            .unwrap_or_else(|| "那家".to_string())
    };
    let tile = b
        .tile
        .map(|t| t.name().to_string())
        .unwrap_or_else(|| "牌".to_string());
    match b.kind {
        BeatKind::Pong => format!(
            "{} 碰了 {} 打的 {}，亮在桌上（牌墙剩 {} 张）",
            p.name,
            who(b.target),
            tile,
            f.wall
        ),
        BeatKind::Kong => format!(
            "{} {}了 {}（牌墙剩 {} 张）",
            p.name,
            b.kong.unwrap_or("杠"),
            tile,
            f.wall
        ),
        BeatKind::Declare => format!("{} 报听了（牌墙剩 {} 张）", p.name, f.wall),
        BeatKind::WinSelf => format!("{} 自摸了 {}", p.name, tile),
        BeatKind::WinDeal => format!("{} 胡了 {} 打的 {}", p.name, who(b.target), tile),
        BeatKind::DealIn => format!("{} 打的 {} 被 {} 胡了", p.name, tile, who(b.target)),
        BeatKind::DeadWall => "牌墙摸完，荒庄".to_string(),
        BeatKind::Reply => "玩家跟你说了句话".to_string(),
    }
}

impl Facts {
    /// 牌桌那一行：谁报听了、谁碰了几副、分差多少。
    pub fn table_line(&self) -> String {
        let parts: Vec<String> = self
            .seats
            .iter()
            .map(|s| {
                let mut tags: Vec<String> = Vec::new();
                if s.declared {
                    tags.push("报听".to_string());
                }
                if s.melds > 0 {
                    tags.push(format!("碰杠 {} 副", s.melds));
                }
                let tail = if tags.is_empty() {
                    "没报听".to_string()
                } else {
                    tags.join(" · ")
                };
                format!("{}【{}】{:+}", s.name, tail, s.score)
            })
            .collect();
        parts.join(" · ")
    }

    /// 分差那一行只写"谁领先多少"，不写绝对分 —— 模型对数字不敏感，对"领先"敏感。
    pub fn gap_line(&self) -> String {
        let mut order: Vec<&SeatFact> = self.seats.iter().collect();
        order.sort_by_key(|s| -s.score);
        match (order.first(), order.last()) {
            (Some(a), Some(b)) if a.score != b.score => {
                format!("{} 领先 {} {} 分", a.name, b.name, a.score - b.score)
            }
            _ => "四家一样".to_string(),
        }
    }
}

/// 拼"接话"的提示词：玩家说了 `heard`，这个座位要回一句。
///
/// 跟节拍那套的区别只有一处：**它回的是"人话"**，所以多给一条
/// "先回应他说的事，再顺手说牌"；牌局事实还是只给看得见的（同一份 `Facts`）。
pub fn build_reply(p: &Persona, heard: &str, f: &Facts, recent: &[String]) -> Messages {
    let max = p.chars(BeatKind::Reply);
    let system = format!(
        "{persona}\n{RULES}\n\n玩家刚跟你说了句话，你要接一句。规则：\n\
         1. 只说一句，不超过 {max} 个字。中文口语，不加引号、括号、表情、换行。\n\
         2. 先回应他说的事——他骂你你就回嘴，他问你就答，他开玩笑你就接。\n\
         3. 不要念牌名，不要猜别人的手牌；没人在【桌上】标了报听之前，不许提\"听\"\"等张\"\"点炮\"。\n\
         4. 不许重复【最近说过】。\n\
         5. 用 JSON 输出：{{\"say\": \"...\"}}；不想理他就输出 {{\"say\": \"\"}}。",
        persona = p.prompt,
        max = max,
        RULES = RULES,
    );
    let recent_line = if recent.is_empty() {
        "（还没有）".to_string()
    } else {
        recent
            .iter()
            .map(|s| format!("「{s}」"))
            .collect::<Vec<_>>()
            .join("")
    };
    let user = format!(
        "【这一局】第 {} 局 · {} · 庄家 {} · 牌墙剩 {} 张\n\
         【桌上】{}\n\
         【分差】{}\n\
         【玩家刚才说】{}\n\
         【最近说过】{}\n\
         【你】{}",
        f.round,
        f.circle,
        f.seats.get(f.dealer).map(|s| s.name).unwrap_or("?"),
        f.wall,
        f.table_line(),
        f.gap_line(),
        heard,
        recent_line,
        p.name,
    );
    Messages { system, user }
}

/// 拼提示词。`recent` 是最近说过的两三句（防复读）。
pub fn build(p: &Persona, b: &Beat, f: &Facts, recent: &[String]) -> Messages {
    let max = p.chars(b.kind);
    let system = format!(
        "{persona}\n{RULES}\n\n{action}\n\n\
         你刚做完一个动作，要说一句。规则：\n\
         1. 只说一句，不超过 {max} 个字。中文口语，不加引号、括号、表情、换行。\n\
         2. 只说刚发生的这一件事，不预测牌局，不教别人打牌。\n\
         3. 只能引用【刚发生】里给出的牌名，不许自己编牌名，不许猜别人的手牌。\n\
         4. 没有人在【桌上】标了报听之前，不许出现\"听\"\"等张\"\"点炮\"这些字眼。\n\
         5. 不许重复【最近说过】里的句子。\n\
         6. 用 JSON 输出：{{\"say\": \"...\"}}；这次不想说话就输出 {{\"say\": \"\"}}。",
        persona = p.prompt,
        max = max,
        action = action_rule(b.kind),
        RULES = RULES,
    );
    let recent_line = if recent.is_empty() {
        "（还没有）".to_string()
    } else {
        recent
            .iter()
            .map(|s| format!("「{s}」"))
            .collect::<Vec<_>>()
            .join("")
    };
    let user = format!(
        "【这一局】第 {} 局 · {} · 庄家 {} · 牌墙剩 {} 张\n\
         【桌上】{}\n\
         【分差】{}\n\
         【刚发生】{}\n\
         【最近说过】{}\n\
         【你】{}（{}）",
        f.round,
        f.circle,
        f.seats.get(f.dealer).map(|s| s.name).unwrap_or("?"),
        f.wall,
        f.table_line(),
        f.gap_line(),
        happened(p, b, f),
        recent_line,
        p.name,
        keyi(b.kind),
    );
    Messages { system, user }
}

#[cfg(test)]
mod tests {
    use super::*;
    use majiang_core::tile::Tile;

    fn facts() -> Facts {
        Facts {
            round: 3,
            circle: "东圈",
            dealer: 1,
            wall: 24,
            seats: [
                SeatFact {
                    name: "你",
                    declared: false,
                    melds: 0,
                    score: -8,
                },
                SeatFact {
                    name: "老炮",
                    declared: true,
                    melds: 1,
                    score: 12,
                },
                SeatFact {
                    name: "苏苏",
                    declared: false,
                    melds: 2,
                    score: 1,
                },
                SeatFact {
                    name: "老陈",
                    declared: false,
                    melds: 0,
                    score: -5,
                },
            ],
        }
    }

    fn pong() -> Beat {
        let mut b = Beat::new(BeatKind::Pong, 1, 10.0, 8);
        b.target = Some(2);
        b.tile = Some(Tile::new(14)); // 六筒
        b
    }

    #[test]
    fn 提示词里有牌名_圈风_分差() {
        let m = build(&Persona::of(1).unwrap(), &pong(), &facts(), &[]);
        assert!(m.user.contains("六筒"), "牌名要从事件里来");
        assert!(m.user.contains("东圈"));
        assert!(m.user.contains("领先"), "分差要说人话，不是四个数字");
        assert!(m.system.contains("不超过 8 个字"));
    }

    /// 最要紧的一条：提示词里只准出现**事件那一张牌**。
    ///
    /// `Facts` 里没有手牌字段是设计，不是疏忽 —— 但"没人会加"这种话不能靠自觉。
    /// 这条测试数一遍 34 个牌名在提示词里出现了几次：多于一次就说明有人
    /// 把别的东西（手牌、弃牌堆）塞进来了。
    #[test]
    fn 提示词里没有别家的手牌() {
        let m = build(&Persona::of(1).unwrap(), &pong(), &facts(), &[]);
        let all: Vec<String> = (0..34).map(|i| Tile::new(i).name().to_string()).collect();
        let hits: Vec<&String> = all.iter().filter(|n| m.user.contains(*n)).collect();
        assert_eq!(
            hits,
            vec!["六筒"],
            "除了事件那张，不许出现任何牌名：{hits:?}"
        );
        // 系统提示词里一个牌名都不该有
        let system = m.system.replace("一条龙", "");
        assert!(
            !all.iter().any(|n| system.contains(n)),
            "系统提示词里不该出现牌名"
        );
    }

    #[test]
    fn 碰_不许说出牌的话术() {
        let m = build(&Persona::of(1).unwrap(), &pong(), &facts(), &[]);
        assert!(m.system.contains("谁要谁拿"));
        assert!(m.system.contains("这不是你在打牌"));
    }

    #[test]
    fn 最近说过会进提示词() {
        let recent = vec!["这张我要了".to_string(), "拿来吧你".to_string()];
        let m = build(&Persona::of(1).unwrap(), &pong(), &facts(), &recent);
        assert!(m.user.contains("这张我要了"));
        assert!(m.user.contains("拿来吧你"));
    }

    /// 局末（胡/荒庄）说长句、局中说短句 —— 上限是从语速量出来的。
    #[test]
    fn 局中短句局末长句() {
        let p = Persona::of(1).unwrap();
        let pong = build(&p, &pong(), &facts(), &[]);
        let mut win = Beat::new(BeatKind::WinSelf, 1, 10.0, 11);
        win.tile = Some(Tile::new(0));
        let win = build(&p, &win, &facts(), &[]);
        assert!(pong.system.contains("不超过 8 个字"));
        assert!(win.system.contains("不超过 11 个字"));
    }

    /// 报听是公开信息 —— 有人报听了，提示词里就要写出来，模型才敢提"听"。
    #[test]
    fn 报听状态进提示词() {
        let m = build(&Persona::of(1).unwrap(), &pong(), &facts(), &[]);
        assert!(
            m.user.contains("老炮【报听 · 碰杠 1 副】"),
            "报听和碰杠都要写进去：\n{}",
            m.user
        );
        assert!(m.user.contains("苏苏【碰杠 2 副】"));
    }
}
