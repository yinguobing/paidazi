//! 提示词：把"这一手"讲清楚，然后让它只说一句。
//!
//! 两条纪律，都在这里落地：
//!
//! 1. **只喂桌上看得见的东西**。[`Facts`] 里**没有手牌**这个字段 —— 不是忘了加，
//!    是故意不给：模型手里一旦有手牌，就会开始"你这张该打"或者泄露听口。
//!    类型上没有的东西，提示词里就不会出现。
//! 2. **不许编牌名**。玩家说的话可以回，但模型不许自己报牌 —— 编错一张当场露馅。
//!
//! 2026-11-25：**"节拍"那套提示词（碰/杠/胡各一条 `action_rule`）已经删了**。
//! 牌桌事件现在走 [`crate::judge`]：先问"值不值得说"，再让它自己写。
//! 这里只剩"玩家开口了，接一句"。

use crate::beat::BeatKind;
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

/// 一条对话消息。2026-11-25 用户："你调用的是 chat completion 接口？"
///
/// 是。但以前每次都只发 `[system, user]` 两条 —— **历史是我用文字伪造的**
/// （"最近说过：……"），模型看不到自己上一轮到底回了什么。现在按接口本来的样子发：
/// system 一条 + 真正的多轮 user/assistant。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Turn {
    pub role: Role,
    pub content: String,
    /// 谁说的（官方 `messages[].name`：让模型区分同一角色下的不同参与者）。
    ///
    /// 2026-11-25 用户："牌桌现状按 user + name 的形式提供。" AI 的话也从这里进来，
    /// 由 `name` 标出是哪家说的 —— 这样一条对话里能同时容纳四个人的话。
    pub name: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    User,
    Assistant,
}

impl Role {
    pub fn key(self) -> &'static str {
        match self {
            Role::User => "user",
            Role::Assistant => "assistant",
        }
    }
}

impl Turn {
    pub fn user(content: impl Into<String>) -> Self {
        Turn {
            role: Role::User,
            content: content.into(),
            name: None,
        }
    }

    /// 带名字的 user 消息（"牌桌"、"玩家"、"老炮"……）。
    pub fn named(name: impl Into<String>, content: impl Into<String>) -> Self {
        Turn {
            role: Role::User,
            content: content.into(),
            name: Some(name.into()),
        }
    }

    pub fn assistant(content: impl Into<String>) -> Self {
        Turn {
            role: Role::Assistant,
            content: content.into(),
            name: None,
        }
    }
}

/// 拼好的一整段对话。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Messages {
    pub system: String,
    pub turns: Vec<Turn>,
}

impl Messages {
    pub fn one(system: String, user: String) -> Self {
        Messages {
            system,
            turns: vec![Turn::user(user)],
        }
    }

    /// 最后一条 user 消息（测试和日志用）。
    pub fn user(&self) -> &str {
        self.turns
            .iter()
            .rev()
            .find(|t| t.role == Role::User)
            .map(|t| t.content.as_str())
            .unwrap_or("")
    }
}

/// 扣点子的要点，压缩成三行 —— 模型只需要知道"为什么这手值得说"，
/// 不需要会算番。
const RULES: &str =
    "规矩（山西扣点子）：不能吃，只能碰和杠。必须报听才能胡，报听之后手牌锁死，摸什么打什么。
点炮要满六点才能胡，自摸翻倍、三点就能胡。没报听的人点炮要一包三，一个人赔三家。
龙胡（七对/一条龙/清一色）加十分。";

impl Facts {
    /// "桌上"那一行：每家报没报听、几副碰杠、多少分。
    pub fn table_line(&self) -> String {
        let parts: Vec<String> = self
            .seats
            .iter()
            .map(|s| {
                // 只写"报听 + 分数"。副露明细由调用方单独一行（【副露】）交代 ——
                // 两边都写会重复占 token，而且格式不一致时模型要对齐两个来源。
                let _ = s.melds;
                if s.declared {
                    format!("{}【报听】{:+}", s.name, s.score)
                } else if s.score != 0 {
                    format!("{}{:+}", s.name, s.score)
                } else {
                    s.name.to_string()
                }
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
    Messages::one(system, user)
}

#[cfg(test)]
mod tests {
    use super::*;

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

    /// 接话的提示词：玩家说的话、分差、报听状态都要在，且只许说一句。
    #[test]
    fn 接话的提示词带上玩家的话和局势() {
        let p = Persona::of(1).unwrap();
        let m = build_reply(&p, "老炮你别碰", &facts(), &["这张我要了".to_string()]);
        assert!(m.user().contains("老炮你别碰"), "玩家的话要进提示词");
        assert!(m.user().contains("领先"), "分差要说人话，不是四个数字");
        assert!(m.user().contains("老炮【报听】"), "报听状态要写进去");
        assert!(m.user().contains("这张我要了"), "最近说过要防复读");
        assert!(m.system.contains("只说一句"));
    }
}
