//! API key 与缓存目录。

use super::*;

/// API key：`DEEPSEEK_API_KEY` 优先，其次 `~/.config/majiang-3d/deepseek.key`。
pub(crate) fn key() -> Option<String> {
    if let Ok(k) = std::env::var("DEEPSEEK_API_KEY") {
        let k = k.trim().to_string();
        if !k.is_empty() {
            return Some(k);
        }
    }
    let path = crate::settings::path()?.parent()?.join("deepseek.key");
    let raw = std::fs::read_to_string(path).ok()?;
    let k = raw.trim().to_string();
    (!k.is_empty()).then_some(k)
}

/// 阿里云的 key。
pub(crate) fn dashscope_key() -> Option<String> {
    if let Ok(k) = std::env::var("DASHSCOPE_API_KEY") {
        let k = k.trim().to_string();
        if !k.is_empty() {
            return Some(k);
        }
    }
    let path = crate::settings::path()?.parent()?.join("dashscope.key");
    let raw = std::fs::read_to_string(path).ok()?;
    let k = raw.trim().to_string();
    (!k.is_empty()).then_some(k)
}

pub(crate) fn cache_dir() -> Option<std::path::PathBuf> {
    crate::paths::data().map(|d| d.join("talk"))
}

/// 有 key 吗。（暂时没人调用：`Speech::new` 是分别判两把 key 的。见检视 P2-15）
#[allow(dead_code)]
pub(crate) fn has_key() -> bool {
    key().is_some() && dashscope_key().is_some()
}
