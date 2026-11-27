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
/// **牌桌上能说完的上限**：实测 4.3 字/秒，12 字 ≈ 2.8 秒。
/// 2026-11-25 调试期裁剪已停用（`parse` 不再调 `clamp`），这里只留给 `clamp` 用。
pub const MAX_CHARS: usize = 12;

/// `why` 最多留几个字（只进日志，不进牌桌）。
///
/// 16 字会把"顺带损老炮一句，不泄露牌型"切在"不泄露"这种半句上，日志读着别扭；
/// 24 字够写完一句理由，而且 `max_tokens` 由 64 顶着，不会撑爆。
const WHY_CHARS: usize = 24;

/// 把这一桌的规矩写成模型能读的几条。
///
/// 2026-11-25 用户："不如直接把玩牌规则发给它让它自己判断。" ——
/// 与其我手写"生张算不算冒险"这种猜测，不如把**真实规则**给它：
/// 报听之后手牌锁死、点炮要满六点、一包三赔三家 —— 这些约束本身就在告诉它
/// "什么算拼/算稳"。
/// "说话密度"落到提示词里的一句话。
///
/// 2026-11-27 用户问"说话密度还有实际用处吗"——查出它只剩一个字段：
/// 存了、显示"少/中/多"、日志里还写着"（现在不起作用）"。既然开口与否交给模型，
/// 就把密度写成模型能听懂的倾向，而不是在代码里配额。
pub fn density_text(d: crate::Density) -> &'static str {
    match d {
        crate::Density::Low => {
            "- 【密度·少】只在真正值得开口的地方说（胡、杠、点炮、有人报听）；其余行牌多数时候沉默。"
        }
        crate::Density::Mid => "- 【密度·中】关键时刻说，普通的摸打可以说一两句。",
        crate::Density::High => "- 【密度·多】可以多点评几手，但同一件事别重复，也别每张牌都说。",
    }
}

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
    /// 模型这一轮写了多少字（**裁剪之前**）。
    ///
    /// 2026-11-25 用户："先看看 LLM 倾向输出多少字。" 提示词里已经不写字数上限，
    /// 那就得把原始长度记进日志 —— 否则只能看到被裁过的结果，量不出倾向。
    pub chars: usize,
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

/// 怎么看牌桌上发来的三种消息。
///
/// 2026-11-25 用户改写：「开局时，你会收到一条消息……本局结束后……」
/// 这一段是用户自己写的，除了补上【座次】（开局消息里真有这一行）之外照抄。
const TABLE: &str = "\
开局时，你会收到一条消息，内容：
- 【开局】：圈、第几局、庄家是谁、你从哪家往右、各家累计分、上一局谁怎么胡的、你的起手牌。一局来一次。
行牌中，桌上一有动静就来一条消息：
- 【墙N · 第M巡】……【我】……【河】：墙=牌墙还剩几张，巡=第几轮。
本局结束后：
- 【本局结束】……【摊牌】……【结算】：一局打完，四家手牌全开，分数落定。
牌面写法：「万1559」是一万、五万、五万、九万（同一个数字出现几次就是几张）；「字 东南」是东风、南风；没有的花色不写。
【河】是各家打出去的牌；【我】是你自己的手牌——牌局中别人看不见。牌局结束后大家会摊牌。";

/// 行牌中（含开局）的落笔要求：用户原话，只多了一条物理上限。
///
/// 「最多 12 个字」不是风格要求，是 TTS 的 3 秒天花板（`MAX_SECONDS`）：
/// 实测 4.3 字/秒，超了会被掐成半截话，比不说更糟。
/// 落笔要求：用户原话 + 三种消息各自的长短。
///
/// 2026-11-25 用户："需要在提示词中限制字符数量……在牌局开始和结束时，允许较长的
/// 字符数，但是在牌局中，要简短。" system 仍然一局不换（用户定的），所以长短按
/// **消息头**分，不按阶段换提示词。
///
/// 数字不是拍脑袋：实测念白 ≈4.3 字/秒，12 字 ≈ 2.8 秒、30 字 ≈ 7 秒。
/// 行牌中两句之间只有半秒到一秒，说长了别人就没地方说话；开局和结算有大片空当，
/// 那是她该热闹的时候。
const WRITE: &str = "\
当你收到消息后，你可以选择说一句话或者不说。如果要说，记得不要泄露自己的底牌。当牌局结束后，大家摊牌，此时可以评论自己底牌。

两条硬规矩：
- 桌上已经有人替你报牌了：出牌、碰、杠、胡、报听都有现成的念牌音，说得清清楚楚。所以别再说「碰」「一万」「我胡了」这种话——那是重复，桌上的人已经听见了。
- 「不泄露底牌」是说：不报自己手里的牌名，不说自己在等哪几张，不说「我差一张」，不说自己几对几搭。要提牌，就提已经打出来的、河里的、别人副露的。

