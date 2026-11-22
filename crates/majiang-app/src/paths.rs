//! 用户目录：设置、中途存档、牌谱、战绩海报分别写哪儿。
//!
//! 以前这几处各写各的，判据都是 `XDG_CONFIG_HOME` / `HOME`。Windows 上这两个变量
//! **都不存在**（`HOME` 只有 Linux/macOS 和 MSYS 才设），于是：
//!
//! - `resume::path()` 返回 `None` → `save()` 第一个 `?` 就短路 → **中途存档一个字节都没写过**。
//!   自动保存看着在工作（菜单照样留着「继续对局」的位置），关掉再开就是没有；
//! - `settings::path()` 同理 → 音量和节奏调完，下次启动全回默认；
//! - `replay::data_dir()` 直接报「找不到数据目录（HOME 没设？）」。
//!
//! 现在统一从这里拿：Windows 走 `%APPDATA%` / `%LOCALAPPDATA%`，其它平台照旧走 XDG ——
//! Linux/macOS 老玩家的存档位置一个字符都不能变。

use std::path::PathBuf;

/// 配置与中途存档的根目录（`settings.conf`、`resume.json` 都在里面）。
///
/// Windows：`%APPDATA%\majiang-3d`；其它：`$XDG_CONFIG_HOME/majiang-3d` 或 `~/.config/...`。
#[cfg(windows)]
pub fn config() -> Option<PathBuf> {
    std::env::var_os("APPDATA").map(|p| PathBuf::from(p).join("majiang-3d"))
}

#[cfg(not(windows))]
pub fn config() -> Option<PathBuf> {
    resolve("XDG_CONFIG_HOME", ".config").map(|d| d.join("majiang-3d"))
}

/// 数据目录（牌谱）。
///
/// Windows：`%LOCALAPPDATA%\majiang-3d`；其它：`$XDG_DATA_HOME/majiang-3d` 或 `~/.local/share/...`。
#[cfg(windows)]
pub fn data() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(|p| PathBuf::from(p).join("majiang-3d"))
}

#[cfg(not(windows))]
pub fn data() -> Option<PathBuf> {
    resolve("XDG_DATA_HOME", ".local/share").map(|d| d.join("majiang-3d"))
}

/// 家目录。Windows 用 `USERPROFILE`：Git Bash / MSYS 之类会塞一个 `/c/Users/...` 风格的
/// `HOME`，那个东西拿来 `PathBuf::from` 拼出来的路径在 Windows API 下根本打不开。
#[cfg(windows)]
pub fn home() -> Option<PathBuf> {
    std::env::var_os("USERPROFILE").map(PathBuf::from)
}

#[cfg(not(windows))]
pub fn home() -> Option<PathBuf> {
    std::env::var_os("HOME").map(PathBuf::from)
}

/// XDG_* 优先，其次 `$HOME/<sub>`。
#[cfg(not(windows))]
fn resolve(var: &str, sub: &str) -> Option<PathBuf> {
    std::env::var_os(var)
        .map(PathBuf::from)
        .or_else(|| home().map(|h| h.join(sub)))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 目录名得还是 `majiang-3d`：改名等于把老玩家的存档当垃圾扔了。
    #[test]
    fn 目录名没变() {
        let Some(dir) = config() else {
            return; // 环境里连家目录都没有：跳过，不当失败
        };
        assert!(dir.ends_with("majiang-3d"), "配置目录：{}", dir.display());
    }
}
