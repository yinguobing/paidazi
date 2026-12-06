//! 窗口开多大、要不要全屏、下次还记不记得。
//!
//! 三件事凑在一个模块里，因为它们必须互相知道：
//!
//! 1. **开多大**：第一次打开按屏幕算 —— **4:3，逻辑像素 1920×1440 封顶**
//!    （宽 1920 就是界面设计基准，高按 4:3 给）。存过尺寸就用存的：
//!    拖动/缩放**停下来 1 秒**才写盘，拖动过程中每帧写一次没意义。
//! 2. **全屏**：`F11` / `Alt+Enter` 随时切，设置页「显示模式」那一行也能切；选择存盘。
//! 3. **切回来**：退出无边框全屏得**自己**把尺寸和位置摆回去 —— winit 不保证记得，
//!    在部分合成器上回来会变成一个贴在左上角的小窗口。
//!
//! 为什么全屏这个开关是 `AtomicBool` 而不是 `Resource`：设置页那一行的读数是
//! `menu::setting_value` 算的（一个纯函数），而 `sync_menu` 的 Bevy 参数**已经到
//! 16 个上限**了，塞不进 `Res<Display>`（难度那一行的图标为同样的原因单独拆了系统）。
//! 窗口只有一个，"现在是不是全屏"确实是个进程级事实，用一个原子量不吃亏；
//! 真正落到窗口上的动作仍旧在系统里做（`apply_display`）。
//!
//! 尺寸为什么按**逻辑像素**算：界面全是逻辑像素画的（`px(...)`），而窗口的
//! 物理:逻辑 比例由合成器决定（这台机器是 1.3333）。按物理像素给一个"看着够大"的
//! 数，换台机器就得到一张尺寸完全不同的界面 —— 4:3 的 1920×1440 应该在**界面**
//! 上成立，而不是在显卡上成立。

use bevy::prelude::*;
use bevy::window::{
    Monitor, MonitorSelection, PrimaryMonitor, PrimaryWindow, WindowMode, WindowPosition,
};
use std::sync::atomic::{AtomicBool, Ordering};

/// 设计基准（**逻辑像素**）：宽 1920 跟界面设计基准一致，高按 4:3 给。
///
/// 用户 2026-11-23 定的：默认 4:3（竖屏片要裁得下牌桌，16:9 裁成 9:16 只剩中间一条）。
const BASE: (f32, f32) = (1920.0, 1440.0);
/// 占屏幕多少：留出标题栏、任务栏和一点呼吸，别一开机就顶着屏幕边
const FILL: f32 = 0.9;
/// 兜底：一个屏幕信息都读不到时（headless / 奇怪的合成器）就开这么大
const FALLBACK: (f32, f32) = (1280.0, 960.0);
/// 界面的设计宽度（逻辑像素）：窗口宽度除以它就是 [`sync_ui_scale`] 的比例。
const UI_BASE_W: f32 = 1920.0;
/// 拖动/缩放停下来多久才写盘
const SAVE_IDLE: f32 = 1.0;
/// 等不到屏幕信息时最多试几帧（大约 2 秒），之后窗口就用兜底尺寸先露出来
const FIT_TRIES: u32 = 120;

static FULLSCREEN: AtomicBool = AtomicBool::new(false);

/// 现在**应该**是全屏吗（期望状态，不是窗口此刻的 `mode`）。
pub fn fullscreen() -> bool {
    FULLSCREEN.load(Ordering::Relaxed)
}

/// 请求切到全屏 / 窗口。真正落到窗口上在 `apply_display` 那一帧，改完立刻生效。
pub fn set_fullscreen(on: bool) {
    FULLSCREEN.store(on, Ordering::Relaxed);
}

/// 反过来。返回切换后的状态。
pub fn toggle_fullscreen() -> bool {
    let want = !fullscreen();
    set_fullscreen(want);
    want
}

/// 设置页那一行的读数。
pub fn label() -> &'static str {
    if fullscreen() { "全屏" } else { "窗口" }
}

