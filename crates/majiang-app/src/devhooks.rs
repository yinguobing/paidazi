//! 验收脚本：替玩家点菜单、按键、回菜单、退出程序。
//!
//! 这些东西**不参与游戏逻辑**，只在跑验收（截图 / 日志对比）时用环境变量打开。
//! 以前它们混在 `menu.rs` 里，那文件已经 2000 行，读菜单的人得先跨过两百行脚本；
//! 更要紧的是"生产代码里有一堆谁都能误触的分支"。现在集中在这里，
//! 一眼能看出游戏本体和验收夹具的边界。
//!
//! 约定：每个系统自己检查自己的环境变量，没设就直接返回 —— 不注册成"关掉"的
//! 另一种状态机，免得又多一个要维护的开关。

use bevy::prelude::*;

use crate::menu::{MenuAct, MenuChoice, MenuLeave, MenuNav, MenuSettings, apply};
use crate::tuning::tuning;

/// `MJ3D_RENAME_TEST=名字`：进菜单就打开改名框（验收 egui 输入框用）。
pub fn scripted_rename(
    state: Res<State<crate::AppState>>,
    mut frames: Local<u32>,
    mut onboarding: ResMut<crate::onboard::Onboarding>,
) {
    let Ok(name) = std::env::var("MJ3D_RENAME_TEST") else {
        return;
    };
    if *state.get() != crate::AppState::Menu {
        return;
    }
    *frames += 1;
    if *frames != 30 {
        return;
    }
    onboarding.begin_name(None);
    onboarding.name = name;
}

/// `MJ3D_MENU_BACK=帧号`：进牌局若干帧之后自动回主菜单（验收用）。
pub fn auto_back(
    state: Res<State<crate::AppState>>,
    mut frames: Local<u32>,
    mut next: ResMut<NextState<crate::AppState>>,
) {
    if *state.get() != crate::AppState::Play {
        return;
    }
    *frames += 1;
    if tuning().menu_back == Some(*frames) {
        info!("自动回主菜单（第 {} 帧）", *frames);
        next.set(crate::AppState::Menu);
    }
}

/// `MJ3D_QUIT_AT=60`：牌局第 N 帧直接退出程序（等于点窗口右上角的 X）。
///
/// 跟 `MJ3D_MENU_BACK` 的区别：那条是"回菜单"（走 `OnExit(Play)` 写盘），
/// 这条是**关程序**（走 `AppExit` + `save_on_exit`）。两条路都要写盘，各验一次。
pub fn scripted_quit(
    state: Res<State<crate::AppState>>,
    mut frames: Local<u32>,
    mut exit: MessageWriter<AppExit>,
) {
    if *state.get() != crate::AppState::Play {
        return;
    }
    *frames += 1;
    if tuning().quit_at == Some(*frames) {
        info!("自动退出（牌局第 {} 帧，模拟点窗口的 X）", *frames);
        exit.write(AppExit::Success);
    }
}

/// `MJ3D_CLOSE_AT=200`：牌局第 N 帧**模拟点窗口右上角的 X**。
///
/// 跟 `MJ3D_QUIT_AT` 不是一回事：那条自己写 `AppExit`（直接退），这条写
/// `WindowCloseRequested`——走的是真 X 按钮那条路（`session::save_on_window_close`
/// 就是靠它写盘的，以前只测 AppExit，把这条路漏了）。
pub fn scripted_close(
    state: Res<State<crate::AppState>>,
    mut frames: Local<u32>,
    windows: Query<Entity, With<bevy::window::PrimaryWindow>>,
    mut close: MessageWriter<bevy::window::WindowCloseRequested>,
) {
    if *state.get() != crate::AppState::Play {
        return;
    }
    *frames += 1;
    if tuning().close_at.is_none_or(|n| n != *frames) {
        return;
    }
    let Ok(window) = windows.single() else {
        return;
    };
    info!("自动关窗口（牌局第 {} 帧，模拟点 X）", *frames);
    close.write(bevy::window::WindowCloseRequested { window });
}

