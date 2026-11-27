//! 玩家人设：名字。
//!
//! 名字是**开局时输入**的（用户 2026-11-26），写进 `settings.conf` 的 `name=` 一行，
//! 下次开局自动带出来。它有两个去处：
//!
//! 1. 给 LLM 看的牌桌消息里，座位 0 不再叫"玩家"，叫真名（`judge_name(0)`）；
//! 2. 三个人设提示词里，各自知道"玩家是谁、该怎么称呼"（姓、名拆开给）。
//!
//! 为什么是全局而不是 Bevy 资源：拼牌桌消息的那一堆函数（`opening` / `step` /
//! `settle` / `event_line` …）都是纯函数，只在 `judge_name` 这一处要名字。
//! 为此把它们全改签名、再传染到几十个测试里，不划算。名字一局不变，用 `&'static str`
//! 换来的是"签名一个字都不用改"。

use std::sync::{OnceLock, RwLock};

/// 默认名字（用户 2026-11-26 定：不要"老四"那种外号）。
pub const DEFAULT_NAME: &str = "王磊";

static NAME: OnceLock<RwLock<&'static str>> = OnceLock::new();

fn cell() -> &'static RwLock<&'static str> {
    NAME.get_or_init(|| RwLock::new(DEFAULT_NAME))
}

/// 玩家叫什么（给 LLM 的文本用）。
pub fn name() -> &'static str {
    *cell().read().unwrap_or_else(|e| e.into_inner())
}

/// 改名。名字会被 `Box::leak` 成 `'static` —— 一个会话里改几次，漏几十字节，
/// 换来所有拼文案的地方都不必带参数。
pub fn set_name(raw: &str) {
    let clean = clean_name(raw);
    let leaked: &'static str = Box::leak(clean.into_boxed_str());
    *cell().write().unwrap_or_else(|e| e.into_inner()) = leaked;
}

/// 姓："尹国冰" → "尹"（单字姓够用；复姓的两字就当姓）。
///
/// 三个人设里的称呼都从这来：陈老师叫"小尹"、苏苏叫"国冰哥"、老炮直呼"国冰"。
pub fn surname() -> &'static str {
    let n = name();
    let mut it = n.chars();
    match it.next() {
        Some(a) => {
            // 复姓（欧阳/司马/上官…）按两个字算
            const TWO: [&str; 8] = [
                "欧阳", "司马", "上官", "诸葛", "东方", "皇甫", "尉迟", "公孙",
            ];
            if TWO.iter().any(|s| n.starts_with(s)) {
                Box::leak(n.chars().take(2).collect::<String>().into_boxed_str())
            } else {
                Box::leak(a.to_string().into_boxed_str())
            }
        }
        None => "王",
    }
}

/// 名："尹国冰" → "国冰"；只剩一个字就返回那个字。
pub fn given() -> &'static str {
    let n = name();
    let skip = surname().chars().count().min(n.chars().count());
    let rest: String = n.chars().skip(skip).collect();
    if rest.is_empty() {
        Box::leak(n.to_string().into_boxed_str())
    } else {
        Box::leak(rest.into_boxed_str())
    }
}

/// 清理输入：去掉空白和引号、最多 8 个字；清空了就回默认名。
pub fn clean_name(raw: &str) -> String {
    let s: String = raw
        .chars()
        .filter(|c| !c.is_whitespace() && !matches!(c, '"' | '\'' | '「' | '」'))
        .take(8)
        .collect();
    if s.is_empty() {
        DEFAULT_NAME.to_string()
    } else {
        s
    }
}

/// 界面上显示用的名字：超过 `max` 个字就截断加省略号。
///
/// 设置页右栏固定 130 px（22 px 字），6 个汉字就开始折行、8 个字会压到下一行
/// （2026-11-26 检视 P2-12）。真实名字不改，只是显示时收一收。
pub fn display_name(max: usize) -> String {
    let full = name();
    let n = full.chars().count();
    if n <= max {
        return full.to_string();
    }
    let head: String = full.chars().take(max.saturating_sub(1)).collect();
    format!("{head}…")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    /// 名字是全局的，测试并行跑会互相踩 —— 串起来。
    static LOCK: Mutex<()> = Mutex::new(());

    #[test]
    fn 名字拆成姓和名() {
        let _g = LOCK.lock().unwrap();
        set_name("尹国冰");
        assert_eq!(name(), "尹国冰");
        assert_eq!(surname(), "尹");
        assert_eq!(given(), "国冰");
        // 单字名
        set_name("王磊");
        assert_eq!(surname(), "王");
        assert_eq!(given(), "磊");
        // 复姓
        set_name("欧阳锋");
        assert_eq!(surname(), "欧阳");
        assert_eq!(given(), "锋");
        // 只有一个字
        set_name("磊");
        assert_eq!(surname(), "磊");
        assert_eq!(given(), "磊");
    }

    #[test]
    fn 显示名超长要截断() {
        let _g = LOCK.lock().unwrap();
        set_name("欧阳司马诸葛");
        assert_eq!(display_name(9), "欧阳司马诸葛", "够短就原样");
        assert_eq!(display_name(5), "欧阳司马…", "超过就截断加省略号");
    }

    #[test]
    fn 脏输入会清理() {
        let _g = LOCK.lock().unwrap();
        set_name("  尹 国冰 ");
        assert_eq!(name(), "尹国冰");
        set_name("\"");
        assert_eq!(name(), DEFAULT_NAME, "空名字回默认");
        set_name("一二三四五六七八九十");
        assert_eq!(name().chars().count(), 8, "最多 8 个字");
        set_name(DEFAULT_NAME);
    }
}