/// 启动时窗口该长什么样。
#[derive(Resource, Clone, Copy, Debug, Default)]
pub struct Start {
    /// 窗口模式下的尺寸（**物理**像素，跟 `MJ3D_WINDOW` 一致）
    pub size: Option<(u32, u32)>,
    pub pos: Option<(i32, i32)>,
    /// 第一份：按屏幕算一次
    pub auto_fit: bool,
    /// 存不存。`MJ3D_WINDOW` / `MJ3D_WINDOW_POS` 是调试/录屏用的，
    /// 那种尺寸不该写回玩家的设置文件（下次正常启动会还是它）
    pub persist: bool,
}

/// 读设置和环境变量，定下启动时的样子（顺手把全屏开关装进 [`FULLSCREEN`]）。
///
/// 优先级：`MJ3D_WINDOW`（录屏要钉死比例）> 设置文件 > 按屏幕算。
/// 全屏是设置文件 > `MJ3D_FULLSCREEN`。
pub fn begin() -> Start {
    let prefs = crate::settings::load();
    let t = crate::tuning::tuning();
    let full = prefs.fullscreen.unwrap_or(t.fullscreen);
    FULLSCREEN.store(full, Ordering::Relaxed);
    let env_size = t.window_given.then_some(t.window);
    Start {
        size: env_size.or(prefs.window),
        pos: t.window_pos.or(prefs.window_pos),
        auto_fit: !full && env_size.is_none() && prefs.window.is_none(),
        persist: !t.window_given && t.window_pos.is_none(),
    }
}

/// 窗口模式下的尺寸/位置 —— **进全屏前记下来，退出来要摆回去**。
#[derive(Resource, Clone, Copy, Debug, Default)]
pub struct Restore {
    pub size: Option<(u32, u32)>,
    pub pos: Option<(i32, i32)>,
    /// 最后一次变动的时刻（用来攒够 1 秒再写盘）
    pub changed_at: Option<f32>,
    /// 退出全屏后还要"把窗口摆回原尺寸"重试几帧。
    ///
    /// 退出无边框全屏时，合成器会先把窗口恢复成它自己记的那个尺寸（这台机器上是
    /// 800×600 —— 窗口一开始就是全屏创建的，"进全屏之前多大"它没得可记），
    /// 同一帧里下的 `request_inner_size` 会被这一下盖掉。所以退出来以后
    /// 连着几帧把尺寸按回去，等合成器稳定下来（实测 2~3 帧就够，给 30 帧余量）。
    pub retry: u32,
}

impl From<Start> for Restore {
    fn from(s: Start) -> Self {
        Restore {
            size: s.size,
            pos: s.pos,
            changed_at: None,
            retry: 0,
        }
    }
}

/// 按屏幕算窗口该多大：4:3，占屏幕 [`FILL`]，高封顶 [`BASE`].1。
///
/// 参数和返回值都是**逻辑像素**（桌面 3840×2160 在 1.3333 的比例下就是 2880×1620）。
/// 1920 高的桌面 → 1920×1440；1080 高的桌面 → 1296×972；再窄的屏按宽度回推。
fn fit(desk_w: f32, desk_h: f32) -> (f32, f32) {
    let mut h = (desk_h * FILL).min(BASE.1);
    let mut w = h * 4.0 / 3.0;
    // 横着放不下（窄屏、竖屏）就按宽度回推，别让窗口比屏幕还宽
    if w > desk_w * FILL && desk_w > 0.0 {
        w = desk_w * FILL;
        h = w * 3.0 / 4.0;
    }
    (w.round().max(320.0), h.round().max(240.0))
}

fn is_full(mode: WindowMode) -> bool {
    matches!(
        mode,
        WindowMode::BorderlessFullscreen(_) | WindowMode::Fullscreen(..)
    )
}