牌桌上的分寸：不是每张牌都值得一句。你上一句刚说完，下一张牌就当没看见——除非有人报听、有人点炮、有人杠。一局下来，能让人记住的也就几句。

长短按消息分：
- 【开局】：只说一句，最多 20 个字 —— 招呼、损人、说手气，都行。
- 【墙N · 第M巡】：只说一句，5~12 个字，能短就短。桌上一张一张出，你没空长篇大论。
- 【本局结束】：可以多说两句，最多 30 个字 —— 复盘、甩锅、损人都行。

语言要简短，有幽默感就更好了。";

/// 收尾：怎么输出。
const JSON_LINE: &str = "输出JSON：{\"say\": \"要说的话\", \"why\": \"简短的理由\"}；不说就输出 {\"say\": \"\", \"why\": \"为什么不说\"}。\n\n玩得开心！";

/// 玩家是谁 —— 人设里要用真名，还得知道怎么称呼（姓、名分开给）。
///
/// 2026-11-26 用户："为了提升沉浸感，我们需要把玩家与角色的关系也一起植入提示词内，
/// 包括玩家名字。" 人设文本里用 `{玩家}` / `{姓}` / `{名}` 三个占位符，
/// 由 [`build`] 填 —— 这样 `Persona` 还是 `&'static str`，不用为每个玩家造一份。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Who {
    pub name: String,
    pub surname: String,
    pub given: String,
}

impl Who {
    pub fn new(name: &str, surname: &str, given: &str) -> Self {
        Who {
            name: name.to_string(),
            surname: surname.to_string(),
            given: given.to_string(),
        }
    }

    /// 把一段人设里的占位符换成真名。
    pub fn fill(&self, text: &str) -> String {
        text.replace("{玩家}", &self.name)
            .replace("{姓}", &self.surname)
            .replace("{名}", &self.given)
    }
}

/// 拼"要不要说、说什么"的对话。
///
/// `user` 是这一轮给它的牌桌消息（开局 / 一步 / 结算），`history` 是这个角色
/// 自己的对话历史（含它选择沉默的那些轮）。`system` = 人设 + 这一桌的规矩。
///
/// 2026-11-25 用户定的结构：**每个 AI 一份对话，各自有自己的 system**；
/// 牌桌现状用 `user + name` 提供。**system 一局不换** —— 阶段差异全在 user 那条
/// 消息里（"system prompt 是统一的。不要在结算时做 system prompt 的替换工作。"）。
/// 这也正好吃到前缀缓存：同一局里 system 不会被改写。
pub fn build(p: &Persona, who: &Who, user: String, rules: &str, history: &[Turn]) -> Messages {
    let system = format!(
        "{persona}\n\n{rules}\n\n{TABLE}\n\n{WRITE}\n\n{JSON_LINE}",
        persona = who.fill(p.prompt),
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
        // JSON 坏了（最常见是 `max_tokens` 把 `why` 写到一半切断）：别把整句
        // 一起扔掉 —— 已经写完的 `say` 还能用，见 `salvage`。
        Err(_) => {
            return match salvage(raw) {
                Some(say) => {
                    let chars = say.chars().count();
                    Judged {
                        say: Some(say),
                        on: None,
                        why: String::new(),
                        chars,
                    }
                }
                None => Judged::default(),
            };
        }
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
        .take(WHY_CHARS)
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
            chars: 0,
        };
    }
    // 2026-11-25 用户："解除 12 字的限制，看下 AI 写的长文本究竟是什么内容。"
    // 所以这一层**不裁**：原样交给调用方，长度记在 `chars` 里，怎么念由播放那层
    // 自己的物理上限决定（3 秒音频）。要恢复裁剪，把 `clamp` 接回来即可。
    let chars = say.chars().count();
    Judged {
        say: Some(say),
        on,
        why,
        chars,
    }
}

