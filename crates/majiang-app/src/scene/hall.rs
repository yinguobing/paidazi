//! 四壁：把牌桌摆进一间四面都是壁画的殿里。
//!
//! 为什么这么简单
//! --------------
//! 一开始想做成"院子"：院墙、墙帽、门楼、屋脊、灯笼。做了一版就发现掉进陷阱了 ——
//! 一个经得起推敲的环境，工作量不比桌面小（用户 2026-11-30 的原话：我们掉进了
//! 环境陷阱）。这一版的要求只有一条：**不空**。
//!
//! 于是选了个便宜又有理由的办法：四面墙都挂壁画。壁画是`永乐宫《朝元图》`的几个
//! 分段（公有领域，见 `assets/NOTICE.md`），一面墙一段 —— 不重复，也就不会露出
//! "同一张图铺两遍"的破绽。默认机位下它们只是远处的暗背景；宣传片的低机位和
//! 拉升镜头经过时，画面里有东西接住。
//!
//! 为什么不做天花板
//! ----------------
//! `docs/SHOOTING.md` 最后一条镜头是从桌上拉出去。有天花板就只能穿模。
//! 没有天花板，抬头看见的是夜空和月亮 —— 当作"殿前"，不细究。
//!
//! 为什么墙面是 10×3.75 m
//! ------------------
//! 壁画贴图是 2048×766（比例 2.67），墙面比例照着它定（10 / 3.75 = 2.67），1:1 铺一次，
//! 不拉伸也不重复 —— 这是唯一不需要做 UV 拼缝的尺寸。

use bevy::camera::visibility::RenderLayers;
use bevy::light::NotShadowCaster;
use bevy::math::{Affine2, Mat3};
use bevy::prelude::*;

use crate::scene::FLOOR_Y;

/// 墙面离场地中心多远。第一版给了 8 m，壁画把整个背景吃满，像坐在画里打牌；
/// 退到 10 m，它才退回「背景」的位置。
const HALL_HALF: f32 = 5.0;
/// 墙高。**不超过 3 m**：宣传片要从桌上飞出去（见模块注释）。
const WALL_H: f32 = 3.75;
/// 墙板厚度（只是给墙角一点实心感，视觉上几乎看不见）
const WALL_T: f32 = 0.30;
/// 一面墙的壁画贴图（按顺序：东、南、西、北）
const WALLS: [&str; 4] = [
    "textures/mural_wall1.jpg",
    "textures/mural_wall2.jpg",
    "textures/mural_wall3.jpg",
    "textures/mural_wall4.jpg",
];

/// 一面墙的朝向：法线朝屋里，而且**画是立着的**（纹理的"上"就是世界 +Y）。
///
/// 以前用 `Quat::from_rotation_arc(Vec3::Y, normal)` —— 它只保证**法线**对，
/// 画在墙面里的朝向是"最短弧顺手给的"，四面各转各的。实测（2026-12-01 四个
/// 机位各拍一张）：北墙正、西墙正、东墙横躺 90°、南墙倒立 180°。
///
/// `Plane3d` 的约定：局部 +Y 是法线，纹理的"上"是局部 −Z（从北墙那面已知是
/// 正的推出来）。所以约束就两条：局部 Y → `normal`，局部 −Z → 世界 +Y。
/// 剩下那一根轴由叉乘定，旋转矩阵就是右手系（不会镜像）。
fn wall_rot(normal: Vec3) -> Quat {
    // 局部 +Z 要落到"世界向下"，局部 −Z 才是"上"
    let z = Vec3::NEG_Y;
    let x = normal.cross(z);
    Quat::from_mat3(&Mat3::from_cols(x, normal, z))
}

