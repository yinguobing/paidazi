//! 场景：桌子、牌、牌墙、灯、相机。
//!
//! 尺寸全部来自 `docs/PLAN.md` §3，写死在这里 —— 不写死就会每一版都"看着差不多"。
//! 1 Bevy 单位 = 1 米，所以 900 mm 的桌子是 0.9。
//!
//! 牌的本地方向约定：x = 宽 26 mm，y = 高 36 mm，z = 厚 20 mm，牌面朝 +z。
//! 立起来面向玩家 = 不转；躺下朝上 = 绕 x 轴转 -90°；背朝上 = 绕 x 轴转 +90°。

use bevy::asset::RenderAssetUsages;
use bevy::camera::ScalingMode;
use bevy::camera::visibility::RenderLayers;
use bevy::core_pipeline::tonemapping::Tonemapping;
use bevy::image::ImageSampler;
use bevy::light::NotShadowCaster;
use bevy::math::{Affine2, Mat2};
use bevy::pbr::{ContactShadows, ScreenSpaceAmbientOcclusion};
use bevy::prelude::*;
use bevy::render::render_resource::Face;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use bevy::window::PrimaryWindow;

use crate::tuning::tuning;
use std::f32::consts::PI;

use majiang_core::tile::Tile;

use crate::asset_root;

// --- 尺寸（PLAN §3） ---------------------------------------------------

/// 台面高度：场景里把桌面放在 y = 0，地板在 -0.72，省得给全世界加偏移。
pub const TABLE_TOP_Y: f32 = 0.0;
pub const TABLE_SIZE: f32 = 0.9;
/// 色温 → sRGB（黑体近似，Tanner Helland 的常用拟合）。
///
/// 场景主光、手牌层灯、以及手牌面的 unlit 提亮**共用这一个值**，三层色温才可能
/// 真的一致 —— 之前手牌是 5000K、场景主光是 4400K，手牌一眼就看得出"没被这盏灯照到"。
fn key_color() -> Color {
    kelvin_color(env_f32("MJ3D_KELVIN", 6000.0))
}

/// 任意色温 → sRGB。主光用自己的色温，桌上那盏吊灯用另一个（默认更暖）。
fn kelvin_color(kelvin: f32) -> Color {
    let t = kelvin / 100.0;
    let r = if t <= 66.0 {
        255.0
    } else {
        329.698_73 * (t - 60.0).powf(-0.133_204_76)
    };
    let g = if t <= 66.0 {
        99.470_8 * t.ln() - 161.119_57
    } else {
        288.122_16 * (t - 60.0).powf(-0.075_514_85)
    };
    let b = if t >= 66.0 {
        255.0
    } else if t <= 19.0 {
        0.0
    } else {
        138.517_73 * (t - 10.0).ln() - 305.044_8
    };
    Color::srgb(
        (r / 255.0).clamp(0.0, 1.0),
        (g / 255.0).clamp(0.0, 1.0),
        (b / 255.0).clamp(0.0, 1.0),
    )
}

/// 木纹贴图一张铺多少米（世界尺度 UV 用）
const WOOD_TILE: f32 = 0.35;

/// 牌面图案相对牌面的缩放：>1 表示图案缩小、四周留出象牙边（约 6% 一圈）
const FACE_INSET: f32 = 1.06;

/// 台呢贴图的铺分倍数：一张 1k 绒布铺满 0.9 m 太糊，铺 4×4 才看得见纤维
pub const FELT_UV_SCALE: f32 = 4.0;

/// 台呢这一帧实际铺几分。
///
/// 机关板（`mechanism::felt_uv`）和桌面材质都读这个 —— 以前一边读环境变量、
/// 一边读常量，`MJ3D_FELT_UV` 一调，机关的正面就跟台呢对不上了。
pub fn felt_uv_scale() -> f32 {
    env_f32("MJ3D_FELT_UV", FELT_UV_SCALE)
}
/// 牌的物理放大系数。
///
/// 真牌是 26 × 36 × 20 mm，但在"半个身子俯视整张桌子"的视角下，牌在屏幕上只有
/// 4% 宽 —— 小屏根本看不清。整组牌（含牌与牌之间的间距）等比放大 1.2 倍到
/// 31 × 43 × 24 mm，桌子尺寸和相机都不动。
///
/// 上限不是随手定的：牌墙四边角角相接，需要
/// `17 墩的半长 + 半张牌长 ≤ WALL_RING`，1.2 倍时是 285.6 + 21.6 = 307 mm ≤ 315 mm。
/// 再大就得把牌墙往外挪，会顶到自家手牌。
pub const TILE_SCALE: f32 = 1.2;
/// 牌：26 × 36 × 20 mm × TILE_SCALE
pub const TILE_W: f32 = 0.026 * TILE_SCALE;
pub const TILE_H: f32 = 0.036 * TILE_SCALE;
pub const TILE_T: f32 = 0.020 * TILE_SCALE;
/// 手牌后倾 8°
pub const HAND_TILT_DEG: f32 = 8.0;
/// 牌与牌之间的缝：真牌搓起来 1 mm 上下，桌上摆开大概就这个量。
/// 缝按**绝对值**给，不按比例 —— 牌放大以后缝跟着放大，看着就散了。
pub const TILE_GAP: f32 = 0.0012;
/// 立牌（手牌、副露）的步距：牌宽 + 一条缝
pub const TILE_PITCH: f32 = TILE_W + TILE_GAP;
/// 弃牌一行的列距：弃牌比手牌再松一点点，方便数
const DISCARD_PITCH: f32 = TILE_W + 0.002;
/// 弃牌换一行的进深
const DISCARD_ROW: f32 = TILE_H + 0.002;
/// 副露的格距
const MELD_PITCH: f32 = TILE_W + TILE_GAP;
/// 手牌离桌沿的距离
pub const HAND_INSET: f32 = 0.03;
/// 牌墙中心线离桌心的距离。欢乐麻将的码法：牌墙是**紧贴手牌前方**的一圈长墙，
/// 弃牌在牌墙内侧（靠桌心），中心留一小块空。
/// 调小 = 牌墙更靠外、离手牌更近，中间留出更大的牌河区。
/// 注意：不能超过"手牌到桌沿 30 mm + 副露带"，否则墙会压到手牌。
pub const WALL_RING: f32 = 0.315;
/// 满墙（136 张 = 每边 17 墩）时，一侧墙的半长。牌被取走后每边从同一头开始变短。
///
/// 四角**不**追求相接：牌之间按统一的 `TILE_GAP` 贴紧以后，墙总长比锁定的这一环短，
/// 角上自然会空出一截。牌墙贴紧比角上严丝合缝更像真牌。
pub const WALL_HALF_SIDE: f32 = 17.0 * TILE_PITCH / 2.0;
/// 地板高度（台面在 720 mm 高处）
pub const FLOOR_Y: f32 = -0.72;

/// 桌下那块地毯：4.0 × 3.0 m（跟素材的 4:3 同比例，图案不会被拉扁）、11 mm 厚。
///
/// 尺寸和位置是照相机算的。默认相机在 (0, 1.03, 0.77)、俯角 55°、水平视野 58°，
/// 画面**上沿**那条射线打到地面（y = −0.72）的 z：
///
/// - 16:9 窗口：z ≈ −1.50 m
/// - 16:10 窗口：z ≈ −1.60 m
/// - 4:3 窗口：z ≈ −1.99 m（垂直视野更大，看到的地面更远）
///
/// 3.6 m 深居中时远边只有 −1.35 m，头顶会露一条青砖；现在是 3.0 m 深、中心往远侧
/// 挪 0.25 m → 远边 −1.75 m、近边 +1.25 m，16:9/16:10 都盖得住。
/// **4:3 的窗口还会露几厘米** —— 用户看过 3.0 和 3.6 两版，选了 3.0（"m13-rug40
/// 那个就挺好"），所以留在这个尺寸；要再保险就把 `RUG_SIZE` 加深。
pub const RUG_SIZE: Vec2 = Vec2::new(4.0, 3.0);
/// 地毯中心往远侧（−Z）挪多少。
pub const RUG_CENTER_Z: f32 = -0.25;
pub const RUG_THICK: f32 = 0.011;

/// 从环境变量读一个 f32，读不到就用默认值。
fn env_f32(key: &str, default: f32) -> f32 {
    std::env::var(key)
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(default)
}

/// 牌面图文件名，按**引擎牌 id 顺序**排，不是按素材文件名排。
///
/// 素材是立直麻将的命名（东南西北**白发中**），引擎是 `27=东 … 31=中 32=发 33=白`，
/// 所以 31/33 两个位置跟文件名是反的 —— 这一行就是那张对照表，改之前先看
/// `docs/ASSETS.md` 和 `assets/faces/png/`。
pub const FACE_FILES: [&str; 34] = [
    "00-Man1.png",
    "01-Man2.png",
    "02-Man3.png",
    "03-Man4.png",
    "04-Man5.png",
    "05-Man6.png",
    "06-Man7.png",
    "07-Man8.png",
    "08-Man9.png",
    "09-Pin1.png",
    "10-Pin2.png",
    "11-Pin3.png",
    "12-Pin4.png",
    "13-Pin5.png",
    "14-Pin6.png",
    "15-Pin7.png",
    "16-Pin8.png",
    "17-Pin9.png",
    "18-Sou1.png",
    "19-Sou2.png",
    "20-Sou3.png",
    "21-Sou4.png",
    "22-Sou5.png",
    "23-Sou6.png",
    "24-Sou7.png",
    "25-Sou8.png",
    "26-Sou9.png",
    "27-Ton.png",
    "28-Nan.png",
    "29-Shaa.png",
    "30-Pei.png",
    "33-Chun.png",  // 中
    "32-Hatsu.png", // 发
    "31-Haku.png",  // 白
];

/// 把牌身网格沿 z 切成前后两段（真实麻将牌是两层：前面象牙、后面深绿）。
///
/// 牌身网格只有侧身（正/背面是独立网格），这里用 Sutherland–Hodgman 把每个三角形
/// 裁到切平面两侧，跨平面的三角形两边各留一份 —— 接缝严丝合缝，不会漏光。
fn split_body_z(mesh: &Mesh, cut: f32) -> (Mesh, Mesh) {
    use bevy::mesh::VertexAttributeValues;

    #[derive(Clone, Copy)]
    struct Vert {
        p: [f32; 3],
        uv: [f32; 2],
        n: [f32; 3],
    }
    let mix = |a: Vert, b: Vert, t: f32| Vert {
        p: [
            a.p[0] + (b.p[0] - a.p[0]) * t,
            a.p[1] + (b.p[1] - a.p[1]) * t,
            a.p[2] + (b.p[2] - a.p[2]) * t,
        ],
        uv: [
            a.uv[0] + (b.uv[0] - a.uv[0]) * t,
            a.uv[1] + (b.uv[1] - a.uv[1]) * t,
        ],
        n: [
            a.n[0] + (b.n[0] - a.n[0]) * t,
            a.n[1] + (b.n[1] - a.n[1]) * t,
            a.n[2] + (b.n[2] - a.n[2]) * t,
        ],
    };
    // 保留 d >= 0（keep_front）或 d <= 0 的那一侧多边形
    let clip = |poly: &[Vert], keep_front: bool| -> Vec<Vert> {
        let mut out: Vec<Vert> = Vec::new();
        let n = poly.len();
        for i in 0..n {
            let a = poly[i];
            let b = poly[(i + 1) % n];
            let da = a.p[2] - cut;
            let db = b.p[2] - cut;
            let (a_in, b_in) = if keep_front {
                (da >= 0.0, db >= 0.0)
            } else {
                (da <= 0.0, db <= 0.0)
            };
            if a_in {
                out.push(a);
            }
            if a_in != b_in {
                let t = da / (da - db);
                out.push(mix(a, b, t));
            }
        }
        out
    };

    let Some(VertexAttributeValues::Float32x3(positions)) =
        mesh.attribute(Mesh::ATTRIBUTE_POSITION)
    else {
        panic!("牌身网格缺位置属性");
    };
    let uvs: Vec<[f32; 2]> = match mesh.attribute(Mesh::ATTRIBUTE_UV_0) {
        Some(VertexAttributeValues::Float32x2(uv)) => uv.clone(),
        _ => vec![[0.0, 0.0]; positions.len()],
    };
    let normals: Vec<[f32; 3]> = match mesh.attribute(Mesh::ATTRIBUTE_NORMAL) {
        Some(VertexAttributeValues::Float32x3(n)) => n.clone(),
        _ => vec![[0.0, 0.0, 1.0]; positions.len()],
    };
    let Some(bevy::mesh::Indices::U32(indices)) = mesh.indices() else {
        panic!("牌身网格缺索引");
    };

    let mut front: Vec<Vert> = Vec::new();
    let mut front_idx: Vec<u32> = Vec::new();
    let mut back: Vec<Vert> = Vec::new();
    let mut back_idx: Vec<u32> = Vec::new();

    for tri in indices.chunks(3) {
        let poly: Vec<Vert> = tri
            .iter()
            .map(|i| {
                let i = *i as usize;
                Vert {
                    p: positions[i],
                    uv: uvs[i],
                    n: normals[i],
                }
            })
            .collect();
        for (target, target_idx, keep_front) in [
            (&mut front, &mut front_idx, true),
            (&mut back, &mut back_idx, false),
        ] {
            let clipped = clip(&poly, keep_front);
            if clipped.len() < 3 {
                continue;
            }
            let base = target.len() as u32;
            target.extend_from_slice(&clipped);
            for k in 1..clipped.len() - 1 {
                target_idx.extend_from_slice(&[base, base + k as u32, base + k as u32 + 1]);
            }
        }
    }

    let build = |verts: Vec<Vert>, idx: Vec<u32>| {
        let mut mesh = Mesh::new(
            bevy::mesh::PrimitiveTopology::TriangleList,
            RenderAssetUsages::default(),
        );
        mesh.insert_attribute(
            Mesh::ATTRIBUTE_POSITION,
            verts.iter().map(|v| v.p).collect::<Vec<_>>(),
        );
        mesh.insert_attribute(
            Mesh::ATTRIBUTE_UV_0,
            verts.iter().map(|v| v.uv).collect::<Vec<_>>(),
        );
        mesh.insert_attribute(
            Mesh::ATTRIBUTE_NORMAL,
            verts.iter().map(|v| v.n).collect::<Vec<_>>(),
        );
        mesh.insert_indices(bevy::mesh::Indices::U32(idx));
        mesh
    };
    (build(front, front_idx), build(back, back_idx))
}

/// 把已经烘好的牌身网格等比放大到 `TILE_SCALE`。
///
/// 牌"变大"必须是物理尺寸变大 —— 网格放大 1.2 倍，桌子、相机、视口全都不动，
/// 所以牌在画面里占的比例自然变大，透视关系也不变。
pub fn scaled_mesh(mut mesh: Mesh, scale: Vec3) -> Mesh {
    if let Some(bevy::mesh::VertexAttributeValues::Float32x3(pos)) =
        mesh.attribute_mut(Mesh::ATTRIBUTE_POSITION)
    {
        for p in pos.iter_mut() {
            *p = [p[0] * scale.x, p[1] * scale.y, p[2] * scale.z];
        }
    }
    mesh
}

/// 牌面图是 512×768（2:3）。
pub const FACE_IMG: (f32, f32) = (512.0, 768.0);

/// 网格在 x / y 方向的跨度（牌面网格是按法线拆出来的一块平面）。
fn mesh_extent(mesh: &Mesh) -> Vec2 {
    let Some(bevy::mesh::VertexAttributeValues::Float32x3(pos)) =
        mesh.attribute(Mesh::ATTRIBUTE_POSITION)
    else {
        return Vec2::ONE;
    };
    let mut lo = Vec2::splat(f32::MAX);
    let mut hi = Vec2::splat(f32::MIN);
    for p in pos {
        lo = lo.min(Vec2::new(p[0], p[1]));
        hi = hi.max(Vec2::new(p[0], p[1]));
    }
    (hi - lo).max(Vec2::splat(1e-6))
}

/// 网格用掉的 UV 范围（不是 0~1，生成器按牌身尺寸映射过一遍）：返回 (起点, 跨度)。
fn mesh_uv_bounds(mesh: &Mesh) -> (Vec2, Vec2) {
    let Some(bevy::mesh::VertexAttributeValues::Float32x2(uv)) =
        mesh.attribute(Mesh::ATTRIBUTE_UV_0)
    else {
        return (Vec2::ZERO, Vec2::ONE);
    };
    let mut lo = Vec2::splat(f32::MAX);
    let mut hi = Vec2::splat(f32::MIN);
    for p in uv {
        lo = lo.min(Vec2::from_array(*p));
        hi = hi.max(Vec2::from_array(*p));
    }
    (lo, (hi - lo).max(Vec2::splat(1e-6)))
}

/// 牌面的 UV 变换：让图案在 x / y 上"每毫米纹素数"一样，同时**不改变网格尺寸**。
///
/// 牌面网格的 UV 只用了 0.905 × 0.929 那么一块（生成器按牌身尺寸映射的），
/// 直接贴会让图案横向多拉 8% —— 1 筒的圆就成了椭圆。
///
/// 这里把 UV 横向铺满 0~1，纵向按纹素密度等比裁掉一点点（上下各 2.6%）。牌面网格
/// 保持原来的大小铺在牌面正面，所以牌面上**不会**出现一条网格边界。
/// 34 张牌面的图案四周留白最少也有 12.9%，裁 2.6% 碰不到任何笔画。
/// 把采样窗口挪到"图案墨迹的包围盒中心"，修正素材本身的留白不均。
///
/// `FACE_OFFSETS` 由 `tools/gen-face-offsets.py` 从素材算出来（每张图墨迹的
/// 包围盒中心相对画布中心的偏移），一萬上留 168 px、下留 129 px 这种差异就靠它抹平。
fn face_shift(id: usize) -> Affine2 {
    let (dx, dy) = crate::face_offsets::FACE_OFFSETS[id];
    Affine2::from_translation(Vec2::new(dx, dy))
}

/// 留象牙边：把"采样窗口"绕图像中心放大 `FACE_INSET` 倍。
///
/// 窗口放大 → 图案相对牌面变小 → 四周多出一圈象牙色（牌面图像边缘本身就是象牙色，
/// 采样越界由 ClampToEdge 延拓）。必须绕中心缩放，否则图案会被推偏。
fn face_inset() -> Affine2 {
    Affine2::from_translation(Vec2::splat(0.5))
        * Affine2::from_scale(Vec2::splat(FACE_INSET))
        * Affine2::from_translation(Vec2::splat(-0.5))
}

fn face_uv_transform(mesh: &Mesh) -> Affine2 {
    let size = mesh_extent(mesh);
    let (lo, uv) = mesh_uv_bounds(mesh);
    // 横向：UV 铺满整张图（变换后跨度 = 1）
    let sx = 1.0 / uv.x;
    // 纵向：变换后跨度要等于 "纹素密度对齐" 需要的那个值
    //   want = (图宽/图高) × (网格高/网格宽)
    let want_v = (FACE_IMG.0 / FACE_IMG.1) * (size.y / size.x);
    let sv = want_v / uv.y;
    let tx = -lo.x * sx;
    // 纵向裁一点时上下对称，图案保持在正中
    let ty = -lo.y * sv + (1.0 - want_v) / 2.0;
    Affine2 {
        matrix2: Mat2::from_cols(Vec2::new(sx, 0.0), Vec2::new(0.0, sv)),
        translation: Vec2::new(tx, ty),
    }
}

/// 圆角牌身网格：圆角矩形沿 z 挤出（四角半径 r）。
///
/// M8 打磨用。首版渲染时上角有白色尖刺，先留着函数与断言测试定位 ——
/// 断言"所有顶点不出界、所有三角形面积为正"，尖刺一定会在其中一条上露出来。
pub fn rounded_tile_mesh(w: f32, h: f32, t: f32, r: f32) -> Mesh {
    use bevy::asset::RenderAssetUsages;
    use bevy::mesh::{Indices, PrimitiveTopology};

    let r = r.min(w / 2.0).min(h / 2.0);
    let cx = w / 2.0 - r;
    let cy = h / 2.0 - r;
    let tau = std::f32::consts::TAU;
    let corners = [
        (cx, cy, 0.0, std::f32::consts::FRAC_PI_2),
        (-cx, cy, std::f32::consts::FRAC_PI_2, std::f32::consts::PI),
        (-cx, -cy, std::f32::consts::PI, 1.5 * std::f32::consts::PI),
        (cx, -cy, 1.5 * std::f32::consts::PI, tau),
    ];
    let seg = 6;
    let mut outline: Vec<[f32; 2]> = Vec::new();
    for (ox, oy, a0, a1) in corners {
        for k in 0..seg {
            let a = a0 + (a1 - a0) * (k as f32 / seg as f32);
            outline.push([ox + r * a.cos(), oy + r * a.sin()]);
        }
    }

    let n = outline.len() as u32;
    let mut positions: Vec<[f32; 3]> = Vec::new();
    let mut normals: Vec<[f32; 3]> = Vec::new();
    let mut uvs: Vec<[f32; 2]> = Vec::new();
    let mut indices: Vec<u32> = Vec::new();

    for (i, p) in outline.iter().enumerate() {
        let len = (p[0] * p[0] + p[1] * p[1]).sqrt();
        let nrm = if len > 1e-6 {
            [p[0] / len, p[1] / len, 0.0]
        } else {
            [0.0, 0.0, 1.0]
        };
        for z in [t / 2.0, -t / 2.0] {
            positions.push([p[0], p[1], z]);
            normals.push(nrm);
            uvs.push([i as f32 / n as f32, if z > 0.0 { 1.0 } else { 0.0 }]);
        }
    }
    for i in 0..n {
        let a = i * 2;
        let b = a + 1;
        let c = ((i + 1) % n) * 2;
        let d = c + 1;
        indices.extend_from_slice(&[a, c, b, b, c, d]);
    }

    for z in [t / 2.0, -t / 2.0] {
        let center = positions.len() as u32;
        positions.push([0.0, 0.0, z]);
        normals.push([0.0, 0.0, if z > 0.0 { 1.0 } else { -1.0 }]);
        uvs.push([0.5, 0.5]);
        let base = positions.len() as u32;
        for p in &outline {
            positions.push([p[0], p[1], z]);
            normals.push([0.0, 0.0, if z > 0.0 { 1.0 } else { -1.0 }]);
            uvs.push([(p[0] / w) + 0.5, (p[1] / h) + 0.5]);
        }
        for i in 0..n {
            let a = base + i;
            let b = base + (i + 1) % n;
            if z > 0.0 {
                indices.extend_from_slice(&[center, a, b]);
            } else {
                indices.extend_from_slice(&[center, b, a]);
            }
        }
    }

    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals)
    .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uvs)
    .with_inserted_indices(Indices::U32(indices))
}

