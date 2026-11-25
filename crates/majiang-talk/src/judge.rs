//! "此刻值不值得说一句" 的判断（实验版，只读）。
//!
//! 背景（2026-11-24 用户）：现在的语音是"事件触发 + 各种节流 + 从池子里抽一句"，
//! 结果密度可调、**相关性不可调**。要把它翻过来：由看得到局势的那一层判断
//! "有没有值得说的话"，**沉默是默认**，长度跟内容走。
//!
//! 这个模块只负责两件事：拼提示词、解析回答。要不要真的发声、怎么和牌桌耦合，
//! 由调用方决定 —— 第一版只记日志，不播音。

use crate::persona::Persona;
use crate::prompt::{Facts, Messages};

/// 一句话最多多少个字。
///
/// 不是"短评那把尺子"（那是 8/11），而是**牌桌上能说完的上限**：合成出来
/// 超过 3 秒就会被掐断（`MAX_SECONDS`），实测 4.3 字/秒，12 字 ≈ 2.8 秒。
/// 用户 2026-11-25："晚 2 秒说问题不大，太晚的不对" —— 一样，说一半更糟。
pub const MAX_CHARS: usize = 12;

/// 拼"要不要说、说什么"的提示词。
///
/// `event` 是刚发生的事（"3 号打出一张六筒"），`situation` 是额外态势
/// （危险张数、谁在追分……），`recent` 是最近说过的话（防复读），
/// `since` 是"距上一次开口多少秒"（`None` = 还没开过口）。
///
/// **节奏要交给它自己**：2026-11-25 实测，同一局里它想说 19 句、桌上只能容 6 句 ——
/// 差的那 13 句是在外面被间隔挡掉的（挡掉的那几句和播出来的那几句一样无关紧要）。
/// 与其在门口丢，不如把"你上一句才隔 3 秒"写进提示词，让它自己挑更值得的那一件。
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
         现在给你**刚发生的一件事**和**当前局势**。你要判断：此刻有没有一句\
         **值得说出口**的话。\n\n\
         规则：\n\
         1. **大多数时候没什么可说的**——那就返回空字符串。不要为了说话而说话。\
            一整局里你大概只会开口三五次。\n\
         2. 值得说的信号：有人冒险、有人听牌、牌墙见底、场面翻盘、有人做了反常的事、\
            你想给对方施压/提醒/调侃。\n\
         3. 不值得说：重复刚才说过的、只是复述规则、跟这张牌没有关系、\
            或者只是在垫场（\"嗯\"\"啊\"）。**打风牌、打幺九是常规打法，\
            不算胆量**，别拿它当话题。\n\
         4. 如果要说：中文口语，像真的在牌桌上说；该长就长、该短就短，\
            一般 5~10 个字，**最多 {max} 个字**。不许念牌名以外的解释，不许旁白。\n\
         5. **同一件事只点评一次**：你刚才说过\"报听了\"这类话，就别换个牌名再说一遍；\
            宁可不说。\n\
         6. 如果距你上一次开口不到 10 秒，除非这件事**明显**比刚才那件更重要，\
            否则别说（一场牌局里沉默不扣分）。\n\
         7. 用 JSON 输出：{{\"say\": \"...\"}}；不说就输出 {{\"say\": \"\"}}。\n",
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
         【刚发生】{event}\n\
         【态势】{situation}\n\
         【最近说过】{recent_line}\n\
         【节奏】{since_line}\n\
         【你】{you}",
        round = f.round,
        circle = f.circle,
        dealer = f.dealer,
        wall = f.wall,
        table_line = f.table_line(),
        event = event,
        situation = situation,
        recent_line = recent_line,
        since_line = since_line,
        you = p.name,
    );
    Messages { system, user }
}

/// 从模型回答里取出 `say`。空字符串/缺失 = 不说。
pub fn parse(raw: &str) -> Option<String> {
    let v: serde_json::Value = serde_json::from_str(raw.trim()).ok()?;
    let say = v.get("say")?.as_str()?.trim().to_string();
    if say.is_empty() {
        return None;
    }
    let cut = clamp(&say);
    (!cut.is_empty()).then_some(cut)
}

/// 超长的句子**在标点处断开**：宁可少说半句，也不说半截话。
///
/// 2026-11-25 实测的反例：`苏苏听牌还打白板，胆子不` —— 硬截 12 个字，
/// 最后一个词断在半路。模型偶尔写超，这不是"短一点"的问题：这句本身不成立了。
/// 断不出一个像样的句子就干脆不说（沉默是默认）。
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
        assert_eq!(parse(r#"{"say": ""}"#), None);
        assert_eq!(parse(r#"{"say": "   "}"#), None);
        assert_eq!(parse("不是 json"), None);
    }

    #[test]
    fn 说出来就留下() {
        assert_eq!(
            parse(r#"{"say": "这巡还敢打生张"}"#),
            Some("这巡还敢打生张".into())
        );
    }

    #[test]
    fn 太长就在标点处断开() {
        // 断在第一个逗号上：7 个字，一句完整的话
        let long = "这一手打得漂亮，可惜点炮了，你说是不是";
        assert_eq!(
            parse(&format!(r#"{{"say": "{long}"}}"#)).unwrap(),
            "这一手打得漂亮"
        );
        // 长句里没有标点可断：不说，而不是说半截
        let wall = "啊".repeat(60);
        assert_eq!(parse(&format!(r#"{{"say": "{wall}"}}"#)), None);
        // 刚好放得下：原样保留
        let fit = "十一个字的一句话啊啊啊啊";
        assert_eq!(fit.chars().count(), MAX_CHARS, "这条用例要正好卡上线");
        assert_eq!(parse(&format!(r#"{{"say": "{fit}"}}"#)).unwrap(), fit);
    }

    #[test]
    fn 提示词里有事件和态势_且要求可以不说() {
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
        assert!(m.system.contains("空字符串"), "必须把'不说'写成正解");
        assert!(m.system.contains("大多数时候没什么可说的"));
    }
}
