//! 桌上的 3D 筹码：碰 / 杠 / 胡 / 过 / 报听 / 继续。
//!
//! 之前这些是屏幕底部的 2D 按钮条（`ui::sync_bar`）。用户的要求从一开始就是
//! "UI 要做成桌子上的实物" —— 场景已经是拟真的桌子、灯、影子，界面却是一排
//! 平板方块，一眼就把人从场景里拽出来。
//!
//! 这里的做法：**复用牌的网格**（同一套圆角盒 + 牌面片），缩成 42×42×14 mm 的小方牌，
//! 面朝上躺在玩家手牌前面。字用用户给的书法图（`assets/labels/*.png`，见
//! `tools/gen-chip-labels.py`），乘在象牙底色上；不用额外的字体，也没有 2D 文字。
//!
//! 拾取不走 `bevy_picking`（那是整个 feature，且我们关掉了）：筹码平躺在桌上、
//! 轴对齐，所以"射线打到一个平面再判矩形"就够了，跟手牌拾取用的是同一套思路。

use bevy::{prelude::*, window::PrimaryWindow};

use crate::ui::ButtonAction;

/// 筹码尺寸（米）：56 × 56 mm，厚 14 mm。
///
/// 第一版做 42 mm、平躺在台呢上：55° 俯角把牌面压扁成 cos55°≈0.57，
/// 书法字挤成一条，根本上认不出。现在放大到 56 mm **并朝玩家立起**
/// （`CHIP_TILT_DEG`），牌面接近垂直于视线，字才立得住。
pub const CHIP_W_DEFAULT: f32 = 0.050;
/// 现场可调（`MJ3D_CHIP_W`，米）
pub fn chip_w() -> f32 {
    std::env::var("MJ3D_CHIP_W")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(CHIP_W_DEFAULT)
}
/// 筹码的倾角。**平躺**（0°）—— 试过立起来 55°：屏幕上正好被手牌那一排挡住。
/// 俯视造成的竖向压缩改成在贴图里预拉伸（见 `tools/gen-chip-labels.py`）。
pub const CHIP_TILT_DEG: f32 = 0.0;
pub const CHIP_T: f32 = 0.014;
/// 筹码之间的缝：比牌的缝（1.2 mm）宽得多，不然一排小方牌会连成一条。
pub const CHIP_GAP: f32 = 0.013;
/// 筹码中心到桌心的距离（沿玩家方向）。落在"副露带"和"手牌"之间那条空带上。
pub const CHIP_R_DEFAULT: f32 = 0.300;
pub fn chip_r() -> f32 {
    std::env::var("MJ3D_CHIP_R")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(CHIP_R_DEFAULT)
}
/// 悬停抬起来多少、按下沉多少
const HOVER_LIFT: f32 = 0.0022;
const PRESS_SINK: f32 = 0.0012;

/// 筹码的姿态：先绕 X 转 -90°（把牌面从 +z 翻到朝上），再往回倒一点，
/// 让牌面朝向玩家（相机在 +z 上方）。倾角由 `CHIP_TILT_DEG` 给。
fn chip_rotation() -> Quat {
    let tilt = CHIP_TILT_DEG.to_radians();
    Quat::from_rotation_x(-std::f32::consts::FRAC_PI_2 + tilt)
}

/// 一颗筹码。`base` 是它的静止位置，动画只在这上面加减。
#[derive(Component)]
pub struct Chip {
    pub action: ButtonAction,
    pub base: Vec3,
}

/// 筹码的牌面（贴书法的那个子实体）。悬停时用它做高亮。
#[derive(Component)]
pub struct ChipFace;

/// 当前光标压在哪颗筹码上；点下去时用。
#[derive(Resource, Default)]
pub struct ChipFocus {
    pub hovered: Option<ButtonAction>,
}

/// 筹码用到的网格和材质，启动时建一次。
#[derive(Resource)]
pub struct ChipAssets {
    body: Handle<Mesh>,
    face: Handle<Mesh>,
    ivory: Handle<StandardMaterial>,
    /// 每个动作对应的牌面材质（没有对应字的动作用同色空牌）
    faces: Vec<(ButtonAction, Handle<StandardMaterial>)>,
}

impl ChipAssets {
    fn face_of(&self, action: ButtonAction) -> Handle<StandardMaterial> {
        self.faces
            .iter()
            .find(|(a, _)| *a == action)
            .map(|(_, m)| m.clone())
            .unwrap_or_else(|| self.ivory.clone())
    }
}

