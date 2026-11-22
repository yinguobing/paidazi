//! 开局掷骰子（忻州规矩：两颗，定开牌位置）。
//!
//! 用户的要求（2026-11-22）：
//! - **不显示文字**；
//! - 骰子落地后镜头推进，就像杠的近景那样（复用 `closeup`）；
//! - 骰子在**牌墙立起来之后**才掷，掷完才从骰子算出的位置摸牌。
//!
//! 视觉上骰子是台面上的实物（和牌同一个渲染管线）：两颗圆角方块，
//! 从庄家那一侧抛下、弹两下、停稳露出点数。不接真物理，用关键帧+阻尼，
//! 和牌/机关的动画是同一套做法。

use bevy::prelude::*;
use majiang_core::dice::Dice;

use crate::scene::{TABLE_SIZE, TABLE_TOP_Y};

/// 骰子边长（米）。真实骰子约 16 mm，这里放大到 26 mm——手机屏上才看得清点数
const SIDE: f32 = 0.026;
/// 一颗骰子落地后停在哪（相对桌心）
const SPOT_A: Vec3 = Vec3::new(-0.075, 0.0, 0.075);
const SPOT_B: Vec3 = Vec3::new(0.075, 0.0, 0.075);
/// 骰子近景：比杠低、比杠远——骰子才 26 mm，太近就顶满画面
pub const DICE_EYE_H: f32 = 0.30;
pub const DICE_EYE_BACK: f32 = 0.42;
/// 抛掷起点高度
const TOSS_H: f32 = 0.42;
/// 整段动画：落下 0.42s、两次弹跳 0.34s、摆正 0.26s
const FALL: f32 = 0.42;
const BOUNCE: f32 = 0.34;
const SETTLE: f32 = 0.26;
/// 从开始抛到停稳
pub const TOSS_SECS: f32 = FALL + BOUNCE + SETTLE;
/// 发牌前要等多久。
///
/// 用户定的节奏（2026-11-22）：**骰子落地 → 镜头推进 → 停 1 秒 → 镜头收回 → 开始发牌**。
/// 骰子从牌墙升完那一刻开始抛，1.02 s 完全静止（落地 0.42 + 弹跳 0.34 + 摆正 0.26）；
/// **静止之后**镜头才推：0.20 推近、1.00 停、0.30 退回 = 1.50 s。
/// 发牌在"墙升完 + DEAL_GAP + 本常量"之后开始，所以减去 DEAL_GAP，
/// 让第一张牌正好在镜头退回来时出发。
pub const DICE_WAIT: f32 = TOSS_SECS + 1.50 - crate::deal::DEAL_GAP;

/// 骰子用的网格、材质、落地声（建一次，之后每局复用）
#[derive(Resource)]
pub struct DiceAssets {
    mesh: Handle<Mesh>,
    material: Handle<StandardMaterial>,
    sound: Handle<AudioSource>,
}

#[derive(Component)]
pub struct Die {
    /// 这颗骰子的点数
    pub value: u8,
    /// 停在哪
    pub spot: Vec3,
    /// 这颗骰子的"摆正"目标朝向：把点数转到朝上
    pub target: Quat,
    /// 错开 0.06 秒落下，别两颗完全同步
    pub lag: f32,
}

/// 掷骰的进度（0..TOSS_SECS）
#[derive(Resource, Default)]
pub struct DiceRoll {
    pub dice: Option<Dice>,
    pub t: f32,
    pub spawned: bool,
    /// 第一次砸到桌面（响一声用）
    pub touched: bool,
    /// **完全静止**（摆正结束）——镜头这时候才推进
    pub landed: bool,
    /// 骰子落地声（`sfx/dice.ogg`，CC0）
    pub sound: Option<Handle<AudioSource>>,
}