/// 一张牌用到的共享资源。34 个牌面材质 + 两个基础材质 + 三个 mesh。
#[derive(Resource)]
pub struct TileAssets {
    /// 桌心方位字的面片（躺平的一小块，法线朝上）
    #[allow(dead_code)] // 方位字现在由机关（mechanism.rs）自己建面片，这个留作备用
    pub wind_quad_mesh: Handle<Mesh>,
    /// 四个方位各一份材质：贴的是自己那个字（东/南/西/北），
    /// 座位是**固定**的，所以贴图一辈子不用换，只改颜色
    pub wind_materials: Vec<Handle<StandardMaterial>>,
    /// 三家 AI 各自的座位名牌（座位 0 是自己，不印）
    pub seat_plate_mesh: Handle<Mesh>,
    pub seat_plate_materials: Vec<Handle<StandardMaterial>>,
    /// 烟花用的小方块（1×1×1，按粒子缩放）
    pub spark_mesh: Handle<Mesh>,
    /// 烟花/高亮用的几种纯色自发光材质
    pub spark_materials: Vec<Handle<StandardMaterial>>,
    /// 最新弃牌那支箭头（unlit 白色：跟烟花同一套管线，不多编译一次）
    pub marker: Handle<StandardMaterial>,
    pub body_front_mesh: Handle<Mesh>,
    pub body_back_mesh: Handle<Mesh>,
    pub face_mesh: Handle<Mesh>,
    pub back_mesh: Handle<Mesh>,
    pub ivory: Handle<StandardMaterial>,
    pub green: Handle<StandardMaterial>,
    /// 手牌层用的发光版牌背
    pub green_overlay: Handle<StandardMaterial>,
    pub faces: Vec<Handle<StandardMaterial>>,
    /// 手牌层用的自发光版本（正交层不跟场景灯打交道，省得靠灯猜亮度）
    pub ivory_overlay: Handle<StandardMaterial>,
    pub faces_overlay: Vec<Handle<StandardMaterial>>,
    /// 卡通描边：牌身放大一圈的黑壳（正面剔除，只留轮廓）。
    /// 现在走写实路线不挂它，切卡通时在 `spawn_tile` 里打开那段注释即可。
    #[allow(dead_code)]
    pub outline_mesh: Handle<Mesh>,
    #[allow(dead_code)]
    pub outline: Handle<StandardMaterial>,
    /// 描边的放大系数
    #[allow(dead_code)]
    pub outline_scale: f32,
}

impl TileAssets {
    pub fn load(
        asset_server: &AssetServer,
        meshes: &mut Assets<Mesh>,
        materials: &mut Assets<StandardMaterial>,
    ) -> Self {
        // 圆角牌身：amenoasa/mahjong_assets 的模型（CC BY 4.0，署名见 NOTICE），
        // 已按法线拆成 侧身 / 正面 / 背面，并旋转缩放到 26×36×20 mm、牌面朝 +z，
        // 再按 TILE_SCALE 放大成实际在桌上用的尺寸
        // 牌身/牌背等比放大；牌面只放大不改比例，横向再按图案比例收窄
        // 牌身是两层：前面 2/3 象牙色，后面 1/3 深绿（真牌就是这样，侧看能看到分界）
        let body_scaled = scaled_mesh(crate::tile_mesh::body_mesh(), Vec3::splat(TILE_SCALE));
        // 牌厚 24 mm，z ∈ [-T/2, +T/2]（+z 是牌面）。后面 1/3 是绿，前面 2/3 是象牙，
        // 所以分界在 z = -T/6。
        let cut = -TILE_T / 6.0;
        let (body_front, body_back) = split_body_z(&body_scaled, cut);
        let body_front_mesh = meshes.add(body_front);
        let body_back_mesh = meshes.add(body_back);
        let raw_face = crate::tile_mesh::face_mesh();
        // 牌面网格保持整张脸的大小，比例交给 uv_transform（见该函数说明）
        let face_uv = face_uv_transform(&raw_face);
        let face_mesh = meshes.add(scaled_mesh(raw_face, Vec3::splat(TILE_SCALE)));
        let back_mesh = meshes.add(scaled_mesh(
            crate::tile_mesh::back_mesh(),
            Vec3::splat(TILE_SCALE),
        ));
        // 卡通描边：把牌身整体放大一点点，配一个"只画背面"的纯黑材质，
        // 渲染出来就是一圈等宽的墨线（卡通 3D 的标准做法）。
        const OUTLINE_SCALE: f32 = 1.07;
        let outline_mesh = meshes.add(scaled_mesh(
            crate::tile_mesh::body_mesh(),
            Vec3::splat(TILE_SCALE * OUTLINE_SCALE),
        ));
        let outline = materials.add(StandardMaterial {
            base_color: Color::srgb(0.06, 0.05, 0.05),
            unlit: true,
            cull_mode: Some(Face::Front),
            ..default()
        });

        // 象牙：不光是白，要有一层清漆似的高光 —— 真实牌是抛光骨/塑料
        // 象牙：**别给暖底色**。原来 (0.88,0.85,0.77) 本身就偏黄，再被一盏暖灯一照，
        // 牌面就是"发黄的塑料"（用户原话）。真象牙是微暖的中性白，暖度让灯给就行。
        let ivory = materials.add(StandardMaterial {
            base_color: Color::srgb(0.90, 0.90, 0.87),
            perceptual_roughness: 0.22,
            clearcoat: 0.45,
            clearcoat_perceptual_roughness: 0.18,
            ..default()
        });
        // 牌背青绿。注意 sRGB 转线性后会暗一大截：写 (0.09,0.33,0.28) 渲染出来接近黑，
        // 所以这里按"线性空间看着像青绿"来取值，再补一点点自发光当桌面反光。
        // 牌背：墨绿。真麻将的背面就是深色（墨绿/深蓝），中间那版浅青玉是走偏了 ——
        // 用户："麻将牌的背面一般都是深一点的颜色，偏墨绿"。
        //
        // 但它跟台呢 albedo (0.115,0.60,0.40) 的关系要摆对：**靠明度差分开，不能同明度**。
        // 牌背比台呢暗一档、冷一档，牌墙才立得起来（同明度就会糊在一起）。
        let green_color = Color::srgb(0.090, 0.280, 0.200);
        let green = materials.add(StandardMaterial {
            base_color: green_color,
            emissive: LinearRgba::from(green_color) * 0.05,
            perceptual_roughness: 0.34,
            // 牌背是哑光塑料，清漆只留一点点，不然会被环境光洗成灰绿
            clearcoat: 0.12,
            ..default()
        });

        let faces: Vec<_> = FACE_FILES
            .iter()
            .enumerate()
            .map(|(id, file)| {
                materials.add(StandardMaterial {
                    base_color_texture: Some(asset_server.load(format!("faces/png/{file}"))),
                    // 留一圈象牙边：UV 往四周多采一点点，ClampToEdge 会把图像边缘那
                    // 圈象牙色延拓出去 —— 图案四周就多出一条边，像真牌的留白
                    uv_transform: face_shift(id) * face_inset() * face_uv,
                    perceptual_roughness: 0.45,
                    ..default()
                })
            })
            .collect();
        let ivory_overlay = materials.add(StandardMaterial {
            base_color: Color::srgb(0.95, 0.92, 0.84),
            // 注意单位：`LinearRgba` 是**线性**值。0.18 线性 ≈ sRGB 0.47 ——
            // 那等于给每张牌糊一层中灰，墨迹全被洗白。这里只给 0.025 当"微微自发光"。
            //
            // 这个值还有一个作用：**压住牌边的亮度**。手牌的牌面是 unlit 的贴图，
            // 牌身（倒角那一圈）是受光的 —— 自发光给多了，倒角会比牌面还亮，
            // 一圈边发光，看上去像"光从底下打上来"（用户就说了这个）。
            emissive: LinearRgba::rgb(0.025, 0.024, 0.022),
            perceptual_roughness: 0.28,
            clearcoat: 0.45,
            clearcoat_perceptual_roughness: 0.2,
            ..default()
        });
        let green_overlay = materials.add(StandardMaterial {
            base_color: green_color,
            emissive: LinearRgba::from(green_color) * 0.9,
            perceptual_roughness: 0.3,
            ..default()
        });
        let faces_overlay = FACE_FILES
            .iter()
            .enumerate()
            .map(|(id, file)| {
                let tex: Handle<Image> = asset_server.load(format!("faces/png/{file}"));
                materials.add(StandardMaterial {
                    base_color_texture: Some(tex.clone()),
                    uv_transform: face_shift(id) * face_inset() * face_uv,
                    // 自发光用同一张图调制，亮度**跟牌身对齐**：
                    // 比牌身亮的话，牌面贴图那块矩形会显成一圈亮边（看着像两条竖线）

                    // 牌面直接当"印刷层"处理：unlit + 原图。
                    //
                    // **2026-11-17 用户拍板：保持 unlit。** 手牌是拿来"看牌"的，
                    // 受光会把最暗的笔画抬灰、清晰度掉下去；要沉浸感也认这个代价。
                    // 所以"给手牌单独打光"实际只影响牌身/倒角（`ivory_overlay` + 手牌灯），
                    // 牌面亮度只能通过 `MJ3D_FACE_TINT` 乘贴图来调。
                    //
                    // 为什么不用光照：手牌层是一块"拟真的 UI 面板"，正对着光，
                    // 任何漫反射/高光都会把墨迹往上抬（实测最暗的笔画从 0 被抬到 63），
                    // 图案立刻发灰。自发光也一样 —— 线性 0.18 就相当于糊了层中灰。
                    unlit: true,
                    // unlit 出原图，但亮度要跟牌身的象牙对齐，否则牌面比边框暗，
                    // 看着像"一块灰底贴在白框里"。墨迹是纯黑，乘系数仍是 0。
                    // 提亮倍数里带上主光的色温（5000K → 1.0/0.894/0.808），
                    // 不然 unlit 的牌面是中性的白，跟被暖光照着的桌面/牌身对不上
                    base_color: {
                        let tint = env_f32("MJ3D_FACE_TINT", 0.85);
                        let k = key_color().to_linear();
                        Color::linear_rgb(tint * k.red, tint * k.green, tint * k.blue)
                    },
                    ..default()
                })
            })
            .collect();

        // 烟花：小方块 + 几种纯色 unlit 材质（unlit 的管线跟全景/牌面同一套，
        // 不会在庆祝那一刻才临时编译出新管线）
        let spark_mesh = meshes.add(Cuboid::new(1.0, 1.0, 1.0));
        let spark_materials = [
            (0.28, 0.96, 0.55), // 绿
            (1.0, 0.82, 0.35),  // 金
            (1.0, 0.95, 0.80),  // 白
            (1.0, 0.45, 0.35),  // 红
        ]
        .into_iter()
        .map(|(r, g, b)| {
            materials.add(StandardMaterial {
                base_color: Color::srgb(r, g, b),
                unlit: true,
                ..default()
            })
        })
        .collect();

        let marker = materials.add(StandardMaterial {
            // 白色：台呢是深绿、牌是象牙，白箭头最干净（用户："白色就好，简洁一点"）
            base_color: Color::srgb(1.0, 0.98, 0.95),
            unlit: true,
            ..default()
        });

        // 桌心方位字 + 边栏名牌：都是烘好的贴图贴在躺平面片上。
        // 用面片而不是 Text2d 的原因：Bevy 的 2D 渲染图只跑 2D 相机，
        // 3D 视图里的 Text2d 根本不会被画出来。
        //
        // 方位字是**按座位固定**的（你=东、下家=南、对家=西、上家=北），
        // 不跟庄位转 —— 所以贴图在创建材质时就定死，运行时只染颜色。
        let wind_materials = WIND_FILES
            .iter()
            .map(|n| {
                let tex: Handle<Image> = asset_server.load(format!("textures/wind/{n}.png"));
                materials.add(StandardMaterial {
                    base_color_texture: Some(tex),
                    base_color: Color::srgba(1.0, 1.0, 1.0, 0.0),
                    alpha_mode: AlphaMode::Blend,
                    unlit: true,
                    cull_mode: None,
                    ..default()
                })
            })
            .collect();
        let wind_quad_mesh = meshes.add(
            Plane3d::default()
                .mesh()
                .size(WIND_QUAD_SIZE, WIND_QUAD_SIZE),
        );

        // 四家各一块名牌：用户 2026-11-18 定"四家都挂名牌下" —— 自己那侧也补一块，
        // 近端桌沿要挪进画面（摄像头的事，玩家自己调）。
        let seat_plate_materials = (0..4)
            .map(|seat| {
                let tex: Handle<Image> =
                    asset_server.load(format!("textures/labels/seat{seat}.png"));
                materials.add(StandardMaterial {
                    base_color_texture: Some(tex),
                    base_color: Color::srgba(1.0, 1.0, 1.0, 0.0),
                    alpha_mode: AlphaMode::Blend,
                    unlit: true,
                    cull_mode: None,
                    ..default()
                })
            })
            .collect();
        let seat_plate_mesh = meshes.add(
            Plane3d::default()
                .mesh()
                .size(SEAT_PLATE_SIZE.0, SEAT_PLATE_SIZE.1),
        );

        TileAssets {
            wind_quad_mesh,
            wind_materials,
            seat_plate_mesh,
            seat_plate_materials,
            spark_mesh,
            spark_materials,
            marker,
            body_front_mesh,
            body_back_mesh,
            face_mesh,
            back_mesh,
            outline_mesh,
            outline,
            outline_scale: OUTLINE_SCALE,
            ivory,
            green,
            green_overlay,
            faces,
            ivory_overlay,
            faces_overlay,
        }
    }
}

/// 边栏上的一块座位名牌（0..4 = 你/老炮/苏苏/老陈）。
///
/// 名字是烘好的贴图，右边一格留给**累计分**（`settle::sync_totals` 往里摆铜字）。
#[derive(Component)]
pub struct SeatPlate(pub usize);

/// 牌实体上的标记。M6 的拾取、M7 的动画都靠它找回牌 —— 现在只写不读，
/// 等拾取接上就有主了。
#[derive(Component, Debug)]
pub struct TileView {
    pub tile: Tile,
    /// 牌面朝上（玩家自己的牌和弃牌）还是背朝上
    pub face_up: bool,
    /// 属于哪家（牌墙上的是 None）
    pub seat: Option<usize>,
    /// 静止时的位置，抬牌/选中都在它上面叠偏移
    pub base: Vec3,
    /// 静止时的朝向（从牌墙飞过来的牌要一边飞一边转向它）
    pub base_rot: Quat,
}

/// 这张牌"现在该摆在哪"—— 动画系统唯一的出口。
///
/// 以前入场、滑动、倒下、抬牌、高亮全挤在一个系统里（9 个可选组件的查询），
/// 最后对**每一张牌每一帧**写 Transform：136 个 Transform 全被标成"改过"，
/// Bevy 的变更检测形同虚设。现在分三层，各写各的字段：
///
/// - `play::animate_entry`：入场/滑动/倒下 → `pos` / `rot`（覆盖静止位）
/// - `play::animate_lift`：悬停/报听提示/落下/胡牌高亮 → `lift` / `scale`（叠在位置上）
/// - `play::apply_pose`：最后一个写 Transform，值没变就不写
///
/// 分开的关键不是"少写几个字节"，而是**互不覆盖**：弃牌那一下同时有 `Drop`（抬升）
/// 和 `Appear`（滑过去），两条路合在一次写入里，谁先谁后都对。
#[derive(Component)]
pub struct Pose {
    /// 入场/滑动/倒下给出的位置；`None` = 就在静止位
    pub pos: Option<Vec3>,
    /// 入场/倒下带来的朝向；`None` = 静止朝向
    pub rot: Option<Quat>,
    /// 抬升（米），叠在位置上
    pub lift: f32,
    /// 整排位移（米），叠在位置上 —— 顶视过渡时手牌往外滑（见 `peek_hand_exit`）
    pub shift: Vec3,
    /// 缩放（胡的那张牌脉动）；`ONE` = 原大
    pub scale: Vec3,
}

impl Default for Pose {
    fn default() -> Self {
        Pose {
            pos: None,
            rot: None,
            lift: 0.0,
            shift: Vec3::ZERO,
            scale: Vec3::ONE,
        }
    }
}

impl Pose {
    /// 合成最终位姿：位置 = (动画位置或静止位) + 抬升 + 位移；朝向/缩放同理。
    pub fn settled(&self, base: Vec3, base_rot: Quat) -> (Vec3, Quat, Vec3) {
        (
            self.pos.unwrap_or(base) + Vec3::Y * self.lift + self.shift,
            self.rot.unwrap_or(base_rot),
            self.scale,
        )
    }
}

/// 坐一桌的标记，M6 换相机视角时用。
#[derive(Component)]
pub struct TableRoot;

/// 牌画在哪一层。原来是 `layer: u8` 的 0/1 魔法值 —— 传错不报错，只会画错图层。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Layer {
    /// 桌面（主相机、吃场景光、投影）
    World,
    /// 玩家手牌层（正交相机 + 独立图层，不跟桌面透视、不投影）
    HandOverlay,
}

impl Layer {
    /// Bevy 的渲染图层号。
    pub fn render_layers(self) -> RenderLayers {
        RenderLayers::layer(match self {
            Layer::World => 0,
            Layer::HandOverlay => 1,
        })
    }

    /// 这一层要不要吃场景阴影（手牌层是"拟真 UI"，不该在台呢上投一排影子）。
    fn casts_shadow(self) -> bool {
        self == Layer::World
    }
}

/// 生成一张牌要的样子：除了位置朝向，只剩这三件事。
#[derive(Clone, Copy, Debug)]
pub struct TileSpec {
    /// 牌面朝上（自己的手牌、弃牌、副露、摊牌后的手牌）
    pub face_up: bool,
    /// 属于哪家（牌墙上是 None）
    pub seat: Option<usize>,
    pub layer: Layer,
    /// 是不是最新打出的那张弃牌：它旁边要放一个**箭头**（`discard_marker_bars`）。
    ///
    /// 这张牌本身什么都不改：不抬高度（抬起来会被看成"动画没演完、牌悬着"），
    /// 也不改颜色（牌面染成暖金色，用户："发黄，不好看"）。
    pub marked: bool,
}

impl TileSpec {
    /// 牌墙：背面朝上，不属于任何人。
    pub fn wall() -> Self {
        Self {
            face_up: false,
            seat: None,
            layer: Layer::World,
            marked: false,
        }
    }

    /// 某家的手牌（世界层）：只露牌背。
    pub fn hand(seat: usize) -> Self {
        Self {
            face_up: false,
            seat: Some(seat),
            layer: Layer::World,
            marked: false,
        }
    }

    /// 玩家自己的手牌：手牌层 + 牌面朝上。
    pub fn hand_overlay(seat: usize) -> Self {
        Self {
            face_up: true,
            seat: Some(seat),
            layer: Layer::HandOverlay,
            marked: false,
        }
    }

    /// 报听后扣倒的手牌（世界层）：背面朝上。
    pub fn hand_lay(seat: usize) -> Self {
        Self {
            face_up: false,
            seat: Some(seat),
            layer: Layer::World,
            marked: false,
        }
    }

    /// 弃牌、副露、摊开的牌：牌面朝上，在桌面上。
    pub fn face_up(seat: Option<usize>) -> Self {
        Self {
            face_up: true,
            seat,
            layer: Layer::World,
            marked: false,
        }
    }
}

impl TileSpec {
    /// 这张是最新打出的弃牌（旁边要放箭头）。
    pub fn marked(mut self) -> Self {
        self.marked = true;
        self
    }
}

// --- 最新弃牌的箭头标记 ------------------------------------------------

/// 箭头的两根杆多长（沿各自的方向）。
///
/// 第一版给 8 mm，截图上只有几个像素、看不出是箭头 —— 现在按"半张牌"给。
pub const MARKER_ARM: f32 = 0.018;
/// 杆的粗细（横向）
pub const MARKER_THICK: f32 = 0.0028;
/// 杆的厚度（竖直）：贴着台呢放，别立起来，不然又成了"悬空"
pub const MARKER_HEIGHT: f32 = 0.0014;
/// 箭头尖离牌边的空隙
pub const MARKER_GAP: f32 = 0.005;
/// 两根杆张开的角度（半角，度）
const MARKER_HALF_ANGLE_DEG: f32 = 30.0;

/// 箭头尖指在哪：最新那张弃牌**朝桌心那一侧的边上**（屏幕上就是牌的"顶部"）。
///
/// 那一侧为什么一定是空的：弃牌行是从玩家往外、一行一行朝桌心长的，
/// 最新这张永远是最后一张 —— 比它更靠桌心的位置还没有牌。
///
/// 为什么不用"牌上面/牌旁边抬起来的小图标"：这张牌本身要是被挪了位置，
/// 玩家就会看成"动画没演完"。箭头躺在台呢上，跟牌是分开的，不会有这个歧义。
pub fn marker_tip(seat: usize, at: Vec3) -> Vec3 {
    // 直接从那张牌自己的位姿推：弃牌的格子会随张数加宽（`discard_slot`），
    // 箭头要是按"第几张"另算一套，张数一多就指到别人身上去了
    let local = seat_facing(seat).inverse() * at;
    seat_facing(seat)
        * Vec3::new(
            local.x,
            TABLE_TOP_Y + MARKER_HEIGHT / 2.0,
            local.z - TILE_H / 2.0 - MARKER_GAP,
        )
}

/// 箭头的两根杆（V 形）：尖在 `marker_tip` 上、朝回指着牌，两根杆往桌心方向张开。
///
/// 复用烟花那套小方块网格和一支白色 unlit 材质 —— 不新增网格、不新增管线。
pub fn discard_marker_bars(seat: usize, at: Vec3) -> [Transform; 2] {
    let tip = marker_tip(seat, at);
    let facing = seat_facing(seat);
    let half = MARKER_HALF_ANGLE_DEG.to_radians();
    // 杆从尖端往**桌心**那一侧伸（座位本地 -z），两根各偏 ±30°
    [1.0f32, -1.0].map(|side| {
        let dir = Vec3::new(side * half.sin(), 0.0, -half.cos());
        Transform::from_translation(tip + facing * (dir * (MARKER_ARM * 0.5)))
            // 小方块的长边在本地 +x：转到 `dir` 上就是绕 y 转 90°∓half
            .with_rotation(facing * Quat::from_rotation_y(PI / 2.0 - side * half))
            .with_scale(Vec3::new(MARKER_ARM, MARKER_HEIGHT, MARKER_THICK))
    })
}

