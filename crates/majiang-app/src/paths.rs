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

use std::ffi::OsString;
use std::path::{Path, PathBuf};

/// 原子写：同目录写 `<名字>.tmp` → `sync_all` → `rename` 覆盖。
///
/// `fs::write` 是"先截断再写"：写一半出事（磁盘满、断电、任务管理器结束进程），
/// **旧存档已经被截断**，新的只有半截。下次启动把那半截当坏档 —— 玩家看到的是
/// 「继续对局」凭空消失，日志里一行「存档写失败」都没有。
///
/// 同目录 rename 在 Linux / macOS / Windows 上都是原子的（Windows 走
/// `MoveFileEx(REPLACE_EXISTING)`）：要么是旧档，要么是新档，没有第三种。
pub fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = tmp_path(path);
    {
        let mut file = std::fs::File::create(&tmp)?;
        file.write_all(bytes)?;
        // 先落盘再改名：不然断电后 rename 可能先于数据到达磁盘
        file.sync_all()?;
    }
    std::fs::rename(&tmp, path).inspect_err(|_| {
        let _ = std::fs::remove_file(&tmp);
    })
}

/// 临时文件的路径（跟目标同目录，`rename` 才不会跨文件系统）。
fn tmp_path(path: &Path) -> PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(".tmp");
    path.with_file_name(name)
}

// 2026-11-26 检视 P0-1：`cargo test` 之前会写到真实的 `~/.config/majiang-3d`
// （菜单测试每次 `adjust` 都落盘），等于"跑一次回归清一次玩家设置"。
// 现在测试默认不碰磁盘；确实要验落盘的测试（见 `onboard`）把这里指到临时目录。
#[cfg(test)]
thread_local! {
    /// 测试用：配置目录指到哪儿。
    ///
    /// **按线程存**，不是全局变量：测试默认并行，全局变量会被别的线程的
    /// 系统调用（`settings::save` 之类）看到、甚至覆盖别人临时目录里的文件 ——
    /// 这条偶发红查了半天（2026-11-27）。按线程隔离以后，只有测试自己的线程
    /// 看得见它的临时目录，其它线程一律"不碰磁盘"。
    static TEST_CONFIG: std::cell::RefCell<Option<PathBuf>> =
        const { std::cell::RefCell::new(None) };
}

/// 测试用：当前线程指向哪儿（`None` = 不碰磁盘）。
#[cfg(test)]
pub fn test_config() -> Option<PathBuf> {
    TEST_CONFIG.with(|slot| slot.borrow().clone())
}

/// 测试用：把配置目录指到别处（`None` = 还原）。
#[cfg(test)]
pub fn set_test_config(dir: Option<PathBuf>) {
    TEST_CONFIG.with(|slot| *slot.borrow_mut() = dir);
}

/// 配置与中途存档的根目录（`settings.conf`、`resume.json` 都在里面）。
///
/// Windows：`%APPDATA%\majiang-3d`；其它：`$XDG_CONFIG_HOME/majiang-3d` 或 `~/.config/...`。
#[cfg(windows)]
pub fn config() -> Option<PathBuf> {
    // `%APPDATA%` 为空（服务账户、精简过的 launcher）时退回 `%USERPROFILE%\AppData\Roaming`
    env_dir("APPDATA")
        .or_else(|| home().map(|h| h.join("AppData").join("Roaming")))
        .map(|p| p.join("majiang-3d"))
}

#[cfg(not(windows))]
pub fn config() -> Option<PathBuf> {
    #[cfg(test)]
    if let Some(dir) = test_config() {
        return Some(dir);
    }
    resolve("XDG_CONFIG_HOME", ".config").map(|d| d.join("majiang-3d"))
}

/// 数据目录（牌谱）。
///
/// Windows：`%LOCALAPPDATA%\majiang-3d`；其它：`$XDG_DATA_HOME/majiang-3d` 或 `~/.local/share/...`。
#[cfg(windows)]
pub fn data() -> Option<PathBuf> {
    env_dir("LOCALAPPDATA")
        .or_else(|| home().map(|h| h.join("AppData").join("Local")))
        .map(|p| p.join("majiang-3d"))
}

#[cfg(not(windows))]
pub fn data() -> Option<PathBuf> {
    resolve("XDG_DATA_HOME", ".local/share").map(|d| d.join("majiang-3d"))
}

/// 家目录。Windows 用 `USERPROFILE`：Git Bash / MSYS 之类会塞一个 `/c/Users/...` 风格的
/// `HOME`，那个东西拿来 `PathBuf::from` 拼出来的路径在 Windows API 下根本打不开。
#[cfg(windows)]
pub fn home() -> Option<PathBuf> {
    env_dir("USERPROFILE")
}

#[cfg(not(windows))]
pub fn home() -> Option<PathBuf> {
    env_dir("HOME")
}

/// XDG_* 优先，其次 `$HOME/<sub>`。
#[cfg(not(windows))]
fn resolve(var: &str, sub: &str) -> Option<PathBuf> {
    env_dir(var).or_else(|| home().map(|h| h.join(sub)))
}

/// 环境变量里的目录，**空值和非绝对路径一律当没设**。
///
/// XDG 基础目录规范就是这么要求的（"all paths set in these environment variables
/// must be absolute. If an implementation encounters a relative path … it should
/// consider the path invalid and ignore it"）。
///
/// 照收空值是另一条静默丢档的路：`XDG_CONFIG_HOME=` 在 launcher、容器、`env -i`
/// 下都出现过，`PathBuf::from("").join("majiang-3d")` 拼出来是**相对路径** ——
/// 从 `.desktop` 启动时 CWD 是 `/`（写不进去，只剩一行 log），
/// 从终端启动时存进了当前目录（下次从桌面进来读不到）。
fn env_dir(var: &str) -> Option<PathBuf> {
    var_dir(std::env::var_os(var))
}

/// `env_dir` 的纯函数版（好在测试里喂各种值，不用改进程环境）。
fn var_dir(value: Option<OsString>) -> Option<PathBuf> {
    let path = PathBuf::from(value?);
    (!path.as_os_str().is_empty() && path.is_absolute()).then_some(path)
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

    /// 空值 / 相对路径当没设 —— 这一条不守住，存档就又变成"看 CWD 的脸色"。
    #[test]
    fn 空值和相对路径都当没设() {
        assert_eq!(var_dir(None), None, "环境变量没设");
        assert_eq!(var_dir(Some(OsString::new())), None, "空值");
        assert_eq!(var_dir(Some("".into())), None, "空字符串");
        assert_eq!(var_dir(Some("relative/dir".into())), None, "相对路径");
        assert_eq!(var_dir(Some("./x".into())), None, "点开头的相对路径");
        // 绝对路径照收
        let abs = if cfg!(windows) {
            "C:\\Users\\x"
        } else {
            "/home/x"
        };
        assert_eq!(var_dir(Some(abs.into())), Some(PathBuf::from(abs)));
    }

    /// 原子写：覆盖得掉旧的，也不留 `.tmp` 垃圾。
    #[test]
    fn 原子写覆盖旧档且不留临时文件() {
        let dir = std::env::temp_dir().join(format!("paidazi-paths-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let file = dir.join("resume.json");

        write_atomic(&file, b"first").expect("第一次写");
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "first");
        write_atomic(&file, b"second").expect("覆盖写");
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "second");
        assert!(
            !dir.join("resume.json.tmp").exists(),
            "临时文件没收掉：{}",
            dir.join("resume.json.tmp").display()
        );

        let _ = std::fs::remove_dir_all(&dir);
    }
}