/// 六面点数的贴图（一张 6 格的竖条，每格一个面）
fn pip_texture(images: &mut Assets<Image>) -> Handle<Image> {
    const CELL: u32 = 64;
    let mut img = Image::new(
        bevy::render::render_resource::Extent3d {
            width: CELL,
            height: CELL * 6,
            depth_or_array_layers: 1,
        },
        bevy::render::render_resource::TextureDimension::D2,
        vec![0u8; (CELL * CELL * 6 * 4) as usize],
        bevy::render::render_resource::TextureFormat::Rgba8UnormSrgb,
        bevy::asset::RenderAssetUsages::default(),
    );
    // pip 布局（相对格子的 0..1 坐标）
    let pips: [&[(f32, f32)]; 6] = [
        &[(0.5, 0.5)],
        &[(0.28, 0.28), (0.72, 0.72)],
        &[(0.28, 0.28), (0.5, 0.5), (0.72, 0.72)],
        &[(0.28, 0.28), (0.72, 0.28), (0.28, 0.72), (0.72, 0.72)],
        &[
            (0.28, 0.28),
            (0.72, 0.28),
            (0.5, 0.5),
            (0.28, 0.72),
            (0.72, 0.72),
        ],
        &[
            (0.28, 0.25),
            (0.72, 0.25),
            (0.28, 0.5),
            (0.72, 0.5),
            (0.28, 0.75),
            (0.72, 0.75),
        ],
    ];
    let ivory = [0xf7u8, 0xf3u8, 0xea];
    let ink = [0x1cu8, 0x1au8, 0x17];
    let data = img.data.as_mut().expect("刚建好的图必然有 data");
    for (face, face_pips) in pips.iter().enumerate() {
        let base_y = face as u32 * CELL;
        for y in 0..CELL {
            for x in 0..CELL {
                let (fx, fy) = (x as f32 / CELL as f32, y as f32 / CELL as f32);
                let mut color = ivory;
                for (px, py) in *face_pips {
                    let d = ((fx - px).powi(2) + (fy - py).powi(2)).sqrt();
                    if d < 0.085 {
                        color = ink;
                    }
                }
                let i = (((base_y + y) * CELL + x) * 4) as usize;
                data[i..i + 4].copy_from_slice(&[color[0], color[1], color[2], 255]);
            }
        }
    }
    images.add(img)
}

/// 六个面各自采样贴图里的一格
fn die_mesh(meshes: &mut Assets<Mesh>) -> Handle<Mesh> {
    use bevy::mesh::Mesh;
    let h = SIDE * 0.5;
    // 每个面：法线方向 + 四个角（逆时针），UV 取竖直贴图里的一格
    // 贴图第 i 格画的是 i+1 点；对面相加必须是 7：
    // +X=1 / -X=6 / +Y=2 / -Y=5 / +Z=3 / -Z=4
    let faces: [(Vec3, [Vec3; 4], u32); 6] = [
        (
            Vec3::X,
            [
                Vec3::new(h, -h, -h),
                Vec3::new(h, h, -h),
                Vec3::new(h, h, h),
                Vec3::new(h, -h, h),
            ],
            0,
        ),
        (
            Vec3::NEG_X,
            [
                Vec3::new(-h, -h, h),
                Vec3::new(-h, h, h),
                Vec3::new(-h, h, -h),
                Vec3::new(-h, -h, -h),
            ],
            5,
        ),
        (
            Vec3::Y,
            [
                Vec3::new(-h, h, -h),
                Vec3::new(-h, h, h),
                Vec3::new(h, h, h),
                Vec3::new(h, h, -h),
            ],
            1,
        ),
        (
            Vec3::NEG_Y,
            [
                Vec3::new(-h, -h, h),
                Vec3::new(-h, -h, -h),
                Vec3::new(h, -h, -h),
                Vec3::new(h, -h, h),
            ],
            4,
        ),
        (
            Vec3::Z,
            [
                Vec3::new(-h, -h, h),
                Vec3::new(h, -h, h),
                Vec3::new(h, h, h),
                Vec3::new(-h, h, h),
            ],
            2,
        ),
        (
            Vec3::NEG_Z,
            [
                Vec3::new(h, -h, -h),
                Vec3::new(-h, -h, -h),
                Vec3::new(-h, h, -h),
                Vec3::new(h, h, -h),
            ],
            3,
        ),
    ];
    let mut positions = Vec::with_capacity(24);
    let mut normals = Vec::with_capacity(24);
    let mut uvs = Vec::with_capacity(24);
    let mut indices = Vec::with_capacity(36);
    for (n, corners, cell) in faces {
        let base = positions.len() as u32;
        let v0 = cell as f32 / 6.0;
        let v1 = (cell as f32 + 1.0) / 6.0;
        for (i, c) in corners.iter().enumerate() {
            positions.push(*c);
            normals.push(n);
            // 贴图是 6 格的竖条，格子 cell 的 v 区间就是 [cell/6, (cell+1)/6]
            // （Bevy 的 UV 原点在左上，v 向下增大——之前写成 1-v，整块翻了 180°，
            // 点到的那一面点数就是镜像的）
            let uv = match i {
                0 => [0.0, v1],
                1 => [0.0, v0],
                2 => [1.0, v0],
                _ => [1.0, v1],
            };
            uvs.push(uv);
        }
        indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }
    let mut mesh = Mesh::new(
        bevy::render::render_resource::PrimitiveTopology::TriangleList,
        bevy::asset::RenderAssetUsages::default(),
    );
    mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, positions);
    mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, normals);
    mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, uvs);
    mesh.insert_indices(bevy::mesh::Indices::U32(indices));
    meshes.add(mesh)
}