/// 生成最新弃牌的箭头（两根杆，用完一重建就收掉）。
///
/// 一开始是**藏着**的：牌还在飞的时候不该有标记，落地才亮出来
/// （`motion::sync_marker_visibility` 盯着那张牌的 `Appear` 演没演完）。
pub fn spawn_discard_marker(
    commands: &mut Commands,
    assets: &TileAssets,
    tile: Entity,
    seat: usize,
    at: Vec3,
) {
    for bar in discard_marker_bars(seat, at) {
        commands.spawn((
            Mesh3d(assets.spark_mesh.clone()),
            MeshMaterial3d(assets.marker.clone()),
            bar,
            NotShadowCaster,
            Visibility::Hidden,
            crate::motion::DiscardMarker { tile },
        ));
    }
}

/// 画在"屏幕下方那一层"（手牌层）上的牌。
///
/// 只有玩家自己那手牌会挂它。顶视过渡要把整排滑出画面（见 `peek_hand_exit`），
/// 得能一眼把这一层挑出来 —— 按 `base.y > 1.0` 那种魔法判据迟早会错。
#[derive(Component)]
pub struct HandOverlayTile;

/// 生成一张牌。`transform` 决定位置与朝向，牌面始终朝实体本地 +z。
pub fn spawn_tile(
    commands: &mut Commands,
    assets: &TileAssets,
    tile: Tile,
    transform: Transform,
    spec: TileSpec,
) -> Entity {
    let base = transform.translation;
    let layers = spec.layer.render_layers();
    let mut entity = commands.spawn((
        transform,
        layers.clone(),
        // 父实体也要有 Visibility：子网格带 Visibility，父实体没有的话
        // Bevy 会刷 B0004（"parent without Visibility"），一重建就刷几千条。
        Visibility::default(),
        TileView {
            tile,
            face_up: spec.face_up,
            seat: spec.seat,
            base,
            base_rot: transform.rotation,
        },
        // 每张牌都带一份：悬停抬牌、胡牌高亮都要往上面叠偏移
        Pose::default(),
    ));
    if spec.layer == Layer::HandOverlay {
        entity.insert(HandOverlayTile);
    }
    // 手牌层浮在桌面上方 1.6 m，正好在灯和桌子之间 —— 不排除的话，主光会把整排
    // 手牌的影子投到台呢正中（画面里一块莫名其妙的暗矩形）。这一层只给正交相机看，
    // 本来就不该参与桌面阴影。阴影标记要打在真正带网格的子实体上。
    let casts_shadow = spec.layer.casts_shadow();
    entity.with_children(move |p| {
        let body_material = if spec.layer == Layer::HandOverlay {
            assets.ivory_overlay.clone()
        } else {
            assets.ivory.clone()
        };
        // 卡通描边暂时不挂（现路线是写实）。要切卡通时把这段打开即可：
        // let mut ink = p.spawn((
        //     Mesh3d(assets.outline_mesh.clone()),
        //     MeshMaterial3d(assets.outline.clone()),
        //     layers.clone(),
        //     Transform::default(),
        // ));
        // ink.insert(NotShadowCaster);
        // 前半段（象牙）
        let mut front = p.spawn((
            Mesh3d(assets.body_front_mesh.clone()),
            MeshMaterial3d(body_material),
            layers.clone(),
        ));
        if !casts_shadow {
            front.insert(NotShadowCaster);
        }
        // 后半段（深绿）—— 侧看牌身能看到 2/3 象牙 + 1/3 绿的分界
        let mut back_shell = p.spawn((
            Mesh3d(assets.body_back_mesh.clone()),
            MeshMaterial3d(if spec.layer == Layer::HandOverlay {
                assets.green_overlay.clone()
            } else {
                assets.green.clone()
            }),
            layers.clone(),
        ));
        if !casts_shadow {
            back_shell.insert(NotShadowCaster);
        }
        let mut face = if spec.face_up && !tuning().no_face {
            p.spawn((
                Mesh3d(assets.face_mesh.clone()),
                MeshMaterial3d(if spec.layer == Layer::HandOverlay {
                    assets.faces_overlay[tile.id()].clone()
                } else {
                    assets.faces[tile.id()].clone()
                }),
                layers.clone(),
            ))
        } else {
            p.spawn((
                Mesh3d(assets.back_mesh.clone()),
                MeshMaterial3d(if spec.layer == Layer::HandOverlay {
                    assets.green_overlay.clone()
                } else {
                    assets.green.clone()
                }),
                layers.clone(),
            ))
        };
        if !casts_shadow {
            face.insert(NotShadowCaster);
        }
    });
    entity.id()
}

// --- 座位几何 ----------------------------------------------------------

/// 某个座位在桌面上的朝向（本地 +z 指向该座位外侧）。
pub fn seat_facing(seat: usize) -> Quat {
    match seat {
        0 => Quat::IDENTITY,
        1 => Quat::from_rotation_y(PI / 2.0),
        2 => Quat::from_rotation_y(PI),
        _ => Quat::from_rotation_y(-PI / 2.0),
    }
}

/// 手牌行里第 `index` 张（共 `count` 张）沿行的偏移。
///
/// 桌面上的立牌和相机前的正交手牌层都从这一条线推：整行居中，最后一张
/// 要是"刚摸进来的"就多留一条缝（`gap_before_last`）。以前两处各算一套，
/// 改间距就得改两个地方，还容易有一边忘了。
fn hand_row_offset(index: usize, count: usize, gap_before_last: f32) -> f32 {
    if count == 0 {
        return 0.0;
    }
    let width = (count as f32 - 1.0) * TILE_PITCH + gap_before_last;
    let gap = if index + 1 == count {
        gap_before_last
    } else {
        0.0
    };
    -width / 2.0 + index as f32 * TILE_PITCH + gap
}

/// 排一行牌的位置（立起来、面向该座位）。
fn hand_transform(seat: usize, index: usize, count: usize) -> Transform {
    let offset = hand_row_offset(index, count, 0.0);
    let inset = TABLE_SIZE / 2.0 - HAND_INSET;
    // 座位本地坐标：+x 是右手边，+z 是朝外
    let local = Vec3::new(offset, TILE_H / 2.0, inset);
    let pos = seat_facing(seat) * local;
    let rot = seat_facing(seat) * Quat::from_rotation_x(-HAND_TILT_DEG.to_radians());
    // 手牌不严格遵循透视，比例就是牌本身的大小（曾经写死过 1.2 倍，早撤了）
    Transform::from_translation(pos + Vec3::Y * TABLE_TOP_Y).with_rotation(rot)
}

// --- 场景搭建 ----------------------------------------------------------

/// 参数多是因为它是 Bevy 系统：命令、三个资产库、资源、窗口各一份。
#[allow(clippy::too_many_arguments)]
pub fn setup_table_scene(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    asset_server: Res<AssetServer>,
    mut images: ResMut<Assets<Image>>,
    rig: Res<CameraRig>,
    pano: Res<PanoRig>,
    windows: Query<&Window, With<PrimaryWindow>>,
) {
    // 素材先落地：IBL 立方图、牌面/牌身、台呢与木料贴图
    let env = EnvMaps::load(&mut images);
    let assets = TileAssets::load(&asset_server, &mut meshes, &mut materials);
    let maps = TableMaps::load(&mut images);

    // 然后是场景本身：屋子、桌子、两台相机、灯
    spawn_room(
        &mut commands,
        &mut meshes,
        &mut materials,
        &asset_server,
        &pano,
        &assets,
    );
    let felt = spawn_table(&mut commands, &mut meshes, &mut materials, &maps, &asset_server);
    // 结算牌（番牌 / 荒庄牌）：牌面在这里挂上句柄，摆不摆由 `settle::sync_settle` 决定
    crate::settle::spawn(&mut commands, &asset_server, &mut materials);
    crate::settle::spawn_totals(&mut commands, &asset_server, &mut meshes, &mut materials);
    // 桌心机关：方位字就长在它们正面，翻转即变筹码
    let plates = crate::mechanism::setup(
        &mut commands,
        &asset_server,
        &mut meshes,
        &mut materials,
        &felt,
        &assets,
    );
    commands.insert_resource(plates);
    spawn_cameras(&mut commands, &rig, window_aspect(&windows), env);
    spawn_lights(&mut commands);

    commands.insert_resource(assets);
}

/// 环境光照贴图：由 `tools/gen-ibl.py` 从 HDRI 烘出来的两张立方体贴图。
struct EnvMaps {
    diffuse: Handle<Image>,
    specular: Handle<Image>,
}

impl EnvMaps {
    fn load(images: &mut Assets<Image>) -> Self {
        let root = format!("{}/ibl", asset_root());
        EnvMaps {
            diffuse: load_env_cube(images, &format!("{root}/diffuse.bin"), 32),
            specular: load_env_cube(images, &format!("{root}/specular.bin"), 64),
        }
    }
}