/// 从坏掉的 JSON 里把 `say` 捞出来。
///
/// 2026-11-25 实测（结算那一问）：
///
/// ```text
/// {"say": "我这一手万子一到九，摆着好看，结果全给人家当嫁妆了——算数我擅长，输钱这门功课还得补补。",
///  "why": "摊牌后自嘲，气氛轻松，顺带点出自己其实牌不差只是没成
/// ```
///
/// `why` 写到一半断了，整段不是合法 JSON —— 于是那句**已经说完整**的话也跟着
/// 消失，模型在日志里表现为"不说、理由空"。这里把 `say` 的值单独扫出来：
/// 引号成对出现就是完整的原话；没合上（被从中间切断）就退到最后一个标点，
/// 还是凑不出一句完整的话就放弃。
fn salvage(raw: &str) -> Option<String> {
    let at = raw.find("\"say\"")?;
    let rest = &raw[at + "\"say\"".len()..];
    let start = rest.find('"')? + 1;
    let mut out = String::new();
    let mut esc = false;
    let mut closed = false;
    for c in rest[start..].chars() {
        if esc {
            out.push(c);
            esc = false;
            continue;
        }
        match c {
            '\\' => esc = true,
            '"' => {
                closed = true;
                break;
            }
            _ => out.push(c),
        }
    }
    let out = out.trim().to_string();
    if out.is_empty() {
        return None;
    }
    if closed {
        return Some(out);
    }
    // 话本身也被切断了：退到最后一个标点，凑不出整句就不说
    let cut = out
        .char_indices()
        .rfind(|(_, c)| matches!(c, '。' | '！' | '？' | '，' | '～' | '…'))?;
    // 标点留着：念出来那一顿是句子的一部分
    let head = out[..cut.0 + cut.1.len_utf8()].trim().to_string();
    (!head.is_empty()).then_some(head)
}