/// 挑一块屏幕。
///
/// **不能只认 `PrimaryMonitor`**：`bevy_winit` 只在"这一帧才新出现的屏幕"上打这个标记，
/// 而它第一次跑的时候 `event_loop.primary_monitor()` 可能还没就绪 —— 于是标记永远
/// 补不上（这台机器实测就是：`Monitor` 实体在、`PrimaryMonitor` 没有，第一次打开
/// 因为读不到屏幕退化成了 16:9 的 1280×720，用户看到的是"窗口大小不对劲"）。
/// 退路依次是：唯一的那块 → 左上角那块（约定俗成的"主屏"）→ 第一块。
fn pick<'a>(monitors: impl Iterator<Item = (&'a Monitor, bool)>) -> Option<&'a Monitor> {
    let mut only: Option<&Monitor> = None;
    let mut origin: Option<&Monitor> = None;
    let mut first: Option<&Monitor> = None;
    let mut count = 0;
    for (mon, primary) in monitors {
        if primary {
            return Some(mon);
        }
        count += 1;
        only = Some(mon);
        if mon.physical_position == IVec2::ZERO {
            origin = Some(mon);
        }
        first.get_or_insert(mon);
    }
    if count == 1 { only } else { origin.or(first) }
}

/// 屏幕装得下就别动，装不下就按比例缩（记下来的尺寸可能是大屏幕上的）。
fn clamp_to_screen((w, h): (u32, u32), mon: Option<&Monitor>) -> (u32, u32) {
    let Some(mon) = mon else {
        return (w, h);
    };
    if w <= mon.physical_width && h <= mon.physical_height {
        return (w, h);
    }
    let s = (mon.physical_width as f32 / w as f32).min(mon.physical_height as f32 / h as f32);
    (
        ((w as f32 * s) as u32).max(320),
        ((h as f32 * s) as u32).max(240),
    )
}

/// 把尺寸/位置/露面一次做完（第一帧那条路的收尾）。
fn settle(window: &mut Window, start: &Start, restore: &mut Restore, size: (u32, u32)) {
    restore.size = Some(size);
    restore.pos = start.pos;
    restore.changed_at = None;
    // 没存过位置就交给窗口管理器（GNOME 会把新窗口摆在屏中间）。
    // 别在这时候 `Centered(Current)`：窗口还没露面，winit 解析不出"在哪块屏"，
    // 只会打一句 "Couldn't get monitor selected" 然后退回 Automatic —— 白响一声。
    window.position = match start.pos {
        Some((x, y)) => WindowPosition::At(IVec2::new(x, y)),
        None => WindowPosition::Automatic,
    };
    window.visible = true;
}

