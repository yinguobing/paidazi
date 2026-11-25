//! "此刻要不要开口"的判断 —— 这一桌唯一的说话渠道。
//!
//! 2026-11-25 用户："将要不要开口这件事完全交给 LLM。" 所以这里不再有任何
//! 配额暗示（"一局只说三五次"、"距上次不到 10 秒别说"全部删除），也不在
//! 外面做频率闸门。提示词负责两件事：
//!
//! 1. 把**桌上公开的事实**说清楚（这一手生不生、谁报了听、谁几副副露、河里什么情况）
//! 2. 给一套**判断标准**，不给配额：什么算"非说不可"，什么只是复述
//!
//! 输出带一个 `why`：它为什么说 / 为什么不说。这个字段不进牌桌，只进日志 ——
//! 没有它，调提示词就是盲调。

use crate::persona::Persona;
use crate::prompt::{Facts, Messages};

/// 一句话最多多少个字。
///
/// **牌桌上能说完的上限**：合成出来超过 3 秒会被掐断（`MAX_SECONDS`），
/// 实测 4.3 字/秒，12 字 ≈ 2.8 秒。说一半比不说更糟。
pub const MAX_CHARS: usize = 12;

/// 模型的回答。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Judged {
    /// 要说的话（`None` = 不说）
    pub say: Option<String>,
    /// 说的是【刚发生】里第几件（从 1 开始；单件时可以不给）
    pub on: Option<usize>,
    /// 为什么（≤8 字，只进日志）
    pub why: String,
}