/// 让点数朝上的旋转
fn face_up(value: u8) -> Quat {
    use std::f32::consts::{FRAC_PI_2, PI};
    // 面和点数的对应：+X=1 / -X=6 / +Y=2 / -Y=5 / +Z=3 / -Z=4
    match value {
        1 => Quat::from_rotation_z(FRAC_PI_2),  // +X → +Y
        2 => Quat::IDENTITY,                    // +Y 本来就是上
        3 => Quat::from_rotation_x(-FRAC_PI_2), // +Z → +Y
        4 => Quat::from_rotation_x(FRAC_PI_2),  // -Z → +Y
        5 => Quat::from_rotation_x(PI),         // -Y → +Y
        _ => Quat::from_rotation_z(-FRAC_PI_2), // 6：-X → +Y
    }
}

pub fn load_dice_assets(
    mut commands: Commands,
    server: Res<AssetServer>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut images: ResMut<Assets<Image>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let mesh = die_mesh(&mut meshes);
    let tex = pip_texture(&mut images);
    let material = materials.add(StandardMaterial {
        base_color_texture: Some(tex),
        perceptual_roughness: 0.35,
        clearcoat: 0.2,
        ..default()
    });
    commands.insert_resource(DiceAssets {
        mesh,
        material,
        sound: server.load("sfx/dice.ogg"),
    });
}

/// 生成两颗骰子（网格/材质/声音都来自 `DiceAssets`）
pub fn spawn_dice(commands: &mut Commands, dice: Dice, assets: &DiceAssets) {
    let mesh = assets.mesh.clone();
    let mat = assets.material.clone();
    for (i, value) in [dice.a, dice.b].into_iter().enumerate() {
        let spot = if i == 0 { SPOT_A } else { SPOT_B };
        commands.spawn((
            Die {
                value,
                spot,
                target: face_up(value),
                lag: i as f32 * 0.06,
            },
            Mesh3d(mesh.clone()),
            MeshMaterial3d(mat.clone()),
            // 牌墙还没立完之前藏着：骰子是"墙立好之后才掷"的
            Visibility::Hidden,
            Transform::from_translation(
                spot + Vec3::new(0.0, TABLE_TOP_Y + TOSS_H, -TABLE_SIZE * 0.2),
            ),
        ));
    }
    info!("骰子：{} + {} = {} 点", dice.a, dice.b, dice.sum());
}