/// 台呢那块材质的句柄。机关（`mechanism.rs`）要克隆它、只改 `uv_transform`，
/// 正面才跟台呢严丝合缝。
#[derive(Resource)]
pub struct FeltMaterial(#[allow(dead_code)] pub Handle<StandardMaterial>);

/// 台呢与木料的贴图（CC0，来自 Poly Haven，见 `assets/NOTICE.md`）。
struct TableMaps {
    felt_diffuse: Option<Handle<Image>>,
    felt_normal: Option<Handle<Image>>,
    wood_diffuse: Handle<Image>,
}

impl TableMaps {
    fn load(images: &mut Assets<Image>) -> Self {
        let tex_root = asset_root();
        let felt_diffuse = images.add(load_texture(
            &format!("{tex_root}/textures/felt_diffuse.jpg"),
            true,
            true,
        ));
        let felt_normal: Option<Handle<Image>> = Some(images.add(load_texture(
            &format!("{tex_root}/textures/felt_normal.jpg"),
            false,
            true,
        )));
        // 临时诊断开关
        let felt_test: u8 = std::env::var("MJ3D_FELT_TEST")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(0);
        let felt_diffuse = Some(felt_diffuse);
        let (felt_diffuse, felt_normal) = match felt_test {
            1 => (None, None),
            2 => (felt_diffuse, None),
            3 => (None, felt_normal),
            _ => (felt_diffuse, felt_normal),
        };
        // 木料贴图：`MJ3D_WOOD` 可以现场换（wood_rosewood / wood_dark / table_wood）。
        // UV 走的是世界尺度（见 wood_box_mesh），木纹不会被拉长。
        let wood_name = std::env::var("MJ3D_WOOD").unwrap_or_else(|_| "wood_dark".into());
        let wood_diffuse = images.add(load_texture(
            &format!("{tex_root}/textures/{wood_name}.jpg"),
            true,
            true,
        ));

        TableMaps {
            felt_diffuse,
            felt_normal,
            wood_diffuse,
        }
    }
}

/// 屋子：背景全景、远处的灯、桌心的方位字、三家的名牌。
fn spawn_room(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    asset_server: &AssetServer,
    pano: &PanoRig,
    assets: &TileAssets,
) {
    // 以前桌子底下只有一块平地和纯黑背景，像飘在虚空里。这里给一间屋子：
    // 木地板（10 m 见方）、桌子底下的一块地毯、四面墙。
    // 相机俯角 50° 时墙基本在画面外，但调高俯角、或按 F 切斜俯视就能看到。

    // 背景：一间真实房间的全景照片（Poly Haven CC0 的 wooden_lounge，经
    // tools/gen-hdri-backdrop.py 从 HDRI 转成 LDR 等距柱状图），做成一个
    // 从内侧看的大球。桌子和近处地面仍是 3D，远处直接交给这张实拍全景。
    // 地面：真实的一块地，而不是全景球下半截。
    //
    // 相机俯角 50° 时画面里只有"桌子 + 周围一圈地面"，所以**不需要户外全景**：
    // 一块 24 m 见方的青砖地 + 雾把边缘吃掉，比一张糊掉的照片可信得多，
    // 而且桌子终于能在地面上投下影子（以前桌子是浮在照片前面的）。
    commands.spawn((
        Mesh3d(meshes.add(Plane3d::default().mesh().size(24.0, 24.0))),
        MeshMaterial3d(materials.add(StandardMaterial {
            base_color_texture: Some(asset_server.load("textures/night_paving.jpg")),
            // 贴图就是青砖的 albedo（均值 ≈ 0.32），**不要再乘一层暗色**：
            // 原来乘了 0.52，加上贴图本身是压暗版，地面在画面上几乎是纯黑，
            // 玩家只看到"一块暗背景"，看不出是砖。夜色交给灯和雾。
            base_color: Color::srgb(0.96, 0.98, 1.0),
            // 一张贴图铺 4 m，24 m 就重复 6 次
            uv_transform: Affine2::from_scale(Vec2::splat(6.0)),
            perceptual_roughness: 0.93,
            reflectance: 0.18,
            ..default()
        })),
        Transform::from_xyz(0.0, FLOOR_Y, 0.0),
        RenderLayers::layer(0),
        // 地面本身不投影子（它是最底下那层），但**要接影子**
        NotShadowCaster,
        GroundPlane,
    ));

    // 桌下的团花地毯（`MJ3D_FLOOR_CARPET=1`）：
    // 2.4 m 见方一张铺开（不重复 —— 图案是团花，铺开会破），桌子 0.9 m 坐在正中。
    // 厚 11 mm 的一块实心：只放一张平面的话，边缘贴着地砖像一张贴纸。
    if crate::tuning::tuning().floor_carpet {
        let carpet = asset_server.load("textures/carpet_diffuse.jpg");
        let rug = Vec3::new(RUG_SIZE.x, RUG_THICK, RUG_SIZE.y);
        // 毯身：正面那张照片是正面图案，侧面用从毯子上取的一个深红，
        // 免得同一张团花在 11 mm 的边上被拉成条纹
        let body = materials.add(StandardMaterial {
            base_color: Color::srgb(0.14, 0.026, 0.022),
            perceptual_roughness: 0.94,
            reflectance: 0.05,
            ..default()
        });
        commands.spawn((
            Mesh3d(meshes.add(Cuboid::new(rug.x, rug.y, rug.z))),
            MeshMaterial3d(body),
            // 抬起 0.5 mm：底面跟地砖共面会打架（看不见，但没必要留着）
            Transform::from_xyz(0.0, FLOOR_Y + 0.0005 + rug.y / 2.0, RUG_CENTER_Z),
            RenderLayers::layer(0),
            NotShadowCaster,
        ));
        let top = materials.add(StandardMaterial {
            base_color_texture: Some(carpet),
            // 毯子只在灯池外面，压一档才不会跟桌面抢眼。实测（宽景截图取毯面均值）：
            // 1.0 时毯面 sRGB 红通道 0.279，压到 0.62 是 0.207，台呢的绿是 0.503 ——
            // 台面始终更亮，毯子只是一块偏红的底色。
            base_color: Color::srgb(
                crate::scene::env_f32("MJ3D_RUG_BRIGHT", 0.62),
                crate::scene::env_f32("MJ3D_RUG_BRIGHT", 0.62) - 0.04,
                crate::scene::env_f32("MJ3D_RUG_BRIGHT", 0.62) - 0.06,
            ),
            // 一张 4:3 的照片裁成了正方形，整幅铺一次（`tools/gen-carpet.py`）
            uv_transform: Affine2::from_scale(Vec2::ONE),
            perceptual_roughness: 0.93,
            reflectance: 0.06,
            ..default()
        });
        commands.spawn((
            Mesh3d(meshes.add(Plane3d::default().mesh().size(rug.x, rug.z))),
            MeshMaterial3d(top),
            Transform::from_xyz(0.0, FLOOR_Y + 0.0005 + rug.y + 0.0002, RUG_CENTER_Z),
            RenderLayers::layer(0),
            // 毯子接桌子的影子，但它自己不投影（影子落在它上面）
            NotShadowCaster,
        ));
    }

    // 萤火虫：4 只，**都在桌子外侧**，各自在原地小范围打转。
    //
    // 用户三轮反馈定下来的形状：
    //   1. "偶尔飞过桌面就可以了，不需要一直有；要常驻，三五只即可" —— 常驻 4 只
    //   2. "不要进桌面，太吸引注意力" —— 删掉原来横穿牌面那一只
    //   3. "像飞机，慢慢地飞，光斑巨大" —— 振幅收到 ±15 cm（原地浮动而不是巡航），
    //      面片从 7.5 cm 缩到 3.2 cm，光点直径约 16 mm
    // 亮灭是两条不同频率的正弦**相乘**再取三次方：脉冲不等间隔，所以不像呼吸灯。
    // 轨迹是时间的解析函数，不用随机数：每次启动一样，截图/录屏可复现。
    {
        let tex: Handle<Image> = asset_server.load("textures/firefly_glow.png");
        let material = materials.add(StandardMaterial {
            base_color_texture: Some(tex),
            base_color: Color::srgba(0.9, 1.0, 0.85, 1.0),
            alpha_mode: AlphaMode::Blend,
            unlit: true,
            cull_mode: None,
            ..default()
        });
        // 面片只有 32 mm，光晕本身（贴图里 alpha ≥ 1/255 的范围）占一半，
        // 实际亮起来的直径 ≈ 16 mm —— 2 m 外的 1080p 画面里约 10 px，就是"一点"。
        let quad = meshes.add(Plane3d::default().mesh().size(0.032, 0.032));
        // 位置要贴着桌面/地面的远半侧：俯角 50° 时，**高于桌面 30 cm 的东西
        // 就直接飞出画面顶部了**（相机在 0.88 m 高、往下看 50°）。
        // 所以萤火虫压得很低（离地 15~28 cm），并且都在桌子外侧（|x| 或 |z| > 0.6 m）。
        // (中心, 振幅, 角速度, 相位, 闪频, 第二个闪频)
        let specs = [
            (
                Vec3::new(1.05, 0.19, -0.62),
                Vec3::new(0.13, 0.03, 0.11),
                0.13,
                0.0,
                0.11,
                0.037,
            ),
            (
                Vec3::new(-1.12, 0.24, -0.88),
                Vec3::new(0.16, 0.03, 0.14),
                0.17,
                1.9,
                0.09,
                0.043,
            ),
            (
                Vec3::new(-0.78, 0.16, -1.28),
                Vec3::new(0.12, 0.02, 0.12),
                0.11,
                3.7,
                0.13,
                0.029,
            ),
            (
                Vec3::new(0.88, 0.27, -1.15),
                Vec3::new(0.14, 0.03, 0.11),
                0.15,
                5.1,
                0.10,
                0.041,
            ),
        ];
        for (base, amp, speed, phase, blink_hz, blink2_hz) in specs {
            let mut entity = commands.spawn((
                Transform::from_translation(base),
                Visibility::default(),
                Firefly {
                    base,
                    amp,
                    speed,
                    phase,
                    blink_hz,
                    blink2_hz,
                },
                RenderLayers::layer(0),
            ));
            entity.with_children(|parent| {
                // 两张**竖着**的交叉面片（Plane3d 默认是平躺的，得先转 90°）：
                // 从任何角度都看得见，不会转到侧面就消失
                for turn in [0.0f32, std::f32::consts::FRAC_PI_2] {
                    parent.spawn((
                        Mesh3d(quad.clone()),
                        MeshMaterial3d(material.clone()),
                        Transform::from_rotation(
                            Quat::from_rotation_y(turn)
                                * Quat::from_rotation_x(std::f32::consts::FRAC_PI_2),
                        ),
                        RenderLayers::layer(0),
                        NotShadowCaster,
                    ));
                }
            });
        }
    }

    if std::env::var("MJ3D_NO_PANO").is_err() {
        commands.spawn((
            Mesh3d(meshes.add(Sphere::new(40.0).mesh().uv(48, 24))),
            MeshMaterial3d(materials.add(StandardMaterial {
                base_color_texture: Some(asset_server.load("textures/night_sky.jpg")),
                // Bevy 的 UV 球 v 轴是从下往上，等距柱状图是从上往下（上天、下地），
                // 不翻的话照片里的地面会跑到墙上
                uv_transform: StandardMaterial::FLIP_VERTICAL,
                unlit: true,
                double_sided: true,
                cull_mode: None,
                ..default()
            })),
            pano_transform(pano),
            PanoSphere,
            // 40 m 的球把整个场景罩在里面，绝对不能进影子贴图
            NotShadowCaster,
        ));
    }

    // 屋子里的灯：挂在**画面能看到的那一侧**（桌子远端上方）。
    // 放玩家身后的话，照亮的地板全在画面外，等于没加。
    commands.spawn((
        PointLight {
            // 远处的一点灯：只要让人相信"那边还有别的东西"，别抢桌上这盏
            intensity: 12_000.0,
            color: Color::srgb(1.0, 0.84, 0.66),
            range: 12.0,
            shadow_maps_enabled: false,
            ..default()
        },
        Transform::from_xyz(-2.2, FLOOR_Y + 2.4, -2.6),
        RenderLayers::layer(0),
    ));

    // 屋子里的灯：挂在**画面能看到的那一侧**（桌子远端上方）。
    // 放玩家身后的话，照亮的地板全在画面外，等于没加。
    commands.spawn((
        PointLight {
            // 远处的一点灯：只要让人相信"那边还有别的东西"，别抢桌上这盏
            intensity: 12_000.0,
            color: Color::srgb(1.0, 0.84, 0.66),
            range: 12.0,
            shadow_maps_enabled: false,
            ..default()
        },
        Transform::from_xyz(-2.2, FLOOR_Y + 2.4, -2.6),
        RenderLayers::layer(0),
    ));

    // 桌心四个方位字已经搬到机关的正面（`mechanism.rs`）：它们不再是一张浮在台呢上的
    // 贴图，而是"藏成台呢的机关板"上的字 —— 翻转时整块板跟着翻。
    // 老的 `WindQuad` 只剩标记类型留给兼容，不再生成实体。
    // 四家的座位名牌（含自己那侧）；右边那一格是累计分，数字由 `settle::sync_totals` 摆
    for seat in 0..4 {
        commands.spawn((
            Mesh3d(assets.seat_plate_mesh.clone()),
            MeshMaterial3d(assets.seat_plate_materials[seat].clone()),
            seat_plate_pose(seat),
            RenderLayers::layer(0),
            NotShadowCaster,
            SeatPlate(seat),
        ));
    }
}

/// 桌子：台呢、木框、桌沿、桌身。
fn spawn_table(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    maps: &TableMaps,
    asset_server: &AssetServer,
) -> Handle<StandardMaterial> {
    let felt_diffuse = maps.felt_diffuse.clone();
    let felt_normal = maps.felt_normal.clone();
    let wood_diffuse = maps.wood_diffuse.clone();
    // 欢乐麻将那种观感：深木框 + 一圈微微立起的桌沿 + 台呢。
    // 原来的"一块绿板子"没有厚度感，牌像是贴在空中的。

    // 台呢：0.90×0.90，绒布贴图（布纹本身偏中性，这里上绿）
    let felt_material = materials.add(StandardMaterial {
        base_color: Color::srgb(0.115, 0.60, 0.40),
        base_color_texture: felt_diffuse.clone(),
        normal_map_texture: felt_normal.clone(),
        // 4×4 铺分：一张 1k 绒布铺满 0.9 m 太糊，铺开以后纤维才看得见
        uv_transform: Affine2::from_scale_angle_translation(
            Vec2::splat(felt_uv_scale()),
            0.0,
            Vec2::ZERO,
        ),
        perceptual_roughness: 0.88,
        ..default()
    });
    commands.spawn((
        Mesh3d(meshes.add(Plane3d::default().mesh().size(TABLE_SIZE, TABLE_SIZE))),
        MeshMaterial3d(felt_material.clone()),
        Transform::from_xyz(0.0, TABLE_TOP_Y, 0.0),
        TableRoot,
    ));
    // 机关要做成"藏在台呢里"：它们的正面必须用**同一个台呢材质**，
    // 只改 UV 偏移采样到正确的那一小块，才能做到平时完全看不出接缝。
    commands.insert_resource(FeltMaterial(felt_material.clone()));

    // 木料：桌面框、桌沿、桌身共用一套（胡桃木，颜色压深）
    // 木料：铺 2×，不然 1k 木纹摊在 1 m 长的桌沿上就糊成了纯色（看着像塑料）
    let wood = materials.add(StandardMaterial {
        base_color: Color::srgb(0.70, 0.64, 0.60),
        base_color_texture: Some(wood_diffuse),
        // 木器表面基本都刷清漆：底材别太亮、粗糙度给低，再压一层清漆高光，
        // 桌沿上就会有一条顺光的高光带 —— 这是"木头"和"塑料"的分水岭
        perceptual_roughness: 0.28,
        clearcoat: 0.30,
        clearcoat_perceptual_roughness: 0.16,
        ..default()
    });

    // 桌沿：四根压在台呢外圈、比台呢高 18 mm 的木条
    let rim_h = RIM_TOP_Y;
    let rim_w = RIM_W;
    let rim_len = TABLE_SIZE + rim_w * 2.0;
    let rim_center = TABLE_SIZE / 2.0 + rim_w / 2.0;
    for (translation, size) in [
        (
            Vec3::new(0.0, rim_h / 2.0, rim_center),
            Vec3::new(rim_len, rim_h, rim_w),
        ),
        (
            Vec3::new(0.0, rim_h / 2.0, -rim_center),
            Vec3::new(rim_len, rim_h, rim_w),
        ),
        (
            Vec3::new(rim_center, rim_h / 2.0, 0.0),
            Vec3::new(rim_w, rim_h, rim_len),
        ),
        (
            Vec3::new(-rim_center, rim_h / 2.0, 0.0),
            Vec3::new(rim_w, rim_h, rim_len),
        ),
    ] {
        commands.spawn((
            Mesh3d(meshes.add(wood_box_mesh(
                size,
                WOOD_TILE,
                if size.x >= size.z {
                    GrainAxis::X
                } else {
                    GrainAxis::Z
                },
            ))),
            MeshMaterial3d(wood.clone()),
            Transform::from_translation(translation),
        ));
    }

    // 桌身：台呢底下那一坨，给厚度和落影。顶面故意比台呢低 1 mm ——
    // 共面会跟台呢打架（z-fighting），整张桌子会看起来是木色。
    let apron_h = 0.085;
    let apron_top = TABLE_TOP_Y - 0.001;
    commands.spawn((
        Mesh3d(meshes.add(wood_box_mesh(
            Vec3::new(rim_len, apron_h, rim_len),
            WOOD_TILE,
            GrainAxis::X,
        ))),
        MeshMaterial3d(wood.clone()),
        Transform::from_xyz(0.0, apron_top - apron_h / 2.0, 0.0),
    ));
    // 桌沿外侧的挂件：托板 + 局牌（圈/局）。放在玩家右手边，不占台呢。
    // 要等木料材质建好，所以放在最后。
    crate::sideboard::spawn(commands, meshes, materials, &wood, asset_server);

    felt_material
}

/// 两台相机：主相机（透视 + 环境光 + SSAO/接触阴影）和手牌层的正交相机。
fn spawn_cameras(commands: &mut Commands, rig: &CameraRig, _aspect: f32, env: EnvMaps) {
    // 相机：眼高 1200 mm（桌面在 720 mm，所以比桌面高 480 mm）、
    // 距近边 380 mm、FOV 58°（PLAN §3）。
    //
    // 俯角：PLAN 写的是 18°（抬头看三家那一端）。实机摆下来会发现 18° 时
    // 自己的手牌和近侧牌墙都在画面下沿之外 —— 这正是 PLAN §3 警告的那个坑。
    // 默认给 35°（坐下低头看牌），M6 用鼠标/按键在 18°~50° 之间调。
    // 视角只在这一处定义（camera_transform），启动与运行时调整共用
    // 开机第一帧：要进主菜单就先站在菜单机位（不然会闪一帧打牌场景再跳过去），
    // 自动开局（`MJ3D_AUTOSTART`，验收脚本用）才用牌局的坐姿机位。
    let initial_transform = if crate::tuning::tuning().autostart {
        camera_transform(rig.pitch_deg, rig.height, rig.back, rig.overhead)
    } else {
        crate::menu::boot_camera()
    };
    // PLAN 的 58° 按水平视野理解；Bevy 的 fov 是垂直的，按 16:9 换算
    let hfov = env_f32("MJ3D_HFOV", 58.0).to_radians();
    let vfov = 2.0 * (hfov / 2.0).tan().atan2(16.0 / 9.0);

    // 诊断开关：逐项关掉相机上的特效，用来二分"谁把影子吃掉了"
    let mut camera_entity = commands.spawn((
        Camera3d::default(),
        Projection::Perspective(PerspectiveProjection {
            fov: vfov,
            ..default()
        }),
        // 环境光贴图：房间的真实光照信息（漫反射 + 柔和镜面），
        // 让牌面、木框、台呢之间开始"互相照亮"，而不是靠一盏聚光烘出来
        EnvironmentMapLight {
            diffuse_map: env.diffuse,
            specular_map: env.specular,
            intensity: env_f32("MJ3D_IBL", 220.0),
            ..default()
        },
        // SSAO 要求 MSAA 关掉，锯齿交给 FXAA（牌边是长直线，够用）
        Msaa::Off,
        initial_transform,
        // 距离雾：把 24 m 的地面边缘化进夜色里，尽头不是一条生硬的边
        DistanceFog {
            color: Color::srgb(0.035, 0.052, 0.066),
            falloff: FogFalloff::Linear {
                // 起始点要**早于**桌子远侧那一圈地：原来 5.5 m，导致桌边往外
                // 一直到 17 m 全糊成同一个雾色，地面整片消失。
                start: 3.6,
                end: 16.0,
            },
            ..default()
        },
        MainCamera,
        // 空间音频的"耳朵"。**必须自己给间距**：Bevy 默认 4 m，
        // 而我们的桌子才 0.9 m —— 用默认值等于左右不分，整体音量还会掉 10 dB 以上。
        // 0.18 m 约等于真人的两耳间距，桌面大小也匹配。
        SpatialListener::new(0.18),
    ));
    // AcesFitted 会把正对灯光的牌面顶到纯白；TonyMcMapface 的高光过渡柔和得多
    {
        camera_entity.insert(Tonemapping::TonyMcMapface);
    }
    // **主相机不再常驻 HDR/辉光**：手牌层相机（order 1，往同一个窗口叠加）跟
    // 带 `Hdr` 的主相机同帧时，手牌会被画两遍（每张牌下方多出半张，用户截图里
    // 的"残影"）。所以 HDR + 辉光改成**只在主菜单里挂**（`menu::enter` / `exit`），
    // 进牌局前就摘掉。
    // 屏幕空间环境光遮蔽 + 接触阴影：牌根、桌沿、牌与牌之间的缝会暗下去
    // 这两个是屏幕空间效果，跟光源无关。诊断开关：`MJ3D_NO_SSAO` / `MJ3D_NO_CONTACT`
    if std::env::var("MJ3D_NO_SSAO").is_err() {
        camera_entity.insert(ScreenSpaceAmbientOcclusion {
            radius: env_f32("MJ3D_SSAO_R", 0.075),
            constant_object_thickness: env_f32("MJ3D_SSAO_T", 0.012),
            ..default()
        });
    }
    if std::env::var("MJ3D_NO_CONTACT").is_err() {
        camera_entity.insert(ContactShadows {
            linear_steps: 16,
            thickness: env_f32("MJ3D_CONTACT_THICK", 0.018),
            length: env_f32("MJ3D_CONTACT_LEN", 0.06),
        });
    }
    {
        camera_entity.insert(bevy::anti_alias::fxaa::Fxaa::default());
    }
    let camera_entity = camera_entity.id();
    commands.insert_resource(MainCameraEntity(camera_entity));

    // MJ3D_NO_HAND=1：不建手牌层相机（诊断用 —— 查"第二个相机跟辉光打架"）
    if std::env::var("MJ3D_NO_HAND").is_ok() {
        commands.insert_resource(HandCameraEntity(Entity::PLACEHOLDER));
        return;
    }

    // 手牌层相机**不在启动时建**（见 `spawn_hand_camera`）：主相机一旦带 `Hdr`，
    // 再叠加第二只写同一窗口的相机，整帧就卡住。所以它跟着"牌局"这个状态来：
    // 进牌局建、离牌局删（`main.rs` 的 OnEnter/OnExit(Play)）。
    commands.insert_resource(HandCameraEntity(Entity::PLACEHOLDER));
}

/// 手牌层相机：正交投影（没有灭点），只渲染第 1 层，叠在主画面上。
///
/// **为什么它是可建可删的**：主菜单要在主相机上开 HDR + 辉光（灯要发光），
/// 而 HDR 的主相机 + 另一只叠在同一窗口的相机 = 渲染卡死（0.20.1 实测）。
/// 主菜单不需要手牌，进牌局才建。
pub fn spawn_hand_camera(
    commands: &mut Commands,
    windows: &Query<&Window, With<PrimaryWindow>>,
) {
    let aspect = window_aspect(windows);
    let (_, view_h) = hand_view(aspect);
    let hand_camera = commands
        .spawn((
            Camera3d::default(),
            hand_projection(aspect),
            Camera {
                order: 1,
                clear_color: ClearColorConfig::None,
                // **关掉 MSAA writeback**：这只"叠在主画面上、不清屏"的相机按 Auto
                // 会把上一帧的主纹理拷过来（里面已经有上一帧的手牌），于是手牌出现
                // 重影（用户截图里的"残影"就是这么来的）。两边都是 Msaa::Off，
                // 根本没东西要写回。
                msaa_writeback: bevy::camera::MsaaWriteback::Off,
                ..default()
            },
            Msaa::Off,
            RenderLayers::layer(1),
            hand_camera_transform(view_h),
            AmbientLight {
                color: kelvin_color(env_f32("MJ3D_HAND_KELVIN", 4000.0)),
                brightness: env_f32("MJ3D_HAND_AMBIENT", 25.0),
                ..default()
            },
            HandCamera,
        ))
        .id();
    bevy::log::info!("建手牌层相机 {hand_camera:?}");
    commands.insert_resource(HandCameraEntity(hand_camera));
}

/// 进牌局：建手牌层相机（主菜单里它是没有的，见 `spawn_hand_camera` 的说明）
pub fn enter_play_camera(mut commands: Commands, windows: Query<&Window, With<PrimaryWindow>>) {
    spawn_hand_camera(&mut commands, &windows);
}

/// 离牌局：删手牌层相机
pub fn leave_play_camera(
    mut commands: Commands,
    cam: Res<HandCameraEntity>,
    mut came: ResMut<crate::menu::CameFromPlay>,
    table: Option<Res<crate::play::Table>>,
) {
    // 退出写盘：这一局的牌谱 + 系列赛的账。关掉程序再开，主菜单会显示「继续对局」。
    bevy::log::info!(
        "离场：有 Table = {}，日志 {} 条，阶段 {:?}",
        table.is_some(),
        table.as_deref().map(|t| t.game.log.len()).unwrap_or(0),
        table.as_deref().map(|t| t.game.phase),
    );
    save_session(table.as_deref());
    despawn_hand_camera(&mut commands, cam.0);
    // 记一笔"刚从牌局出来"：主菜单据此把**反向过渡**演一遍（从坐姿退出来）
    came.0 = true;
}

/// 把这一局写到磁盘（`resume.json`）。两条路都走它：
///
/// - `OnExit(Play)`：回主菜单（用户按 Esc 或者去点「退出」）；
/// - `AppExit`：直接关窗口 —— 这条路以前**不写盘**，用户"关掉窗口再开"就白打了。
///
/// 一将打完就不存，顺手把旧存档删掉：否则下次启动主菜单会冒出「继续对局」，
/// 点进去是一个已经打完的局。
pub fn save_session(table: Option<&crate::play::Table>) {
    if table.is_some_and(|t| t.series.match_over) {
        crate::resume::clear();
        info!("一将打完，清掉中途存档");
        return;
    }
    let Some(table) = table.filter(|t| crate::resume::should_save(&t.game)) else {
        return;
    };
    let mut record = table.record.clone();
    record.hash = table.game.state_hash();
    let saved = crate::resume::Saved {
        record,
        round_no: table.series.round_no,
        zhuang_done: table.series.zhuang_done,
        carry: table.series.carry,
        match_over: table.series.match_over,
    };
    match crate::resume::save(&saved) {
        Some(path) => info!("退出写盘：{}（{} 手）", path.display(), saved.record.steps.len()),
        None => warn!("退出写盘失败（配置目录写不进去？）"),
    }
}

/// `AppExit` 一来就写盘。
///
/// 为什么不能只靠 `OnExit(Play)`：关窗口的时候状态机不跑 —— `AppExit` 是一帧里
/// 最后才被处理的，`OnExit` 永远等不到。用户实测："我退出游戏，然后再进入" ——
/// 他是点窗口的 X，那条路上以前一个字节都没写。
pub fn save_on_exit(mut exits: MessageReader<AppExit>, table: Option<Res<crate::play::Table>>) {
    if !exits.read().any(|e| *e == AppExit::Success) {
        return;
    }
    if table.is_some() {
        info!("关程序：先把这一局写到磁盘");
    }
    save_session(table.as_deref());
}

/// 删掉手牌层相机（离场时）
pub fn despawn_hand_camera(commands: &mut Commands, cam: Entity) {
    if cam != Entity::PLACEHOLDER {
        commands.entity(cam).despawn();
    }
    commands.insert_resource(HandCameraEntity(Entity::PLACEHOLDER));
}

/// 可调光源的名字，下标就是 HUD 里按 1..4 的顺序。
pub const LAMP_NAMES: [&str; 5] = ["吊灯", "主光", "月光", "补光", "手牌"];

/// 灯的数量。加第 5 盏"手牌"是因为：手牌在独立图层（layer 1）上，
/// 肉眼却受**全局环境光**和牌身倒角受光的影响 —— 它需要一套自己的灯，
/// 而不是靠场景灯漏过来。
pub const LAMP_COUNT: usize = LAMP_NAMES.len();

/// 挂在可调光源上。调光工具靠它找实体、记出厂强度。
#[derive(Component)]
pub struct Tunable {
    pub idx: usize,
    /// 出厂强度：点光用 `intensity`，方向光用 `illuminance`
    pub base: f32,
}

/// `MJ3D_LIGHT_TUNE=1` 时的实时调光状态（用户手动调灯用，正常游戏不启用）。
///
/// 为什么要有：光源一旦多起来，"调亮一点"就分不清是谁的功劳 —— 六盏灯互相补，
/// 提哪一盏都看不出变化。这里把每盏灯变成独立可开关、可倍率，从全关开始一盏盏加。
#[derive(Resource)]
pub struct LightTuner {
    pub sel: usize,
    pub scale: [f32; LAMP_COUNT],
    pub on: [bool; LAMP_COUNT],
    /// 每盏灯的色温（K）。象牙发黄就是**色温 + 强度**两件事一起造成的：
    /// 一盏 2700K 的灯当唯一光源，白牌必然变黄（实测 R−B 偏到 +31）。
    pub kelvin: [f32; LAMP_COUNT],
    /// 每盏灯的**物理位置**（米，世界坐标）。灯摆在哪决定了三件事：
    /// 光池落在哪、影子往哪铺、色温怎么爬。所以这是第一个要能调的。
    ///
    /// - 吊灯（idx 0）：位置锁在**桌面正中央**，只调高度 `y`（用户："吊灯位于桌面
    ///   中央的正上方，位置上我只调整高度"）。点光的位置直接决定光池和影子方向。
    /// - 方向光（idx 1..3）：三轴都能动。方向光没有距离衰减，所以位置只决定**朝向**，
    ///   但改成直接给坐标比给方位/仰角直观 —— 用户要的是"调到左前方"，不是"145°"。
    pub pos: [Vec3; LAMP_COUNT],
    /// 方向光看向哪里。桌面的灯都看向桌心；**手牌灯要看向手牌**，
    /// 否则朝桌心看会让它从一个俯角打在手牌上，跟桌面灯一个方向。
    pub target: [Vec3; LAMP_COUNT],
}

/// 吊灯的默认高度（世界坐标 y）。地板在 -0.72、桌面在 0，所以这大约是桌上 1.23 m。
const LAMP_HEIGHT: f32 = -0.72 + 1.95;

impl LightTuner {
    pub fn enabled() -> bool {
        std::env::var("MJ3D_LIGHT_TUNE").is_ok()
    }

    /// 初始倍率可以先用环境变量给好（`MJ3D_L_lamp=0` 之类），省得每次开机再按一遍。
    pub fn from_env() -> Self {
        // 倍率默认值就是这个灯最终的相对强度。吊灯默认 **1.60** —— 这是用户调好
        // 的那一档（95000 × 1.60 = 152000），不是 1.0。
        let m = |name: &str, default: f32| {
            std::env::var(format!("MJ3D_L_{name}"))
                .ok()
                .and_then(|v| v.parse().ok())
                .unwrap_or(default)
        };
        // 位置用 `MJ3D_<NAME>`（KEY_X / LAMP_Y / ...）。
        // 之前这里拼的是 `MJ3D_A_{name}`，于是 `MJ3D_LAMP_Y`、`MJ3D_KEY_X` 这些
        // 一个都没生效 —— 测"灯高对光池的影响"时三档数值完全一样才发现。
        let a = |name: &str, default: f32| {
            std::env::var(format!("MJ3D_{name}"))
                .ok()
                .and_then(|v| v.parse().ok())
                .unwrap_or(default)
        };
        let k = |name: &str, default: f32| {
            std::env::var(format!("MJ3D_K_{name}"))
                .ok()
                .and_then(|v| v.parse().ok())
                .unwrap_or(default)
        };
        Self {
            sel: 0,
            scale: [
                m("lamp", 1.60),
                m("key", 1.0),
                m("moon", 1.0),
                m("fill", 1.0),
                m("hand", 5.0),
            ],
            // 2026-11-17 用户手动调出来的一套：**只开吊灯**（×1.60），主光/月光/补光全关。
            // 他要的是"一盏灯罩着桌子"的单一光源，四周让阴影和雾自己暗下去。
            // 这四盏灯的开关、强度、色温、位置现在只有这一个来源（`apply_light_tune` 每帧写回），
            // 不再有"生成时一套值、调光时另一套值"的分叉。
            on: [true, false, false, false, true],
            kelvin: [
                // 用户定：4000K。3600 偏黄，象牙部分会发暖过头
                k("lamp", 4000.0),
                k("key", 6000.0),
                k("moon", 12000.0),
                k("fill", 9000.0),
                // 手牌灯的色温要跟吊灯一致，否则手牌和桌面"不是同一个房间"
                k("hand", 4700.0),
            ],
            // 方向光的默认位置就是"半径 3 m、原方位/仰角"换算出来的坐标：
            //   主光 az 145° el 57° → (-1.34, 2.52, 0.94)  玩家这一侧的左上方
            //   月光 az -39° el 35° → ( 1.91, 1.72,-1.55)  右后方，勾冷边
            //   补光 az  83° el 32° → ( 0.31, 1.59, 2.53)  玩家这一侧往回照
            pos: [
                Vec3::new(0.0, a("LAMP_Y", LAMP_HEIGHT), 0.0),
                Vec3::new(a("KEY_X", -1.34), a("KEY_Y", 2.52), a("KEY_Z", 0.94)),
                Vec3::new(a("MOON_X", 1.91), a("MOON_Y", 1.72), a("MOON_Z", -1.55)),
                Vec3::new(a("FILL_X", 0.31), a("FILL_Y", 1.59), a("FILL_Z", 2.53)),
                // 手牌灯：相机这一侧上方，往回照手牌（layer 1 专属）
                Vec3::new(a("HAND_X", -0.20), a("HAND_Y", 3.25), a("HAND_Z", 3.20)),
            ],
            target: [
                Vec3::ZERO,
                Vec3::ZERO,
                Vec3::ZERO,
                Vec3::ZERO,
                Vec3::new(0.0, HAND_OVERLAY_Y, 0.0),
            ],
        }
    }
}

/// 调光按键：1..5 选灯、`,`/`.` 减/加强度、`/` 开关当前这盏、
/// `0` 全关（从零开始）、`M` 全开、`P` 把当前倍率打到日志里（方便抄进代码）。
pub fn light_hotkeys(
    keys: Res<ButtonInput<KeyCode>>,
    mut t: ResMut<LightTuner>,
    rig: Option<Res<CameraRig>>,
    pano: Option<Res<PanoRig>>,
) {
    for (i, k) in [
        KeyCode::Digit1,
        KeyCode::Digit2,
        KeyCode::Digit3,
        KeyCode::Digit4,
        KeyCode::Digit5,
    ]
    .into_iter()
    .enumerate()
    {
        if keys.just_pressed(k) {
            t.sel = i;
        }
    }
    if keys.just_pressed(KeyCode::Slash) {
        let sel = t.sel;
        t.on[sel] = !t.on[sel];
    }
    if keys.just_pressed(KeyCode::Digit0) {
        t.on = [false; LAMP_COUNT];
    }
    if keys.just_pressed(KeyCode::KeyM) {
        t.on = [true; LAMP_COUNT];
    }
    let mut step = 0.0;
    if keys.just_pressed(KeyCode::Comma) || keys.just_pressed(KeyCode::NumpadSubtract) {
        step -= 0.1;
    }
    if keys.just_pressed(KeyCode::Period) || keys.just_pressed(KeyCode::NumpadAdd) {
        step += 0.1;
    }
    if step != 0.0 {
        let sel = t.sel;
        t.scale[sel] = (t.scale[sel] + step).clamp(0.0, 6.0);
    }
    // 色温：Z 降 X 升，步长 200K
    let mut dk = 0.0;
    if keys.just_pressed(KeyCode::KeyZ) {
        dk -= 200.0;
    }
    if keys.just_pressed(KeyCode::KeyX) {
        dk += 200.0;
    }
    if dk != 0.0 {
        let sel = t.sel;
        t.kelvin[sel] = (t.kelvin[sel] + dk).clamp(1500.0, 20000.0);
    }
    // 位置：数字小键盘推"当前选中那盏"。
    //   4/6 左右（x）、8/2 前后（z）、9/3 升/降（y），每步 5 cm。
    //   吊灯锁在桌心正上方，只认 9/3（用户："位置上我只调整高度"）。
    const STEP: f32 = 0.05;
    // 没有小键盘的机器（笔记本）用 Shift+方向键：
    //   Shift+←/→ 左右、Shift+↑/↓ 前后、PageUp/PageDown 升降。
    // 方向键平时是相机，**按住 Shift 才推灯** —— camera_control 里会跳过带 Shift 的方向键，
    // 两套不会打架。
    let shift = keys.pressed(KeyCode::ShiftLeft) || keys.pressed(KeyCode::ShiftRight);
    let mut d = Vec3::ZERO;
    if shift && keys.just_pressed(KeyCode::ArrowLeft) {
        d.x -= STEP;
    }
    if shift && keys.just_pressed(KeyCode::ArrowRight) {
        d.x += STEP;
    }
    if shift && keys.just_pressed(KeyCode::ArrowUp) {
        d.z -= STEP;
    }
    if shift && keys.just_pressed(KeyCode::ArrowDown) {
        d.z += STEP;
    }
    if keys.just_pressed(KeyCode::PageUp) {
        d.y += STEP;
    }
    if keys.just_pressed(KeyCode::PageDown) {
        d.y -= STEP;
    }
    if keys.just_pressed(KeyCode::Numpad4) {
        d.x -= STEP;
    }
    if keys.just_pressed(KeyCode::Numpad6) {
        d.x += STEP;
    }
    if keys.just_pressed(KeyCode::Numpad8) {
        d.z -= STEP;
    }
    if keys.just_pressed(KeyCode::Numpad2) {
        d.z += STEP;
    }
    if keys.just_pressed(KeyCode::Numpad9) {
        d.y += STEP;
    }
    if keys.just_pressed(KeyCode::Numpad3) {
        d.y -= STEP;
    }
    if d != Vec3::ZERO {
        let sel = t.sel;
        let mut p = t.pos[sel] + d;
        if sel == 0 {
            // 吊灯：桌心正上方，x/z 一律锁 0，只留高度
            p.x = 0.0;
            p.z = 0.0;
            p.y = p.y.clamp(0.35, 3.0);
        } else {
            p.x = p.x.clamp(-4.0, 4.0);
            p.y = p.y.clamp(0.15, 5.0);
            p.z = p.z.clamp(-4.0, 4.0);
        }
        t.pos[sel] = p;
    }
    if keys.just_pressed(KeyCode::KeyP) {
        // 一次打全：灯 + 相机 + 全景。三者是耦合的 —— 俯角一变，
        // 画面里地面/牌墙/手牌的比例全变，分开调等于盲调。
        info!(
            "灯 —— 倍率 [{:.2}, {:.2}, {:.2}, {:.2}] · 色温 [{:.0}, {:.0}, {:.0}, {:.0}] · 开关 {:?}",
            t.scale[0],
            t.scale[1],
            t.scale[2],
            t.scale[3],
            t.kelvin[0],
            t.kelvin[1],
            t.kelvin[2],
            t.kelvin[3],
            t.on
        );
        for (i, name) in LAMP_NAMES.iter().enumerate() {
            info!(
                "  {name} 位置 ({:.2}, {:.2}, {:.2})",
                t.pos[i].x, t.pos[i].y, t.pos[i].z
            );
        }
        if let Some(r) = rig.as_deref() {
            info!(
                "相机 —— 俯角 {:.0}° · 眼高 {:.2} m · 离近边 {:.2} m · 斜俯视 {}",
                r.pitch_deg,
                r.height,
                r.back,
                if r.overhead { "开" } else { "关" }
            );
        }
        if let Some(p) = pano.as_deref() {
            info!(
                "全景 —— 偏航 {:.0}° · 俯仰 {:.0}° · 侧倾 {:.0}°",
                p.yaw_deg, p.pitch_deg, p.roll_deg
            );
        }
    }
}

/// 把调光状态写回光源。每帧都很便宜（4 个实体），不用脏标记。
pub fn apply_light_tune(
    t: Res<LightTuner>,
    mut lights: Query<(
        &Tunable,
        Option<&mut SpotLight>,
        Option<&mut DirectionalLight>,
        &mut Transform,
    )>,
) {
    for (tag, spot, dir, mut transform) in &mut lights {
        let k = t.scale[tag.idx] * if t.on[tag.idx] { 1.0 } else { 0.0 };
        let want = tag.base * k;
        let color = kelvin_color(t.kelvin[tag.idx]);
        if let Some(mut sp) = spot {
            if sp.intensity != want {
                sp.intensity = want;
            }
            if sp.color != color {
                sp.color = color;
            }
            // 聚光：只挪位置，朝向固定朝下（吊灯就是垂直照下来的）
            let want_tf = Transform::from_translation(t.pos[tag.idx])
                .with_rotation(Quat::from_rotation_x(-std::f32::consts::FRAC_PI_2));
            if transform.translation != want_tf.translation
                || transform.rotation != want_tf.rotation
            {
                *transform = want_tf;
            }
        }
        if let Some(mut d) = dir {
            if d.illuminance != want {
                d.illuminance = want;
            }
            if d.color != color {
                d.color = color;
            }
            // 方向光：位置只决定朝向（没有距离衰减），所以把灯摆在 pos、看向桌心。
            // pos 退化到桌心正上方时 looking_at 会退化，给一个兜底位置。
            let from = if t.pos[tag.idx].length() < 0.05 {
                Vec3::new(0.0, 1.0, 0.05)
            } else {
                t.pos[tag.idx]
            };
            let want_tf = Transform::from_translation(from).looking_at(t.target[tag.idx], Vec3::Y);
            if transform.translation != want_tf.translation
                || transform.rotation != want_tf.rotation
            {
                *transform = want_tf;
            }
        }
    }
}

/// 灯：手牌层的专用灯 + 台面四盏（吊灯 / 主光 / 月光 / 补光）。
///
/// **从六盏砍到四盏。** 原来还有"冷色侧光""补光 2""左右两侧低角度光"三盏，
/// 都是早期为了"牌背别发黑"加的补丁；补丁互相叠着，最后没有一盏说得清自己
/// 在画面里负责什么。现在只剩：
///
/// | 灯 | 作用 | 能不能投影子 |
/// |---|---|---|
/// | 吊灯 | 唯一的主照明，1/r² 衰减才有"光池" | 不能（点光影子 6 面太贵） |
/// | 主光 | 造型 + 牌在台呢上的接触影子 | 能，级联只覆盖桌子 |
/// | 月光 | 冷边光，把桌沿/牌背从背景里勾出来 | 不能 |
/// | 补光 | 提一点竖面（AI 牌背），免得死黑 | 不能 |
fn spawn_lights(commands: &mut Commands) {
    // —— 手牌层专用光：只作用于 layer 1，跟场景灯互不影响 ——
    //
    // 手牌层是独立的"拟真 UI 面板"：只吃这盏灯 + 全局环境光，场景灯一律看不到
    // layer 1，所以画面主光怎么调都不会影响手牌亮度；但方位要跟主光一致，
    // 否则手牌和桌面的明暗方向不一致，一眼就假。
    let hand_light = env_f32("MJ3D_HAND_LIGHT", 900.0);
    commands.spawn((
        DirectionalLight {
            color: key_color(),
            illuminance: hand_light,
            shadow_maps_enabled: false,
            ..default()
        },
        // 第 5 盏：手牌层专用。调光灯能单独开关/调它，不跟场景灯混在一起
        Tunable {
            idx: 4,
            base: hand_light,
        },
        RenderLayers::layer(1),
        Transform::from_xyz(
            env_f32("MJ3D_HAND_X", -0.9),
            env_f32("MJ3D_HAND_Y", HAND_OVERLAY_Y + 0.7),
            env_f32("MJ3D_HAND_Z", 1.6),
        )
        .looking_at(Vec3::new(0.0, HAND_OVERLAY_Y, 0.0), Vec3::Y),
    ));

    // —— 1. 吊灯：暖、罩着桌子，光会漏到地上一圈 ——
    //
    // 用**聚光**而不是点光：点光的阴影是立方（6 面），而且实测在 0.20.1 里
    // 只有当"灯本身被某个相机看见"时才会算可见集 —— 我们的灯挂在相机上方，
    // 永远不在视锥里，于是它的影子从来不存在（固定种子 A/B 像素差 0.0）。
    // 聚光只有 1 面阴影贴图，还便宜 6 倍。
    let lamp = env_f32("MJ3D_LANTERN", 95_000.0);
    commands.spawn((
        SpotLight {
            intensity: lamp,
            color: kelvin_color(env_f32("MJ3D_LANTERN_KELVIN", 4000.0)),
            range: env_f32("MJ3D_LANTERN_RANGE", 3.2),
            // 光锥：内 31°、外 54°。外角要够大才罩得住整张桌子（灯高 1.23 m 时
            // 外角 54° 对应半径 1.69 m，桌子半宽 0.45 m 加上桌沿绰绰有余），
            // 内角决定"光池中心有多平"，外角决定边缘多软。
            inner_angle: env_f32("MJ3D_LAMP_INNER", 0.55),
            outer_angle: env_f32("MJ3D_LAMP_OUTER", 0.95),
            shadow_maps_enabled: std::env::var("MJ3D_LAMP_SHADOW")
                .map(|v| v != "0")
                .unwrap_or(true),
            shadow_depth_bias: env_f32("MJ3D_LAMP_BIAS", 0.005),
            shadow_normal_bias: env_f32("MJ3D_LAMP_NORMAL", 0.05),
            ..default()
        },
        // 换成聚光的时候漏了这个组件 —— 调光工具就找不到这盏灯，
        // 表现是"吊灯的开关/强度/高度全都没反应"。灯和调光工具的桥就是它。
        Tunable { idx: 0, base: lamp },
        RenderLayers::layer(0),
        // **别用 looking_at(桌心)**：灯就在桌心正上方，forward = -Y 与 up = +Y 共线，
        // look_at 会退化（结果可能是 NaN 或任意朝向）。直接给"朝下"的旋转：
        // 相机/灯沿着 -Z 看，绕 X 转 -90° 就是 -Y。
        Transform::from_xyz(0.0, LAMP_HEIGHT, 0.0)
            .with_rotation(Quat::from_rotation_x(-std::f32::consts::FRAC_PI_2)),
    ));

    // —— 2. 主光：斜着照下来，牌在台呢上的影子全靠它 ——
    //
    // 为什么是方向光：Bevy 0.20 里聚光灯完全不投影（同样的参数放在
    // `examples/shadow_probe.rs` 里连一个 15 cm 方块都没有影子，方向光却正常）。
    let key = env_f32("MJ3D_KEY", 260.0);
    commands.spawn((
        DirectionalLight {
            illuminance: key,
            color: key_color(),
            // `MJ3D_NO_KEY_SHADOW=1` 关掉投影（诊断用：判断"影子有问题"是不是投影贴图）
            shadow_maps_enabled: std::env::var("MJ3D_NO_KEY_SHADOW").is_err(),
            shadow_depth_bias: env_f32("MJ3D_SHADOW_BIAS", 0.0003),
            shadow_normal_bias: env_f32("MJ3D_SHADOW_NORMAL", 0.02),
            ..default()
        },
        Tunable { idx: 1, base: key },
        // 灯放在**左前上方**：影子朝右后方落，整桌都能看见。
        Transform::from_xyz(-1.15, 2.15, 0.75).looking_at(Vec3::new(0.0, 0.0, -0.05), Vec3::Y),
        // 阴影只覆盖桌子这一小块：级联半径按 1 m 量级给，texel 才够细
        bevy::light::CascadeShadowConfigBuilder {
            num_cascades: 2,
            minimum_distance: 0.4,
            maximum_distance: 3.0,
            first_cascade_far_bound: 1.2,
            ..default()
        }
        .build(),
        RenderLayers::layer(0),
    ));

    // —— 3. 月光：冷、弱、从右后方来，只负责勾一道冷边 ——
    let moon = env_f32("MJ3D_MOON", 340.0);
    commands.spawn((
        DirectionalLight {
            illuminance: moon,
            color: Color::srgb(0.62, 0.74, 1.0),
            shadow_maps_enabled: false,
            ..default()
        },
        Tunable { idx: 2, base: moon },
        Transform::from_xyz(3.0, 2.6, -2.4).looking_at(Vec3::ZERO, Vec3::Y),
    ));

    // —— 4. 补光：从玩家这一侧往回照，提住 AI 的牌背（竖面） ——
    let fill = env_f32("MJ3D_FILL", 55.0);
    commands.spawn((
        DirectionalLight {
            illuminance: fill,
            color: Color::srgb(0.78, 0.86, 1.0),
            shadow_maps_enabled: false,
            ..default()
        },
        Tunable { idx: 3, base: fill },
        Transform::from_xyz(0.4, 2.2, 3.5).looking_at(Vec3::new(0.0, 0.0, -0.3), Vec3::Y),
        RenderLayers::layer(0),
    ));
}

/// 最小影子场景：一块地板 + 一个方块 + 一盏方向光。
///
/// 跟 `examples/shadow_probe.rs` 内容一致，但跑在**主 app 的插件配置**里 ——
/// 用来判断"没有影子"是场景问题还是 app 的插件/资源问题。
pub fn setup_shadow_scene(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    commands.spawn((
        Camera3d::default(),
        Msaa::Off,
        Transform::from_xyz(0.0, 1.2, 1.8).looking_at(Vec3::new(0.0, 0.1, 0.0), Vec3::Y),
    ));
    commands.spawn((
        Mesh3d(meshes.add(Plane3d::default().mesh().size(4.0, 4.0))),
        MeshMaterial3d(materials.add(StandardMaterial {
            base_color: Color::srgb(0.35, 0.55, 0.38),
            perceptual_roughness: 0.9,
            ..default()
        })),
    ));
    commands.spawn((
        Mesh3d(meshes.add(Cuboid::new(0.15, 0.15, 0.15))),
        MeshMaterial3d(materials.add(StandardMaterial {
            base_color: Color::WHITE,
            perceptual_roughness: 0.4,
            ..default()
        })),
        Transform::from_xyz(0.0, 0.075, 0.0),
    ));
    commands.spawn((
        DirectionalLight {
            illuminance: 6000.0,
            shadow_maps_enabled: true,
            ..default()
        },
        Transform::from_xyz(1.2, 2.0, 1.2).looking_at(Vec3::ZERO, Vec3::Y),
    ));
}

/// 牌面验收场景：34 张牌排成一堵墙，正面朝相机。
///
/// M5 的验收要求"截图里 34 种牌面都能一眼认出"。这是那张图。
pub fn setup_faces_scene(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    asset_server: Res<AssetServer>,
) {
    let assets = TileAssets::load(&asset_server, &mut meshes, &mut materials);

    let single = std::env::var("MJ3D_SINGLE").is_ok();
    let cols = if single { 1 } else { 9 };
    let rows = if single { 1 } else { 4 };
    let pitch_x = 0.030;
    let pitch_y = 0.040;
    let tile_count = if single { 1 } else { 34 };
    for id in 0..tile_count {
        let col = id % cols;
        let row = id / cols;
        let x = (col as f32 - (cols as f32 - 1.0) / 2.0) * pitch_x;
        let y = ((rows as f32 - 1.0) / 2.0 - row as f32) * pitch_y + 0.1;
        spawn_tile(
            &mut commands,
            &assets,
            Tile::new(id as u8),
            Transform::from_xyz(x, y, 0.0),
            TileSpec::face_up(None),
        );
    }

    commands.spawn((
        Camera3d::default(),
        Projection::Perspective(PerspectiveProjection {
            fov: 58f32.to_radians(),
            ..default()
        }),
        Transform::from_xyz(0.0, 0.1, 0.30).looking_at(Vec3::new(0.0, 0.1, 0.0), Vec3::Y),
    ));
    commands.spawn((
        DirectionalLight {
            illuminance: 6000.0,
            ..default()
        },
        Transform::from_xyz(0.3, 0.6, 0.8).looking_at(Vec3::ZERO, Vec3::Y),
    ));
    commands.insert_resource(assets);
}

// --- 摆牌位置（play.rs 按牌局状态用） ---------------------------------

/// 手牌第 `index` 张（共 `count` 张）在桌面上的位姿（立着、面向该座位）。
pub fn hand_pose(seat: usize, index: usize, count: usize) -> Transform {
    hand_transform(seat, index, count)
}

/// 报听后扣倒的手牌：躺平、背朝上，还摆在自己手牌那一行。
///
/// 朝向跟牌墙一样（绕 X 转 +90°），所以看到的就是一片牌背 —— 真牌桌上
/// 报了听就把牌扣下，等那张牌来。
pub fn hand_lay_pose(seat: usize, index: usize, count: usize) -> Transform {
    let offset = hand_row_offset(index, count, 0.0);
    let inset = TABLE_SIZE / 2.0 - HAND_INSET;
    let local = Vec3::new(offset, TILE_T / 2.0, inset);
    let pos = seat_facing(seat) * local;
    let rot = seat_facing(seat) * Quat::from_rotation_x(PI / 2.0);
    Transform::from_translation(pos + Vec3::Y * TABLE_TOP_Y).with_rotation(rot)
}

/// 报听后扣倒的牌**摊开**时：还是躺平，但面朝上（跟副露同一个朝向）。
pub fn hand_reveal_pose(seat: usize, index: usize, count: usize) -> Transform {
    let offset = hand_row_offset(index, count, 0.0);
    let inset = TABLE_SIZE / 2.0 - HAND_INSET;
    let local = Vec3::new(offset, TILE_T / 2.0, inset);
    let pos = seat_facing(seat) * local;
    let rot = seat_facing(seat) * Quat::from_rotation_x(-PI / 2.0);
    Transform::from_translation(pos + Vec3::Y * TABLE_TOP_Y).with_rotation(rot)
}

/// 副露：躺平在自己手牌前面一行。`leading` 是这一组之前所有副露占的格数。
pub fn meld_pose(seat: usize, leading: usize, tile_index: usize, tiles: usize) -> Transform {
    // 一组副露最多 4 张，加上组间 1 格空隙
    let slot = leading + tile_index;
    let offset = -0.40 + slot as f32 * MELD_PITCH;
    // 副露躺在手牌与牌墙之间的那条缝里（欢乐麻将也是压在自家手牌前方）。
    // 位置得跟着牌算：手牌前沿 - 一点缝 - 半张牌长，牌放大以后才不会被手牌压住。
    let hand_front = TABLE_SIZE / 2.0
        - HAND_INSET
        - (TILE_T / 2.0 + TILE_H / 2.0 * HAND_TILT_DEG.to_radians().sin());
    let local = Vec3::new(offset, TILE_T / 2.0, hand_front - 0.005 - TILE_H / 2.0);
    let pos = seat_facing(seat) * local;
    // 躺平、面朝上：绕 x 轴 -90°
    let rot = seat_facing(seat) * Quat::from_rotation_x(-PI / 2.0);
    let _ = tiles;
    Transform::from_translation(pos + Vec3::Y * TABLE_TOP_Y).with_rotation(rot)
}

/// 弃牌：每家 6 张一行，朝各自方向；行数够了往桌心方向再开一行。
/// 弃牌区第一排摆几张。前两排先横着摆满，再一列一对地往右边加。
const DISCARD_BASE_COLS: usize = 6;

/// 第 `index` 张弃牌落在(第几排, 第几列, 这一块一共几列)。
///
/// **永远只摆两排。** 再往里 45 mm 就是桌心那五块机关牌了 —— 记分牌翻起来是
/// 一块 1 cm 厚的象牙钮，弃牌会从牌身上穿过去
/// （用户 2026-11-18："台呢分数牌与弃牌穿模了"）。
/// 实测单家一局最多 19 张弃牌（200 局 / 800 次），两排装得下，所以张数多了是
/// **加宽**，不是往里加深。
///
/// 前 12 张的摆法跟以前一模一样（横着摆满两排），多的那几张一列一对补在右边，
/// 这样"这一张算哪一排"永远不会因为张数变了而改 —— 否则加列时会有牌从内排
/// 跳到外排去。
fn discard_slot(index: usize, total: usize) -> (usize, usize, usize) {
    let extra = total.saturating_sub(2 * DISCARD_BASE_COLS);
    let cols = DISCARD_BASE_COLS + extra.div_ceil(2);
    if index < 2 * DISCARD_BASE_COLS {
        (index / DISCARD_BASE_COLS, index % DISCARD_BASE_COLS, cols)
    } else {
        // 先补内排、再补外排，一对一对往右长
        let k = index - 2 * DISCARD_BASE_COLS;
        (1 - k % 2, DISCARD_BASE_COLS + k / 2, cols)
    }
}

pub fn discard_pose(seat: usize, index: usize, total: usize) -> Transform {
    let (row, col, cols) = discard_slot(index, total);
    let offset = (col as f32 - (cols as f32 - 1.0) / 2.0) * DISCARD_PITCH;
    let inward = row as f32 * DISCARD_ROW;
    let local = Vec3::new(
        offset,
        TILE_T / 2.0,
        // 弃牌必须落在牌墙**内侧**：墙在 0.238，牌 36 mm 长，所以从 0.185 起
        TABLE_SIZE / 2.0 - HAND_INSET - 0.18 - inward,
    );
    let pos = seat_facing(seat) * local;
    let rot = seat_facing(seat) * Quat::from_rotation_x(-PI / 2.0);
    Transform::from_translation(pos + Vec3::Y * TABLE_TOP_Y).with_rotation(rot)
}

/// 收拢后的弃牌：一局结束，把**赢家那侧**的弃牌推到两边，中间让给结算牌。
///
/// 为什么不收起来：一局打完是要复盘的（用户的四步里第三步就是"复盘自己这局的胜算"），
/// 消失的弃牌等于把复盘材料扔了。所以是**推开**，不是淡出。
///
/// 左半边（沿桌沿的负方向）放前一半、右半边放后一半；每边三列、往外加行 ——
/// 中间空出来的宽度按 `DISCARD_PITCH` 算：(0.175 - 1.5×0.032) × 2 ≈ 254 mm，
/// 刚好放一排 40 mm 的结算牌（5 块 + 缝）。
pub const DISCARD_GATHER_SHIFT: f32 = 0.175;

/// 收拢弃牌要给它让出多宽的中间带子（半宽，米）。
///
/// 一块弃牌 31 mm、结算牌最宽 40 mm —— 45 mm 差不多是一张半牌，两组分开看得清。
pub const DISCARD_CLEARANCE: f32 = 0.045;

pub fn discard_pose_gathered(seat: usize, index: usize, total: usize, band_half: f32) -> Transform {
    let half = total.div_ceil(2);
    let (side, k) = if index < half {
        (-1.0, index)
    } else {
        (1.0, index - half)
    };
    // 每边超过 12 张才加一列（一局通常打不到 24 张，加列会让中间变窄）
    let cols = if half > 12 { 4 } else { 3 };
    let col = (k % cols) as f32;
    let row = (k / cols) as f32;
    // 让多宽**按结算牌那一排的实际宽度算**：写死 175 mm 的时候，4 番以上那排牌
    // 就直接戳进弃牌里了（用户 2026-11-18："侧边玩家胡牌后，弃牌区让开的空间不够"）。
    // 让完的"最近边" = 结算牌半宽 + `DISCARD_CLEARANCE`。
    //
    // 上限：两组弃牌得还留在台呢上。番数多到那排牌自己比整条带子还长的时候，
    // 只能退化成"挤一点"（一张牌上 10 番本来也摆不下，得换两排 —— 还没做）。
    let room = TABLE_SIZE / 2.0
        - (cols as f32 - 1.0) / 2.0 * DISCARD_PITCH
        - TILE_W / 2.0
        - 0.005;
    let shift = (band_half + DISCARD_CLEARANCE + DISCARD_PITCH + TILE_W / 2.0)
        .max(DISCARD_GATHER_SHIFT)
        .min(room);
    let offset = side * shift + (col - (cols as f32 - 1.0) / 2.0) * DISCARD_PITCH;
    let local = Vec3::new(
        offset,
        TILE_T / 2.0,
        TABLE_SIZE / 2.0 - HAND_INSET - 0.18 - row * DISCARD_ROW,
    );
    let pos = seat_facing(seat) * local;
    let rot = seat_facing(seat) * Quat::from_rotation_x(-PI / 2.0);
    Transform::from_translation(pos + Vec3::Y * TABLE_TOP_Y).with_rotation(rot)
}

/// 牌墙某一段：躺平、背朝上，围着桌心一圈。
/// `layer` = 0 是下层，1 是上层（真牌墙是两墩叠起来的）。
pub fn wall_pose(side: usize, index: usize, count: usize, layer: usize) -> Transform {
    // 每一段都从 -半长 这一端排起：牌的位置只跟它是整副牌里的第几张有关，
    // 被取走的牌就留下一个缺口（那正是取牌的位置）
    let _ = count;
    let offset = -WALL_HALF_SIDE + index as f32 * TILE_PITCH;
    let local = Vec3::new(offset, TILE_T / 2.0 + layer as f32 * TILE_T, WALL_RING);
    let pos = seat_facing(side) * local;
    let rot = seat_facing(side) * Quat::from_rotation_x(PI / 2.0);
    Transform::from_translation(pos + Vec3::Y * TABLE_TOP_Y).with_rotation(rot)
}

/// 一圈牌墙里每一段摆多少张（17 墩 = 34 张）。四段合起来是整副 136 张。
pub const WALL_SIDE_TILES: usize = 34;

/// 整副牌墙的张数
pub const WALL_TOTAL: usize = WALL_SIDE_TILES * 4;

/// 牌墙一圈的取牌顺序：**顺时针**，从自己面前那段起，走左手边。
///
/// 座位 0 面朝 -z，屏幕上"上"就是 -z、"右"就是 +x。所以顺时针是
/// 近（自己）→ 左 → 对 → 右。原来按 0,1,2,3 排是逆时针，反了。
const WALL_CLOCKWISE: [usize; 4] = [0, 3, 2, 1];

/// 牌墙里第 `index` 张在桌上的位置。
///
/// 牌墙是**一条线**，不是四堆：引擎从队头一张张取，一段取完再取下一段
/// （`Game::wall` 就是个队列）。所以位置只跟"整副牌里的第几张"有关 ——
/// 已经取走的位置就空着，那正是取牌的地方；剩下多少张不影响它们摆哪儿。
///
/// 两条规矩：
/// - **顺时针**一圈（近 → 左 → 对 → 右），一段之内也顺着这个方向走，
///   所以取牌点在桌沿上是连续移动的，不会跳段走回头路。
/// - **一墩先取上面那张，再取下面那张**。反过来先取下面的话，上面那张就悬空了。
///
/// 发牌、摸牌、牌墙渲染全都用这一个映射，三处不会各算一套。
///
/// `dealer` 决定从**哪一段**开牌：真实牌桌上牌墙是在庄家面前破开的，
/// 所以顺时针那一圈从庄家面前起算（庄家换人，整圈位置跟着转）。
pub fn wall_slot(index: usize, dealer: usize) -> Option<Transform> {
    if index >= WALL_TOTAL {
        return None;
    }
    let segment = index / WALL_SIDE_TILES;
    // 段内倒着数：顺时针走的时候，下一段的起点正好接上一段的终点
    let within = WALL_SIDE_TILES - 1 - (index % WALL_SIDE_TILES);
    let side = (dealer + WALL_CLOCKWISE[segment]) % 4;
    let stack = within / 2;
    // 上层（1）先取，然后才是下层（0）。`within` 是倒着数的，所以 33%2=1 正好是上层
    let layer = within % 2;
    Some(wall_pose(side, stack, WALL_SIDE_TILES, layer))
}

/// 第 `slot` 格是这一墩的上层（1）还是下层（0）。
#[cfg(test)]
pub fn wall_layer(slot: usize) -> usize {
    (WALL_SIDE_TILES - 1 - (slot % WALL_SIDE_TILES)) % 2
}

/// 跟 `slot` 同一墩的另一张。
#[cfg(test)]
pub fn wall_partner(slot: usize) -> usize {
    if wall_layer(slot) == 1 {
        slot + 1
    } else {
        slot - 1
    }
}

/// 队尾补张（杠后补牌）第 `k` 张（从 0 起）占的那一格。
///
/// 队尾是**倒着拆墩**的：先拿最后一墩的上层，再拿下层，然后前一墩……
/// 要是不按墩拆，直接按序号从 135 往回数，第一张就是下层 ——
/// 上层那张当场悬空（踩过：一局结束墙尾漂着一张牌）。
pub fn wall_back_taken(k: usize) -> usize {
    let stack = k / 2;
    // 每墩两张，上层（+0）先走
    WALL_TOTAL - 2 * (stack + 1) + (k % 2)
}

/// 现在牌墙里还剩哪几格：队头取走 `front` 张、队尾补走 `back` 张之后。
///
/// 返回的格子按"从队头到队尾"排：`slots[i]` 就是牌墙里第 `i` 张（从队头数）该摆的位置。
pub fn wall_survivors(front: usize, back: usize) -> Vec<usize> {
    let mut gone = [false; WALL_TOTAL];
    for hole in gone.iter_mut().take(front.min(WALL_TOTAL)) {
        *hole = true;
    }
    for k in 0..back {
        if let Some(s) = gone.get_mut(wall_back_taken(k)) {
            *s = true;
        }
    }
    // 取牌的先后只跟位置有关，剩多少张不影响它们摆哪儿（见 `wall_slot`）
    let left = WALL_TOTAL.saturating_sub(front).saturating_sub(back);
    let mut slots: Vec<usize> = (0..WALL_TOTAL).filter(|s| !gone[*s]).collect();
    slots.truncate(left);
    slots
}

/// 桌沿木条的高度 / 宽度（米）。名牌就贴在桌沿顶面。
pub const RIM_TOP_Y: f32 = 0.018;
pub const RIM_W: f32 = 0.045;

/// 桌心方位字离桌心的距离（米）。四个字围一圈。
pub const WIND_TEXT_RADIUS: f32 = 0.105;
/// 方位字那块面片多大（米）。字图四周带一圈柔光，所以比字本身大。
pub const WIND_QUAD_SIZE: f32 = 0.09;
/// 字贴在台呢上抬 1 mm，免得跟绒毛 z-fight
pub const WIND_TEXT_LIFT: f32 = 0.001;

/// 四张方位字图的名字，顺序就是风序（东 南 西 北）。
pub const WIND_FILES: [&str; 4] = ["east", "south", "west", "north"];
/// 四个字的字面（"东圈"就是拿这个拼的）。字义在 core 里 —— 算番和界面必须同一个来源。
pub use majiang_core::tile::WIND_NAMES;

/// 某个座位在这一桌上固定的方位（0=东 1=南 2=西 3=北）。
///
/// **不跟庄位转**：本地规矩只做圈风，桌上这四个字是固定方位，
/// 所以"谁坐庄"只能靠金色单独标出来（转起来的话庄家永远是东，金色就没意义了）。
pub fn seat_wind(seat: usize) -> usize {
    seat % 4
}

/// 圈的说法："东圈" / "南圈" / "西圈" / "北圈"。
pub fn circle_name(circle: usize) -> String {
    format!("{}圈", WIND_NAMES[circle.min(3)])
}

/// 桌心方位字已经并入机关（`mechanism.rs`），这个类型保留给以后可能的独立贴字。
#[allow(dead_code)]
#[derive(Component)]
pub struct WindQuad;
/// 座位名牌离桌心的距离（米）：印在台呢最外圈、牌墙外面那条空边上。
///
/// 直接印在木质桌沿的顶面上（像嵌进去的一块小牌子）。桌沿顶面高 18 mm，
/// 名牌抬 1 mm 贴在上面。
/// 名牌离桌心的距离：**就在边框正中**（用户 2026-11-18：
/// "名牌不需要为了避让手牌而挪位置，它就应该位于边框的中央"）。
///
/// 代价是 55° 俯角下它下半截会被立着的手牌挡住 —— 这一条用**俯视键**解决
/// （`Shift` 按住切顶视，整张桌子一览无余），而不是把牌子挪开。
pub const SEAT_PLATE_RADIUS: f32 = TABLE_SIZE / 2.0 + RIM_W / 2.0;
/// 名牌面片多大（米）。4:1 左右，跟烘出来的字图一致。
/// 名牌尺寸：160 × 44 mm。
pub const SEAT_PLATE_SIZE: (f32, f32) = (0.16, 0.044);
/// 光点贴在台呢上抬 1 mm，免得跟绒毛 z-fight
pub const LABEL_LIFT: f32 = 0.001;

/// 座位名牌的位姿：印在边栏上，每块朝自己那一家（字朝着那家的座位读）。
///
/// 左右两块在屏幕上就是竖着的 —— 真牌桌的座位牌也是朝各自玩家的。
pub fn seat_plate_pose(seat: usize) -> Transform {
    let pos = seat_facing(seat) * Vec3::new(0.0, 0.0, SEAT_PLATE_RADIUS)
        + Vec3::Y * (RIM_TOP_Y + LABEL_LIFT);
    // Plane3d 本来就是平躺的（法线朝上），**不要再加 X 轴旋转** —— 加了就是
    // 把它立起来当牌子插在桌上（踩过：名牌"竖着站着"）。
    // 只绕 Y 转，让牌子顺着桌沿的方向摆：左右两块的字因此是横着的，跟真牌桌的
    // 座位牌一个朝向。
    let yaw = match seat {
        1 => -PI / 2.0, // 右手那家
        3 => PI / 2.0,  // 左手那家
        _ => 0.0,       // 对面：正对着镜头读
    };
    Transform::from_translation(pos).with_rotation(Quat::from_rotation_y(yaw))
}

/// 桌心方位字的位姿：一圈四个，贴在台呢上，字朝镜头读。
#[allow(dead_code)]
pub fn wind_glyph_pose(seat: usize) -> Transform {
    let pos = seat_facing(seat) * Vec3::new(0.0, 0.0, WIND_TEXT_RADIUS)
        + Vec3::Y * (TABLE_TOP_Y + WIND_TEXT_LIFT);
    // Plane3d 默认就躺在 XZ 平面、法线朝上，所以不用再加旋转
    Transform::from_translation(pos)
}

/// 某家"手牌所在的位置"（世界坐标）—— 副露动画里那几张牌从这里飞出来。
///
/// 玩家自己的手牌其实画在正交相机那一层，世界坐标里没有实体；这里取的是
/// 手牌行的世界位置（跟 `hand_pose` 同一条线），当成"手里的牌在哪"。
pub fn hand_region(seat: usize, spread: f32) -> Vec3 {
    let local = Vec3::new(spread, TILE_T / 2.0, TABLE_SIZE / 2.0 - HAND_INSET);
    seat_facing(seat) * local + Vec3::Y * TABLE_TOP_Y
}

/// 人类玩家出牌时，那张牌在世界坐标里的出发点：**桌子的右下方**。
///
/// 自己的手牌不在世界坐标系里（它是挂在正交相机上的拟真 UI 层，见
/// `hand_overlay_pose`），世界坐标里根本找不到"我手里那张牌在哪"。所以拿桌子
/// 右下方顶替：屏幕上看正好在整排手牌的右端再往右下一点，牌像是从手背后翻出来的。
///
/// 别把它挪到牌墙里：这一点到弃牌行之间横着一段牌墙（`WALL_RING`），
/// 直着飞会穿墙 —— 入场动画必须走抛物线（见 `layout::discard_arc`）。
pub fn human_discard_origin() -> Vec3 {
    Vec3::new(
        TABLE_SIZE / 2.0 - 0.15,
        TILE_T / 2.0,
        TABLE_SIZE / 2.0 - 0.01,
    ) + Vec3::Y * TABLE_TOP_Y
}

/// 某个世界坐标点正上方有多高的牌墙（`None` = 这一点上面没有墙）。
///
/// 墙牌躺平：厚度 `TILE_T` 竖着、牌长 `TILE_H` 沿径向、牌宽 `TILE_W` 沿段方向，
/// 两墩叠起来，顶面在 `2 * TILE_T`。
/// 位置直接从 `wall_pose` 推 —— 墙怎么摆，占位就怎么算，两边不会各算一套。
/// `pad` 是查询者自己的半个身子（沿段、径向两个方向）：**牌不是质点**。
/// 中心擦着墙边飞过去的时候，牌子本身早就压进墙里了 —— 不撑开这一点，
/// 慢放截图里能看到牌从墙的边角上"蹭"过去（截图验证过，不是理论问题）。
pub fn wall_top_at(p: Vec3, pad: Vec2) -> Option<f32> {
    let along_lim = TILE_W / 2.0 + pad.x;
    let radial_lim = TILE_H / 2.0 + pad.y;
    for side in 0..4 {
        let along = seat_facing(side) * Vec3::X;
        let radial = seat_facing(side) * Vec3::Z;
        for stack in 0..(WALL_SIDE_TILES / 2) {
            let center = wall_pose(side, stack, WALL_SIDE_TILES, 0).translation;
            let d = Vec3::new(p.x - center.x, 0.0, p.z - center.z);
            if d.dot(along).abs() <= along_lim && d.dot(radial).abs() <= radial_lim {
                return Some(TABLE_TOP_Y + 2.0 * TILE_T);
            }
        }
    }
    None
}

/// 手牌在**相机本地坐标**里的位置：前方 0.42 m、下方 13 cm。
/// 挂到相机下面，手牌就不参与桌面的透视 —— 欢乐麻将那种"手牌不严格透视"的观感。
pub fn hand_overlay_pose(index: usize, count: usize, gap_before_last: f32) -> Transform {
    // 最后一张（刚摸的那张）前面多留一条缝，按整行宽度居中：
    // 13 张按序排好、摸进来的那张隔开一点放在最右边 —— 欢乐麻将的排法
    let offset = hand_row_offset(index, count, gap_before_last);
    // 手牌层放在桌面上方，由正交相机从正面拍；y 负值是画面下半部分
    Transform::from_xyz(offset, HAND_OVERLAY_Y - 0.14, 0.0)
}

/// 摸进来那张跟手牌之间的空档（约 0.8 张牌宽）。
pub const HAND_DRAWN_GAP: f32 = TILE_PITCH * 0.8;

// --- 相机 --------------------------------------------------------------

#[derive(Component)]
pub struct MainCamera;

/// 主相机实体（留给后面的视角切换用）。
#[derive(Resource)]
#[allow(dead_code)]
pub struct MainCameraEntity(pub Entity);

/// 手牌层相机实体
#[derive(Resource)]
#[allow(dead_code)]
pub struct HandCameraEntity(pub Entity);

/// 手牌层相机：正交投影，只渲染 RenderLayers::layer(1)。
#[derive(Component)]
pub struct HandCamera;

/// 手牌层的世界高度（放在桌面上方，专门给正交相机看）
pub const HAND_OVERLAY_Y: f32 = 1.6;
/// 手牌层可见范围（米）：宽 × 高。
///
/// 这是**相机**参数，不跟着牌的尺寸走 —— 牌放大以后，同样一片视口里牌自然就更大。
/// 宽是基准：手牌行（14 张）必须放得下；高是下限，超宽屏时才用得上。
pub const HAND_VIEW: (f32, f32) = (0.62, 0.34);

/// 手牌行中心离画面中心的距离（按视口高度归一）。屏幕上位置 = 0.5 + 这个值。
/// 0.41 ≈ 手牌压在画面 74%~97% —— 贴在最下沿，桌面看得多一些。
/// 按钮不让它往下挤，而是挪到手牌上方（见 `BUTTON_BOTTOM_PERCENT`）。
pub const HAND_ROW_DROP: f32 = 0.41;

/// 手牌层视口尺寸（米）：**永远等比**，牌不会被拉成椭圆。
///
/// 以前用的是 `ScalingMode::Fixed { width, height }` —— 它把这片世界尺寸硬拉满整个
/// 窗口，窗口一改宽高比，图案（比如 1 筒的圆）就跟着变成椭圆。改成按比例算：
/// 宽度先满足手牌行，不够高再按高度下限补。
fn hand_view(aspect: f32) -> (f32, f32) {
    let aspect = aspect.max(0.1);
    let mut w = HAND_VIEW.0;
    let mut h = w / aspect;
    if h < HAND_VIEW.1 {
        h = HAND_VIEW.1;
        w = h * aspect;
    }
    (w, h)
}

/// 手牌相机到牌的距离（米）。`MJ3D_HAND_PERSP=0` 退回正交投影。
///
/// 为什么要这个：正交投影没有灭点，一排牌的前后边**一样宽**，看着像贴图
/// （用户："当前牌的前后一样宽，不符合近大远小的规律"）。
/// 用透视投影就得给一个真实的"眼到牌"距离 —— 人坐在桌前，手牌大概 45~55 cm。
pub fn hand_camera_distance() -> f32 {
    env_f32("MJ3D_HAND_PERSP", 1.0)
}

/// 手牌层的投影：默认透视（有近大远小），`MJ3D_HAND_PERSP=0` 退回正交。
///
/// 透视的竖直 FOV 是按"在牌所在的那个平面上，可见高度正好是 `view_h`"反算的，
/// 所以换投影不会改变牌在屏幕上的大小 —— 只多了前后边的宽度差。
pub fn hand_projection(aspect: f32) -> Projection {
    let (w, h) = hand_view(aspect);
    let d = hand_camera_distance();
    if d > 1e-3 {
        Projection::Perspective(PerspectiveProjection {
            fov: 2.0 * (h * 0.5 / d).atan(),
            ..default()
        })
    } else {
        Projection::Orthographic(OrthographicProjection {
            scaling_mode: ScalingMode::Fixed {
                width: w,
                height: h,
            },
            ..OrthographicProjection::default_3d()
        })
    }
}

/// 手牌层相机的位姿：y 跟着视口高度走，手牌行永远贴在画面下方同一条线上。
pub fn hand_camera_transform(view_h: f32) -> Transform {
    let center_y = HAND_OVERLAY_Y - 0.14 + view_h * HAND_ROW_DROP;
    // **从上方略俯视手牌。** 原来是水平正视：正交相机 + 正对，牌面之外什么都看不到，
    // 一排牌就是一张纸（用户："手牌当前的视角看上去像纸——因为只看得到正面"）。
    // 抬高一点再看向同一排，牌顶的倒角和厚度就露出来了，牌才"立着"。
    // 仰角由 `MJ3D_HAND_TILT` 给（度），相机在 z=1 m 处，所以抬高 tan(θ) 米。
    let tilt = env_f32("MJ3D_HAND_TILT", 12.0).to_radians();
    let d = hand_camera_distance().max(1e-3);
    // 透视会把整排牌往上推（牌在画面下方、离轴，透视收敛把它的上沿往里收）：
    // 实测 1440p 下 d=1.2 m 上移 22 px、d=0.5 上移 37 px、d=0.28 上移 55 px。
    // 把注视点抬高一点就能抵回去 —— 拟合出来是 2.9 + 2.9/d（毫米），
    // `MJ3D_HAND_ROW_COMP` 可以按倍数微调。
    let comp =
        if d > 1e-3 { 0.0029 + 0.0029 / d } else { 0.0 } * env_f32("MJ3D_HAND_ROW_COMP", 1.0);
    let center_y = center_y + comp;
    Transform::from_xyz(0.0, center_y + tilt.tan() * d, d)
        .looking_at(Vec3::new(0.0, center_y, 0.0), Vec3::Y)
}

/// 窗口宽高比；拿不到窗口就按 16:9 算。
pub fn window_aspect(windows: &Query<&Window, With<PrimaryWindow>>) -> f32 {
    windows
        .single()
        .map(|w| (w.width() / w.height().max(1.0)).max(0.1))
        .unwrap_or(16.0 / 9.0)
}

/// 窗口一变，手牌层的视口和相机位姿就跟着重算（只在真的变了时写）。
pub fn sync_hand_camera(
    windows: Query<&Window, With<PrimaryWindow>>,
    mut hand: Query<(&mut Projection, &mut Transform), With<HandCamera>>,
) {
    let aspect = window_aspect(&windows);
    let (_, h) = hand_view(aspect);
    let want = hand_camera_transform(h);
    let Ok((mut projection, mut transform)) = hand.single_mut() else {
        return;
    };
    let want_proj = hand_projection(aspect);
    let stale = match (&*projection, &want_proj) {
        // `ScalingMode` 没实现 PartialEq，按它的两个分量自己比
        (Projection::Orthographic(a), Projection::Orthographic(b)) => {
            match (&a.scaling_mode, &b.scaling_mode) {
                (
                    ScalingMode::Fixed {
                        width: aw,
                        height: ah,
                    },
                    ScalingMode::Fixed {
                        width: bw,
                        height: bh,
                    },
                ) => (aw - bw).abs() > 1e-6 || (ah - bh).abs() > 1e-6,
                _ => true,
            }
        }
        (Projection::Perspective(a), Projection::Perspective(b)) => (a.fov - b.fov).abs() > 1e-6,
        _ => true,
    };
    if stale {
        *projection = want_proj;
    }
    if transform.translation != want.translation {
        *transform = want;
    }
}

/// 木纹走向：这根木条的**长度方向**是哪根轴。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum GrainAxis {
    X,
    Z,
}

