//! 桌心的"机关"：四块方位字 + 中间一块，平时**藏成台呢**，触发时翻面变成筹码。
//!
//! 用户的设计：
//! > 桌面上已有的东南西北设计成机关，然后背面分别藏着碰杠胡过，当触发时，
//! > 对应的区域翻转出按钮，玩家点击后再翻转回去。
//! > 「方位字需要保持现状不变——这才是机关，平时隐藏，用时出现。触发时直接翻转，
//! > 从绿色牌呢翻转成象牙筹码。」
//!
//! 所以做法的关键不是"把按钮藏起来"，而是**让机关在静止时就是台呢本身**：
//! 正面用和桌面**同一个台呢材质**（只改 `uv_transform` 采到对应的那一小块），
//! 上面照旧叠着方位字的贴图。这样静止时看不出接缝，翻转之后背面才是象牙筹码。
//!
//! 几何（一张 90 mm 见方的薄板，厚 6 mm）：
//! - 静止：正面朝上、和台呢齐平（抬 0.8 mm 防 z-fighting），板身埋在台面以下；
//! - 翻转：绕**自身中线**（板平面内的一根轴）转 180°，过程中抬 4 mm 越过台呢；
//! - 翻完：背面朝上、同样和台呢齐平 —— 看上去就是"台呢开了一扇窗，露出象牙筹码"。
//!
//! 方位与动作的对应是用户定的：胡→东、碰→北、过→西、杠→南；
//! 报听和"继续"放最中间那块，不和东南西北重叠。

use bevy::{math::Affine2, prelude::*, window::PrimaryWindow};

use crate::scene::{self, TABLE_SIZE, TABLE_TOP_Y};
use crate::ui::ButtonAction;

/// 机关板边长（米）。和现在的方位字面片一样大，位置也完全对齐。
pub const PLATE: f32 = 0.09;
/// 板厚。板身埋在台面以下，只有正面露出来。
const PLATE_T: f32 = 0.006;
/// 静止时正面比台呢高多少（防 z-fighting，肉眼看不出来）
const FLUSH_LIFT: f32 = 0.0008;
/// 翻转过程中抬多高（越过台呢，不然板会从台面里穿出来）
const FLIP_LIFT: f32 = 0.004;
/// 翻转时长（秒）
pub const FLIP_SECS: f32 = 0.34;

/// 一块机关。`slot` 决定它在桌面上的位置，`label` 决定背面藏的是哪个动作。
#[derive(Component)]
pub struct Plate {
    /// 0=东(自己) 1=南(下家) 2=西(对家) 3=北(上家) 4=桌心
    pub slot: usize,
    /// 背面藏的动作；None = 这块机关这一手不用
    pub action: Option<ButtonAction>,
    /// 翻面进度：0 = 正面（方位字）朝上，1 = 背面（筹码）朝上
    pub p: f32,
    /// 目标：1 要翻出来，0 要翻回去
    pub target: f32,
}

/// 机关板的位置（世界坐标）。四块和现在的方位字同半径，中间那块在桌心。
pub fn plate_pos(slot: usize) -> Vec3 {
    if slot >= 4 {
        return Vec3::new(0.0, TABLE_TOP_Y, 0.0);
    }
    scene::seat_facing(slot) * Vec3::new(0.0, 0.0, scene::WIND_TEXT_RADIUS) + Vec3::Y * TABLE_TOP_Y
}

/// 某个世界位置（板心 x/z）对应的台呢 UV 偏移。
///
/// 台呢是 0.9 m 见方、UV 铺 4×4：`u = 4 × (x / 0.9 + 0.5)`。
/// 板自己也是 0..1 的 UV，所以缩放 = 4 × (板宽 / 桌宽)，平移 = 板左上角对应的 u。
fn felt_uv(cx: f32, cz: f32) -> Affine2 {
    let scale = crate::scene::FELT_UV_SCALE * (PLATE / TABLE_SIZE);
    // Plane3d 的 u 沿 +x、v 沿 +z（Bevy 的平面 UV 是从 -x/+z 那边起算的，
    // 这里用对称的写法：从板心推半块板的偏移）
    let half = PLATE / 2.0;
    let u = crate::scene::FELT_UV_SCALE * ((cx - half) / TABLE_SIZE + 0.5);
    let v = crate::scene::FELT_UV_SCALE * ((cz - half) / TABLE_SIZE + 0.5);
    Affine2::from_scale_angle_translation(Vec2::splat(scale), 0.0, Vec2::new(u, v))
}

