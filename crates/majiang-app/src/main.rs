//! 二进制入口：真正的应用在 `lib.rs`（这样 `cargo test` 能把整个 app 当库测）。

// 别让发布版像控制台程序那样启动：不写这条时 exe 会链接成 console 子系统，双击先弹一个
// 控制台窗口（Win11 默认终端是 Windows Terminal 时，看着就像"弹了个 PowerShell"）。
// debug 版保留控制台，日志能直接看。
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

fn main() {
    majiang_app::run();
}
