//! 三个 AI 座位上的私人物品：让"这张桌子"一眼能分出谁是谁。
//!
//! 只靠名字牌，三个对手看上去都差不多：手牌一样、牌背一样、名牌也是同一块深色
//! 底板。这里给每家送一组**自己的东西**，放在他家那一侧的桌角、牌墙和木沿之间
//! 那条空台呢上（一圈牌墙/手牌/副露都占不到那儿，理由见 `prop_origin`）：
//!
//! - 老炮（右家）：墨镜 + 车钥匙（出租车牌挂坠）
//! - 苏苏（对家）：奶茶 + 亮着的手机
//! - 陈老师（左家）：保温杯/搪瓷缸 + 老花镜 + 《古文观止》
//!
//! 不引入外部模型：全部用 Bevy 的基本体拼，字和图案由 `tools/gen-seat-props.py`
//! 烘成三张小贴图（`assets/textures/props/`）。第一版全是静态摆设，不跑每帧系统。

use bevy::prelude::*;
use std::f32::consts::PI;

use crate::scene::{TABLE_TOP_Y, seat_facing};
use crate::sideboard::TableDressing;

/// 物件组在座位本地坐标里的落点（米）。
///
/// 座位本地坐标：+x 是那家的右手边，+z 是朝桌外（`scene::seat_facing`）。
/// 选在**右手的桌角**、并且贴近木沿的那条带子上：
/// - 手牌最多 14 张时占到本地 x ≈ ±0.226；副露从 x = -0.40 开始往右排到约 +0.20；
/// - 选在 `x = +0.29`：手牌右边、自己副露右边、相邻那家副露（从 |x|≈0.354 起）
///   左边的夹缝里，沿桌边 12 cm 宽的一条带子；
/// - `z = 0.418` 贴着桌沿（内沿 0.45），离所有副露的径向带（最外 0.397）留了 21 mm。
///
/// 组的范围控制在 x ∈ [-0.063, +0.063]、z ∈ [-0.020, +0.020] 内（见各 `*_parts`
/// 与老炮那组的 1.1 倍缩放），落在台呢里、不压木沿，也不进副露/手牌区。
pub const PROP_ANCHOR: Vec2 = Vec2::new(0.29, 0.418);

/// 物件离台呢面抬 1 mm：跟台呢共面会 z-fight，也会在接触处漏一条底色。
const PROP_LIFT: f32 = 0.001;

/// 座位上的私人物品组（挂在父节点上，主菜单和侧托板一起收起）。
#[derive(Component)]
pub struct SeatProp(pub usize);

/// 某个座位那组物件在本地坐标里的沿边位置：
///
/// 苏苏和陈老师放在各自的右手边桌角；老炮放**靠玩家一侧**的左手边桌角 ——
/// 画面右边那家如果放在远角，会被自己那排手牌挡住（相机在玩家这侧斜着看，
/// 手牌在近处、物件在远处）。近端那个角离镜头更近，墨镜和钥匙看得清。
fn prop_along(seat: usize) -> f32 {
    if seat == 1 {
        -PROP_ANCHOR.x
    } else {
        PROP_ANCHOR.x
    }
}

/// 某个座位那组物件的父节点位置（世界坐标）。
pub fn prop_origin(seat: usize) -> Vec3 {
    seat_facing(seat) * Vec3::new(prop_along(seat), TABLE_TOP_Y + PROP_LIFT, PROP_ANCHOR.y)
}

/// 一组里的一个零件：网格 + 材质 + 组内位姿。
struct Part {
    mesh: Handle<Mesh>,
    material: Handle<StandardMaterial>,
    transform: Transform,
}

struct Parts<'a> {
    meshes: &'a mut Assets<Mesh>,
    list: Vec<Part>,
}

impl<'a> Parts<'a> {
    fn new(meshes: &'a mut Assets<Mesh>) -> Self {
        Self {
            meshes,
            list: Vec::new(),
        }
    }

    fn add(
        &mut self,
        mesh: impl Into<Mesh>,
        material: &Handle<StandardMaterial>,
        transform: Transform,
    ) {
        self.list.push(Part {
            mesh: self.meshes.add(mesh),
            material: material.clone(),
            transform,
        });
    }

    fn at(x: f32, y: f32, z: f32) -> Transform {
        Transform::from_xyz(x, y, z)
    }

    /// 圆柱：`y` 是底面的高度，中心自动抬半个高。
    fn cyl(
        &mut self,
        radius: f32,
        height: f32,
        x: f32,
        bottom: f32,
        z: f32,
        material: &Handle<StandardMaterial>,
    ) {
        self.add(
            Cylinder::new(radius, height).mesh(),
            material,
            Self::at(x, bottom + height / 2.0, z),
        );
    }