/// 超长的句子**在标点处断开**：宁可少说半句，也不说半截话。
///
/// 2026-11-25 实测的反例：`苏苏听牌还打白板，胆子不` —— 硬截 12 个字，
/// 最后一个词断在半路。模型偶尔写超，这不是"短一点"的问题：这句本身不成立了。
/// 断不出一个像样的句子就干脆不说。
///
/// **现在 `parse` 不调它**（用户在量模型自己的长度），留着给量完以后接回去用。
pub fn clamp(say: &str) -> String {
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

    fn who() -> Who {
        Who::new("尹国冰", "尹", "国冰")
    }

    /// 说话密度要真的进提示词（2026-11-27：以前它只是个没用的字段）。
    #[test]
    fn 密度写进提示词() {
        use crate::Density;
        let texts = [
            (Density::Low, density_text(Density::Low)),
            (Density::Mid, density_text(Density::Mid)),
            (Density::High, density_text(Density::High)),
        ];
        for (d, t) in texts {
            assert!(t.contains("【密度"), "{d:?} 缺标记：{t}");
        }
        assert_ne!(texts[0].1, texts[1].1);
        assert_ne!(texts[1].1, texts[2].1);
        assert_ne!(texts[0].1, texts[2].1);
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

    /// 长度：**现在不裁**，原样留着（用户在量模型自己想写多长）。
    ///
    /// 2026-11-25 用户："解除 12 字的限制，看下 AI 写的长文本究竟是什么内容。"
    #[test]
    fn 超长的话原样保留并记下长度() {
        let long = "这一手打得漂亮，可惜点炮了，你说是不是";
        let v = parse(&format!(r#"{{"say": "{long}"}}"#));
        assert_eq!(v.say.as_deref(), Some(long), "一个字都不许动");
        assert_eq!(v.chars, long.chars().count());
        assert!(v.chars > MAX_CHARS);
        // 空就是空
        assert_eq!(parse(r#"{"say":""}"#).chars, 0);
        assert_eq!(parse(r#"{"say":"要"}"#).chars, 1);
    }

    /// 被 `max_tokens` 切断的 JSON：已经说完的那一句要救回来。
    ///
    /// 2026-11-25 实测的原文（用户日志里那一行），`why` 断在半路 —— 以前整句都丢。
    #[test]
    fn json被切断也把那句话救回来() {
        let raw = r#"{"say": "我这一手万子一到九，摆着好看，结果全给人家当嫁妆了——算数我擅长，输钱这门功课还得补补。", "why": "摊牌后自嘲，气氛轻松，顺带点出自己其实牌不差只是没成"#;
        let v = parse(raw);
        assert_eq!(
            v.say.as_deref(),
            Some(
                "我这一手万子一到九，摆着好看，结果全给人家当嫁妆了——算数我擅长，输钱这门功课还得补补。"
            )
        );
        assert_eq!(v.why, "");
        // 话本身被切断：退到最后一个标点
        let cut = r#"{"say": "二筒摸进来，手气不错呀～结果后面还有一大截没写完"#;
        assert_eq!(parse(cut).say.as_deref(), Some("二筒摸进来，手气不错呀～"));
        // 一个字都没断出来：不说
        assert_eq!(parse(r#"{"say": "二筒摸进来手气不错结果后面"#).say, None);
        // 完全不是 JSON：还是不说
        assert_eq!(parse("抱歉，我不能").say, None);
    }

    /// 裁剪这一层还留着（量完长度要接回去），规矩不变：断不出整句就不说。
    #[test]
    fn 裁剪在标点处断_断不出就不说() {
        // 断在第一个逗号上：7 个字，一句完整的话
        assert_eq!(
            clamp("这一手打得漂亮，可惜点炮了，你说是不是"),
            "这一手打得漂亮"
        );
        // 长句里没有标点可断：不说，而不是说半截
        assert_eq!(clamp(&"啊".repeat(60)), "");
        // 刚好放得下：原样保留
        let fit = "十一个字的一句话啊啊啊啊";
        assert_eq!(fit.chars().count(), MAX_CHARS, "这条用例要正好卡上线");
        assert_eq!(clamp(fit), fit);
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
            &who(),
            "【墙 40 · 第 3 巡】3 号打出一张六筒".to_string(),
            &rules,
            &history,
        );
        assert!(m.system.contains("你叫苏苏"), "system 是这个角色的人设");
        assert!(m.system.contains("报听之后手牌锁死"), "规矩要在 system 里");
        assert!(m.system.contains("不要泄露自己的底牌"), "自己的底牌要封住");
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

    /// 人设里的 `{玩家}` / `{姓}` / `{名}` 要换成真名。
    ///
    /// 2026-11-26 用户："把玩家与角色的关系也一起植入提示词内，包括玩家名字。"
    #[test]
    fn 人设里填真名() {
        let p = Persona::of(2).unwrap();
        let rules = rules_text(&majiang_core::rules::Rules::koudian());
        let m = build(&p, &who(), "【开局】…".into(), &rules, &[]);
        assert!(m.system.contains("尹国冰"), "全名要出现");
        assert!(m.system.contains("国冰哥"), "苏苏叫他「国冰哥」");
        assert!(!m.system.contains("{玩家}"), "占位符没填：{}", m.system);
        assert!(!m.system.contains("{姓}"));
        // 陈老师叫"小尹"
        let chen = Persona::of(3).unwrap();
        let m = build(&chen, &who(), "【开局】…".into(), &rules, &[]);
        assert!(m.system.contains("「小尹」"), "{}", m.system);
        // 老炮叫他"国冰"、熟了喊"老尹"
        let pao = Persona::of(1).unwrap();
        let m = build(&pao, &who(), "【开局】…".into(), &rules, &[]);
        assert!(m.system.contains("你叫他国冰"), "{}", m.system);
        assert!(m.system.contains("老尹"), "{}", m.system);
    }

    /// 一局的三种消息共用同一份 system —— 阶段差异只在 user 那条里。
    ///
    /// 2026-11-25 用户："system prompt 是统一的。不要在结算时做 system prompt
    /// 的替换工作。" 顺带的好处：同一局里 system 不变，前缀缓存一直命中。
    #[test]
    fn 三个阶段共用同一份system() {
        let p = Persona::of(2).unwrap();
        let rules = rules_text(&majiang_core::rules::Rules::koudian());
        let opening = build(&p, &who(), "【开局】…".into(), &rules, &[]);
        let step = build(&p, &who(), "【墙 40 · 第 3 巡】…".into(), &rules, &[]);
        let settle = build(&p, &who(), "【本局结束】…".into(), &rules, &[]);
        assert_eq!(opening.system, step.system);
        assert_eq!(step.system, settle.system, "结算不许换 system");
        // 三个阶段都得看得懂三种消息（否则结算时不知道【摊牌】是什么）
        for what in ["【开局】", "【墙N · 第M巡】", "【本局结束】", "「万1559」"]
        {
            assert!(settle.system.contains(what), "格式说明缺 {what}");
        }
        // 两条硬规矩：别重复念牌音、不许报手里的牌
        assert!(settle.system.contains("已经有人替你报牌了"));
        assert!(settle.system.contains("不报自己手里的牌名"));
        assert!(settle.system.contains("不说自己在等哪几张"));
        // 底牌：用户原话，一个字不改
        assert!(
            settle
                .system
                .contains("记得不要泄露自己的底牌。当牌局结束后，大家摊牌，此时可以评论自己底牌。")
        );
        // 长短按消息头分（2026-11-25 用户：开局/结算可以长，行牌中要短）：
        // 一条 system 里把三种情况都写清楚，不换提示词
        // 开局一句、20 字以内（2026-11-26 用户："同意，限制到20字"）
        assert!(settle.system.contains("【开局】：只说一句，最多 20 个字"));
        assert!(settle.system.contains("5~12 个字"), "行牌中要短");
        assert!(
            settle
                .system
                .contains("【本局结束】：可以多说两句，最多 30 个字")
        );
    }
}