/// `MJ3D_MENU_RESUME=帧号`：进主菜单第 N 帧替玩家点「开始 / 继续对局」（验收用）。
///
/// 跟 `MJ3D_MENU_BACK` 拼起来验的是这条闭环：牌局 → Esc 回菜单 → 点「继续对局」。
/// 只有这条路上"回菜单以后牌局真的停住"才看得见（日志里菜单之后不该再有落子）。
#[allow(clippy::too_many_arguments)]
pub fn scripted_resume(
    state: Res<State<crate::AppState>>,
    mut frames: Local<u32>,
    mut next: ResMut<NextState<crate::AppState>>,
    mut nav: ResMut<MenuNav>,
    mut choice: ResMut<MenuChoice>,
    mut settings: ResMut<MenuSettings>,
    mut leave: ResMut<MenuLeave>,
    mut exit: MessageWriter<AppExit>,
    session: Option<Res<crate::play::Table>>,
    mut saved: ResMut<crate::session::PendingResume>,
    mut fresh: ResMut<crate::session::FreshGame>,
) {
    if *state.get() != crate::AppState::Menu {
        return;
    }
    *frames += 1;
    if tuning().menu_resume != Some(*frames) {
        return;
    }
    info!("自动继续对局（菜单第 {} 帧）", *frames);
    apply(
        MenuAct::Start,
        &mut next,
        &mut exit,
        &mut nav,
        &mut choice,
        &mut settings,
        &mut leave,
        session.as_deref(),
        &mut saved,
        &mut fresh,
    );
}

/// `MJ3D_MENU_CLICK=start`：进菜单第 5 帧替玩家点「开始一将」。
///
/// 文字菜单的鼠标交互还没接（下一步），但验收要一条"从菜单真的进得去"的路。
#[allow(clippy::too_many_arguments)]
pub fn scripted_click(
    mut frames: Local<u32>,
    mut next: ResMut<NextState<crate::AppState>>,
    mut nav: ResMut<MenuNav>,
    mut choice: ResMut<MenuChoice>,
    mut settings: ResMut<MenuSettings>,
    mut exit: MessageWriter<AppExit>,
    mut leave: ResMut<MenuLeave>,
    session: Option<Res<crate::play::Table>>,
    mut saved: ResMut<crate::session::PendingResume>,
    mut fresh: ResMut<crate::session::FreshGame>,
) {
    *frames += 1;
    if *frames != 5 {
        return;
    }
    let Some(name) = tuning().menu_click.clone() else {
        return;
    };
    // 逗号分隔的一串动作，按顺序执行：`settings,volume+,about,start`
    for step in name.split(',').map(str::trim) {
        let act = match step {
            "start" => MenuAct::Start,
            "new" => MenuAct::NewGame,
            "settings" => MenuAct::Settings,
            "about" => MenuAct::About,
            "quit" => MenuAct::Quit,
            "back" => MenuAct::Back,
            // 这一版只有一套规矩（忻州），规矩页是只读说明
            "rules" => MenuAct::RuleInfo,
            // `page7`：直接跳到设置的第 7 组（截图验版式用）
            other if other.starts_with("page") => {
                match other[4..].parse::<u8>() {
                    Ok(n) if n < crate::menu::PAGE_COUNT => {
                        let from = (nav.page, nav.focus);
                        nav.history.push(from);
                        nav.page = n;
                        nav.focus = 0;
                    }
                    _ => info!("菜单脚本：不认识的页号 {other}"),
                }
                continue;
            }
            "volume+" => MenuAct::Volume(1),
            "volume-" => MenuAct::Volume(-1),
            "voice+" => MenuAct::Volume(2),
            "voice-" => MenuAct::Volume(-2),
            "pace+" => MenuAct::Pace(1),
            "pace-" => MenuAct::Pace(-1),
            "hint" => MenuAct::HintCycle,
            "reset" => MenuAct::ResetAll,
            other => {
                info!("菜单脚本：不认识的动作 {other}");
                continue;
            }
        };
        info!("菜单脚本：{step}");
        apply(
            act,
            &mut next,
            &mut exit,
            &mut nav,
            &mut choice,
            &mut settings,
            &mut leave,
            session.as_deref(),
            &mut saved,
            &mut fresh,
        );
    }
}