    fn cuboid(&mut self, size: Vec3, x: f32, y: f32, z: f32, material: &Handle<StandardMaterial>) {
        self.add(
            Cuboid::new(size.x, size.y, size.z),
            material,
            Self::at(x, y, z),
        );
    }
}

struct Mats {
    lens: Handle<StandardMaterial>,
    gold: Handle<StandardMaterial>,
    silver: Handle<StandardMaterial>,
    taxi_yellow: Handle<StandardMaterial>,
    taxi_tag: Handle<StandardMaterial>,
    cup_cream: Handle<StandardMaterial>,
    cup_sleeve: Handle<StandardMaterial>,
    lid_white: Handle<StandardMaterial>,
    straw: Handle<StandardMaterial>,
    phone_body: Handle<StandardMaterial>,
    phone_screen: Handle<StandardMaterial>,
    book_cloth: Handle<StandardMaterial>,
    book_pages: Handle<StandardMaterial>,
    book_cover: Handle<StandardMaterial>,
    glasses: Handle<StandardMaterial>,
    enamel_white: Handle<StandardMaterial>,
    enamel_blue: Handle<StandardMaterial>,
    tea: Handle<StandardMaterial>,
}

impl Mats {
    fn load(materials: &mut Assets<StandardMaterial>, asset_server: &AssetServer) -> Self {
        let prop = |name: &str| asset_server.load(format!("textures/props/{name}.png"));
        Self {
            // 墨镜：黑得发亮的镜片 + 细金框，桌面对比最强的一组
            lens: materials.add(StandardMaterial {
                base_color: Color::srgb(0.022, 0.026, 0.038),
                metallic: 0.1,
                perceptual_roughness: 0.12,
                clearcoat: 0.6,
                clearcoat_perceptual_roughness: 0.08,
                ..default()
            }),
            gold: materials.add(StandardMaterial {
                base_color: Color::srgb(0.78, 0.60, 0.30),
                metallic: 0.9,
                perceptual_roughness: 0.24,
                ..default()
            }),
            silver: materials.add(StandardMaterial {
                base_color: Color::srgb(0.72, 0.74, 0.78),
                metallic: 0.9,
                perceptual_roughness: 0.30,
                ..default()
            }),
            taxi_yellow: materials.add(StandardMaterial {
                base_color: Color::srgb(0.95, 0.72, 0.10),
                perceptual_roughness: 0.45,
                ..default()
            }),
            taxi_tag: materials.add(StandardMaterial {
                base_color_texture: Some(prop("taxi_tag")),
                unlit: true,
                ..default()
            }),
            // 奶茶：奶油色杯身 + 珊瑚色杯套 + 白盖 + 珊瑚吸管
            cup_cream: materials.add(StandardMaterial {
                base_color: Color::srgb(0.93, 0.82, 0.68),
                perceptual_roughness: 0.55,
                ..default()
            }),
            cup_sleeve: materials.add(StandardMaterial {
                base_color: Color::srgb(0.84, 0.39, 0.30),
                perceptual_roughness: 0.62,
                ..default()
            }),
            lid_white: materials.add(StandardMaterial {
                base_color: Color::srgb(0.94, 0.91, 0.84),
                perceptual_roughness: 0.40,
                ..default()
            }),
            straw: materials.add(StandardMaterial {
                base_color: Color::srgb(0.90, 0.52, 0.48),
                perceptual_roughness: 0.50,
                ..default()
            }),
            phone_body: materials.add(StandardMaterial {
                base_color: Color::srgb(0.055, 0.060, 0.075),
                metallic: 0.35,
                perceptual_roughness: 0.25,
                ..default()
            }),
            phone_screen: materials.add(StandardMaterial {
                base_color_texture: Some(prop("phone_screen")),
                unlit: true,
                ..default()
            }),
            // 旧书：深蓝布面 + 米色纸页
            book_cloth: materials.add(StandardMaterial {
                base_color: Color::srgb(0.11, 0.16, 0.26),
                perceptual_roughness: 0.78,
                ..default()
            }),
            book_pages: materials.add(StandardMaterial {
                base_color: Color::srgb(0.84, 0.80, 0.70),
                perceptual_roughness: 0.92,
                ..default()
            }),
            book_cover: materials.add(StandardMaterial {
                base_color_texture: Some(prop("book_cover")),
                perceptual_roughness: 0.80,
                ..default()
            }),
            glasses: materials.add(StandardMaterial {
                base_color: Color::srgb(0.32, 0.26, 0.18),
                metallic: 0.8,
                perceptual_roughness: 0.32,
                ..default()
            }),
            // 搪瓷缸：白底蓝口，茶汤一小圈
            enamel_white: materials.add(StandardMaterial {
                base_color: Color::srgb(0.90, 0.90, 0.86),
                perceptual_roughness: 0.32,
                clearcoat: 0.35,
                clearcoat_perceptual_roughness: 0.15,
                ..default()
            }),
            enamel_blue: materials.add(StandardMaterial {
                base_color: Color::srgb(0.09, 0.17, 0.34),
                perceptual_roughness: 0.32,
                clearcoat: 0.35,
                clearcoat_perceptual_roughness: 0.15,
                ..default()
            }),
            tea: materials.add(StandardMaterial {
                base_color: Color::srgb(0.30, 0.13, 0.045),
                perceptual_roughness: 0.16,
                clearcoat: 0.5,
                ..default()
            }),
        }
    }
}