/// 造一个"木纹按世界尺度铺、且顺着木条长度方向"的方盒网格。
///
/// Bevy 自带 `Cuboid` 的 UV 是每面 0..1 —— 1 m 长的桌沿和 45 mm 宽的窄面
/// 都用同一张图，木纹必然被拉成长条。这里按法线选投影面、用世界坐标当 UV，
/// 并且让贴图的 u 轴始终对齐 `grain` 轴：左右两根桌沿沿 z，木纹就顺着 z，
/// 不会出现"竖直边的木纹是横着的"。
fn wood_box_mesh(size: Vec3, tile: f32, grain: GrainAxis) -> Mesh {
    use bevy::mesh::VertexAttributeValues;

    let mut mesh = bevy::mesh::Mesh::from(bevy::prelude::Cuboid::from_size(size));
    let Some(VertexAttributeValues::Float32x3(positions)) =
        mesh.attribute(Mesh::ATTRIBUTE_POSITION)
    else {
        panic!("方盒网格缺位置属性");
    };
    let normals = match mesh.attribute(Mesh::ATTRIBUTE_NORMAL) {
        Some(VertexAttributeValues::Float32x3(n)) => n.clone(),
        _ => panic!("方盒网格缺法线"),
    };
    // 先把世界坐标换成"沿木纹方向 / 垂直木纹方向"两个分量
    let along = |p: &[f32; 3]| match grain {
        GrainAxis::X => p[0],
        GrainAxis::Z => p[2],
    };
    let across = |p: &[f32; 3]| match grain {
        GrainAxis::X => p[2],
        GrainAxis::Z => p[0],
    };
    let uvs: Vec<[f32; 2]> = positions
        .iter()
        .zip(&normals)
        .map(|(p, n)| {
            // 法线落在哪根轴上：顶/底面、端面、侧面
            let (ax, ay, az) = (n[0].abs(), n[1].abs(), n[2].abs());
            let (u, v) = if ay >= ax && ay >= az {
                // 顶/底面：长边方向朝 u
                (along(p), across(p))
            } else {
                // 侧面（含端面）：木纹沿 u，竖直方向朝 v
                (along(p), p[1])
            };
            [u / tile, v / tile]
        })
        .collect();
    mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, uvs);
    mesh
}

