//! 最小影子复现：一个地板、一个立方体、一盏方向光。
//!
//! 用途：桌面上的牌"没有影子、看着像悬浮"时，用这个场景判断是**引擎/环境**
//! 的问题还是**我们场景**的问题。
//!
//! ```bash
//! MJ3D_SHOT=/tmp/probe.png cargo run -p majiang-app --example shadow_probe
//! ```

use bevy::camera::visibility::RenderLayers;
use bevy::prelude::*;
use bevy::render::view::screenshot::{Screenshot, save_to_disk};

fn main() {
    App::new()
        .add_plugins(DefaultPlugins.set(WindowPlugin {
            primary_window: Some(Window {
                resolution: (1280, 720).into(),
                ..default()
            }),
            ..default()
        }))
        .insert_resource(bevy::light::PointLightShadowMap {
            size: if std::env::var("MJ3D_PROBE_PLSM").is_ok() {
                2048
            } else {
                1024
            },
        })
        .add_systems(Startup, setup)
        .add_systems(Update, shoot)
        .run();
}

#[derive(Resource, Default)]
struct Shoot {
    frame: u32,
}

fn setup(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    commands.insert_resource(Shoot::default());
    let no_msaa = std::env::var("MJ3D_PROBE_MSAA_OFF").is_ok();
    commands.spawn((
        Camera3d::default(),
        // 0.20 里 Msaa 是组件，不是资源
        if no_msaa { Msaa::Off } else { Msaa::Sample4 },
        Transform::from_xyz(0.0, 1.2, 1.8).looking_at(Vec3::new(0.0, 0.1, 0.0), Vec3::Y),
    ));
    commands.spawn((
        Mesh3d(meshes.add(Plane3d::default().mesh().size(4.0, 4.0))),
        MeshMaterial3d(materials.add(StandardMaterial {
            base_color: Color::srgb(0.35, 0.55, 0.38),
            perceptual_roughness: 0.9,
            ..default()
        })),
    ));
    commands.spawn((
        Mesh3d(meshes.add(Cuboid::new(0.15, 0.15, 0.15))),
        MeshMaterial3d(materials.add(StandardMaterial {
            base_color: Color::WHITE,
            perceptual_roughness: 0.4,
            ..default()
        })),
        Transform::from_xyz(0.0, 0.075, 0.0),
    ));
    if std::env::var("MJ3D_PROBE_POINT").is_ok() {
        commands.spawn((
            PointLight {
                intensity: 380_000.0,
                radius: 0.1,
                range: 6.0,
                shadow_maps_enabled: true,
                ..default()
            },
            Transform::from_xyz(0.0, 1.2, 0.3),
        ));
    } else if std::env::var("MJ3D_PROBE_SPOT").is_ok() {
        // 复刻主场景那盏聚光灯（同样的位置/角度/半径）
        commands.spawn((
            SpotLight {
                intensity: std::env::var("MJ3D_PROBE_INT")
                    .ok()
                    .and_then(|v| v.parse().ok())
                    .unwrap_or(380_000.0),
                radius: 0.25,
                range: std::env::var("MJ3D_PROBE_RANGE")
                    .ok()
                    .and_then(|v| v.parse().ok())
                    .unwrap_or(20.0),
                shadow_maps_enabled: std::env::var("MJ3D_PROBE_SHADOW")
                    .map(|v| v != "0")
                    .unwrap_or(true),
                outer_angle: std::env::var("MJ3D_PROBE_ANGLE")
                    .ok()
                    .and_then(|v| v.parse().ok())
                    .unwrap_or(1.2),
                inner_angle: std::env::var("MJ3D_PROBE_ANGLE")
                    .ok()
                    .and_then(|v| v.parse().ok())
                    .unwrap_or(1.2)
                    * 0.75,
                ..default()
            },
            {
                // 显式算朝向：让灯的 -Z 指向目标（不依赖 looking_at 的 up 退化行为）
                let pos = Vec3::new(0.0, 1.80, 0.55);
                let dir = (Vec3::new(0.0, 0.0, -0.2) - pos).normalize();
                Transform::from_translation(pos)
                    .with_rotation(Quat::from_rotation_arc(Vec3::NEG_Z, dir))
            },
        ));
    } else {
        commands.spawn((
            DirectionalLight {
                illuminance: 6000.0,
                shadow_maps_enabled: true,
                ..default()
            },
            Transform::from_xyz(1.2, 2.0, 1.2).looking_at(Vec3::ZERO, Vec3::Y),
        ));
    }
    commands.spawn(AmbientLight {
        brightness: 120.0,
        ..default()
    });

    // 复刻主场景的第二个相机（手牌层：order 1、不清屏、只看 layer 1）
    if std::env::var("MJ3D_PROBE_OVERLAY").is_ok() {
        commands.spawn((
            Camera3d::default(),
            Projection::Orthographic(OrthographicProjection {
                scale: 0.34,
                ..OrthographicProjection::default_3d()
            }),
            Camera {
                order: 1,
                clear_color: ClearColorConfig::None,
                ..default()
            },
            Msaa::Off,
            RenderLayers::layer(1),
            Transform::from_xyz(0.0, 1.6, 0.0).looking_at(Vec3::ZERO, Vec3::Y),
        ));
    }
}

fn shoot(mut shot: ResMut<Shoot>, mut commands: Commands) {
    shot.frame += 1;
    match shot.frame {
        400 => {
            let path =
                std::env::var("MJ3D_SHOT").unwrap_or_else(|_| "/tmp/shadow_probe.png".into());
            commands
                .spawn(Screenshot::primary_window())
                .observe(save_to_disk(path));
        }
        460 => {
            commands.write_message(AppExit::Success);
        }
        _ => {}
    }
}
