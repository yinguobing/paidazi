//! The Paidazi (Bevy) app on the XComponent surface.

use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;

use bevy::core_pipeline::Core3d;
use bevy::prelude::*;
use bevy::render::RenderPlugin;
use bevy::render::camera::CameraRenderGraph;
use bevy::render::settings::{Backends, RenderCreation, WgpuSettings};
use bevy::text::FontSize;
use bevy::window::{Window, WindowPlugin};

static STARTED: AtomicBool = AtomicBool::new(false);

pub fn start() {
    if STARTED.swap(true, Ordering::SeqCst) {
        return;
    }
    match thread::Builder::new()
        .name("paidazi-loop".to_owned())
        .spawn(run)
    {
        Ok(_) => log::info!("Started the Paidazi Bevy thread"),
        Err(error) => log::error!("Could not start the Bevy thread: {error}"),
    }
}

fn run() {
    log::info!("Paidazi OHOS host: starting Bevy PoC");
    let mut app = App::new();
    app.add_plugins(
        DefaultPlugins
            .set(WindowPlugin {
                primary_window: Some(Window {
                    title: "Paidazi".to_owned(),
                    ..default()
                }),
                ..default()
            })
            .set(RenderPlugin {
                render_creation: RenderCreation::Automatic(Box::new(WgpuSettings {
                    backends: Some(Backends::VULKAN),
                    ..default()
                })),
                synchronous_pipeline_compilation: true,
                ..default()
            })
            .disable::<bevy::log::LogPlugin>(),
    );
    app.add_systems(Startup, setup);
    app.add_systems(Update, spin);
    app.add_systems(Last, first_frame);
    app.run();
    log::info!("Paidazi Bevy app exited");
}

fn setup(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    commands.spawn(AmbientLight {
        color: Color::WHITE,
        brightness: 300.0,
        ..default()
    });
    commands.spawn((
        Name::new("PoC cube"),
        Mesh3d(meshes.add(Cuboid::new(1.2, 1.2, 1.2))),
        MeshMaterial3d(materials.add(StandardMaterial {
            base_color: Color::srgb(0.18, 0.55, 0.85),
            metallic: 0.2,
            perceptual_roughness: 0.35,
            clearcoat: 0.6,
            clearcoat_perceptual_roughness: 0.25,
            ..default()
        })),
    ));
    commands.spawn((
        DirectionalLight {
            illuminance: 8_000.0,
            ..default()
        },
        Transform::from_xyz(3.0, 5.0, 2.0).looking_at(Vec3::ZERO, Vec3::Y),
    ));
    commands.spawn((
        Camera3d::default(),
        CameraRenderGraph::new(Core3d),
        Transform::from_xyz(0.0, 1.6, 5.0).looking_at(Vec3::ZERO, Vec3::Y),
    ));
    commands.spawn((
        Text::new("Paidazi OHOS"),
        Node {
            position_type: PositionType::Absolute,
            top: Val::Px(24.0),
            left: Val::Px(24.0),
            ..default()
        },
        TextFont {
            font_size: FontSize::Px(36.0),
            ..default()
        },
        TextColor(Color::WHITE),
    ));
    log::info!("PoC scene spawned");
}

fn spin(time: Res<Time>, mut cubes: Query<&mut Transform, With<Mesh3d>>) {
    for mut transform in &mut cubes {
        transform.rotate_y(time.delta_secs() * 0.6);
    }
}

fn first_frame(mut logged: Local<bool>) {
    if !*logged {
        *logged = true;
        log::info!("First frame rendered");
    }
}