/// 同步读一张贴图并指定采样方式。台呢要按 4×4 铺分才看得清绒布纹理，
/// 而走 `asset_server.load` 拿到的图默认是 ClampToEdge（铺分会拉出条纹）。
fn load_texture(path: &str, srgb: bool, repeat: bool) -> Image {
    let bytes = std::fs::read(path).unwrap_or_else(|err| panic!("读不到贴图 {path}: {err}"));
    let sampler = if repeat {
        ImageSampler::Descriptor(bevy::image::ImageSamplerDescriptor {
            address_mode_u: bevy::image::ImageAddressMode::Repeat,
            address_mode_v: bevy::image::ImageAddressMode::Repeat,
            address_mode_w: bevy::image::ImageAddressMode::Repeat,
            ..Default::default()
        })
    } else {
        ImageSampler::linear()
    };
    Image::from_buffer(
        &bytes,
        bevy::image::ImageType::Extension("jpg"),
        bevy::image::CompressedImageFormats::NONE,
        srgb,
        sampler,
        RenderAssetUsages::default(),
    )
    .unwrap_or_else(|err| panic!("解码贴图 {path} 失败: {err}"))
}

/// 从 `assets/ibl/*.bin` 装一张立方体贴图。
///
/// 文件是我们自己的 `tools/gen-ibl.py` 烘的原始 RGBA8（6 面依次排列），
/// 读进来直接当 `TextureDimension::Cube` 用，不需要 KTX2 工具链。
fn load_env_cube(images: &mut Assets<Image>, path: &str, size: u32) -> Handle<Image> {
    let bytes = std::fs::read(path).unwrap_or_else(|err| panic!("读不到 IBL 贴图 {path}: {err}"));
    let expected = (size * size * 4 * 6) as usize;
    assert_eq!(bytes.len(), expected, "IBL 贴图尺寸对不上: {path}");

    let mut image = Image::new(
        Extent3d {
            width: size,
            height: size,
            depth_or_array_layers: 6,
        },
        // 立方体贴图在 Bevy 里就是 6 层的 2D 数组 + 一个 Cube 的视图描述
        TextureDimension::D2,
        bytes,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::default(),
    );
    image.texture_view_descriptor = Some(bevy::render::render_resource::TextureViewDescriptor {
        dimension: Some(bevy::render::render_resource::TextureViewDimension::Cube),
        ..default()
    });
    image.sampler = ImageSampler::linear();
    images.add(image)
}