/// 第一帧把窗口摆好：存过的尺寸/位置，或者按屏幕算一份 4:3。
///
/// **为什么不在建窗口的时候就把尺寸给 `WindowPlugin`**：Bevy 建窗口时把
/// `WindowResolution` 当**逻辑**尺寸交给 winit，而那一刻窗口的比例还是 1.0 ——
/// 于是"存下来的 2560×1920"会变成"逻辑 2560×1920"，在 1.3333 的桌面上就是
/// 3413×2560，比屏幕还大，合成器只好把它按工作区裁成 3840×1976（实测，
/// 用户 2026-11-23 说的"菜单大小、位置错乱"就是这一下：窗口根本不是 4:3 了）。
/// 第一帧这时候比例已经是真值了，`set_physical_resolution` 才是精确的。
///
/// 这一组系统**跨状态跑**（不挂 `run_if`）：菜单里能按 F11，牌局里也能。
pub fn fit_first(
    start: Res<Start>,
    monitors: Query<(&Monitor, Has<PrimaryMonitor>)>,
    mut windows: Query<&mut Window, With<PrimaryWindow>>,
    mut restore: ResMut<Restore>,
    mut done: Local<bool>,
    mut tries: Local<u32>,
) {
    if *done {
        return;
    }
    // web：没有"屏幕"这个概念，窗口尺寸就是 canvas 的 CSS 尺寸。这套按显示器
    // 比例去算的布局一旦跑起来，会把窗口改成 4:3 兜底值，跟 canvas 的真实尺寸
    // 对不上 —— 渲染时深度/颜色附件尺寸不一致，整帧报 Validation Error（2026-12-04）。
    #[cfg(target_arch = "wasm32")]
    {
        let _ = (&start, &monitors, &mut windows, &mut restore, &mut tries);
        *done = true;
        return;
    }
    #[allow(unreachable_code)]
    let Ok(mut window) = windows.single_mut() else {
        return;
    };
    // 全屏：尺寸交给合成器，只把窗口露出来
    if fullscreen() {
        window.visible = true;
        *done = true;
        return;
    }
    let mon = pick(monitors.iter());
    // 存过的尺寸是**物理**像素（跟 `MJ3D_WINDOW` 一个口径），直接照用
    if let Some((w, h)) = start.size {
        let (w, h) = clamp_to_screen((w, h), mon);
        window.resolution.set_physical_resolution(w, h);
        settle(&mut window, &start, &mut restore, (w, h));
        *done = true;
        return;
    }
    // 没存过：要读屏幕。读不到就先藏着等（最多 `FIT_TRIES` 帧）
    let Some(mon) = mon else {
        *tries += 1;
        if *tries > FIT_TRIES {
            warn!(
                "没读到屏幕信息，窗口就用 {}×{} 兜底",
                FALLBACK.0, FALLBACK.1
            );
            window.resolution.set(FALLBACK.0, FALLBACK.1);
            let size = (
                window.resolution.physical_width(),
                window.resolution.physical_height(),
            );
            settle(&mut window, &start, &mut restore, size);
            *done = true;
        }
        return;
    };
    // 屏幕的物理尺寸 ÷ **窗口的**比例 = 逻辑桌面。别用 `monitor.scale_factor`：
    // 那是屏幕自己的比例（这台机器报 2.0），窗口拿到的是 1.3333，两个数不是一回事。
    let scale = window.scale_factor().max(0.1);
    let (desk_w, desk_h) = (
        mon.physical_width as f32 / scale,
        mon.physical_height as f32 / scale,
    );
    let (w, h) = fit(desk_w, desk_h);
    // `set` 吃**逻辑**像素（内部乘窗口比例）
    window.resolution.set(w, h);
    let size = (
        window.resolution.physical_width(),
        window.resolution.physical_height(),
    );
    info!(
        "第一次打开：屏幕 {}×{}（逻辑 {:.0}×{:.0}，比例 {:.3}）→ 窗口 {}×{} 物理",
        mon.physical_width, mon.physical_height, desk_w, desk_h, scale, size.0, size.1
    );
    settle(&mut window, &start, &mut restore, size);
    // 这份是"第一次算出来的"，记下来：下次直接照用，不用再看屏幕
    if start.persist {
        save_window(size, start.pos);
    }
    *done = true;
}

/// 把 [`FULLSCREEN`] 落到窗口上（每次切换只动一次，不会每帧重设）。
///
/// 第一帧不做事：窗口建出来的时候已经按设置摆好了。
pub fn apply_display(
    mut windows: Query<&mut Window, With<PrimaryWindow>>,
    mut restore: ResMut<Restore>,
    menu: Option<ResMut<crate::menu::MenuSettings>>,
    mut inited: Local<bool>,
    mut applied: Local<bool>,
) {
    let Ok(mut window) = windows.single_mut() else {
        return;
    };
    if !*inited {
        *inited = true;
        *applied = is_full(window.mode);
        return;
    }
    let want = fullscreen();
    if want == *applied {
        return;
    }
    if want {
        // 进全屏前把窗口模式下的尺寸/位置记下来
        let (w, h) = (
            window.resolution.physical_width(),
            window.resolution.physical_height(),
        );
        if w > 0 && h > 0 {
            restore.size = Some((w, h));
        }
        if let WindowPosition::At(p) = window.position {
            restore.pos = Some((p.x, p.y));
        }
        window.mode = WindowMode::BorderlessFullscreen(MonitorSelection::Current);
        info!("全屏（无边框）· 退出用 F11 或 Alt+Enter");
    } else {
        window.mode = WindowMode::Windowed;
        if let Some((w, h)) = restore.size {
            window.resolution.set_physical_resolution(w, h);
            // 合成器多半会把这一下盖掉（见 `Restore::retry` 的注释）
            restore.retry = 30;
        }
        window.position = match restore.pos {
            Some((x, y)) => WindowPosition::At(IVec2::new(x, y)),
            None => WindowPosition::Centered(MonitorSelection::Primary),
        };
        info!("窗口模式");
    }
    *applied = want;
    // 存盘 + 让菜单那一行跟上（F11 在牌局里也能按，那时没有 `MenuSettings`）
    let mut prefs = crate::settings::load();
    prefs.fullscreen = Some(want);
    crate::settings::save(&prefs);
    if let Some(mut menu) = menu {
        menu.inner.fullscreen = Some(want);
    }
}

