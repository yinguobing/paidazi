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
/// 筹码的倾角：**平铺，0°**。
///
/// 用户两次否掉了"矫正"：不要贴图预拉伸，也不要倾斜 ——
/// "这个按钮就平铺，桌面上的其它牌不都是平铺嘛"。
/// 所以俯角带来的竖向压缩（cos55° ≈ 0.57）就**保留着**：
/// 它本来就是"一块平放在桌上的象牙牌"该有的样子，跟桌面上其他平铺的牌一致。
/// 字因此偏扁，但那是视角，不是变形。
pub const CHIP_TILT_DEG: f32 = 0.0;
pub const CHIP_T: f32 = 0.014;
/// 筹码之间的缝：比牌的缝（1.2 mm）宽得多，不然一排小方牌会连成一条。
pub const CHIP_GAP: f32 = 0.013;
/// 筹码**露出来**时中心到桌心的距离：桌心前方一点（z=0.18）。
///
/// 为什么不放在"手牌和牌墙之间"：装上牌墙之后那道缝只有 8 cm（牌墙 0.315、
/// 手牌 0.42，两边各 2.4 cm 厚），50 mm 的筹码塞进去会被牌墙挡掉大半（用户实测）。
/// 桌心那一圈才是长期空着的：方位字之外没有牌，牌河从 0.24 才开始往外码。
pub const CHIP_R_DEFAULT: f32 = 0.180;

/// 筹码**收起来**时的高度：整颗埋进台呢下面。
///
/// 台呢是一块不透明的平面，相机在上面看下来，桌面以下的东西全被挡住 ——
/// 所以"埋下去"是真的看不见，不是靠透明度或距离做的假隐藏。
/// 留 10 mm 余量，免得阴影/自发光从缝里漏出来。
pub fn chip_hidden_y() -> f32 {
    -CHIP_T * 0.5 - 0.010
}

/// 推出来/收回去的时长（秒）。`MJ3D_CHIP_SLIDE` 可调（截动效中间帧时放慢用）
pub fn chip_slide_secs() -> f32 {
    std::env::var("MJ3D_CHIP_SLIDE")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(0.18)
}
/// 升起来时越过台面多少（顶出一点点再落回）：0.8 mm 的"咔哒"感。
/// 不做大弧线 —— 用户看过横穿桌面的那版后说"动作不宜过大"。
const CHIP_POP: f32 = 0.0008;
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
pub fn chip_rotation() -> Quat {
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
        ButtonAction::MainMenu => Some("主菜单"),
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
    let sx = chip_w() / 0.026;
    let sy = chip_w() / 0.036;
    let sz = CHIP_T / 0.020;
    let body = meshes.add(crate::scene::scaled_mesh(body, Vec3::new(sx, sy, sz)));
    // 牌面**不用牌的 face_mesh**：那张网格的 UV 需要一个专门的仿射校正
    // （`scene::face_uv_transform`）才能铺满贴图；第一版忘了这一步，
    // 贴图只在 UV 的一小块里采样，字被横向压窄（用户一眼看出来"文字变形了"）。
    // 这里直接用一块正方形面片，UV 干净地铺满 0..1，不需要任何校正。
    // 面片铺满整个牌面（略小一点点），边缘正好落在倒角上 —— 铺到 90% 会露出
    // 一圈"贴纸边"，SSAO 还会在那 0.1 mm 的台阶上勾一条暗线。
    let label = chip_w() * 0.995;
    let face = meshes.add(Rectangle::new(label, label).mesh());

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
            (
                Vec3::new(x, y, chip_r()),
                Vec3::new(x, chip_hidden_y(), chip_r()),
            )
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
    gate: Res<crate::flow::BoardGate>,
    assets: Option<Res<ChipAssets>>,
    mut existing: Query<(Entity, &mut Chip)>,
) {
    let Some(assets) = assets else {
        return;
    };
    // **默认不生成**：动作按钮由桌心的机关（`mechanism.rs`）承担。
    // 这套"从桌下升起的小牌"留作对照，`MJ3D_CHIPS=1` 才启用。
    if std::env::var("MJ3D_CHIPS").is_err() || std::env::var("MJ3D_NO_CHIPS").is_ok() {
        for (e, _) in &existing {
            commands.entity(e).despawn();
        }
        return;
    }
    let wanted = crate::ui::buttons_for(&table, &gate);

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
                    // 贴在牌身正面（局部 +z = 世界 +y），抬 0.1 mm 免得 z-fighting
                    Transform::from_xyz(0.0, 0.0, CHIP_T * 0.5 + 0.00002),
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
        // 顶出来的一点点"咔哒"：sin(πp) 中间最高、两头为 0
        pos.y += (std::f32::consts::PI * chip.p).sin() * CHIP_POP;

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
pub fn ease_out(t: f32) -> f32 {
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
    mut next_state: ResMut<NextState<crate::AppState>>,
) {
    let cursor = windows.single().ok().and_then(|w| w.cursor_position());
    let hovered = cursor.and_then(|c| pick_chip(c, &cameras, &chips));
    focus.hovered = hovered;

    // 点下去就执行：动作是即时生效的（碰/杠/胡/过/继续都是"点了就算"）
    if mouse.just_pressed(MouseButton::Left)
        && let Some(action) = hovered
    {
        // 「回主菜单」是状态切换，不走 `resolve`（它只有 `&mut Table`）
        if action == crate::ui::ButtonAction::MainMenu {
            next_state.set(crate::AppState::Menu);
        } else if let Err(err) = crate::ui::resolve(&mut table, action) {
            warn!("筹码 {action:?} 失败：{err}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 收起状态必须**整颗**在台面以下（台呢是不透明平面，会把它们挡住）。
    #[test]
    fn 收起时整颗埋进桌面以下() {
        let layout = chip_layout(4);
        assert_eq!(layout.len(), 4);
        for (shown, hidden) in &layout {
            assert!((hidden.x - shown.x).abs() < 1e-6, "只做竖直运动，x 不变");
            assert!((hidden.z - shown.z).abs() < 1e-6, "只做竖直运动，z 不变");
            assert!(hidden.y < -CHIP_T, "收起来要整颗沉到台面以下");
            // 顶面也得在桌面以下，否则会露出一条边
            assert!(
                hidden.y + CHIP_T * 0.5 < 0.0,
                "顶面必须在台面（y=0）以下，否则会露边"
            );
        }
        // 露出时贴在台呢上（不能悬空）
        assert!((layout[0].0.y - CHIP_T * 0.5).abs() < 1e-3);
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

    /// 升起来的过程只沿 y 走，中途顶出一点点，两头贴住（不悬空、不留缝）。
    #[test]
    fn 升起时只走竖直方向() {
        let (shown, hidden) = chip_layout(1)[0];
        let at = |p: f32| {
            let mut pos = hidden.lerp(shown, ease_out(p));
            pos.y += (std::f32::consts::PI * p).sin() * CHIP_POP;
            pos
        };
        assert!((at(0.0).x - hidden.x).abs() < 1e-6);
        assert!((at(1.0).x - shown.x).abs() < 1e-6);
        assert!((at(0.5).z - shown.z).abs() < 1e-6, "全程 z 不变");
        // 中途比直线插值高一点（那 0.8 mm 的"咔哒"）
        assert!(at(0.5).y > hidden.y.lerp(shown.y, ease_out(0.5)));
        assert!((at(0.0).y - hidden.y).abs() < 1e-6);
        assert!((at(1.0).y - shown.y).abs() < 1e-5);
    }
}
