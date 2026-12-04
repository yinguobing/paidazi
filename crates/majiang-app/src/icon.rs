//! 窗口图标（**只在原生目标**）。
//!
//! wasm 上没有 `WinitWindows`、也不需要设图标：浏览器标签页的图标由页面自己给。
//!
//! Bevy 0.20 的 `Window` **没有** `icon` 字段了（0.14 时代有），`bevy_winit` 也不设
//! 窗口图标 —— 所以只能自己去 winit 的窗口上设。
//!
//! 注意 Bevy 0.20 把 `WinitWindows` 从 NonSend 资源改成了**线程局部静态**
//! （`bevy::winit::WINIT_WINDOWS`）：以前写 `NonSend<WinitWindows>` 现在拿不到（实测
//! 是 `None`），得用 `WINIT_WINDOWS.with(|w| w.borrow())`。
//!
//! 光是窗口图标还不够：Windows 的资源管理器/任务栏读的是 **exe 里嵌的图标**
//! （`build.rs` 用 winresource 塞进去），macOS 读的是 **.app 包里的 .icns**
//! （`release.yml` 里组装）。三处都补上，才算"图标设好了"。

use bevy::ecs::system::NonSendMarker;
use bevy::prelude::*;
use bevy::window::PrimaryWindow;
use bevy::winit::WINIT_WINDOWS;

/// 128×128 的裸 RGBA（由 `tools/gen-icon.py` 生成），省得运行时带 PNG 解码器
fn trace() -> bool {
    std::env::var_os("MJ3D_TRACE").is_some()
}

const ICON_RGBA: &[u8] = include_bytes!("../../../assets/icons/icon-128.rgba");
const ICON_SIZE: u32 = 128;

/// 把图标装到主窗口上。只在窗口刚建好那几帧做事，之后就是个空转。
pub fn set_window_icon(
    // `WINIT_WINDOWS` 是 **thread_local**：窗口建在 Bevy 的主线程上，而普通系统会被
    // 多线程执行器派到任务池线程去 —— 那边看到的是另一个（空的）thread-local 副本。
    // 掏一个 `NonSendMarker` 出来，就是把系统钉在主线程上执行。
    _main_thread: NonSendMarker,
    windows: Query<Entity, With<PrimaryWindow>>,
    mut done: Local<bool>,
) {
    if *done {
        return;
    }
    let Ok(entity) = windows.single() else {
        if trace() {
            info!("窗口图标：还没有主窗口");
        }
        return;
    };
    if ICON_RGBA.len() != (ICON_SIZE * ICON_SIZE * 4) as usize {
        warn!("窗口图标的像素数对不上，跳过");
        *done = true;
        return;
    }
    let icon = match winit::window::Icon::from_rgba(ICON_RGBA.to_vec(), ICON_SIZE, ICON_SIZE) {
        Ok(icon) => icon,
        Err(e) => {
            warn!("窗口图标构造失败（{e}）");
            *done = true;
            return;
        }
    };
    WINIT_WINDOWS.with(|cell| {
        let winit = cell.borrow();
        let Some(wrapper) = winit.get_window(entity) else {
            if trace() {
                info!("窗口图标：winit 窗口还没登记（{} 个）", winit.windows.len());
            }
            return;
        };
        // `WindowWrapper` 会 Deref 到 winit 的窗口
        wrapper.set_window_icon(Some(icon));
        *done = true;
        info!("窗口图标已装好（{ICON_SIZE}×{ICON_SIZE}）");
    });
}