/// 一个动作配哪个字。用户的书法图只给了这 6 个字，所以：
/// 报听 → 听，其余一一对应，"下一局/新一将"共用"继续"。
fn label_of(action: ButtonAction) -> Option<&'static str> {
    match action {
        ButtonAction::Declare => Some("听"),
        ButtonAction::Pong => Some("碰"),
        ButtonAction::Kong => Some("杠"),
        ButtonAction::Hu => Some("胡"),
        ButtonAction::Pass => Some("过"),
        ButtonAction::NextRound | ButtonAction::NewMatch => Some("继续"),
    }
}

pub fn load_chip_assets(
    mut commands: Commands,
    server: Res<AssetServer>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    // 复用牌的网格：`body_mesh` 是 26×36×20 mm 的圆角盒（牌面朝 +z），
    // `face_mesh` 是正面那张薄片。这里非等比缩放到 42×42×14 —— 倒角会被拉一点，
    // 但筹码本来就比牌更"墩"，看不出问题。
    let body = crate::tile_mesh::body_mesh();
    let face = crate::tile_mesh::face_mesh();
    let sx = chip_w() / 0.026;
    let sy = chip_w() / 0.036;
    let sz = CHIP_T / 0.020;
    let body = meshes.add(crate::scene::scaled_mesh(body, Vec3::new(sx, sy, sz)));
    let face = meshes.add(crate::scene::scaled_mesh(face, Vec3::new(sx, sy, sz)));

    let ivory = materials.add(StandardMaterial {
        base_color: Color::srgb(0.90, 0.90, 0.87),
        perceptual_roughness: 0.22,
        clearcoat: 0.45,
        clearcoat_perceptual_roughness: 0.18,
        ..default()
    });

    let mut faces = Vec::new();
    for action in [
        ButtonAction::Declare,
        ButtonAction::Pong,
        ButtonAction::Kong,
        ButtonAction::Hu,
        ButtonAction::Pass,
        ButtonAction::NextRound,
    ] {
        let Some(name) = label_of(action) else {
            continue;
        };
        let tex: Handle<Image> = server.load(format!("labels/{name}.png"));
        let m = materials.add(StandardMaterial {
            base_color_texture: Some(tex),
            // 贴图是"白底 + 墨"的乘色图：白 × 象牙 = 象牙，墨 × 象牙 = 暖黑
            base_color: Color::srgb(0.90, 0.90, 0.87),
            perceptual_roughness: 0.28,
            clearcoat: 0.40,
            clearcoat_perceptual_roughness: 0.2,
            ..default()
        });
        faces.push((action, m));
    }
    // 新一将也复用"继续"
    if let Some((_, m)) = faces
        .iter()
        .find(|(a, _)| *a == ButtonAction::NextRound)
        .cloned()
    {
        faces.push((ButtonAction::NewMatch, m));
    }

    commands.insert_resource(ChipAssets {
        body,
        face,
        ivory,
        faces,
    });
}

/// 一副筹码的摆位：n 颗沿玩家这一侧的弧线排开（这里用直线，桌子边缘是直的）。
///
/// 纯函数，可以单测：给定几颗、返回每颗的静止位置。
pub fn chip_layout(n: usize) -> Vec<Vec3> {
    let pitch = chip_w() + CHIP_GAP;
    let total = (n as f32 - 1.0).max(0.0) * pitch;
    // 倾斜之后筹码下半截会扎进台呢，按倾角把中心抬起来：半高 × sin(倾角)
    let tilt = CHIP_TILT_DEG.to_radians();
    let y = chip_w() * 0.5 * tilt.sin() * 0.55 + CHIP_T * 0.5;
    (0..n)
        .map(|i| {
            let x = -total * 0.5 + i as f32 * pitch;
            Vec3::new(x, y, chip_r())
        })
        .collect()
}

