//! 玩家自己调出来的设置，重启以后还在。
//!
//! 为什么要有这个：AI 的思考时长以前只能靠环境变量（`MJ3D_AI_DELAY_MS`），
//! 那东西对"给家里人玩"是不存在的 —— 谁会开终端敲环境变量？所以做成
//! 游戏里按键调整 + 存到用户配置目录。
//!
//! 格式故意用最土的 `key=value`：不引 serde，文件坏了也不会崩（认不出就忽略）。

use std::path::PathBuf;

/// 现在只存一项：AI 思考的基准时长（毫秒）。
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Settings {
    pub ai_delay_ms: Option<f32>,
}

impl Settings {
    /// 从文本解析。认不出的行直接跳过 —— 手改坏了不该让游戏起不来。
    pub fn parse(text: &str) -> Settings {
        let mut s = Settings::default();
        for line in text.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            let value = value.trim();
            if key.trim() == "ai_delay_ms" {
                s.ai_delay_ms = value.parse::<f32>().ok();
            }
        }
        s
    }

    /// 写成文本。只写非空项。
    pub fn to_text(self) -> String {
        let mut out = String::from("# 麻将 3D 的设置。删了就是默认值。\n");
        if let Some(ms) = self.ai_delay_ms {
            out.push_str(&format!("ai_delay_ms={ms:.0}\n"));
        }
        out
    }
}

/// 配置文件路径：`$XDG_CONFIG_HOME/majiang-3d/settings.conf`，否则 `~/.config/...`。
pub fn path() -> Option<PathBuf> {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))?;
    Some(base.join("majiang-3d").join("settings.conf"))
}

/// 读设置。文件不存在/读不动 = 默认值。
pub fn load() -> Settings {
    path()
        .and_then(|p| std::fs::read_to_string(p).ok())
        .map(|text| Settings::parse(&text))
        .unwrap_or_default()
}

/// 存设置。失败就算了（比如只读目录）—— 游戏照常玩，只是下次记不住。
pub fn save(settings: &Settings) {
    if let Some(p) = path() {
        save_to(&p, settings);
    }
}

/// 存到指定路径（测试用这个，免得动真的用户配置）。
pub fn save_to(path: &std::path::Path, settings: &Settings) {
    if let Some(dir) = path.parent()
        && std::fs::create_dir_all(dir).is_err()
    {
        return;
    }
    let _ = std::fs::write(path, settings.to_text());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 认得自己写出来的文件() {
        let s = Settings {
            ai_delay_ms: Some(780.0),
        };
        assert_eq!(Settings::parse(&s.to_text()), s);
        assert!(!Settings::default().to_text().contains("ai_delay"));
    }

    #[test]
    fn 坏文件不该让游戏起不来() {
        let text = "# 注释\n\n乱七八糟\nai_delay_ms=abc\nai_delay_ms=900\n";
        assert_eq!(Settings::parse(text).ai_delay_ms, Some(900.0));
        assert_eq!(Settings::parse("ai_delay_ms=-1").ai_delay_ms, Some(-1.0));
        assert_eq!(Settings::parse("别的=1").ai_delay_ms, None);
    }
}
