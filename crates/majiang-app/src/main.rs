//! 麻将 3D · Bevy 应用入口。
//!
//! M0 的验收：一个能打开、能跑、能关的场景 —— 桌子、灯、一台坐在桌边的相机。
//! 真正的场景规格（尺寸、俯角、手牌排布）在 `docs/PLAN.md` §3，等 M5 再往上叠。

use bevy::{
    prelude::*,
    render::view::screenshot::{Screenshot, ScreenshotCaptured, save_to_disk},
};

fn main() {
    let mut app = App::new();
    app.add_plugins(DefaultPlugins.set(WindowPlugin {
        primary_window: Some(Window {
            title: "麻将 3D".into(),
            resolution: (1920u32, 1080u32).into(),
            ..default()
        }),
        ..default()
    }))
    .insert_resource(ClearColor(Color::srgb(0.15, 0.35, 0.55)))
    .add_systems(Startup, setup);

    if let Some(shot) = shot_from_env() {
        app.insert_resource(shot)
            .init_resource::<ShotState>()
            .add_systems(Update, shot_driver);
    }

    app.run();
}

/// 截图模式：`MJ3D_SHOT=/tmp/xx.png` 时渲染若干帧、截屏存盘、退出。
///
/// 这是验收脚本的眼睛 —— 没有截图，"窗口开起来了"就只能靠嘴说。
/// 帧数可用 `MJ3D_SHOT_FRAMES` 调，默认 30（等资产和光照都稳定下来）。
#[derive(Resource)]
struct Shot {
    path: String,
    delay: u32,
    frame: u32,
    requested: bool,
}

#[derive(Resource, Default)]
struct ShotState {
    saved: bool,
}

fn shot_from_env() -> Option<Shot> {
    let path = std::env::var("MJ3D_SHOT").ok()?;
    let delay = std::env::var("MJ3D_SHOT_FRAMES")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(30);
    Some(Shot {
        path,
        delay,
        frame: 0,
        requested: false,
    })
}

fn shot_driver(
    mut commands: Commands,
    shot: Option<ResMut<Shot>>,
    state: Option<Res<ShotState>>,
    capturing: Query<Entity, With<bevy::render::view::screenshot::Capturing>>,
) {
    let (Some(mut shot), Some(state)) = (shot, state) else {
        return;
    };
    if state.saved {
        commands.write_message(AppExit::Success);
        return;
    }
    if !shot.requested {
        shot.frame += 1;
        if shot.frame >= shot.delay {
            shot.requested = true;
            commands
                .spawn(Screenshot::primary_window())
                .observe(save_to_disk(shot.path.clone()))
                .observe(|_: On<ScreenshotCaptured>, mut state: ResMut<ShotState>| {
                    state.saved = true;
                });
        }
        return;
    }
    // 截屏请求丢出去但还没开始抓：再等，别提前退出。
    if capturing.is_empty() && shot.frame > shot.delay + 120 {
        commands.write_message(AppExit::Success);
    }
}

fn setup(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    // 桌面：900 × 900 mm 的正方形。Bevy 里 1 单位 = 1 米，所以是 0.9。
    // 台面在 720 mm 高处 —— 先按"桌面在原点、相机相对搬"来搭，省掉抬地板的麻烦。
    commands.spawn((
        Mesh3d(meshes.add(Cuboid::new(0.9, 0.03, 0.9))),
        MeshMaterial3d(materials.add(StandardMaterial {
            base_color: Color::srgb(0.16, 0.36, 0.24),
            perceptual_roughness: 0.7,
            ..default()
        })),
        Transform::from_xyz(0.0, 0.0, 0.0),
    ));

    // 相机：眼高 1200 mm（桌面在 720 mm，所以相机比桌面高 480 mm）、
    // 距近边 380 mm、俯角 18°、FOV 58°（PLAN §3）。
    // 俯角 18° 意味着往前看 0.48 / tan(18°) ≈ 1.48 m 处落在桌面高度上。
    let eye = Vec3::new(0.0, 0.48, 0.83);
    let target = Vec3::new(0.0, 0.0, 0.83 - 0.48 / 18f32.to_radians().tan());
    commands.spawn((
        Camera3d::default(),
        Projection::Perspective(PerspectiveProjection {
            fov: 58f32.to_radians(),
            ..default()
        }),
        Transform::from_translation(eye).looking_at(target, Vec3::Y),
    ));

    // 主光：桌面正上方 2.2 m，暖白（≈3200K）。
    commands.spawn((
        DirectionalLight {
            illuminance: 4000.0,
            ..default()
        },
        Transform::from_xyz(2.0, 4.0, 3.0).looking_at(Vec3::ZERO, Vec3::Y),
    ));
    commands.spawn((
        PointLight {
            intensity: 900_000.0,
            color: Color::srgb(1.0, 0.86, 0.72),
            shadow_maps_enabled: true,
            ..default()
        },
        Transform::from_xyz(0.0, 2.2, 0.0),
    ));
}
