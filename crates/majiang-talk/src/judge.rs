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
use crate::prompt::{Messages, Turn};

/// 一句话最多多少个字。
///
/// **牌桌上能说完的上限**：合成出来超过 3 秒会被掐断（`MAX_SECONDS`），
/// 实测 4.3 字/秒，12 字 ≈ 2.8 秒。说一半比不说更糟。
pub const MAX_CHARS: usize = 12;

/// 把这一桌的规矩写成模型能读的几条。
///
/// 2026-11-25 用户："不如直接把玩牌规则发给它让它自己判断。" ——
/// 与其我手写"生张算不算冒险"这种猜测，不如把**真实规则**给它：
/// 报听之后手牌锁死、点炮要满六点、一包三赔三家 —— 这些约束本身就在告诉它
/// "什么算拼/算稳"。
pub fn rules_text(r: &majiang_core::rules::Rules) -> String {
    let mut out = vec![format!("这一桌的规矩（{}）：", r.name)];
    out.push(match (r.allow_chow, r.allow_pong, r.allow_kong) {
        (false, true, true) => "- 不能吃，只能碰和杠。".to_string(),
        (true, true, true) => "- 可以吃、碰、杠。".to_string(),
        (false, true, false) => "- 不能吃，只能碰。".to_string(),
        _ => "- 只能自摸。".to_string(),
    });
    if r.must_declare_tenpai {
        out.push(
            "- 必须报听才能胡。报听之后手牌锁死，摸什么打什么；扣点子允许杠、不许换牌。"
                .to_string(),
        );
    } else {
        out.push("- 成牌就能胡，不用报听。".to_string());
    }
    let p = &r.points;
    if p.min_deal_in > 0 {
        out.push(format!(
            "- 点炮要满 {} 点才算胡；自摸点数 ×{}，所以自摸 {} 点就能胡。",
            p.min_deal_in,
            p.self_draw_mult,
            (p.min_deal_in / p.self_draw_mult.max(1))
        ));
    }
    if p.bao_three {
        out.push("- 没报听的人点的炮，被胡时一包三：他一个人赔三家。".to_string());
    }
    if p.dragon_bonus > 0 {
        out.push(format!(
            "- 龙胡（七对 / 一条龙 / 清一色）另加 {} 点。",
            p.dragon_bonus
        ));
    }
    out.push(match r.quemen {
        majiang_core::rules::Quemen::Hard => "- 必须缺一门。".to_string(),
        majiang_core::rules::Quemen::Bonus => "- 缺一门有加分。".to_string(),
        majiang_core::rules::Quemen::Off => "- 不挑门。".to_string(),
    });
    if r.locked_tiles > 0 {
        out.push(format!("- 开局要锁死 {} 张牌，打不出去。", r.locked_tiles));
    }
    out.push("- 牌墙摸完没人胡算荒庄，重来。".to_string());
    out.join("\n")
}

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

/// 牌桌消息的三个阶段 —— 一条消息只答一个阶段的问题。
///
/// 2026-11-25 用户："现在的太过冗余。我们需要给 message 划分阶段。" 一条消息里
/// 混着"一局不变的"（局数、庄家、积分）和"每步都变的"（手牌、牌河、事件），
/// 于是每一问都得把不变的再念一遍。分阶段 = 按**变化频率**分：
///
/// - [`Stage::Opening`]：一局一次。局数、座次、积分、上一局、起手牌。
/// - [`Stage::Step`]：每个事件一次。墙/巡 + 事件 + 我的牌 + 牌河。
/// - [`Stage::Settle`]：一局一次。摊牌 + 结算 —— 这时手牌全开，听口可以直说。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    Opening,
    Step,
    Settle,
}

/// 怎么看牌桌上发来的三种消息。开局、行牌、结算共用（一局里只出现一次的那两种
/// 也在里面交代清楚，省得模型到结算时不知道【摊牌】是什么）。
const TABLE: &str = "\
你在这桌牌上打牌，不是解说，也不是裁判：想说就插一句，不用等轮到你。\
牌桌只给你三种消息：
- 【开局】：圈、第几局、庄家、你从哪家往右、各家累计分、上一局谁怎么胡的、你的起手牌。一局来一次。
- 【墙 N · 第 M 巡】……【我】……【河】：行牌中，桌上一有动静就来一条。墙 = 牌墙还剩几张，巡 = 第几轮。
- 【本局结束】……【摊牌】……【结算】：一局打完，四家手牌全开，分数落定。
牌面写法：「万 1559」是一万、五万、五万、九万（同一个数字出现几次就是几张）；「字 东南」是东风、南风；没有的花色不写。
【河】是各家打出去的牌；【我】是你自己的手牌 —— 只有这个别人看不见。

";

/// 行牌中（含开局）的落笔要求：自己的听口封着。
fn write_rules_step(max: usize) -> String {
    format!(
        "落笔要求：\n\
         - 说，就说给**具体的人**听（\"炮叔，这手你是拼了\"），不是自言自语。\n\
         - 别复述刚发生的事（\"苏苏打了六筒\"不是话）。\n\
         - 你手里有什么只有你知道：**不许说出你在等哪几张牌、也不许暗示**。\n\
         - 没人在牌桌上报听之前，不许提\"听\"\"等张\"\"点炮\"。\n\
         - 把牌名换成别的牌还成立的话，就别说了。\n\
         - 一句 5~10 个字，**最多 {max} 个字**；中文口语，不加引号括号表情。\n\
         - 只许用牌桌消息里给过的牌名，不许自己编。\n\n\
         输出 JSON：{{\"say\": \"要说的话\", \"why\": \"不超过八个字的理由\"}}；\
         不说就输出 {{\"say\": \"\", \"why\": \"为什么不说\"}}。\n"
    )
}

