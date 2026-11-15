//! 麻将 3D · Bevy 应用入口。
//!
//! M0 的验收：一个能打开、能跑、能关的空场景 —— 桌子、灯、一台坐在桌边的相机。
//! 真正的场景规格（尺寸、俯角、手牌排布）在 `docs/PLAN.md` §3，等 M5 再往上叠。

use bevy::prelude::*;

fn main() {
    App::new()
        .add_plugins(DefaultPlugins.set(WindowPlugin {
            primary_window: Some(Window {
                title: "麻将 3D".into(),
                resolution: (1920u32, 1080u32).into(),
                ..default()
            }),
            ..default()
        }))
        .add_systems(Startup, setup)
        .run();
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

    // 相机：眼高 1200 mm、距近边 380 mm、俯角 18°（PLAN §3）。
    let eye = Vec3::new(0.0, 0.48, 0.83);
    let target = Vec3::new(0.0, 0.0, -0.1);
    commands.spawn((
        Camera3d::default(),
        Transform::from_translation(eye).looking_at(target, Vec3::Y),
    ));

    // 主光：桌面正上方 2.2 m，暖白（≈3200K）。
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
