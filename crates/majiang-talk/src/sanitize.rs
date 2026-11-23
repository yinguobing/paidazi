//! 收口：外部文本进门之前必须过这一关。
//!
//! 提示词是"请求"，这里是"强制"。模型可能：不守字数、把牌名编错、顺嘴把别人的
//! 听口说出来、回一段 markdown、什么都不说还回个空串。这一层是唯一能保证
//! "它胡说八道也伤不到牌局"的地方，所以宁可丢，不可猜。
//!
//! 纯函数，测试最好写 —— 每个判断都对应用户能看见的一种坏输出。

use majiang_core::tile::Tile;

/// 从这个节拍允许提的牌名（除了它，别的牌名一律视为"编的"）。
fn allowed_tile(beat: &crate::beat::Beat) -> Option<&'static str> {
    beat.tile.map(|t| t.name())
}

/// 从模型回复里取出一句话。
///
/// 接受三种形状：`{"say": "..."}`、`{"say": ["...", "..."]}`（池子）、以及裸文本
/// （模型没守 JSON 的输出）。都解析不出来就当没有。
pub fn extract(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if let Ok(v) = serde_json::from_str::<serde_json::Value>(trimmed) {
        match v.get("say") {
            Some(serde_json::Value::String(s)) => return Some(s.clone()),
            Some(serde_json::Value::Array(items)) => {
                return items
                    .iter()
                    .filter_map(|i| i.as_str())
                    .find(|s| !s.trim().is_empty())
                    .map(|s| s.to_string());
            }
            _ => {}
        }
    }
    // 裸文本兜底：只认第一行，别把整段解释当台词
    let line = trimmed.lines().next().unwrap_or("").trim();
    if line.is_empty() || line.starts_with('{') {
        return None;
    }
    Some(line.to_string())
}

/// 洗掉壳子：引号、书名号、方括号、markdown、多余空白。
fn tidy(text: &str) -> String {
    let stripped: String = text
        .chars()
        .filter(|c| {
            !matches!(
                c,
                '"' | '\'' | '“' | '”' | '‘' | '’' | '「' | '」' | '『' | '』'
            )
        })
        .filter(|c| !matches!(c, '（' | '）' | '(' | ')' | '【' | '】' | '[' | ']'))
        .filter(|c| !matches!(c, '#' | '*' | '`' | '_' | '~'))
        .map(|c| if c == '\n' || c == '\t' { ' ' } else { c })
        .collect();
    stripped
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .trim_matches(|c: char| c == '，' || c == ',' || c == '。' || c == '；' || c == ';')
        .to_string()
}

/// 截到 `max` 个字以内：优先在标点处断，没有标点就硬截。
fn clamp(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_string();
    }
    let head: Vec<char> = text.chars().take(max + 4).collect();
    // 在"能放下的范围"里找最后一个标点（标点本身不要）
    let mut cut = max;
    for (i, c) in head.iter().enumerate().take(max.max(1)) {
        if matches!(
            c,
            '，' | ',' | '。' | '！' | '!' | '？' | '?' | '；' | ';' | ' '
        ) && i > 0
        {
            cut = i;
        }
    }
    let out: String = text.chars().take(cut).collect();
    out.trim_end_matches(['，', ',', '。', '！', '!', '？', '?', '；', ';', ' '])
        .to_string()
}

/// 该不该拦。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reject {
    /// 模型这次选择不说
    Silent,
    /// 空/纯标点
    Empty,
    /// 提到别人的听口（还没人报听的时候）
    LeakWait,
    /// 编了事件里没有的牌名
    WrongTile,
    /// 含脏话/攻击性词
    Toxic,
    /// 字数压不下来
    TooLong,
}