/// 搭四面壁画墙 + 檐枋 + 踢脚 + 几盏灯。
pub fn spawn(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    asset_server: &AssetServer,
) {
    // 木料：檐枋、踢脚、角柱共用一套。压得比桌面深 —— 它们是背景。
    let wood = materials.add(StandardMaterial {
        base_color: Color::srgb(0.16, 0.10, 0.07),
        perceptual_roughness: 0.62,
        ..default()
    });
    // 墙板背衬：壁画背后的实心板，只在墙外看得到（正常机位看不见），
    // 主要是别让人不小心从背后看穿。
    let backer = materials.add(StandardMaterial {
        base_color: Color::srgb(0.05, 0.045, 0.04),
        perceptual_roughness: 0.9,
        ..default()
    });

    let w = HALL_HALF * 2.0;
    // 四面：(法线朝内的方向, 中心位置)
    let sides: [(Vec3, Vec3); 4] = [
        (Vec3::NEG_Z, Vec3::new(0.0, 0.0, HALL_HALF)),
        (Vec3::Z, Vec3::new(0.0, 0.0, -HALL_HALF)),
        (Vec3::NEG_X, Vec3::new(HALL_HALF, 0.0, 0.0)),
        (Vec3::X, Vec3::new(-HALL_HALF, 0.0, 0.0)),
    ];

    for (i, (normal, at)) in sides.iter().enumerate() {
        // 壁画面片：法线朝内，而且**画立着**（见 `wall_rot`）
        let rot = wall_rot(*normal);
        commands.spawn((
            Mesh3d(meshes.add(Plane3d::default().mesh().size(w, WALL_H))),
            MeshMaterial3d(materials.add(StandardMaterial {
                base_color_texture: Some(asset_server.load(WALLS[i])),
                // 夜里壁画不该是展厅的亮度。压一档，颜色偏暖一点点。
                base_color: Color::srgb(0.62, 0.60, 0.57),
                perceptual_roughness: 0.92,
                reflectance: 0.06,
                ..default()
            })),
            Transform::from_xyz(at.x, FLOOR_Y + WALL_H / 2.0, at.z).with_rotation(rot),
            RenderLayers::layer(0),
            NotShadowCaster,
        ));
        // 墙板：紧贴在壁画背后，给墙角一点厚度
        let body = if normal.x.abs() > 0.5 {
            Vec3::new(WALL_T, WALL_H, w)
        } else {
            Vec3::new(w, WALL_H, WALL_T)
        };
        commands.spawn((
            Mesh3d(meshes.add(Cuboid::new(body.x, body.y, body.z))),
            MeshMaterial3d(backer.clone()),
            Transform::from_xyz(
                at.x - normal.x * (WALL_T / 2.0 + 0.004),
                FLOOR_Y + WALL_H / 2.0,
                at.z - normal.z * (WALL_T / 2.0 + 0.004),
            ),
            RenderLayers::layer(0),
            NotShadowCaster,
        ));
        // 檐枋（墙顶压一道横木）和踢脚（墙脚压一道），一块木头把"壁画"框住，
        // 不然壁画上边直接切在天上，像一张贴纸浮在空间里
        for (y, h, depth) in [
            (FLOOR_Y + WALL_H - 0.09, 0.18, 0.10),
            (FLOOR_Y + 0.07, 0.14, 0.06),
        ] {
            let size = if normal.x.abs() > 0.5 {
                Vec3::new(depth, h, w)
            } else {
                Vec3::new(w, h, depth)
            };
            commands.spawn((
                Mesh3d(meshes.add(Cuboid::new(size.x, size.y, size.z))),
                MeshMaterial3d(wood.clone()),
                Transform::from_xyz(
                    at.x + normal.x * (depth / 2.0 - 0.02),
                    y,
                    at.z + normal.z * (depth / 2.0 - 0.02),
                ),
                RenderLayers::layer(0),
                NotShadowCaster,
            ));
        }
    }

    // 四根角柱：把两面壁画的接缝压住
    for (sx, sz) in [(-1.0f32, -1.0), (-1.0, 1.0), (1.0, -1.0), (1.0, 1.0)] {
        commands.spawn((
            Mesh3d(meshes.add(Cuboid::new(0.26, WALL_H, 0.26))),
            MeshMaterial3d(wood.clone()),
            Transform::from_xyz(sx * HALL_HALF, FLOOR_Y + WALL_H / 2.0, sz * HALL_HALF),
            RenderLayers::layer(0),
            NotShadowCaster,
        ));
    }

    // 月光：一盏冷色平行光，从右后上方打过来，只照被它迎着的西墙和南墙。
    //
    // **默认关**（用户 2026-12-01："关掉殿内月光即可"）。
    // 它没开阴影，所以除了墙，还在台呢上叠了一层冷分量（约 780 lux，吊灯在桌面
    // 约 8000 lux）—— 画面整体带一层冷底，跟"一盏暖灯罩着桌子"的调子不合。
    // `MJ3D_HALL_MOON=<倍率>` 要冷边光的时候再开（1 = 原来的 900 lux）。
    // 关掉以后西墙/南墙只剩四盏暖壁灯，本来"让墙有朝向"的活儿也还给它们。
    let moon = 900.0 * super::env_f32("MJ3D_HALL_MOON", 0.0);
    if moon > 0.0 {
        commands.spawn((
            DirectionalLight {
                color: Color::srgb(0.58, 0.68, 1.0),
                illuminance: moon,
                shadow_maps_enabled: false,
                ..default()
            },
            Transform::from_xyz(2.5, 7.0, -3.0).looking_at(Vec3::ZERO, Vec3::Y),
            RenderLayers::layer(0),
        ));
    }

    // 四壁各一盏壁灯：贴着壁画上沿，暖光。壁画不吃光就是一团黑。
    //
    // `MJ3D_HALL_LAMP`：倍率（月光关掉之后，墙面就靠这几盏了）。
    let lamp = 4200.0 * super::env_f32("MJ3D_HALL_LAMP", 1.0);
    let inner = HALL_HALF - 0.22;
    for (x, z) in [(-inner, 0.0), (inner, 0.0), (0.0, -inner), (0.0, inner)] {
        commands.spawn((
            PointLight {
                color: Color::srgb(1.0, 0.76, 0.5),
                intensity: lamp,
                range: 7.5,
                shadow_maps_enabled: false,
                ..default()
            },
            Transform::from_xyz(x * 0.82, FLOOR_Y + WALL_H - 0.7, z * 0.82),
            RenderLayers::layer(0),
        ));
    }

    // 桌上方原有那盏灯之外，再给两面墙一点"洗墙"的暖光就够了；
    // 灯罩本身用不着画 —— 这一版要的是"不空"，不是"可信"（见模块注释）。
    let _ = Affine2::IDENTITY;
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 四面墙：法线朝里、画立着（局部 −Z 落到世界 +Y）、而且不镜像。
    ///
    /// 这条盯的是"墙只保证了法线"那个坑：以前四面各转各的 ——
    /// 北/西正、东横躺 90°、南倒立 180°（2026-12-01 四个机位各拍一张看出来的）。
    #[test]
    fn 四面墙的壁画画正() {
        for n in [Vec3::NEG_Z, Vec3::Z, Vec3::NEG_X, Vec3::X] {
            let r = wall_rot(n);
            assert!(
                (r * Vec3::Y - n).length() < 1e-5,
                "法线没朝屋里：{n:?} → {:?}",
                r * Vec3::Y
            );
            assert!(
                (r * Vec3::NEG_Z - Vec3::Y).length() < 1e-5,
                "画没立着：局部 −Z 落到了 {:?}（{n:?}）",
                r * Vec3::NEG_Z
            );
            // 右手系 = 不镜像
            let x = r * Vec3::X;
            let y = r * Vec3::Y;
            let z = r * Vec3::Z;
            assert!((x.cross(y) - z).length() < 1e-5, "是镜像：{n:?}");
        }
        // 北墙原本就是正的：新算式必须跟它一模一样（回归会在这条上炸）
        let old = Quat::from_rotation_arc(Vec3::Y, Vec3::Z);
        let new = wall_rot(Vec3::Z);
        for v in [Vec3::X, Vec3::Y, Vec3::Z, Vec3::NEG_Z] {
            assert!(
                ((new * v) - (old * v)).length() < 1e-5,
                "北墙被改歪了：{v:?}"
            );
        }
    }
}