/// 动作集合一变就重建筹码。
pub fn sync_chips(
    mut commands: Commands,
    table: Res<crate::play::Table>,
    assets: Option<Res<ChipAssets>>,
    existing: Query<Entity, With<Chip>>,
) {
    let Some(assets) = assets else {
        return;
    };
    // 量位置用：把筹码整个收掉，就能量出手牌那一排到底压到哪
    if std::env::var("MJ3D_NO_CHIPS").is_ok() {
        for e in &existing {
            commands.entity(e).despawn();
        }
        return;
    }
    let wanted = crate::ui::buttons_for(&table);
    let have = existing.iter().count();
    // 集合没变就不动（每帧重建会有闪烁，也会白白重算阴影）
    if have == wanted.len() && have > 0 {
        return;
    }
    for e in &existing {
        commands.entity(e).despawn();
    }
    if wanted.is_empty() {
        return;
    }
    let layout = chip_layout(wanted.len());
    for (chip, pos) in wanted.into_iter().zip(layout) {
        let action = chip.action;
        commands
            .spawn((
                Transform::from_translation(pos).with_rotation(chip_rotation()),
                Visibility::default(),
                Chip { action, base: pos },
            ))
            .with_children(|parent| {
                parent.spawn((
                    Mesh3d(assets.body.clone()),
                    MeshMaterial3d(assets.ivory.clone()),
                ));
                parent.spawn((
                    Mesh3d(assets.face.clone()),
                    MeshMaterial3d(assets.face_of(action)),
                    ChipFace,
                    // 牌面片正好贴在牌身正面上，稍微抬 0.1 mm 免得 z-fighting
                    Transform::from_xyz(0.0, 0.0, 0.0001),
                ));
            });
    }
}

/// 光标压在哪颗筹码上（屏幕坐标 → 世界射线 → 各筹码顶面的矩形）。
///
/// 筹码平躺在桌上、正方形、轴对齐，所以不需要 AABB 求交：射线打到顶面那个水平面，
/// 再看落点是不是在这颗棋子的正方形里。跟手牌拾取是同一套思路（自己算，不引 picking）。
fn pick_chip(
    cursor: Vec2,
    cameras: &Query<(&Camera, &GlobalTransform), Without<crate::boot::WarmProbeCamera>>,
    chips: &Query<&Chip>,
) -> Option<ButtonAction> {
    let half = chip_w() * 0.5;
    let mut best: Option<(f32, ButtonAction)> = None;
    for (camera, cam_tf) in cameras {
        let Ok(ray) = camera.viewport_to_world(cam_tf, cursor) else {
            continue;
        };
        for chip in chips {
            let top = chip.base.y + CHIP_T * 0.5;
            let Some(dist) =
                ray.intersect_plane(Vec3::new(0.0, top, 0.0), InfinitePlane3d::new(Vec3::Y))
            else {
                continue;
            };
            if dist < 0.0 {
                continue;
            }
            let p = ray.origin + ray.direction * dist;
            if (p.x - chip.base.x).abs() <= half
                && (p.z - chip.base.z).abs() <= half
                && best.is_none_or(|(d, _)| dist < d)
            {
                best = Some((dist, chip.action));
            }
        }
    }
    best.map(|(_, a)| a)
}

/// 悬停 + 点击。悬停抬 2.2 mm，按下沉 1.2 mm；松开时执行动作。
pub fn chip_interaction(
    mouse: Res<ButtonInput<MouseButton>>,
    windows: Query<&Window, With<PrimaryWindow>>,
    cameras: Query<(&Camera, &GlobalTransform), Without<crate::boot::WarmProbeCamera>>,
    chips: Query<&Chip>,
    mut visual: Query<(&Chip, &mut Transform)>,
    mut focus: ResMut<ChipFocus>,
    mut table: ResMut<crate::play::Table>,
) {
    let cursor = windows.single().ok().and_then(|w| w.cursor_position());
    let hovered = cursor.and_then(|c| pick_chip(c, &cameras, &chips));
    focus.hovered = hovered;

    let pressed = mouse.pressed(MouseButton::Left) && hovered.is_some();
    for (chip, mut tf) in &mut visual {
        let hovered_here = hovered == Some(chip.action);
        let dy = if hovered_here {
            if pressed {
                HOVER_LIFT - PRESS_SINK
            } else {
                HOVER_LIFT
            }
        } else {
            0.0
        };
        let want = chip.base + Vec3::Y * dy;
        if tf.translation != want {
            tf.translation = want;
        }
    }

    // 点下去就执行：动作是即时生效的（碰/杠/胡/过/继续都是"点了就算"）
    if mouse.just_pressed(MouseButton::Left)
        && let Some(action) = hovered
        && let Err(err) = crate::ui::resolve(&mut table, action)
    {
        warn!("筹码 {action:?} 失败：{err}");
    }
}