/// 一句话能不能用。`declared_any` = 桌上已经有人报听（报听是公开信息，
/// 那时候聊"听"就不算泄露）。
pub fn check(
    raw: &str,
    max: usize,
    beat: &crate::beat::Beat,
    declared_any: bool,
) -> Result<String, Reject> {
    let Some(text) = extract(raw) else {
        return Err(Reject::Silent);
    };
    let text = tidy(&text);
    if text
        .chars()
        .all(|c| !c.is_alphanumeric() && c != '，' && c != '！' && c != '？')
    {
        return Err(if text.is_empty() {
            Reject::Silent
        } else {
            Reject::Empty
        });
    }
    // 脏话/攻击：宁可少一句，也不让家里人听见
    const TOXIC: [&str; 6] = ["妈", "操", "滚", "傻", "蠢", "贱"];
    if TOXIC.iter().any(|w| text.contains(w)) {
        return Err(Reject::Toxic);
    }
    // 听口：没报听之前不能提"听/等张/放铳"。
    // **报听这个节拍本身例外**：那一句就是"我听了"，拦掉的话这一档永远说不出话
    // （实测 2026-11-23：模型连着两句「报听了」「报个听」都被自己人拦了）。
    let may_say_ting = declared_any || beat.kind == crate::BeatKind::Declare;
    if !may_say_ting && (text.contains('听') || text.contains("等张") || text.contains("放铳"))
    {
        return Err(Reject::LeakWait);
    }
    // 牌名：只许出现事件给的那一张
    let allowed = allowed_tile(beat);
    for i in 0..34 {
        let name = Tile::new(i).name();
        if text.contains(name) && Some(name) != allowed {
            return Err(Reject::WrongTile);
        }
    }
    let out = clamp(&text, max);
    if out.is_empty() {
        return Err(Reject::Empty);
    }
    if out.chars().count() > max {
        return Err(Reject::TooLong);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::beat::{Beat, BeatKind};

    fn pong() -> Beat {
        let mut b = Beat::new(BeatKind::Pong, 1, 1.0, 8);
        b.tile = Some(Tile::new(14)); // 六筒
        b
    }

    #[test]
    fn 取得出_json_里的那句话() {
        let raw = r#"{"say":"这张我要了"}"#;
        assert_eq!(check(raw, 8, &pong(), false).unwrap(), "这张我要了");
    }

    /// 池子（一次要四句）也要能取。
    #[test]
    fn 数组也取第一句() {
        let raw = r#"{"say":["拿来吧你","等的就是这个"]}"#;
        assert_eq!(check(raw, 8, &pong(), false).unwrap(), "拿来吧你");
    }

    /// 模型没守 JSON 的时候，裸文本第一行也能用。
    #[test]
    fn 裸文本兜底() {
        let raw = "拿来吧你\n（这里还有点解释）";
        assert_eq!(check(raw, 8, &pong(), false).unwrap(), "拿来吧你");
    }

    #[test]
    fn 最多八个字_超了在标点处断() {
        let raw = r#"{"say":"碰得你一愣一愣的，老陈你完了"}"#;
        let out = check(raw, 8, &pong(), false).unwrap();
        assert!(out.chars().count() <= 8, "{out}");
        assert_eq!(out, "碰得你一愣一愣的");
    }

    #[test]
    fn 引号括号换行都会被清掉() {
        let raw = r#"{"say":"「碰得好」\n（笑）"}"#;
        let out = check(raw, 8, &pong(), false).unwrap();
        assert_eq!(out, "碰得好 笑");
    }

    #[test]
    fn 空话就不说() {
        assert_eq!(
            check(r#"{"say":""}"#, 8, &pong(), false),
            Err(Reject::Silent)
        );
        assert_eq!(check("   ", 8, &pong(), false), Err(Reject::Silent));
    }

    /// 没报听之前顺嘴说别人的听口 —— 这是最伤玩法的坏输出，必须拦住。
    #[test]
    fn 别家的听口拦得住() {
        let raw = r#"{"say":"他在等六万，别打"}"#;
        assert_eq!(check(raw, 11, &pong(), false), Err(Reject::WrongTile));
        let raw = r#"{"say":"他听了，你小心"}"#;
        assert_eq!(check(raw, 11, &pong(), false), Err(Reject::LeakWait));
        // 桌上有人报听之后，"听"是公开信息，允许说
        assert!(check(r#"{"say":"他听了，小心"}"#, 8, &pong(), true).is_ok());
        // 报听**这一句**本身当然能说"听" —— 否则这一档永远哑巴
        let declare = Beat::new(BeatKind::Declare, 1, 1.0, 8);
        assert_eq!(
            check(r#"{"say":"报听了"}"#, 8, &declare, false).unwrap(),
            "报听了"
        );
    }

    /// 编牌名当场露馅（"六条" vs 实际"六筒"）。
    #[test]
    fn 编牌名拦得住() {
        let raw = r#"{"say":"六条我可要了"}"#;
        assert_eq!(check(raw, 8, &pong(), false), Err(Reject::WrongTile));
    }

    #[test]
    fn 脏话拦得住() {
        assert_eq!(
            check(r#"{"say":"你他妈会不会打"}"#, 8, &pong(), false),
            Err(Reject::Toxic)
        );
    }

    /// 一句"嗯。"也要能说 —— 老陈就靠这个。
    #[test]
    fn 短句不算空() {
        assert_eq!(check(r#"{"say":"嗯。"}"#, 8, &pong(), false).unwrap(), "嗯");
        assert_eq!(check(r#"{"say":"要"}"#, 8, &pong(), false).unwrap(), "要");
    }
}