/// 拼"要不要说、说什么"的提示词。
///
/// `event` 是刚发生的事（"苏苏打出一张六筒（河里此前 0 张，生张）"），
/// `situation` 是额外态势（副露、河里、牌墙、报听、分差），
/// `recent` 是最近真播出去的三句，`since` 是距上次开口多少秒（`None` = 还没开口）。
pub fn build(
    p: &Persona,
    event: &str,
    f: &Facts,
    situation: &str,
    recent: &[String],
    since: Option<f64>,
) -> Messages {
    let system = format!(
        "{persona}\n\n你在一桌山西扣点子麻将上，和另外三个人打牌。\n\
         现在桌上刚发生一件事。你要判断：**此刻有没有一句非说不可的话**。\n\n\
         判断标准 —— 下面三条里至少一条成立，才开口：\n\
         1. **反常**：有人做了不合常理的决定（明显在冒险、明显在缩、被逼到墙角）。\n\
         2. **局面变了**：报听、牌墙见底、一炮多响、分差翻盘 —— 这一手改变了谁的局面。\n\
         3. **你知道一句有用的话**：提醒、施压、拆穿、调侃，而且这话对着**具体的人**说才有意义。\n\n\
         如果【刚发生】里带编号（①②③…），**挑一件说你真想说的**，用 \"on\" 指出是第几件；\
         两件合起来才成立（\"他碰完就打这个给我\"）可以合成一句，\"on\" 给其中更关键的那件。\n\
         不要为了覆盖全部而一件说一句。\n\n\
         不必开口的情形：\n\
         - 只是复述刚发生的事（\"苏苏打了六筒\"不是话）\n\
         - 跟这一手没关系，或者换谁来打都一样\n\
         - 同一件事你已经点过一次\n\
         - 只是为了填个安静\n\n\
         说不说由你定 —— 觉得值得就说，觉得没话就别说。**没有「一局只能说几句」这回事。**\n\n\
         落笔要求：\n\
         - 中文口语，像真的在牌桌上说；一般 5~12 个字，**最多 {max} 个字**。\n\
         - 只许用【刚发生】【桌上】【河里】里给过的牌名，不许自己编。\n\
         - 不许念牌名以外的解释，不许旁白，不许括号和表情。\n\
         - 【态势】里没人报听之前，不许提\"听\"\"等张\"\"点炮\"；报了听就可以聊。\n\n\
         输出 JSON：{{\"say\": \"要说的话\", \"on\": 1, \"why\": \"不超过八个字的理由\"}}；\n\
         不说就输出 {{\"say\": \"\", \"why\": \"为什么不说\"}}。\n",
        persona = p.prompt,
        max = MAX_CHARS,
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
    let since_line = match since {
        Some(secs) => format!("你上一次开口是 {secs:.0} 秒前"),
        None => "你还没开过口".to_string(),
    };
    let user = format!(
        "【这一局】第 {round} 局 · {circle} · 庄家 {dealer} · 牌墙剩 {wall} 张\n\
         【桌上】{table_line}\n\
         【态势】{situation}\n\
         【刚发生】{event}\n\
         【最近说过】{recent_line}\n\
         【节奏】{since_line}\n\
         【你】{you}",
        round = f.round,
        circle = f.circle,
        dealer = f.dealer,
        wall = f.wall,
        table_line = f.table_line(),
        situation = situation,
        event = event,
        recent_line = recent_line,
        since_line = since_line,
        you = p.name,
    );
    Messages { system, user }
}

/// 从模型回答里取出 `say` 和 `why`。空字符串/缺失 = 不说。
pub fn parse(raw: &str) -> Judged {
    let v: serde_json::Value = match serde_json::from_str(raw.trim()) {
        Ok(v) => v,
        Err(_) => return Judged::default(),
    };
    let on = v
        .get("on")
        .and_then(|o| o.as_u64())
        .map(|o| o as usize)
        .filter(|o| *o > 0);
    let why = v
        .get("why")
        .and_then(|w| w.as_str())
        .unwrap_or("")
        .trim()
        .chars()
        .take(16)
        .collect::<String>();
    let say = v
        .get("say")
        .and_then(|s| s.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    if say.is_empty() {
        return Judged {
            say: None,
            on: None,
            why,
        };
    }
    let cut = clamp(&say);
    Judged {
        say: (!cut.is_empty()).then_some(cut),
        on,
        why,
    }
}

/// 超长的句子**在标点处断开**：宁可少说半句，也不说半截话。
///
/// 2026-11-25 实测的反例：`苏苏听牌还打白板，胆子不` —— 硬截 12 个字，
/// 最后一个词断在半路。模型偶尔写超，这不是"短一点"的问题：这句本身不成立了。
/// 断不出一个像样的句子就干脆不说。
fn clamp(say: &str) -> String {
    let chars: Vec<char> = say.chars().collect();
    if chars.len() <= MAX_CHARS {
        return say.trim().to_string();
    }
    let head = &chars[..MAX_CHARS];
    for i in (1..head.len()).rev() {
        if matches!(
            head[i],
            '，' | '。' | '！' | '？' | '；' | ',' | '!' | '?' | ';'
        ) {
            return head[..i].iter().collect::<String>();
        }
    }
    String::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn facts() -> Facts {
        Facts {
            round: 2,
            circle: "东圈",
            dealer: 1,
            wall: 24,
            seats: std::array::from_fn(|i| crate::prompt::SeatFact {
                name: "x",
                declared: i == 2,
                melds: 0,
                score: 0,
            }),
        }
    }

    #[test]
    fn 空字符串就是不说话() {
        assert_eq!(parse(r#"{"say": ""}"#).say, None);
        assert_eq!(parse(r#"{"say": "   "}"#).say, None);
        assert_eq!(parse("不是 json").say, None);
    }

    #[test]
    fn 说出来就留下() {
        assert_eq!(
            parse(r#"{"say": "这巡还敢打生张"}"#).say,
            Some("这巡还敢打生张".into())
        );
    }

    /// `why` 只进日志，但它必须能读出来 —— 没有它，调提示词就是盲调。
    #[test]
    fn 理由也读出来() {
        let v = parse(r#"{"say": "", "why": "普通一手，没话说"}"#);
        assert_eq!(v.say, None);
        assert_eq!(v.why, "普通一手，没话说");
        let v = parse(r#"{"say": "这张敢打", "why": "生张+刚报听"}"#);
        assert_eq!(v.why, "生张+刚报听");
        // 没给理由也不许炸
        assert_eq!(parse(r#"{"say": "要"}"#).why, "");
        // `on`：说的是第几件（给了 0 或负数当没给）
        assert_eq!(parse(r#"{"say": "要", "on": 2}"#).on, Some(2));
        assert_eq!(parse(r#"{"say": "要", "on": 0}"#).on, None);
        assert_eq!(parse(r#"{"say": "要"}"#).on, None);
    }

    #[test]
    fn 太长就在标点处断开() {
        // 断在第一个逗号上：7 个字，一句完整的话
        let long = "这一手打得漂亮，可惜点炮了，你说是不是";
        assert_eq!(
            parse(&format!(r#"{{"say": "{long}"}}"#)).say.unwrap(),
            "这一手打得漂亮"
        );
        // 长句里没有标点可断：不说，而不是说半截
        let wall = "啊".repeat(60);
        assert_eq!(parse(&format!(r#"{{"say": "{wall}"}}"#)).say, None);
        // 刚好放得下：原样保留
        let fit = "十一个字的一句话啊啊啊啊";
        assert_eq!(fit.chars().count(), MAX_CHARS, "这条用例要正好卡上线");
        assert_eq!(parse(&format!(r#"{{"say": "{fit}"}}"#)).say.unwrap(), fit);
    }

    /// 提示词里要有事件、态势、判断框架，且**不许再写配额**。
    ///
    /// 用户 2026-11-25："将要不要开口这件事完全交给 LLM。" —— "一局三五次"
    /// "距上次不到 10 秒别说"这种话就是在替它定频率，必须清掉。
    #[test]
    fn 提示词给了判断框架但不给配额() {
        let p = Persona::of(1).unwrap();
        let m = build(
            &p,
            "3 号打出一张六筒",
            &facts(),
            "牌墙 24 张，2 号已报听",
            &[],
            None,
        );
        assert!(m.user.contains("六筒"));
        assert!(m.user.contains("2 号已报听"));
        assert!(m.system.contains("非说不可"), "要有判断标准");
        assert!(m.system.contains("反常"));
        assert!(m.system.contains("局面变了"));
        assert!(m.system.contains("\"why\""), "要它给出理由");
        for banned in ["三五次", "10 秒", "沉默不扣分"] {
            assert!(!m.system.contains(banned), "配额暗示还在：{banned}");
        }
    }
}