/// 全景背景球的标记。
#[derive(Component)]
pub struct PanoSphere;

/// 脚下那块地（24 m 见方）。雾把它边缘吃掉，远处只剩夜色。
#[derive(Component)]
pub struct GroundPlane;

/// 一只萤火虫：绕一个中心慢慢飘，偶尔亮一下。
#[derive(Component)]
pub struct Firefly {
    base: Vec3,
    amp: Vec3,
    /// 飘动的角速度（弧度/秒），很小
    speed: f32,
    phase: f32,
    /// 闪灭用的两个频率（Hz）。两个**互质似的**频率相乘 → 脉冲不等间隔，
    /// 不会变成"呼吸灯"。只有一个频率时看着像装饰灯在匀速呼吸。
    blink_hz: f32,
    blink2_hz: f32,
}

/// 萤火虫的漂移与明灭。
///
/// 不用随机数：位置是时间的解析函数，所以每次启动看到的是同一条轨迹
/// （截图/录屏可复现，也不会因为帧率不同而漂到别处）。
pub fn animate_fireflies(
    time: Res<Time>,
    mut flies: Query<(&Firefly, &mut Transform, &mut Visibility)>,
) {
    let t = time.elapsed_secs();
    for (fly, mut transform, mut visibility) in &mut flies {
        let p = fly.speed * t + fly.phase;
        transform.translation = fly.base
            + Vec3::new(
                fly.amp.x * p.sin(),
                fly.amp.y * (p * 0.7 + 1.3).sin(),
                fly.amp.z * (p * 0.9 + 0.4).cos(),
            );
        // 两条正弦相乘再取三次方：亮的时刻很窄、间隔还不规则
        let a = (fly.blink_hz * std::f32::consts::TAU * t + fly.phase).sin() * 0.5 + 0.5;
        let b = (fly.blink2_hz * std::f32::consts::TAU * t + fly.phase * 1.7).sin() * 0.5 + 0.5;
        // `MJ3D_FIREFLY_FORCE=1`：强制常亮，用来验收光点的大小和形状
        let glow = if tuning().firefly_force {
            1.0
        } else {
            (a * b).powf(3.0)
        };
        transform.scale = Vec3::splat(0.72 + 0.45 * glow);
        let want = if glow < 0.05 {
            Visibility::Hidden
        } else {
            Visibility::Inherited
        };
        if *visibility != want {
            *visibility = want;
        }
    }
}

/// 全景背景的姿态（**角度**，方便现场调完直接报数）。
///
/// 球心在地板高度、半径 40 m，相机在球内：转它等于"转整个房间"。
/// 调法见 `pano_control`：J/L 左右、I/K 上下、U/O 侧倾，HUD 上实时显示角度。
#[derive(Resource, Clone, Copy, Debug)]
pub struct PanoRig {
    pub yaw_deg: f32,
    pub pitch_deg: f32,
    pub roll_deg: f32,
}

impl Default for PanoRig {
    fn default() -> Self {
        PanoRig {
            // 2026-11-17 用户调成 0/0/0：背景不再刻意对齐地平线，
            // 反正俯角 55° 时画面里几乎只有桌面和近处地面。
            yaw_deg: env_f32("MJ3D_PANO_YAW", 0.0),
            pitch_deg: env_f32("MJ3D_PANO_PITCH", 0.0),
            roll_deg: env_f32("MJ3D_PANO_ROLL", 0.0),
        }
    }
}

/// 全景球的位姿：先侧倾、再俯仰、最后绕竖轴转。
pub fn pano_transform(rig: &PanoRig) -> Transform {
    let rot = Quat::from_rotation_y(rig.yaw_deg.to_radians())
        * Quat::from_rotation_x(rig.pitch_deg.to_radians())
        * Quat::from_rotation_z(rig.roll_deg.to_radians());
    Transform::from_xyz(0.0, FLOOR_Y, 0.0).with_rotation(rot)
}

/// 现场调全景：J/L 左右转、I/K 上下俯仰、U/O 侧倾。按住 Shift 慢速微调。
pub fn pano_control(
    keys: Res<ButtonInput<KeyCode>>,
    time: Res<Time>,
    mut rig: ResMut<PanoRig>,
    mut sphere: Query<&mut Transform, With<PanoSphere>>,
    mut last_log: Local<f32>,
) {
    let fast = keys.pressed(KeyCode::ShiftLeft) || keys.pressed(KeyCode::ShiftRight);
    let speed = if fast { 4.0 } else { 25.0 } * time.delta_secs();
    let mut changed = false;
    let mut turn = |value: &mut f32, dir: f32| {
        if dir != 0.0 {
            *value += dir * speed;
            changed = true;
        }
    };
    let dir =
        |pos: KeyCode, neg: KeyCode| (keys.pressed(pos) as i32 - keys.pressed(neg) as i32) as f32;
    turn(&mut rig.yaw_deg, dir(KeyCode::KeyJ, KeyCode::KeyL));
    turn(&mut rig.pitch_deg, dir(KeyCode::KeyI, KeyCode::KeyK));
    turn(&mut rig.roll_deg, dir(KeyCode::KeyU, KeyCode::KeyO));
    if !changed {
        return;
    }
    // 每 0.3 s 往日志里报一次，方便把数值抄回来固化
    let now = time.elapsed_secs();
    if now - *last_log > 0.3 {
        *last_log = now;
        info!(
            "全景 yaw {:.0}° pitch {:.0}° roll {:.0}°",
            rig.yaw_deg, rig.pitch_deg, rig.roll_deg
        );
    }
    for mut tf in &mut sphere {
        *tf = pano_transform(&rig);
    }
}

/// 相机当前的俯角与视角模式。M6 用键调整，M7 换成鼠标/按钮。
#[derive(Resource)]
pub struct CameraRig {
    /// 俯角（度）
    pub pitch_deg: f32,
    /// 眼高（离桌面，米）
    pub height: f32,
    /// 相机离近边的距离（米）
    pub back: f32,
    /// 备用斜俯视视角（给长辈用，F 切换）
    pub overhead: bool,
    /// 顶视过渡的进度：0 = 原来的斜视角，1 = 正上方看全桌
    pub peek_t: f32,
}

impl Default for CameraRig {
    fn default() -> Self {
        CameraRig {
            pitch_deg: env_f32("MJ3D_PITCH", 55.0),
            height: env_f32("MJ3D_CAM_HEIGHT", 1.03),
            back: env_f32("MJ3D_CAM_BACK", 0.32),
            overhead: std::env::var("MJ3D_OVERHEAD").is_ok(),
            peek_t: match std::env::var("MJ3D_PEEK_AT")
                .ok()
                .and_then(|v| v.trim().parse::<f32>().ok())
            {
                Some(k) => k.clamp(0.0, 1.0),
                None if std::env::var("MJ3D_PEEK").is_ok() => 1.0,
                None => 0.0,
            },
        }
    }
}

/// 视角参数 → 相机变换。眼高和距近边的距离来自 PLAN §3。
pub fn camera_transform(pitch_deg: f32, height: f32, back: f32, overhead: bool) -> Transform {
    let near_edge = TABLE_SIZE / 2.0;
    let (eye_height, back) = if overhead {
        (FLOOR_Y + height + 0.9, back - 0.1)
    } else {
        (FLOOR_Y + 0.72 + height, back)
    };
    let eye = Vec3::new(0.0, eye_height, near_edge + back);
    let pitch = pitch_deg.to_radians();
    let look_dir = Vec3::new(0.0, -pitch.sin(), -pitch.cos());
    Transform::from_translation(eye).looking_at(eye + look_dir, Vec3::Y)
}

/// 顶视（"看整张桌子"）：镜头移到桌心正上方、垂直向下。
///
/// 高度是算出来的：垂直视野 34.6°，要罩住 0.99 m 的桌子（加一点余量取 1.06 m），
/// 眼高 = (1.06/2) / tan(17.3°) ≈ 1.70 m。
pub const PEEK_EYE: f32 = 1.72;

/// 顶视的相机变换：正上方、垂直向下、**桌上沿朝屏幕外**（`up = -Z`）。
///
/// 垂直向下时不能用 `up = Y`（和视线平行，`looking_at` 会退化）。
pub fn peek_transform() -> Transform {
    Transform::from_xyz(0.0, PEEK_EYE, 0.0).looking_at(Vec3::new(0.0, 0.0, 0.001), Vec3::NEG_Z)
}

/// 顶视过渡的时长（秒）：按一下要"荡"过去，不能啪一下跳。
const PEEK_SECS: f32 = 0.26;

/// 手牌换投影的那一点：`peek_t` 过了这里就从"屏幕下方那一层"换成"桌上那一排"。
///
/// 为什么要挑一个点而不是随时换：两个投影之间没有连续性可言（见 `peek_exit`）。
/// 而在这一点上**两边都不在画面里** —— 手牌层那排已经滑出画面下沿，
/// 桌面上那排还被近端桌沿挡在画面外（实测 p=0.51 时画面底部 160 px 全是台呢）。
pub const PEEK_FLIP: f32 = 0.5;

/// 手牌层整排往下滑的距离（米）。
///
/// 得比**整排牌的高度**还多一点：实测手牌在画面上高 179 px（1440p）、
/// 下沿离画面下沿只剩 56 px，加起来 235 px ≈ 57 mm 才彻底滑出画面。
/// 只按"下沿那 13 mm"算会差一大截 —— 牌只会沉下去半个，还留一排牌顶在画面上。
pub const HAND_EXIT_DROP: f32 = 0.070;

/// 编译期就卡住：滑出去的距离必须比"整排牌 + 它离画面下沿那点缝"还大。
/// 实测 179 px + 56 px = 235 px，换算到那一层是 57 mm（1440p、4126 px/m）。
/// 调小了这里直接编不过 —— 那种错在截图上只是"底部还留着一条牌边"，很容易漏掉。
const _: () = assert!(HAND_EXIT_DROP >= 0.057);