/// 机关的资源：网格、正面材质（每块一份，UV 不同）、背面材质（每个动作一份）。
#[derive(Resource)]
pub struct PlateAssets {
    body: Handle<Mesh>,
    front_quad: Handle<Mesh>,
    back_quad: Handle<Mesh>,
    fronts: Vec<Handle<StandardMaterial>>,
    backs: Vec<(ButtonAction, Handle<StandardMaterial>)>,
    ivory: Handle<StandardMaterial>,
    /// 背面在"还没绑动作"时用的材质（平时是象牙；调试时可以换成红色）
    back_default: Handle<StandardMaterial>,
}

fn label_of(action: ButtonAction) -> &'static str {
    match action {
        ButtonAction::Declare => "听",
        ButtonAction::Pong => "碰",
        ButtonAction::Kong => "杠",
        ButtonAction::Hu => "胡",
        ButtonAction::Pass => "过",
        ButtonAction::NextRound | ButtonAction::NewMatch => "继续",
    }
}

/// 方位与动作的固定对应（用户定的）：胡→东、碰→北、过→西、杠→南。
/// 报听和"继续"用桌心那块。
pub fn action_slot(action: ButtonAction) -> usize {
    match action {
        ButtonAction::Hu => 0,
        ButtonAction::Kong => 1,
        ButtonAction::Pass => 2,
        ButtonAction::Pong => 3,
        ButtonAction::Declare | ButtonAction::NextRound | ButtonAction::NewMatch => 4,
    }
}

/// 建桌子的时候调一次：先把机关要用的网格/材质建好，再把五块板摆上桌。
///
/// 必须是**同步**调用（在 `setup_table_scene` 里），不能挂 Startup 系统：
/// 台呢材质和牌的资源都是在那条流程里才有的，挂 Startup 会拿不到，
/// 结果就是"方位字凭空消失"（第一版就这么翻的车）。
#[allow(clippy::too_many_arguments)]
pub fn setup(
    commands: &mut Commands,
    server: &AssetServer,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    felt: &Handle<StandardMaterial>,
    tiles: &scene::TileAssets,
) -> PlateAssets {
    let felt = felt.clone();
    let quad = meshes.add(Plane3d::default().mesh().size(PLATE, PLATE));
    // 板身比两张面片**薄**：面片在 ±PLATE_T/2、板身只有 ±1 mm。
    // 这样静止时正面那片完全盖住板身（不会 z-fighting 露出象牙），
    // 翻过来之后背面那片也盖住板身，板身只从侧边露出一线厚度。
    // 板身厚度**沿 Y**（Bevy 的 Plane3d 是躺在 XZ 平面、法线朝 +Y 的），
    // 所以整块板的"上下"就是世界 Y，"薄"也是薄在 Y 上。
    let body = meshes.add(Cuboid::new(PLATE, PLATE_T * 0.33, PLATE));
    let ivory = materials.add(StandardMaterial {
        base_color: Color::srgb(0.90, 0.90, 0.87),
        perceptual_roughness: 0.22,
        clearcoat: 0.45,
        clearcoat_perceptual_roughness: 0.18,
        cull_mode: None,
        ..default()
    });
    let back_default = ivory.clone();

    // 正面：克隆台呢材质，只改 uv_transform —— 正面才和桌面严丝合缝
    let mut base = materials.get(&felt).cloned().unwrap_or_default();
    // 正面那片也双面：翻到一半时从下往上看不能透
    base.cull_mode = None;
    let fronts = (0..5)
        .map(|slot| {
            let pos = plate_pos(slot);
            let mut m = base.clone();
            m.uv_transform = felt_uv(pos.x, pos.z);
            // 机关板不接影子：它和台呢齐平，投影会在自己正下方留一块假的暗边
            materials.add(m)
        })
        .collect();

    let mut backs = Vec::new();
    for action in [
        ButtonAction::Hu,
        ButtonAction::Kong,
        ButtonAction::Pass,
        ButtonAction::Pong,
        ButtonAction::Declare,
        ButtonAction::NextRound,
    ] {
        let tex: Handle<Image> = server.load(format!("labels/{}.png", label_of(action)));
        backs.push((
            action,
            materials.add(StandardMaterial {
                base_color_texture: Some(tex),
                base_color: Color::srgb(0.90, 0.90, 0.87),
                perceptual_roughness: 0.28,
                clearcoat: 0.40,
                clearcoat_perceptual_roughness: 0.2,
                // 双面：面片朝向由翻转动画决定，不该靠"哪一面算正面"去赌
                cull_mode: None,
                ..default()
            }),
        ));
    }
    // 新一将复用"继续"
    if let Some((_, m)) = backs
        .iter()
        .find(|(a, _)| *a == ButtonAction::NextRound)
        .cloned()
    {
        backs.push((ButtonAction::NewMatch, m));
    }

    let assets = PlateAssets {
        body,
        front_quad: quad.clone(),
        back_quad: quad,
        fronts,
        backs,
        ivory,
        back_default,
    };

    // —— 摆五块板 ——（方位字从 `WindQuad` 搬到机关正面上）
    for slot in 0..5 {
        let pos = plate_pos(slot);
        // 板心在台面以下：正面（局部 +z）正好和台呢齐平
        let center = pos - Vec3::Y * (PLATE_T * 0.5 - FLUSH_LIFT);
        let mut e = commands.spawn((
            Plate {
                slot,
                action: None,
                p: 0.0,
                target: 0.0,
            },
            // **不要预旋转**：Plane3d 本来就躺着，法线朝 +Y。
            // 第一版给它套了 -90°（那是为"法线朝 +Z 的面片"准备的），
            // 结果整块板被转成竖着的 —— 静止时看不出来（方位字那片自己盖住了），
            // 翻起来就露馅。
            Transform::from_translation(center),
            Visibility::default(),
            Name::new(format!("plate{slot}")),
        ));
        e.with_children(|parent| {
            // 板身（象牙）：只在翻起来之后才看得到
            parent.spawn((
                Mesh3d(assets.body.clone()),
                MeshMaterial3d(assets.ivory.clone()),
                Transform::default(),
                bevy::light::NotShadowCaster,
            ));
            // 正面：台呢 + 方位字（方位字沿用现在的贴图，位置和大小都没变）
            parent.spawn((
                Mesh3d(assets.front_quad.clone()),
                MeshMaterial3d(assets.fronts[slot].clone()),
                Transform::from_xyz(0.0, PLATE_T * 0.5, 0.0),
                bevy::light::NotShadowCaster,
                PlateFront(slot),
            ));
            // 背面：筹码的字。绕 Y 转 180°，静止时朝下
            parent.spawn((
                Mesh3d(assets.back_quad.clone()),
                MeshMaterial3d(assets.back_default.clone()),
                // 背面：同样一片平面，绕 X 翻 180° → 法线朝 -Y（静止时朝下）
                Transform::from_xyz(0.0, -PLATE_T * 0.5, 0.0)
                    .with_rotation(Quat::from_rotation_x(std::f32::consts::PI)),
                bevy::light::NotShadowCaster,
                PlateBack(slot),
            ));
            // 方位字贴图：和原来一样，躺在正面之上 1 mm（现在属于机关板了）
            if slot < 4 {
                parent.spawn((
                    Mesh3d(tiles.wind_quad_mesh.clone()),
                    MeshMaterial3d(tiles.wind_materials[scene::seat_wind(slot)].clone()),
                    // 方位字要跟**原来完全同一个高度**（台面之上 1 mm）：
                    // 抬高度差 0.2 mm，在 55° 俯角下就是 1~2 px 的视差位移，
                    // 静止状态就不再"和旧版一模一样"了。
                    Transform::from_xyz(
                        0.0,
                        PLATE_T * 0.5 + (scene::WIND_TEXT_LIFT - FLUSH_LIFT),
                        0.0,
                    ),
                    bevy::light::NotShadowCaster,
                    PlateGlyph(slot),
                ));
            }
        });
    }
    assets
}