/// 结算的落笔要求：摊牌了，听口解禁。
///
/// 2026-11-25 用户："阶段3 解禁听口。" 一局打完，四家的牌都摆在桌上，
/// 这时候说"你等的那张早没了"是复盘，不是泄底。
fn write_rules_settle(max: usize) -> String {
    format!(
        "落笔要求：\n\
         - 已经摊牌了：四家的牌都在桌上，谁在等哪几张、谁差一张，都可以直说。\n\
         - 这局的事可以翻：谁点的炮、谁一包三、谁该摸没摸、谁手上那副可惜了。\n\
         - 说，就说给**具体的人**听，不是自言自语。\n\
         - 一句 5~10 个字，**最多 {max} 个字**；中文口语，不加引号括号表情。\n\
         - 只许用消息里给过的牌名，不许自己编。\n\n\
         输出 JSON：{{\"say\": \"要说的话\", \"why\": \"不超过八个字的理由\"}}；\
         不说就输出 {{\"say\": \"\", \"why\": \"为什么不说\"}}。\n"
    )
}

/// 拼"要不要说、说什么"的对话。
///
/// `user` 是这一阶段给它的牌桌消息（开局 / 一步 / 结算），`history` 是这个角色
/// 自己的对话历史（含它选择沉默的那些轮）。`system` = 人设 + 这一桌的规矩。
///
/// 2026-11-25 用户定的结构：**每个 AI 一份对话，各自有自己的 system**；
/// 牌桌现状用 `user + name` 提供。
pub fn build(p: &Persona, stage: Stage, user: String, rules: &str, history: &[Turn]) -> Messages {
    let tail = match stage {
        Stage::Settle => write_rules_settle(MAX_CHARS),
        Stage::Opening | Stage::Step => write_rules_step(MAX_CHARS),
    };
    let system = format!(
        "{persona}\n\n{rules}\n\n{TABLE}{tail}",
        persona = p.prompt,
        rules = rules,
    );
    let mut turns = history.to_vec();
    turns.push(Turn::named("牌桌", user));
    Messages { system, turns }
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
    use crate::prompt::Role;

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

    /// 结构：system = 人设 + 规矩；历史照原样带上；这一轮是带名字的【牌桌】。
    ///
    /// 2026-11-25 用户："每个 AI 玩家一份对话，各自有各自的 system；牌桌现状按
    /// user + name 的形式提供。"
    #[test]
    fn 一条对话里有人设_规矩_历史和牌桌() {
        let p = Persona::of(2).unwrap();
        let rules = rules_text(&majiang_core::rules::Rules::koudian());
        let history = vec![
            Turn::named("牌桌", "【刚发生】test"),
            Turn::assistant(r#"{"say":"","why":"没事"}"#),
        ];
        let m = build(
            &p,
            Stage::Step,
            "【墙 40 · 第 3 巡】3 号打出一张六筒".to_string(),
            &rules,
            &history,
        );
        assert!(m.system.contains("你叫苏苏"), "system 是这个角色的人设");
        assert!(m.system.contains("报听之后手牌锁死"), "规矩要在 system 里");
        assert!(
            m.system.contains("不许说出你在等哪几张牌"),
            "自己的听口要封住"
        );
        assert_eq!(m.turns.len(), 3, "历史两轮 + 这一轮");
        assert_eq!(m.turns[0].role, Role::User);
        assert_eq!(m.turns[0].name.as_deref(), Some("牌桌"));
        assert_eq!(m.turns[1].role, Role::Assistant);
        assert_eq!(m.turns[2].name.as_deref(), Some("牌桌"));
        assert!(m.turns[2].content.contains("六筒"));
        // 不许再写频率配额
        for banned in ["三五次", "10 秒", "沉默不扣分"] {
            assert!(!m.system.contains(banned), "配额暗示还在：{banned}");
        }
    }

    /// 三个阶段发出去的消息不一样，但 system 只差最后那段落笔要求。
    ///
    /// 2026-11-25 用户："给 message 划分阶段……阶段3 解禁听口。"
    #[test]
    fn 结算解禁听口_行牌不解禁() {
        let p = Persona::of(2).unwrap();
        let rules = rules_text(&majiang_core::rules::Rules::koudian());
        let step = build(&p, Stage::Step, "【我】万 15".into(), &rules, &[]);
        let settle = build(&p, Stage::Settle, "【摊牌】…".into(), &rules, &[]);
        assert!(step.system.contains("不许说出你在等哪几张牌"));
        assert!(
            !settle.system.contains("不许说出你在等哪几张牌"),
            "结算已经摊牌了，听口是明摆着的"
        );
        assert!(settle.system.contains("都可以直说"), "要明确解禁");
        // 开局跟行牌同一套（还没摊牌，自己手里的话不能漏）
        let opening = build(&p, Stage::Opening, "【开局】…".into(), &rules, &[]);
        assert_eq!(opening.system, step.system, "开局和行牌只差用户消息");
        // 三种消息的格式说明三份都要有 —— 否则结算时看不懂【摊牌】
        for s in [&step.system, &settle.system] {
            for what in ["【开局】", "【墙 N · 第 M 巡】", "【摊牌】", "「万 1559」"]
            {
                assert!(s.contains(what), "格式说明缺 {what}");
            }
        }
    }
}