/// 退出全屏后把窗口尺寸/位置按回去（见 [`Restore::retry`]）。
pub fn reapply_windowed(
    mut restore: ResMut<Restore>,
    mut windows: Query<&mut Window, With<PrimaryWindow>>,
) {
    if fullscreen() || restore.retry == 0 {
        return;
    }
    let Ok(mut window) = windows.single_mut() else {
        return;
    };
    restore.retry -= 1;
    let Some((w, h)) = restore.size else {
        restore.retry = 0;
        return;
    };
    // 尺寸和位置一起按：合成器恢复的那一份两个都可能不对
    if window.resolution.physical_width() != w || window.resolution.physical_height() != h {
        window.resolution.set_physical_resolution(w, h);
    }
    let want = match restore.pos {
        Some((x, y)) => WindowPosition::At(IVec2::new(x, y)),
        None => WindowPosition::Centered(MonitorSelection::Current),
    };
    if window.position != want {
        window.position = want;
    }
}

/// 记住玩家拖出来的尺寸/位置：**停了 [`SAVE_IDLE`] 秒**才写盘。
///
/// 全屏时不动：那会儿窗口尺寸是屏幕尺寸，记下来会把"窗口模式该多大"丢掉。
pub fn remember_window(
    time: Res<Time>,
    start: Res<Start>,
    windows: Query<&Window, With<PrimaryWindow>>,
    mut restore: ResMut<Restore>,
) {
    // 全屏时窗口尺寸就是屏幕尺寸；退出全屏那几帧则是合成器恢复出来的假尺寸 ——
    // 两种都不能当成"玩家想要的窗口大小"记下来
    if fullscreen() || restore.retry > 0 {
        return;
    }
    let Ok(window) = windows.single() else {
        return;
    };
    let (w, h) = (
        window.resolution.physical_width().max(1),
        window.resolution.physical_height().max(1),
    );
    let pos = match window.position {
        WindowPosition::At(p) => Some((p.x, p.y)),
        _ => restore.pos,
    };
    if restore.size != Some((w, h)) || restore.pos != pos {
        restore.size = Some((w, h));
        restore.pos = pos;
        restore.changed_at = Some(time.elapsed_secs());
    }
    if !start.persist {
        return;
    }
    let Some(at) = restore.changed_at else {
        return;
    };
    // 刚按完 F11 那一两帧窗口还没量出新尺寸，这时候写盘会把全屏尺寸记成窗口尺寸
    if fullscreen() || time.elapsed_secs() - at < SAVE_IDLE {
        return;
    }
    restore.changed_at = None;
    save_window((w, h), pos);
}

/// 把窗口尺寸/位置写进设置文件（读-改-写：别的项一概不碰）。
fn save_window(size: (u32, u32), pos: Option<(i32, i32)>) {
    let mut prefs = crate::settings::load();
    prefs.window = Some(size);
    prefs.window_pos = pos;
    crate::settings::save(&prefs);
}

/// 界面按窗口宽度等比缩放（设计基准 [`UI_BASE_W`]）。
///
/// 为什么要有：界面全是逻辑像素写的，窗口一换大小，字在画面里占的比例就变了 ——
/// 4:3 窗口切到全屏（逻辑 1920 → 2880）时文字会突然"变小一号"、行距也变松，
/// 用户 2026-11-23 说的"切换过程中菜单大小、位置错乱"就是这个观感。
/// 按宽度等比缩放以后，两边的构图是一致的：牌桌、吊灯、菜单的相对比例都不动。
pub fn sync_ui_scale(windows: Query<&Window, With<PrimaryWindow>>, mut scale: ResMut<UiScale>) {
    let Ok(window) = windows.single() else {
        return;
    };
    // 设计基准是 1920 宽。桌面上窗口不会比 1440 窄，地板 0.75 一直没出事；
    // 手机上窗口逻辑宽度只有 600 多（Bevy 的"逻辑像素"= CSS 像素），0.75 会把
    // 按 1920 设计的结算面板放大到画布外面 —— 用户 2026-12-06 报"结算图尺寸特别大，
    // 超出窗口范围"。web 上按宽度算、地板放到 0.35（真实值大约 0.35~0.6）。
    let floor = if cfg!(target_arch = "wasm32") {
        0.35
    } else {
        0.75
    };
    let want = (window.resolution.width() / UI_BASE_W).clamp(floor, 2.0);
    if (scale.0 - want).abs() > 0.005 {
        scale.0 = want;
    }
}