/// 缓入缓出（0→1）。
pub fn smooth01(x: f32) -> f32 {
    let t = x.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// 顶视过渡第一段：手牌退出画面。
///
/// 0 = 原样站在画面下方，1 = 整排已经完全滑出画面下沿。
///
/// **为什么需要这个**：手牌是另一台相机上的拟真 UI 层，一排牌在屏幕上高约 220 px；
/// 而桌上那一排在同一角度下只有 24 px（实测 2560 宽截图）。这两个投影没法插值 ——
/// 除非让换的那一刻"什么都看不见"。所以先把整排滑出去，到 `PEEK_FLIP` 再换图层；
/// 换完之后桌面上那排还在近端桌沿外面，等镜头抬起来它自己会从画面下方露出来
/// （这一段不用另外写动画：它本来就是镜头抬起来才看得到的）。
pub fn peek_exit(p: f32) -> f32 {
    smooth01(p / PEEK_FLIP)
}

/// 顶视进度对应的整排位移（米）。`peek_exit` 乘上"要滑多远"。
pub fn peek_hand_shift(peek_t: f32) -> Vec3 {
    -Vec3::Y * (HAND_EXIT_DROP * peek_exit(peek_t))
}

/// 顶视过渡里，手牌层整排往外滑。
///
/// 只动 `Pose.shift` 这一个字段：入场/点击/悬停那些动画各写各的字段，互不覆盖。
/// 桌上那一排（`hand_layer` 关掉的时候）不受影响 —— 它本来就靠镜头移动进出画面。
pub fn peek_hand_exit(rig: Res<CameraRig>, mut tiles: Query<&mut Pose, With<HandOverlayTile>>) {
    let shift = peek_hand_shift(rig.peek_t);
    for mut pose in &mut tiles {
        // 值没变就别写：静止的牌不该每帧标记"改过"
        if pose.shift != shift {
            pose.shift = shift;
        }
    }
}

/// 键控抬头/低头 + F 切斜俯视。M6 的临时操作方式。
pub fn camera_control(
    keys: Res<ButtonInput<KeyCode>>,
    time: Res<Time>,
    mut rig: ResMut<CameraRig>,
    mut camera: Query<&mut Transform, With<MainCamera>>,
    mut wheel: MessageReader<bevy::input::mouse::MouseWheel>,
    frames: Option<Res<crate::FpsMeter>>,
) {
    let mut changed = false;
    let speed = 45.0 * time.delta_secs();
    // 滚轮微调俯角 —— 挑角度时不用记按键
    let mut scrolled = 0.0;
    for event in wheel.read() {
        scrolled += event.y;
    }
    if scrolled != 0.0 {
        rig.pitch_deg = (rig.pitch_deg - scrolled * 1.5).clamp(15.0, 85.0);
        changed = true;
    }
    // 按住 Shift 的方向键是"推灯"（见 `light_hotkeys`），相机这边就让开
    let shift = keys.pressed(KeyCode::ShiftLeft) || keys.pressed(KeyCode::ShiftRight);
    if !shift {
        if keys.pressed(KeyCode::ArrowDown) {
            rig.pitch_deg = (rig.pitch_deg + speed).clamp(15.0, 85.0);
            changed = true;
        }
        if keys.pressed(KeyCode::ArrowUp) {
            rig.pitch_deg = (rig.pitch_deg - speed).clamp(15.0, 85.0);
            changed = true;
        }
        // 左右键：相机离近边远近；W/S：眼高
        if keys.pressed(KeyCode::ArrowRight) {
            rig.back = (rig.back - 0.4 * time.delta_secs()).clamp(0.0, 1.5);
            changed = true;
        }
        if keys.pressed(KeyCode::ArrowLeft) {
            rig.back = (rig.back + 0.4 * time.delta_secs()).clamp(0.0, 1.5);
            changed = true;
        }
    }
    if keys.pressed(KeyCode::KeyW) {
        rig.height = (rig.height + 0.5 * time.delta_secs()).clamp(0.3, 3.0);
        changed = true;
    }
    if keys.pressed(KeyCode::KeyS) {
        rig.height = (rig.height - 0.5 * time.delta_secs()).clamp(0.3, 3.0);
        changed = true;
    }
    if keys.just_pressed(KeyCode::KeyF) {
        rig.overhead = !rig.overhead;
        changed = true;
    }
    if changed && let Ok(mut tf) = camera.single_mut() {
        *tf = camera_transform(rig.pitch_deg, rig.height, rig.back, rig.overhead);
    }

    // **按住 Shift = 顶视看全桌**，松开荡回原来的斜视角。
    //
    // 用户 2026-11-18 定的："我们放弃在倾斜视角下的全部元素可见，我们增加一个
    // 切换视角功能 —— 按下功能键就切换到俯视视图，整个桌面一览无余。"
    // 用"按住"而不是"切换"：看一眼就回去，不会把视角留在俯视里忘掉。
    let tuning = crate::tuning::tuning();
    // 调灯模式下 Shift 是推灯的修饰键，别抢它
    // `MJ3D_PEEK_AFTER`：从第 N 帧起当作 Shift 一直按着 —— 走的是**真实**的
    // 那一路上升（`MJ3D_PEEK_AT` 是钉死进度，看不到过程）
    let scripted = tuning
        .peek_after
        .is_some_and(|n| frames.as_ref().is_some_and(|f| f.total_frames() >= n));
    let want_peek = (shift && !LightTuner::enabled()) || tuning.peek || scripted;
    let dt = time.delta_secs();
    let step = dt / PEEK_SECS;
    let before = rig.peek_t;
    if let Some(k) = tuning.peek_at {
        // 验收用：钉死在中间某一帧，好一张张截图
        rig.peek_t = k;
    } else if want_peek {
        rig.peek_t = (rig.peek_t + step).min(1.0);
    } else {
        rig.peek_t = (rig.peek_t - step).max(0.0);
    };
    // 只要还在过渡里（或者刚起步）就每帧写一次 —— 只在"变了"的那一帧写会漏掉
    // `MJ3D_PEEK=1` 这种一上来就停在顶视的情况（`peek_t` 一开始就是 1，没有"变"）。
    if (rig.peek_t > 0.0 || before > 0.0)
        && let Ok(mut tf) = camera.single_mut()
    {
        // 两端用缓入缓出：镜头"荡"过去，不是电机平移
        let t = smooth01(rig.peek_t);
        let base = camera_transform(rig.pitch_deg, rig.height, rig.back, rig.overhead);
        let peek = peek_transform();
        tf.translation = base.translation.lerp(peek.translation, t);
        tf.rotation = base.rotation.slerp(peek.rotation, t);
    }
}

#[cfg(test)]
mod mesh_tests {
    use super::*;

    /// 牌在桌上到底多大 —— 这条断言就是"物理尺寸"的定义。
    ///
    /// 相机和桌子都不许跟着变，所以牌的大小只能由网格 + 摆位常量决定，
    /// 万一哪天网格忘了缩放，这里会立刻红。
    #[test]
    fn 桌上的牌就是常量那么大() {
        let mesh = scaled_mesh(crate::tile_mesh::body_mesh(), Vec3::splat(TILE_SCALE));
        let Some(bevy::mesh::VertexAttributeValues::Float32x3(pos)) =
            mesh.attribute(Mesh::ATTRIBUTE_POSITION)
        else {
            panic!("位置属性应当是 Float32x3");
        };
        let mut max = Vec3::ZERO;
        for p in pos {
            max = max.max(Vec3::new(p[0].abs(), p[1].abs(), p[2].abs()));
        }
        let eps = 2e-4;
        assert!(
            (max.x - TILE_W / 2.0).abs() < eps,
            "宽 {} ≠ {}",
            max.x * 2.0,
            TILE_W
        );
        assert!(
            (max.y - TILE_H / 2.0).abs() < eps,
            "高 {} ≠ {}",
            max.y * 2.0,
            TILE_H
        );
        assert!(
            (max.z - TILE_T / 2.0).abs() < eps,
            "厚 {} ≠ {}",
            max.z * 2.0,
            TILE_T
        );
        // 顺带钉住比例：31.2 × 43.2 × 24 mm
        assert!((TILE_W * 1000.0 - 31.2).abs() < 0.05);
        assert!((TILE_H * 1000.0 - 43.2).abs() < 0.05);
    }

    /// 手牌层视口永远等比：窗口怎么改都会把牌拉成椭圆的老问题，这里是回归测试。
    #[test]
    fn 手牌视口不跟窗口宽高比变形() {
        let hand_row = 14.0 * TILE_PITCH; // 14 张手牌排开要多宽
        for aspect in [
            16.0 / 9.0,
            16.0 / 10.0,
            4.0 / 3.0,
            21.0 / 9.0,
            1.0,
            3.0 / 4.0,
        ] {
            let (w, h) = hand_view(aspect);
            assert!(
                (w / h - aspect).abs() < 1e-4,
                "宽高比 {aspect}: 视口 {w}×{h} 不是等比"
            );
            assert!(
                w >= hand_row,
                "宽高比 {aspect}: 手牌会被截断 {w} < {hand_row}"
            );
            assert!(h >= HAND_VIEW.1 - 1e-6, "宽高比 {aspect}: 视口太矮 {h}");
        }
    }

    /// 牌身切成两段后：前段必须是"牌面这一侧 2/3"，后段是"背面 1/3"，接缝在 z = -T/6。
    /// 牌面偏移表必须跟 FACE_FILES 对得上，且偏移是"小幅修正"（素材本身没偏太多）。
    /// 牌墙槽位：编号越界返回 None；同一套编号下生成与动画取的必须是同一个点。
    #[test]
    fn 牌墙槽位是连续的一圈() {
        assert!(wall_slot(WALL_TOTAL, 0).is_none());
        let mut prev: Option<Vec3> = None;
        for i in 0..WALL_TOTAL {
            let Some(t) = wall_slot(i, 0) else {
                panic!("第 {i} 张取不到");
            };
            // 都在桌沿那一圈的半径上
            let p = t.translation;
            let r = (p.x * p.x + p.z * p.z).sqrt();
            assert!(
                r > WALL_RING - 0.05 && r < WALL_RING + 0.55,
                "第 {i} 张离桌心 {r}"
            );
            // 相邻两张不会重合（否则动画会从原地出发）
            if let Some(l) = prev {
                assert!((p - l).length() > TILE_PITCH * 0.5);
            }
            prev = Some(p);
        }
    }

    /// 队尾补张（杠后补牌）也是一墩一墩拆，而且**先拿上层**。
    ///
    /// 反例是踩过的那个 bug：按序号从 135 往回数，先拿的是下层，
    /// 上层那张当场悬空 —— 一局结束墙尾漂着一张牌。
    #[test]
    fn 牌墙尾部补张先拿上层() {
        // 最后一墩：上层 134、下层 135
        assert_eq!(wall_back_taken(0), WALL_TOTAL - 2);
        assert_eq!(wall_back_taken(1), WALL_TOTAL - 1);
        assert_eq!(wall_layer(wall_back_taken(0)), 1, "第一张必须是上层");
        assert_eq!(wall_layer(wall_back_taken(1)), 0);
        // 再往前一墩
        assert_eq!(wall_back_taken(2), WALL_TOTAL - 4);
        assert_eq!(wall_back_taken(3), WALL_TOTAL - 3);
        // 每一墩都是同一格，只是上下层
        for k in 0..8 {
            assert_eq!(wall_partner(wall_back_taken(k)), wall_back_taken(k ^ 1));
        }
    }

    /// 不管牌墙从哪两个口子取到什么程度，剩下的牌里都**不能有悬空的上层牌**。
    #[test]
    fn 牌墙剩下的牌不会悬空() {
        for front in 0..=WALL_TOTAL {
            for back in 0..=(WALL_TOTAL - front) {
                let slots = wall_survivors(front, back);
                assert_eq!(
                    slots.len(),
                    WALL_TOTAL - front - back,
                    "队头取走 {front}、队尾补走 {back}，剩下的张数不对"
                );
                assert!(slots.windows(2).all(|w| w[0] < w[1]), "格子得按顺序排");
                let live = |s: usize| slots.contains(&s);
                for slot in &slots {
                    if wall_layer(*slot) == 1 {
                        let under = wall_partner(*slot);
                        assert!(
                            live(under),
                            "队头 {front} 队尾 {back}：第 {slot} 格的上层牌悬空了（下面第 {under} 格是空的）"
                        );
                    }
                }
            }
        }
    }

    /// 方位按座位固定（不跟庄位转），圈的名字按圈序来。
    #[test]
    fn 方位和圈名是固定的() {
        // 你=东、下家=南、对家=西、上家=北
        for seat in 0..4 {
            assert_eq!(seat_wind(seat), seat, "座位 {seat} 的方位");
        }
        assert_eq!(circle_name(0), "东圈");
        assert_eq!(circle_name(1), "南圈");
        assert_eq!(circle_name(2), "西圈");
        assert_eq!(circle_name(3), "北圈");
        // 越界不 panic（一将刚好打完那一瞬间可能算到 4）
        assert_eq!(circle_name(4), "北圈");
    }

    /// 右手方向：座位 0 面朝 -z，右手是 +x；逆时针转过来，各家的右手依次是 -z / -x / +z。
    #[test]
    fn 各家右手方向对得上() {
        let check = |seat: usize, want: Vec3| {
            let got = seat_facing(seat) * Vec3::X;
            assert!(
                (got - want).length() < 1e-5,
                "座位 {seat}: {got:?} ≠ {want:?}"
            );
        };
        check(0, Vec3::X);
        check(1, -Vec3::Z);
        check(2, -Vec3::X);
        check(3, Vec3::Z);
    }

    #[test]
    fn 牌面偏移表跟牌面对齐() {
        assert_eq!(crate::face_offsets::FACE_OFFSETS.len(), FACE_FILES.len());
        for (dx, dy) in crate::face_offsets::FACE_OFFSETS {
            assert!(dx.abs() < 0.1 && dy.abs() < 0.1, "偏移过大: {dx} {dy}");
        }
    }

    #[test]
    fn 牌身前后两段切得对() {
        let scaled = scaled_mesh(crate::tile_mesh::body_mesh(), Vec3::splat(TILE_SCALE));
        let cut = -TILE_H * 0.0 - TILE_T / 6.0; // 牌厚的 -1/6
        let (front, back) = split_body_z(&scaled, cut);
        let range = |mesh: &Mesh| {
            let Some(bevy::mesh::VertexAttributeValues::Float32x3(pos)) =
                mesh.attribute(Mesh::ATTRIBUTE_POSITION)
            else {
                panic!("缺位置属性");
            };
            let mut lo = f32::MAX;
            let mut hi = f32::MIN;
            for p in pos {
                lo = lo.min(p[2]);
                hi = hi.max(p[2]);
            }
            (lo, hi)
        };
        let (flo, fhi) = range(&front);
        let (blo, bhi) = range(&back);
        let half = TILE_T / 2.0;
        assert!((fhi - half).abs() < 1e-4, "前段顶部 {fhi} ≠ {half}");
        assert!((flo - cut).abs() < 1e-4, "前段底部 {flo} ≠ {cut}");
        assert!((bhi - cut).abs() < 1e-4, "后段顶部 {bhi} ≠ {cut}");
        assert!((blo + half).abs() < 1e-4, "后段底部 {blo} ≠ {}", -half);
    }

    /// 牌面上的图案不能被拉变形：x / y 上"每毫米纹素数"必须相等。
    ///
    /// 这条是"1 筒的圆看起来像椭圆"的回归测试 —— 直接量密度，不靠肉眼。
    #[test]
    fn 牌面图案不会被拉成椭圆() {
        let raw = crate::tile_mesh::face_mesh();
        let (lo, uv) = mesh_uv_bounds(&raw);
        let tf = face_uv_transform(&raw);
        let face_only = mesh_extent(&raw);
        let mesh = scaled_mesh(raw, Vec3::splat(TILE_SCALE));
        let size = mesh_extent(&mesh);

        // 变换后的 UV 跨度
        let a = tf.transform_point2(lo);
        let b = tf.transform_point2(lo + uv);
        let uv2 = b - a;

        let texel_x = uv2.x * FACE_IMG.0 / size.x;
        let texel_y = uv2.y * FACE_IMG.1 / size.y;
        assert!(
            (texel_x / texel_y - 1.0).abs() < 1e-3,
            "横向 {texel_x:.2} 纹素/mm ≠ 纵向 {texel_y:.2} 纹素/mm"
        );
        // 横向必须把整张图用满（不漏边、不重复）
        assert!((uv2.x - 1.0).abs() < 1e-4, "横向 UV 跨度 {:.4}", uv2.x);
        // 纵向只裁一点点，而且必须留在 0~1 之内
        assert!(
            uv2.y > 0.94 && uv2.y <= 1.0 + 1e-6,
            "纵向 UV 跨度 {:.4}",
            uv2.y
        );
        assert!(
            a.y >= -1e-4 && b.y <= 1.0 + 1e-4,
            "纵向 UV 越界: {a:?} .. {b:?}"
        );
        // 牌面网格必须还是整张脸：一缩窄，牌面上就会多出两条网格边线
        assert!(
            (size.x - face_only.x * TILE_SCALE).abs() < 1e-6,
            "牌面网格被改动过：{} ≠ {}",
            size.x,
            face_only.x * TILE_SCALE
        );
    }

    /// 动画位置和抬升是两个系统各写各的，合成一次：
    /// 位置 = (入场/滑动的位置 或 静止位) + 抬升。这条就是"拆开以后不会互相覆盖"的凭据。
    #[test]
    fn 动画位置和抬升合成一次() {
        let base = Vec3::new(0.10, 0.20, 0.30);
        let base_rot = Quat::from_rotation_y(0.5);
        let pose = Pose::default();
        assert_eq!(
            pose.settled(base, base_rot),
            (base, base_rot, Vec3::ONE),
            "什么都没动就该在静止位"
        );

        // 入场推到 +X，抬牌抬 1 cm：两个偏移叠在一起，谁也没少
        let pose = Pose {
            pos: Some(base + Vec3::X * 0.05),
            lift: 0.01,
            scale: Vec3::splat(1.05),
            ..Pose::default()
        };
        let (pos, rot, scale) = pose.settled(base, base_rot);
        assert_eq!(pos, base + Vec3::X * 0.05 + Vec3::Y * 0.01);
        assert_eq!(rot, base_rot);
        assert_eq!(scale, Vec3::splat(1.05));

        // 只抬不起飞：位置就是静止位 + 抬升
        let pose = Pose {
            lift: 0.004,
            ..Pose::default()
        };
        assert_eq!(pose.settled(base, base_rot).0, base + Vec3::Y * 0.004);

        // 整排位移（顶视过渡）也是叠上去的，而且跟抬升各算各的
        let pose = Pose {
            lift: 0.004,
            shift: Vec3::new(0.0, -0.05, 0.0),
            ..Pose::default()
        };
        assert_eq!(
            pose.settled(base, base_rot).0,
            base + Vec3::Y * (0.004 - 0.05),
            "位移和抬升必须都算进去"
        );
    }

    /// 顶视换手牌投影的那一点，**两边都得在画面外**。
    ///
    /// 手牌层那一排（屏幕上高 179 px）是靠 `peek_exit` 滑出画面下沿的 ——
    /// 滑到 `PEEK_FLIP` 必须已经彻底看不见，换投影才没有跳变。
    /// 桌面那一排不用管：它此刻还在近端桌沿外面（实测 peek_t=0.51 时
    /// 画面底部 160 px 全是台呢，一张牌都没有）。
    #[test]
    fn 换手牌投影时手牌层已经完全滑出画面() {
        assert_eq!(peek_exit(0.0), 0.0, "不顶视就不该动");
        assert_eq!(peek_exit(PEEK_FLIP), 1.0, "换投影那一刻必须已经滑到底");
        assert_eq!(peek_exit(1.0), 1.0, "换完就一直待在画面外");
        // 单调：中途松开 Shift 掉头，滑出去的距离只能往回走，不能跳
        let mut last = -1.0;
        for i in 0..=100 {
            let v = peek_exit(i as f32 / 100.0);
            assert!(v >= last, "peek_exit 不单调：{i}% 处 {v} < {last}");
            last = v;
        }
        // 滑得够不够远由常量旁边那条 `const _: () = assert!(..)` 在编译期管
        assert_eq!(peek_hand_shift(PEEK_FLIP).y, -HAND_EXIT_DROP);
        assert_eq!(peek_hand_shift(0.0), Vec3::ZERO);
    }

    /// 报听后扣倒的手牌：躺平、背朝上 —— 朝向必须跟牌墙一致（那是"背朝上"的定义）。
    #[test]
    fn 扣倒的手牌和牌墙同朝向() {
        let lay = hand_lay_pose(1, 0, 13);
        let wall = wall_pose(1, 0, 17, 0);
        // 用点积比：两个相同的四元数取 angle_between 时 acos 可能吃到 1.0000001 → NaN
        assert!(
            lay.rotation.dot(wall.rotation).abs() > 1.0 - 1e-4,
            "扣倒应当跟牌墙一样：背面朝上"
        );
        // 躺平了：中心高度是一张牌的半厚，不再是立牌的一半高
        assert!((lay.translation.y - TABLE_TOP_Y - TILE_T / 2.0).abs() < 1e-5);
        assert!(lay.translation.y < hand_pose(1, 0, 13).translation.y);
    }

    /// 两种手牌摆法（桌面立牌 / 正交手牌层）共用同一条排法：
    /// 间距一样、整行居中的算法一样，差别只在相机和高度。
    #[test]
    fn 手牌层和立牌用同一条排法() {
        let count = 14;
        for i in 0..count {
            let overlay = hand_overlay_pose(i, count, 0.0).translation.x;
            let table = hand_pose(0, i, count).translation.x;
            assert!(
                (overlay - table).abs() < 1e-6,
                "第 {i} 张两处排法不一致：手牌层 {overlay:.4} / 桌面 {table:.4}"
            );
        }
        // 摸牌那条缝：整行居中，所以缝两边各摊一半 —— 最后一张右移 gap/2，
        // 其余的左移 gap/2。这个"摊一半"也是同一条排法给出的。
        let gap = HAND_DRAWN_GAP;
        let half = gap / 2.0;
        let last = hand_pose(0, count - 1, count).translation.x;
        let first = hand_pose(0, 0, count).translation.x;
        assert!(
            (hand_overlay_pose(count - 1, count, gap).translation.x - last - half).abs() < 1e-6,
            "摸牌缝没摊到最右一张上"
        );
        assert!(
            (hand_overlay_pose(0, count, gap).translation.x - first + half).abs() < 1e-6,
            "摸牌缝没把整行往左推"
        );
    }

    /// 手牌行：摸进来的那张前面要多一条缝，整行仍然居中。
    #[test]
    fn 摸进来的那张单独排在最右边() {
        let n = 14;
        let gap = HAND_DRAWN_GAP;
        let first = hand_overlay_pose(0, n, gap).translation.x;
        let second_last = hand_overlay_pose(n - 2, n, gap).translation.x;
        let last = hand_overlay_pose(n - 1, n, gap).translation.x;
        // 最后一张前的步距 = 常规步距 + 那条缝
        assert!(
            (last - second_last - (TILE_PITCH + gap)).abs() < 1e-6,
            "摸牌缝没生效：{second_last} → {last}"
        );
        // 整行左右对称（居中）
        assert!((first + last).abs() < 1e-6, "整行没居中：{first} .. {last}");
        // 没有摸牌时步距就是常规步距
        let a = hand_overlay_pose(n - 2, n, 0.0).translation.x;
        let b = hand_overlay_pose(n - 1, n, 0.0).translation.x;
        assert!((b - a - TILE_PITCH).abs() < 1e-6);
        // 整行放得进视口（13 张 + 缝也不能顶出去）
        assert!(
            last + TILE_W / 2.0 <= HAND_VIEW.0 / 2.0,
            "手牌行超出视口：{}",
            last + TILE_W / 2.0
        );
    }

    /// 缝的硬约束：牌与牌之间要贴着。
    ///
    /// 缝按绝对值给（`TILE_GAP`），不能按牌宽的比例 —— 牌一放大，比例缝就散开了。
    /// 同时牌墙还得角角相接：17 墩半长 + 半张牌长 ≤ WALL_RING。
    #[test]
    fn 牌缝是贴着的() {
        let gap = TILE_PITCH - TILE_W;
        assert!((0.0005..=0.003).contains(&gap), "立牌缝 {gap} 太大或穿模");
        let dgap = DISCARD_PITCH - TILE_W;
        assert!((0.0005..=0.0035).contains(&dgap), "弃牌列缝 {dgap} 不合理");
        let drow = DISCARD_ROW - TILE_H;
        assert!((0.0005..=0.0035).contains(&drow), "弃牌行缝 {drow} 不合理");
        // 牌墙跟立牌用同一条缝（`WALL_HALF_SIDE` 就是按 TILE_PITCH 推的）
        assert!(
            (TILE_PITCH - TILE_W - TILE_GAP).abs() < 1e-6,
            "步距不是牌宽加一条缝"
        );
        // 四角不再相接，但墙不许顶出这一环（否则会压到副露/手牌）。
        // 全常量表达式，放 const 块里编译期就查掉。
        const {
            assert!(
                WALL_HALF_SIDE + TILE_H / 2.0 <= WALL_RING,
                "牌墙会顶出 WALL_RING 这一环，压到副露/手牌"
            )
        };
    }

    /// 圆角牌网格的两条硬约束：顶点不许出界，三角形不许退化/翻转。
    ///
    /// 另加一条：三角形重心必须落在圆角矩形内部 —— 顶点都在界内但跨到圆角外侧的
    /// 三角形，肉眼看就是角上一根白刺。
    #[test]
    fn 圆角牌网格是干净的() {
        let (w, h, t) = (TILE_W, TILE_H, TILE_T);
        let mesh = rounded_tile_mesh(w, h, t, 0.002);
        let positions = mesh.attribute(Mesh::ATTRIBUTE_POSITION).unwrap();
        let bevy::mesh::VertexAttributeValues::Float32x3(pos) = positions else {
            panic!("位置属性应当是 Float32x3");
        };
        let eps = 1e-5;
        for p in pos {
            assert!(p[0].abs() <= w / 2.0 + eps, "x 出界: {p:?}");
            assert!(p[1].abs() <= h / 2.0 + eps, "y 出界: {p:?}");
            assert!(p[2].abs() <= t / 2.0 + eps, "z 出界: {p:?}");
        }
        let inside = |x: f32, y: f32| {
            let cx = (w / 2.0 - 0.002).max(0.0);
            let cy = (h / 2.0 - 0.002).max(0.0);
            let dx = (x.abs() - cx).max(0.0);
            let dy = (y.abs() - cy).max(0.0);
            (dx * dx + dy * dy).sqrt() <= 0.002 + 1e-5
        };
        let bevy::mesh::Indices::U32(idx) = mesh.indices().unwrap() else {
            panic!("应当是 u32 索引");
        };
        for tri in idx.chunks(3) {
            let a = Vec3::from_array(pos[tri[0] as usize]);
            let b = Vec3::from_array(pos[tri[1] as usize]);
            let c = Vec3::from_array(pos[tri[2] as usize]);
            let area = (b - a).cross(c - a).length() / 2.0;
            assert!(area > 1e-9, "退化三角形: {tri:?}");
            // 结构断言：要么三点同一个 z（盖的三角扇），要么其中两点共享 (x,y)
            // （侧墙的两个前/后顶点）。任何"跨部件连点"的三角形都会在这里露出来。
            let same_z = (a.z - b.z).abs() < 1e-6 && (b.z - c.z).abs() < 1e-6;
            let pair_xy = |u: Vec3, v: Vec3| (u.x - v.x).abs() < 1e-6 && (u.y - v.y).abs() < 1e-6;
            assert!(
                same_z || pair_xy(a, b) || pair_xy(b, c) || pair_xy(a, c),
                "跨部件连点的三角形: {tri:?} 顶点 {:?}{:?}{:?}",
                a,
                b,
                c
            );
            let centroid = (a + b + c) / 3.0;
            assert!(
                inside(centroid.x, centroid.y),
                "三角形跨出圆角外侧: {tri:?} 重心 {centroid:?}  顶点 {:?}{:?}{:?}",
                a,
                b,
                c
            );
        }
    }
}



#[cfg(test)]
mod reveal_tests {
    use super::*;

    /// 摊牌：四家的牌都得**躺平、面朝上**。牌的本地 +Y 是厚度方向（面朝 +Y 才是面朝上），
    /// 所以四条边里的"厚"那条要指世界上方。
    #[test]
    fn 摊牌的牌面一律朝上() {
        for seat in 0..4 {
            for i in 0..13 {
                let rot = hand_reveal_pose(seat, i, 13).rotation;
                // 牌面法线是本地 +Z（牌是"XY 平面 + Z 厚度"建出来的）
                let up = rot * Vec3::Z;
                assert!(
                    up.dot(Vec3::Y) > 0.9,
                    "座位 {seat} 第 {i} 张没躺平：厚度方向 {up:?}"
                );
            }
        }
    }
}