/// 老炮（右家）：墨镜 + 车钥匙 + 出租车小挂坠。
fn laopao_parts(meshes: &mut Assets<Mesh>, m: &Mats) -> Vec<Part> {
    let mut p = Parts::new(meshes);

    // 墨镜：两片黑镜片，外圈一圈细金框，中间一根鼻梁
    for x in [-0.039, -0.005] {
        p.cyl(0.0135, 0.005, x, 0.0, 0.0, &m.lens);
        p.add(
            Torus::new(0.0130, 0.0165)
                .mesh()
                .minor_resolution(10)
                .major_resolution(24),
            &m.gold,
            Parts::at(x, 0.0027, 0.0),
        );
    }
    p.cuboid(
        Vec3::new(0.007, 0.0028, 0.003),
        -0.022,
        0.0038,
        0.0,
        &m.gold,
    );

    // 车钥匙：一个钥匙圈 + 插在圈里的钥匙杆
    p.add(
        Torus::new(0.006, 0.0095)
            .mesh()
            .minor_resolution(8)
            .major_resolution(20),
        &m.silver,
        Parts::at(0.029, 0.0020, 0.004),
    );
    p.cuboid(
        Vec3::new(0.025, 0.0026, 0.0065),
        0.044,
        0.0014,
        0.004,
        &m.silver,
    );
    p.cuboid(
        Vec3::new(0.004, 0.0026, 0.010),
        0.054,
        0.0014,
        0.004,
        &m.silver,
    );

    // 出租车牌挂坠：黄牌，正面贴「出租」小贴图
    p.cuboid(
        Vec3::new(0.019, 0.007, 0.012),
        0.041,
        0.0063,
        0.004,
        &m.taxi_yellow,
    );
    p.add(
        Plane3d::default().mesh().size(0.0175, 0.0095),
        &m.taxi_tag,
        Parts::at(0.041, 0.0099, 0.004),
    );

    p.list
}

/// 苏苏（对家）：奶茶杯 + 亮着的手机。
fn susu_parts(meshes: &mut Assets<Mesh>, m: &Mats) -> Vec<Part> {
    let mut p = Parts::new(meshes);

    // 奶茶：杯身 60 mm（再高吸管会顶到画面上沿），杯套一圈，白盖 + 半球盖面，珊瑚色吸管斜插
    p.cyl(0.020, 0.060, -0.030, 0.0, 0.0, &m.cup_cream);
    p.cyl(0.0206, 0.026, -0.030, 0.019, 0.0, &m.cup_sleeve);
    p.cyl(0.022, 0.006, -0.030, 0.060, 0.0, &m.lid_white);
    p.add(
        Sphere::new(0.019).mesh(),
        &m.lid_white,
        Parts::at(-0.030, 0.066, 0.0).with_scale(Vec3::new(1.0, 0.45, 1.0)),
    );
    p.add(
        Cylinder::new(0.0022, 0.034).mesh(),
        &m.straw,
        Parts::at(-0.032, 0.079, 0.0).with_rotation(Quat::from_rotation_z(0.20)),
    );

    // 手机：横放在奶茶右边，屏幕朝上、贴一张聊天界面的小图
    p.cuboid(
        Vec3::new(0.056, 0.006, 0.032),
        0.023,
        0.003,
        0.0,
        &m.phone_body,
    );
    p.add(
        Plane3d::default().mesh().size(0.050, 0.028),
        &m.phone_screen,
        Parts::at(0.023, 0.0062, 0.0),
    );

    p.list
}

