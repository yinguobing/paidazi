//! 探针：这台机器上 Bevy 能不能读到屏幕信息、窗口实际多大。
//!
//! `cargo run --release -p majiang-app --example monitor_probe`

use bevy::prelude::*;
use bevy::window::{Monitor, PrimaryMonitor, PrimaryWindow};

fn main() {
    App::new()
        .add_plugins(DefaultPlugins.set(WindowPlugin {
            primary_window: Some(Window {
                // 复现游戏里那一份：第一次打开时窗口是藏着的（等屏幕信息）
                visible: std::env::var("PROBE_HIDDEN").is_err(),
                ..default()
            }),
            ..default()
        }))
        .add_systems(Update, probe)
        .run();
}

fn probe(
    monitors: Query<(&Monitor, Has<PrimaryMonitor>)>,
    windows: Query<&Window, With<PrimaryWindow>>,
    mut frame: Local<u32>,
) {
    *frame += 1;
    if !(*frame).is_multiple_of(20) {
        return;
    }
    let n = monitors.iter().count();
    let list: Vec<String> = monitors
        .iter()
        .map(|(m, p)| {
            format!(
                "{}×{} @{},{} scale {:.3}{}",
                m.physical_width,
                m.physical_height,
                m.physical_position.x,
                m.physical_position.y,
                m.scale_factor,
                if p { " [primary]" } else { "" }
            )
        })
        .collect();
    let w = windows
        .single()
        .map(|w| {
            format!(
                "{}×{} 物理 / {}×{} 逻辑 · scale {:.3} · {:?}",
                w.resolution.physical_width(),
                w.resolution.physical_height(),
                w.resolution.width(),
                w.resolution.height(),
                w.scale_factor(),
                w.mode
            )
        })
        .unwrap_or_default();
    info!(
        "[probe] 第 {} 帧 · Monitor {n} 个 {list:?} · 窗口 {w}",
        *frame
    );
    if *frame > 120 {
        std::process::exit(0);
    }
}