/// `begin_deal` 把骰子塞进 `Table.dice_toss`，这里负责生成实体并开始抛
pub fn toss_on_deal(
    mut commands: Commands,
    dice_assets: Option<Res<DiceAssets>>,
    mut table: Option<ResMut<crate::play::Table>>,
    mut roll: ResMut<DiceRoll>,
    mut close: Option<ResMut<crate::closeup::CloseUp>>,
) {
    let Some(dice_assets) = dice_assets else {
        return;
    };
    let Some(table) = table.as_mut() else {
        return;
    };
    let Some(dice) = table.dice_toss.take() else {
        return;
    };
    spawn_dice(&mut commands, dice, &dice_assets);
    // 骰子在牌墙立起来之后才落下：计时从"墙升完"那一刻算 0
    roll.dice = Some(dice);
    roll.t = -crate::deal::WALL_RISE;
    roll.spawned = true;
    roll.touched = false;
    roll.landed = false;
    roll.sound = Some(dice_assets.sound.clone());
    // 落地后推一下镜头（和杠的近景同一套），目标落在两颗骰子中间
    if let Some(close) = close.as_mut() {
        // 不在这里起镜头：先记下"看哪里"，等骰子落地（`landed`）再推
        close.shot = Some(crate::closeup::Shot::Dice);
        close.target = Vec3::new(0.0, TABLE_TOP_Y + SIDE * 0.5, SPOT_A.z);
    }
}

/// 骰子落地 → 镜头推进（和杠一样：推近、停一下、退回来）
pub fn push_in_on_landing(roll: Res<DiceRoll>, mut close: Option<ResMut<crate::closeup::CloseUp>>) {
    if !roll.landed {
        return;
    }
    let Some(close) = close.as_mut() else {
        return;
    };
    if close.shot == Some(crate::closeup::Shot::Dice) && close.elapsed.is_none() {
        close.elapsed = Some(0.0);
        close.stage = "in";
    }
}

/// 每帧推进骰子的抛掷动画（纯关键帧：落下 → 弹两下 → 摆正）
pub fn animate_dice(
    mut commands: Commands,
    time: Res<Time>,
    mut roll: ResMut<DiceRoll>,
    mut q: Query<(&Die, &mut Transform, &mut Visibility)>,
) {
    if roll.dice.is_none() || !roll.spawned {
        return;
    }
    roll.t += time.delta_secs();
    for (die, mut tf, mut vis) in &mut q {
        let t = roll.t - die.lag;
        // 墙还没升完（t<0）：骰子不出现
        if t < 0.0 {
            continue;
        }
        if *vis != Visibility::Inherited {
            *vis = Visibility::Inherited;
        }
        let start = die.spot + Vec3::new(0.0, TABLE_TOP_Y + TOSS_H, -TABLE_SIZE * 0.2);
        let rest = die.spot + Vec3::new(0.0, TABLE_TOP_Y + SIDE * 0.5, 0.0);
        if t < FALL {
            // 自由落体
            let k = t / FALL;
            let y = start.y + (rest.y - start.y) * k * k;
            tf.translation = Vec3::new(start.x, y, start.z + (rest.z - start.z) * k);
            tf.rotation = Quat::from_euler(EulerRot::XYZ, t * 11.0, t * 7.0, t * 9.0);
            continue;
        }
        let t2 = t - FALL;
        if t2 >= 0.0 && !roll.landed {
            roll.landed = true; // 第一次砸到桌面：这时候推镜头、响一声
            if let Some(sound) = roll.sound.clone() {
                commands.spawn((AudioPlayer::new(sound), PlaybackSettings::DESPAWN));
            }
        }
        if t2 < BOUNCE {
            // 两次弹跳，越来越小
            let k = t2 / BOUNCE;
            let hop = (k * std::f32::consts::PI).sin() * (1.0 - k).powi(2);
            tf.translation = rest + Vec3::Y * (hop * TOSS_H * 0.35);
            let spin = 1.0 - k;
            tf.rotation = Quat::from_euler(
                EulerRot::XYZ,
                t * 11.0 * spin,
                t * 7.0 * spin,
                t * 9.0 * spin,
            );
            continue;
        }
        // 摆正：把点数转到朝上，落定
        let k = ((t2 - BOUNCE) / SETTLE).clamp(0.0, 1.0);
        let eased = 1.0 - (1.0 - k).powi(3);
        let from = Quat::from_euler(EulerRot::XYZ, t * 0.6, t * 0.4, t * 0.5);
        tf.rotation = from.slerp(die.target, eased);
        tf.translation = rest;
        if k >= 1.0 {
            // 完全静止了：这时候才该推镜头（用户 2026-11-22："骰子还没静止，画面就推进了"）
            roll.landed = true;
        }
    }
}