/// 陈老师（左家）：搪瓷缸 + 老花镜 + 《古文观止》。
fn chen_parts(meshes: &mut Assets<Mesh>, m: &Mats) -> Vec<Part> {
    let mut p = Parts::new(meshes);
    let bx = -0.018;

    // 书：纸页夹在两层深蓝布面之间，左侧一道书脊
    p.cuboid(
        Vec3::new(0.058, 0.010, 0.036),
        bx,
        0.0075,
        0.0,
        &m.book_pages,
    );
    p.cuboid(
        Vec3::new(0.062, 0.0025, 0.040),
        bx,
        0.00125,
        0.0,
        &m.book_cloth,
    );
    p.cuboid(
        Vec3::new(0.062, 0.0025, 0.040),
        bx,
        0.01375,
        0.0,
        &m.book_cloth,
    );
    p.cuboid(
        Vec3::new(0.003, 0.011, 0.036),
        bx - 0.0295,
        0.0075,
        0.0,
        &m.book_cloth,
    );
    p.add(
        Plane3d::default().mesh().size(0.058, 0.036),
        &m.book_cover,
        Parts::at(bx, 0.01535, 0.0),
    );

    // 老花镜：压在书面上，两只细金属圈加一根鼻梁
    for x in [bx - 0.0125, bx + 0.0125] {
        p.add(
            Torus::new(0.0085, 0.0105)
                .mesh()
                .minor_resolution(8)
                .major_resolution(20),
            &m.glasses,
            Parts::at(x, 0.0166, 0.001),
        );
    }
    p.cuboid(
        Vec3::new(0.006, 0.002, 0.0022),
        bx,
        0.0166,
        0.001,
        &m.glasses,
    );

    // 搪瓷缸：白缸身、蓝口、茶汤面，右手边一个白把手
    let mx = 0.032;
    p.cyl(0.016, 0.055, mx, 0.0, 0.0, &m.enamel_white);
    p.cyl(0.0164, 0.004, mx, 0.053, 0.0, &m.enamel_blue);
    p.cyl(0.014, 0.0008, mx, 0.0568, 0.0, &m.tea);
    p.add(
        Torus::new(0.006, 0.009)
            .mesh()
            .minor_resolution(8)
            .major_resolution(20),
        &m.enamel_white,
        Parts::at(mx + 0.016 + 0.006, 0.031, 0.0).with_rotation(Quat::from_rotation_x(PI / 2.0)),
    );

    p.list
}

/// 搭三组摆设。由 `scene::setup_table_scene` 在桌子建好之后调用。
pub fn spawn(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    asset_server: &AssetServer,
) {
    let mats = Mats::load(materials, asset_server);
    for seat in 1..=3 {
        let parts = match seat {
            1 => laopao_parts(meshes, &mats),
            2 => susu_parts(meshes, &mats),
            _ => chen_parts(meshes, &mats),
        };
        // 老炮那组（墨镜、钥匙全是躺着的）在远角上被透视压得很小，整组放大 1.1 倍
        // 才在同一屏里和奶茶杯、旧书有相近的视觉分量。
        let scale = if seat == 1 { 1.1 } else { 1.0 };
        commands
            .spawn((
                SeatProp(seat),
                TableDressing,
                Transform::from_translation(prop_origin(seat))
                    .with_rotation(seat_facing(seat))
                    .with_scale(Vec3::splat(scale)),
                Visibility::Inherited,
            ))
            .with_children(|parent| {
                for part in parts {
                    parent.spawn((
                        Mesh3d(part.mesh),
                        MeshMaterial3d(part.material),
                        part.transform,
                    ));
                }
            });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::TABLE_SIZE;

    /// 三组物件都在台呢里、离桌沿留 1 mm、且在副露带之外（不能被牌盖住/压到牌）。
    #[test]
    fn 物件都在台呢的空角里() {
        // 牌墙/手牌/副露的本地坐标带（见 scene::meld_pose 与 hand_transform）：x ≤ 0.21，
        // 副露最外沿 z = 0.397。组中心在 x=0.37、z=0.425，外扩的边界自己算一遍。
        let half_x = 0.063; // 老炮那组放大 1.1 后的钥匙杆 / 陈老师把手最远
        let half_z = 0.020;
        for seat in 1..=3 {
            let at = prop_origin(seat);
            // 旋转后仍是"一个坐标靠角、一个坐标贴边"
            let near_rim = at.x.abs().max(at.z.abs());
            let along_edge = at.x.abs().min(at.z.abs());
            assert!(
                (near_rim - PROP_ANCHOR.y).abs() < 1e-4,
                "座位 {seat}: {at:?}"
            );
            assert!(
                (along_edge - PROP_ANCHOR.x).abs() < 1e-4,
                "座位 {seat}: {at:?}"
            );
            assert!(
                near_rim + half_z <= TABLE_SIZE / 2.0,
                "座位 {seat} 的物件压到木沿了：{} + {half_z}",
                near_rim
            );
            assert!(
                along_edge + half_x <= TABLE_SIZE / 2.0,
                "座位 {seat} 超出桌角"
            );
            assert!(along_edge - half_x > 0.226, "座位 {seat} 伸到手牌区了");
            assert!(near_rim - half_z > 0.397, "座位 {seat} 压到副露带了");
        }
    }
}