/// `MJ3D_KEY=菜单:60-160:down`：替玩家按键（验收用）。
///
/// 这一条存在的理由很具体：用户报"按 Esc 回菜单以后，方向键同时在动菜单和视角"。
/// 要证明修好了，就得在**没人碰键鼠**的情况下让方向键真的按下去，再看镜头动没动。
/// 这台机器是原生 Wayland，`xdotool` 注不进去 —— 那就把键写进**菜单和牌局共用的
/// 那个** `ButtonInput<KeyCode>` 里，两套系统看到的还是同一份输入。
///
/// 写法：`状态:帧号:键` 是按一下，`状态:起-止:键` 是按住（含首尾）。
/// 状态写 `菜单` / `牌局`，多条用逗号隔开。按住才验得出真问题：相机每帧按 dt 转，
/// 点一下只挪 0.7°，用户实际是按着不放 —— 一秒就是 45°。
/// 帧号按**所在状态**从 1 数起（换状态重新数）。
pub fn scripted_keys(
    state: Res<State<crate::AppState>>,
    mut menu_frames: Local<u32>,
    mut play_frames: Local<u32>,
    mut last_state: Local<Option<crate::AppState>>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    mut held: Local<Vec<KeyCode>>,
) {
    let now_state = *state.get();
    let switched = *last_state != Some(now_state);
    if switched {
        // 换页了：上一页按住的全松开，帧号从 1 重新数 ——
        // 不然"第二次进菜单"要接着上次的帧号写，脚本没法读。
        for k in held.drain(..) {
            keys.release(k);
        }
        *menu_frames = 0;
        *play_frames = 0;
        *last_state = Some(now_state);
    }
    let (label, now) = match now_state {
        crate::AppState::Play => {
            *play_frames += 1;
            ("牌局", *play_frames)
        }
        crate::AppState::Menu => {
            *menu_frames += 1;
            ("菜单", *menu_frames)
        }
        // 加载界面那一段既不是菜单也不是牌局：不计数。
        // 以前 `_ =>` 把它算成"菜单"，于是"菜单第 40 帧"其实是 Loading 的第 40 帧，
        // 按下的键落在进菜单之前，方向键验收全错（2026-11-19 查出来）。
        _ => return,
    };
    let Some(spec) = tuning().script_key.clone() else {
        return;
    };
    let mut want: Vec<KeyCode> = Vec::new();
    for part in spec.split(',').map(str::trim) {
        let fields: Vec<&str> = part.split(':').map(str::trim).collect();
        let (state_name, range, name) = match fields.as_slice() {
            [s, r, n] => (*s, *r, *n),
            _ => continue,
        };
        if state_name != label {
            continue;
        }
        let (from, to) = match range.split_once('-') {
            Some((a, b)) => (a.trim().parse::<u32>().ok(), b.trim().parse::<u32>().ok()),
            None => {
                let f = range.trim().parse::<u32>().ok();
                (f, f)
            }
        };
        let (Some(from), Some(to)) = (from, to) else {
            continue;
        };
        if now < from || now > to {
            continue;
        }
        match key_of(name) {
            Some(k) => {
                if !want.contains(&k) {
                    want.push(k);
                }
                if now == from {
                    info!("按键脚本：{label}第 {now} 帧按下 {name}（按到第 {to} 帧）");
                }
            }
            None => info!("按键脚本：不认识的键 {name}"),
        }
    }
    held.retain(|k| {
        if want.contains(k) {
            true
        } else {
            keys.release(*k);
            false
        }
    });
    for k in want {
        if !held.contains(&k) {
            keys.press(k);
            held.push(k);
        }
    }
}

/// `MJ3D_SCRIPT_KEY` 里的键名（`菜单:60-160:down` 里的 `down`）
fn key_of(name: &str) -> Option<KeyCode> {
    Some(match name {
        "up" => KeyCode::ArrowUp,
        "down" => KeyCode::ArrowDown,
        "left" => KeyCode::ArrowLeft,
        "right" => KeyCode::ArrowRight,
        "enter" => KeyCode::Enter,
        "esc" => KeyCode::Escape,
        // 全屏切换：验收脚本要能在没人碰键盘时按下它
        "f11" => KeyCode::F11,
        // 布局调试用（`MJ3D_LAYOUT_DEBUG=1`）：切目标、归零
        "switch" => KeyCode::BracketRight,
        "reset" => KeyCode::Digit0,
        "q" => KeyCode::KeyQ,
        "e" => KeyCode::KeyE,
        "r" => KeyCode::KeyR,
        "t" => KeyCode::KeyT,
        // 按住说话（验收"录音→ASR"这条链时替玩家按键）
        "v" => KeyCode::KeyV,
        _ => return None,
    })
}
