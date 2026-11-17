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
/// 筹码**露出来**时中心到桌心的距离。实测：z=0.30 时整颗都在手牌上沿（y=1205）之上，
/// z=0.34 就会被自己那排手牌吃掉。
pub const CHIP_R_DEFAULT: f32 = 0.300;

/// 筹码**收起来**时的位置：藏在自己手牌的后面（z 更大 = 离相机更近 =
/// 屏幕上更低 = 被手牌那一排挡住）。这颗棋子是真的存在，只是被牌挡住看不见。
pub const CHIP_HIDDEN_R: f32 = 0.400;

/// 推出来/收回去的时长（秒）。`MJ3D_CHIP_SLIDE` 可调（截动效中间帧时放慢用）
pub fn chip_slide_secs() -> f32 {
    std::env::var("MJ3D_CHIP_SLIDE")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(0.18)
}
/// 推出来时抬多高（像被手指推上台面，不是滑轨平移）
const CHIP_HOP: f32 = 0.0030;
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

/// 一颗筹码。
///
/// `p` 是"露出来多少"：0 = 完全收在手牌后面，1 = 完全在台面上。
/// 位置 = lerp(hidden, shown, ease(p))，再叠一个抛物线小跳；悬停/按压在动画位置
/// 之上再加偏移，两者不打架。
#[derive(Component)]
pub struct Chip {
    pub action: ButtonAction,
    pub shown: Vec3,
    pub hidden: Vec3,
    pub p: f32,
    /// 目标是 1（要露出来）还是 0（该收回去）
    pub target: f32,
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
pub fn chip_layout(n: usize) -> Vec<(Vec3, Vec3)> {
    let pitch = chip_w() + CHIP_GAP;
    let total = (n as f32 - 1.0).max(0.0) * pitch;
    // 倾斜之后筹码下半截会扎进台呢，按倾角把中心抬起来：半高 × sin(倾角)
    let tilt = CHIP_TILT_DEG.to_radians();
    let y = chip_w() * 0.5 * tilt.sin() * 0.55 + CHIP_T * 0.5;
    (0..n)
        .map(|i| {
            let x = -total * 0.5 + i as f32 * pitch;
            (Vec3::new(x, y, chip_r()), Vec3::new(x, y, CHIP_HIDDEN_R))
        })
        .collect()
}

/// 动作集合一变就调整筹码：要的推出来，不要的收回去，收完才销毁。
///
/// 为什么不再"集合一变就全删重建"：那样出现就是"啪"地跳出来，没有过渡，
/// 而且用户看不见筹码是**从哪来的**。现在它们从手牌后面推出来。
pub fn sync_chips(
    mut commands: Commands,
    table: Res<crate::play::Table>,
    assets: Option<Res<ChipAssets>>,
    mut existing: Query<(Entity, &mut Chip)>,
) {
    let Some(assets) = assets else {
        return;
    };
    if std::env::var("MJ3D_NO_CHIPS").is_ok() {
        for (e, _) in &existing {
            commands.entity(e).despawn();
        }
        return;
    }
    let wanted = crate::ui::buttons_for(&table);

    // 已有的先按"还想不想要"分：留着的 target = 1
    let mut keep: Vec<ButtonAction> = Vec::new();
    for (_, mut chip) in &mut existing {
        let want = wanted.iter().any(|b| b.action == chip.action);
        chip.target = if want { 1.0 } else { 0.0 };
        if want {
            keep.push(chip.action);
        }
    }

    // 缺的补上：一出现就站在"收起"位，然后靠动画推出来
    let layout = chip_layout(wanted.len());
    for (chip, (shown, hidden)) in wanted.iter().zip(layout) {
        if keep.contains(&chip.action) {
            continue;
        }
        let action = chip.action;
        commands
            .spawn((
                Transform::from_translation(hidden).with_rotation(chip_rotation()),
                Visibility::default(),
                Chip {
                    action,
                    shown,
                    hidden,
                    p: 0.0,
                    target: 1.0,
                },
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
                    Transform::from_xyz(0.0, 0.0, 0.0001),
                ));
            });
    }
}

/// 推进抽屉动画：`p` 朝 `target` 走，位置在"收起位"和"台面位"之间插值，
/// 再叠一个抛物线小跳。收完（p=0 且 target=0）才销毁。
pub fn animate_chips(
    time: Res<Time>,
    focus: Res<ChipFocus>,
    mouse: Res<ButtonInput<MouseButton>>,
    mut commands: Commands,
    mut chips: Query<(Entity, &mut Chip, &mut Transform)>,
) {
    let step = time.delta_secs() / chip_slide_secs().max(1e-3);
    for (entity, mut chip, mut tf) in &mut chips {
        // 露出来和收回去都用同一条缓动：先快后慢
        if (chip.p - chip.target).abs() > 1e-4 {
            let d = (chip.target - chip.p).clamp(-step, step);
            chip.p += d;
        } else {
            chip.p = chip.target;
        }
        if chip.p <= 0.001 && chip.target <= 0.001 {
            commands.entity(entity).despawn();
            continue;
        }
        let e = ease_out(chip.p);
        let mut pos = chip.hidden.lerp(chip.shown, e);
        // 推出来时有一个小跳：sin(πp) 在中间最高，两头为 0
        pos.y += (std::f32::consts::PI * chip.p).sin() * CHIP_HOP;

        // 悬停/按压：只有完全露出来之后才响应，免得滑到一半被"点"到
        if chip.p > 0.95 && focus.hovered == Some(chip.action) {
            pos.y += if mouse.pressed(MouseButton::Left) {
                HOVER_LIFT - PRESS_SINK
            } else {
                HOVER_LIFT
            };
        }
        if tf.translation != pos {
            tf.translation = pos;
        }
    }
}