/// 机关正面（台呢那面）。
#[derive(Component)]
pub struct PlateFront(pub usize);
/// 机关背面（筹码那面）。
#[derive(Component)]
pub struct PlateBack(pub usize);
/// 方位字贴图（挂在正面之上）。字段留着：以后要做"该方位高亮"时按座位找它。
#[derive(Component)]
pub struct PlateGlyph(#[allow(dead_code)] pub usize);

/// 每帧看一次动作集合：该翻的翻出来，不该翻的翻回去。
///
/// 方位与动作的对应是固定的（胡→东…），所以这里只按 `buttons_for` 的结果打标记，
/// 不做"就近分配"。
pub fn sync_plates(
    table: Res<crate::play::Table>,
    assets: Option<Res<PlateAssets>>,
    mut plates: Query<&mut Plate>,
    mut backs: Query<(&PlateBack, &mut MeshMaterial3d<StandardMaterial>)>,
) {
    let Some(assets) = assets else {
        return;
    };
    let wanted = crate::ui::buttons_for(&table);
    for mut plate in &mut plates {
        let action = wanted
            .iter()
            .map(|b| b.action)
            .find(|a| action_slot(*a) == plate.slot);
        if plate.action != action {
            plate.action = action;
            plate.target = if action.is_some() { 1.0 } else { 0.0 };
            // 背面贴图跟着动作换
            if let Some(action) = action {
                let mat = assets
                    .backs
                    .iter()
                    .find(|(a, _)| *a == action)
                    .map(|(_, m)| m.clone());
                if let Some(mat) = mat {
                    for (back, mut handle) in &mut backs {
                        if back.0 == plate.slot {
                            handle.0 = mat.clone();
                        }
                    }
                }
            }
        }
    }
}

/// 翻转动画。`p` 从 0 到 1 绕**自身中线**转 180°，过程中抬 4 mm 越过台呢。
pub fn animate_plates(
    time: Res<Time>,
    mut plates: Query<(&mut Plate, &mut Transform)>,
    mut dbg: Local<f32>,
) {
    let step = time.delta_secs() / FLIP_SECS.max(1e-3);
    for (mut plate, mut tf) in &mut plates {
        if (plate.p - plate.target).abs() > 1e-4 {
            let d = (plate.target - plate.p).clamp(-step, step);
            plate.p += d;
        } else {
            plate.p = plate.target;
        }
        let base = plate_pos(plate.slot) - Vec3::Y * (PLATE_T * 0.5 - FLUSH_LIFT);
        let mut pos = base;
        // 翻到一半时最高：sin(πp)
        pos.y += (std::f32::consts::PI * plate.p).sin() * FLIP_LIFT;
        // 绕**板面内**的 X 轴翻 180°：Plane3d 躺着，X 就在板面内
        let rot = Quat::from_rotation_x(std::f32::consts::PI * plate.p);
        if tf.translation != pos {
            tf.translation = pos;
        }
        if tf.rotation != rot {
            tf.rotation = rot;
        }
        *dbg += time.delta_secs();
        if std::env::var("MJ3D_PLATE_DEBUG").is_ok() && *dbg > 1.0 {
            info!(
                "机关{}: p={:.2} target={:.1} action={:?} pos={:?} 朝向法线={:?}",
                plate.slot,
                plate.p,
                plate.target,
                plate.action,
                tf.translation,
                (tf.rotation * Vec3::Z)
            );
        }
    }
    if *dbg > 1.0 {
        *dbg = 0.0;
    }
}

/// 点机关：只认已经完全翻出来（p > 0.9）且有动作的板。
/// 调试：把每块板的面片世界朝向打出来（判断到底是不是立着）
pub fn debug_plate_faces(
    plates: Query<(&Plate, &GlobalTransform)>,
    fronts: Query<(&PlateFront, &GlobalTransform)>,
    backs: Query<(&PlateBack, &GlobalTransform)>,
    mut done: Local<bool>,
    time: Res<Time>,
    mut waited: Local<f32>,
) {
    if std::env::var("MJ3D_PLATE_DEBUG").is_err() || *done {
        return;
    }
    *waited += time.delta_secs();
    if *waited < 2.0 {
        return;
    }
    *done = true;
    for (plate, tf) in &plates {
        info!(
            "机关{} 根: y={:.4} 法线(Z)={:?}",
            plate.slot,
            tf.translation().y,
            tf.rotation() * Vec3::Z
        );
    }
    for (f, tf) in &fronts {
        info!(
            "  正面{}: y={:.4} 法线={:?}",
            f.0,
            tf.translation().y,
            tf.rotation() * Vec3::Z
        );
    }
    for (b, tf) in &backs {
        info!(
            "  背面{}: y={:.4} 法线={:?}",
            b.0,
            tf.translation().y,
            tf.rotation() * Vec3::Z
        );
    }
}

pub fn plate_interaction(
    mouse: Res<ButtonInput<MouseButton>>,
    windows: Query<&Window, With<PrimaryWindow>>,
    cameras: Query<(&Camera, &GlobalTransform), Without<crate::boot::WarmProbeCamera>>,
    plates: Query<(&Plate, &Transform)>,
    mut table: ResMut<crate::play::Table>,
) {
    if !mouse.just_pressed(MouseButton::Left) {
        return;
    }
    let Some(cursor) = windows.single().ok().and_then(|w| w.cursor_position()) else {
        return;
    };
    let half = PLATE * 0.5;
    let mut hit: Option<ButtonAction> = None;
    for (camera, cam_tf) in &cameras {
        let Ok(ray) = camera.viewport_to_world(cam_tf, cursor) else {
            continue;
        };
        for (plate, tf) in &plates {
            let Some(action) = plate.action else { continue };
            if plate.p < 0.9 {
                continue;
            }
            let Some(dist) =
                ray.intersect_plane(Vec3::new(0.0, 0.0, 0.0), InfinitePlane3d::new(Vec3::Y))
            else {
                continue;
            };
            let p = ray.origin + ray.direction * dist;
            if (p.x - tf.translation.x).abs() <= half && (p.z - tf.translation.z).abs() <= half {
                hit = Some(action);
            }
        }
    }
    if let Some(action) = hit
        && let Err(err) = crate::ui::resolve(&mut table, action)
    {
        warn!("机关 {action:?} 失败：{err}");
    }
}