/// `F11` / `Alt+Enter`。
pub fn key_toggle(keys: Res<ButtonInput<KeyCode>>) {
    let alt = keys.pressed(KeyCode::AltLeft) || keys.pressed(KeyCode::AltRight);
    if keys.just_pressed(KeyCode::F11) || (alt && keys.just_pressed(KeyCode::Enter)) {
        toggle_fullscreen();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 第一次打开：4:3，宽 1920 封顶（界面设计基准），高度占屏幕九成但不超 1440。
    #[test]
    fn 第一次打开按屏幕算四比三() {
        // 这台机器：3840×2160 的屏、窗口比例 1.3333 → 逻辑桌面 2880×1620
        assert_eq!(fit(2880.0, 1620.0), (1920.0, 1440.0));
        // 1080 高的桌面：高度吃满九成，宽按 4:3
        assert_eq!(fit(1920.0, 1080.0), (1296.0, 972.0));
        // 宽屏（3440×1080 逻辑）：高度仍受屏幕限制
        assert_eq!(fit(3440.0, 1080.0), (1296.0, 972.0));
        // 窄屏 / 竖屏：宽度卡住，按宽度回推，绝不比屏幕宽
        let (w, h) = fit(1000.0, 1440.0);
        assert_eq!((w, h), (900.0, 675.0));
        // 每一条都得是 4:3
        for (dw, dh) in [(2880.0, 1620.0), (1920.0, 1080.0), (1000.0, 1440.0)] {
            let (w, h) = fit(dw, dh);
            assert!(
                (w * 3.0 - h * 4.0).abs() < 2.0,
                "{dw}×{dh} → {w}×{h} 不是 4:3"
            );
            assert!(w <= dw && h <= dh, "{w}×{h} 比屏幕 {dw}×{dh} 还大");
        }
    }

    /// 主屏标记缺失时也得挑出一块来（`bevy_winit` 在这台机器上就没打上）。
    #[test]
    fn 没有主屏标记也能挑() {
        let a = Monitor {
            name: None,
            physical_height: 2160,
            physical_width: 3840,
            physical_position: IVec2::new(2560, 0),
            refresh_rate_millihertz: None,
            scale_factor: 1.0,
            video_modes: Vec::new(),
        };
        let b = Monitor {
            name: None,
            physical_height: 1080,
            physical_width: 1920,
            physical_position: IVec2::ZERO,
            refresh_rate_millihertz: None,
            scale_factor: 1.0,
            video_modes: Vec::new(),
        };
        // 只有一块：就是它
        assert!(std::ptr::eq(
            pick(std::iter::once((&a, false))).unwrap(),
            &a
        ));
        // 两块都没有标记：取左上角那块（b）
        assert!(std::ptr::eq(
            pick([(&a, false), (&b, false)].into_iter()).unwrap(),
            &b
        ));
        // 有标记就认标记，哪怕它在右边
        assert!(std::ptr::eq(
            pick([(&a, true), (&b, false)].into_iter()).unwrap(),
            &a
        ));
        assert!(pick(std::iter::empty()).is_none());
    }

    /// 全屏开关是个纯标记：`toggle` 翻面，`label` 跟着走。
    #[test]
    fn 全屏开关翻面() {
        set_fullscreen(false);
        assert!(!fullscreen());
        assert_eq!(label(), "窗口");
        assert!(toggle_fullscreen());
        assert_eq!(label(), "全屏");
        set_fullscreen(false);
    }

    #[test]
    fn 窗口模式认得两种全屏() {
        assert!(is_full(WindowMode::BorderlessFullscreen(
            MonitorSelection::Current
        )));
        assert!(is_full(WindowMode::Fullscreen(
            MonitorSelection::Current,
            bevy::window::VideoModeSelection::Current
        )));
        assert!(!is_full(WindowMode::Windowed));
    }
}