/// 缓出：t^0.65（起步快、收尾慢），像被手指推过去
fn ease_out(t: f32) -> f32 {
    t.clamp(0.0, 1.0).powf(0.65)
}

/// 光标压在哪颗筹码上（屏幕坐标 → 世界射线 → 各筹码顶面的矩形）。
///
/// 筹码平躺在桌上、正方形、轴对齐，所以不需要 AABB 求交：射线打到顶面那个水平面，
/// 再看落点是不是在这颗棋子的正方形里。跟手牌拾取是同一套思路（自己算，不引 picking）。
fn pick_chip(
    cursor: Vec2,
    cameras: &Query<(&Camera, &GlobalTransform), Without<crate::boot::WarmProbeCamera>>,
    chips: &Query<(&Chip, &Transform)>,
) -> Option<ButtonAction> {
    let half = chip_w() * 0.5;
    let mut best: Option<(f32, ButtonAction)> = None;
    for (camera, cam_tf) in cameras {
        let Ok(ray) = camera.viewport_to_world(cam_tf, cursor) else {
            continue;
        };
        for (chip, tf) in chips {
            // 还在滑进来的不算：否则会出现"碰"从手牌后面滑出的半路上被点中
            if chip.p < 0.95 {
                continue;
            }
            let top = tf.translation.y + CHIP_T * 0.5;
            let Some(dist) =
                ray.intersect_plane(Vec3::new(0.0, top, 0.0), InfinitePlane3d::new(Vec3::Y))
            else {
                continue;
            };
            if dist < 0.0 {
                continue;
            }
            let p = ray.origin + ray.direction * dist;
            if (p.x - tf.translation.x).abs() <= half
                && (p.z - tf.translation.z).abs() <= half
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
    chips: Query<(&Chip, &Transform)>,
    mut focus: ResMut<ChipFocus>,
    mut table: ResMut<crate::play::Table>,
) {
    let cursor = windows.single().ok().and_then(|w| w.cursor_position());
    let hovered = cursor.and_then(|c| pick_chip(c, &cameras, &chips));
    focus.hovered = hovered;

    // 点下去就执行：动作是即时生效的（碰/杠/胡/过/继续都是"点了就算"）
    if mouse.just_pressed(MouseButton::Left)
        && let Some(action) = hovered
        && let Err(err) = crate::ui::resolve(&mut table, action)
    {
        warn!("筹码 {action:?} 失败：{err}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 筹码必须藏得比"露出来"更靠近玩家 —— 那一侧屏幕上被自己手牌挡着。
    #[test]
    fn 收起时藏到手牌后面() {
        let layout = chip_layout(4);
        assert_eq!(layout.len(), 4);
        for (shown, hidden) in &layout {
            assert!(hidden.z > shown.z, "收起位要比露出位更靠玩家");
            assert!(
                hidden.z > 0.36,
                "得藏进手牌那一排后面（实测 0.40 完全看不见）"
            );
            assert!((shown.x - hidden.x).abs() < 1e-6, "来回只沿 z 轴，x 不变");
        }
        // 左右对称
        assert!((layout[0].0.x + layout[3].0.x).abs() < 1e-6);
    }

    #[test]
    fn 缓动单调且两端对齐() {
        assert!((ease_out(0.0)).abs() < 1e-6);
        assert!((ease_out(1.0) - 1.0).abs() < 1e-6);
        let mut last = -1.0;
        for i in 0..=20 {
            let v = ease_out(i as f32 / 20.0);
            assert!(v >= last, "缓动必须单调");
            last = v;
        }
        // 前段快、后段慢：一半时间走的路程要超过一半
        assert!(ease_out(0.5) > 0.5);
    }

    #[test]
    fn 推出来时中间会抬一下() {
        let (shown, hidden) = chip_layout(1)[0];
        let y_at = |p: f32| {
            let mut pos = hidden.lerp(shown, ease_out(p));
            pos.y += (std::f32::consts::PI * p).sin() * CHIP_HOP;
            pos.y
        };
        let straight = hidden.y.lerp(shown.y, ease_out(0.5));
        assert!(
            y_at(0.5) > straight,
            "中途要比直线插值高一点，才像被推上台面"
        );
        // 两头不能悬空
        assert!((y_at(0.0) - hidden.y).abs() < 1e-6);
        assert!((y_at(1.0) - shown.y).abs() < 1e-5);
    }
}
