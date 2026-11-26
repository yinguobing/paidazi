//! 借系统输入框改名字（GTK 的 `zenity`）。
//!
//! 为什么需要（2026-11-26）：Bevy 没有文本输入控件，我们自己在 3D 里画的输入框
//! 只能拿到 `KeyboardInput` 和 winit 的 IME 事件。这台机器是 Ubuntu + GNOME +
//! Wayland，winit 拿不到 `text-input-v3`，`Ime::Preedit/Commit` 一个都没到 ——
//! 中文名字根本打不进去。
//!
//! `zenity` 是一个 GTK 对话框，输入法由 GTK 负责，任何桌面环境下都能出候选框。
//! 所以给一条退路：按 `Tab` 把名字交给系统输入框去填，填完拉回来。
//!
//! 为什么不自己接 IBus/Fcitx 的 D-Bus：那是一整套输入法客户端，做一个"改名字"
//! 不值得。等以后真要做聊天输入再说。

use std::sync::Mutex;
use std::sync::mpsc::{Receiver, TryRecvError};

use bevy::prelude::*;

use crate::menu::name::NameEntry;
use crate::onboard::Onboarding;

/// 一次"借系统输入框"的请求。
#[derive(Resource, Default)]
pub struct NameDialog {
    /// `Receiver` 不是 `Sync`，装 `Mutex` 里才能当 Bevy 资源
    rx: Option<Mutex<Option<Receiver<Option<String>>>>>,
    /// 对话框还开着（别重复开）
    pub running: bool,
}

impl NameDialog {
    /// 开一个系统输入框，预填 `current`；返回的字符串由 [`poll`] 收。
    pub fn open(&mut self, current: &str) {
        if self.running {
            return;
        }
        let (tx, rx) = std::sync::mpsc::channel();
        let seed = current.to_string();
        std::thread::Builder::new()
            .name("name-dialog".into())
            .spawn(move || {
                let out = std::process::Command::new("zenity")
                    .args([
                        "--entry",
                        "--title=牌搭子",
                        "--text=你叫什么？",
                        "--ok-label=就叫这个",
                        "--cancel-label=算了",
                    ])
                    .arg(format!("--entry-text={seed}"))
                    .output();
                let value = match out {
                    Ok(o) if o.status.success() => {
                        let s = String::from_utf8_lossy(&o.stdout).trim().to_string();
                        (!s.is_empty()).then_some(s)
                    }
                    // 点了取消 / 没装 zenity：就当没改
                    _ => None,
                };
                let _ = tx.send(value);
            })
            .ok();
        self.rx = Some(Mutex::new(Some(rx)));
        self.running = true;
    }
}

/// 系统输入框回来了：填进当前打开的那个名字框。
pub fn poll(
    mut dialog: ResMut<NameDialog>,
    mut name: ResMut<NameEntry>,
    mut onboarding: ResMut<Onboarding>,
) {
    let Some(rx) = dialog.rx.as_ref() else {
        return;
    };
    let Some(rx) = rx.lock().ok().and_then(|mut g| g.take()) else {
        return;
    };
    let recv = rx.try_recv();
    match recv {
        Ok(Some(text)) => {
            let clean = crate::player::clean_name(&text);
            if name.active {
                name.text = clean;
            } else if onboarding.wants_ime() {
                onboarding.name = clean;
            }
            dialog.rx = None;
            dialog.running = false;
        }
        Ok(None) => {
            dialog.rx = None;
            dialog.running = false;
        }
        // 还没回来：把接收端放回去，下一帧接着等
        Err(TryRecvError::Empty) => {
            if let Some(slot) = dialog.rx.as_ref()
                && let Ok(mut g) = slot.lock()
            {
                *g = Some(rx);
            }
        }
        Err(TryRecvError::Disconnected) => {
            dialog.rx = None;
            dialog.running = false;
        }
    }
}
