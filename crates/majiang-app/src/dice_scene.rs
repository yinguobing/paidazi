//! 开局掷骰子（忻州规矩：两颗，定开牌位置）。
//!
//! 用户的要求（2026-11-22，三轮）：
//! - **不显示文字**；
//! - 骰子在**牌墙立起来之后**才掷，掷完才从骰子算出的位置摸牌；
//! - **不推镜头**。第一版落地后学杠那样推近，当天试玩就否了："推进是多余的，
//!   点数清晰可见" —— 骰子摆在靠近玩家的这一侧，基准机位本来就看得清两颗的点数；
//! - **骰子本身要像实物**。第一版是六个平面拼的正方体 + 一张 64 px 的纯色贴图，
//!   放大看是"一块贴了图的方糖"：没有棱边高光、点数像印上去的、侧面发褐。
//!
//! 所以现在这个骰子是**真几何**：
//! - 六个平面 + 12 条棱的圆柱面 + 8 个角的球面，棱角圆角半径 2.4 mm（真骰子的比例）；
//! - 每个平面的点数不是贴图上的黑圆，而是**凹进去的坑**（深 1.2 mm，坑口一圈 0.5 mm
//!   倒角），法线按高度场解析求 —— 坑壁自己吃光、自己出阴影，任何角度都对；
//! - 贴图只负责"漆的颜色"：1 点红、其余墨（用户定的"一点红"），加一点骨料微斑。
//!
//! 不接真物理：抛出、两次弹跳、摆正全是关键帧 + 阻尼，和牌/机关的动画是同一套做法。

use bevy::prelude::*;
use majiang_core::dice::Dice;

use crate::scene::{TABLE_SIZE, TABLE_TOP_Y};

/// 骰子边长（米）。真实骰子约 16 mm，这里放大到 26 mm——手机屏上才看得清点数
const SIDE: f32 = 0.026;
/// 半边长
const HALF: f32 = SIDE * 0.5;
/// 棱角的圆角半径：真骰子 16 mm 上约 1.5 mm，同比例过来就是 2.4 mm
const CORNER: f32 = 0.0024;
/// 平面区的半边长：倒角从这条线往外翻
const FLAT: f32 = HALF - CORNER;
/// 每个平面切成 72×72。点数的凹坑和坑口倒角全靠它成形（一格 0.29 mm）
const FACE_SEG: u32 = 72;
/// 棱/角的圆弧分 6 段（和平面边的分段对齐，接缝没有 T 形缺口）
const BEVEL_SEG: u32 = 6;
/// 点数半径占整面边长的比例（真骰子约 0.22 的直径，这里半径 0.11）
const PIP_R: f32 = 0.11;
/// 骰身的粗糙度（抛光塑料）与点数的粗糙度（哑光漆）
const BODY_ROUGH: f32 = 0.34;
const PIP_ROUGH: f32 = 0.95;
/// 点数坑深 0.6 mm（真骰子 16 mm 上约 0.7 mm）。
/// 先做过 1.2 mm：坑壁太陡，正上方一照就是"中间亮、一圈黑"的甜甜圈，
/// 12 px 的点数看着像纽扣。0.6 mm 只剩坑口一圈阴影，读起来才是"黑点"。
const PIP_DEPTH: f32 = 0.0006;
/// 坑底平区占坑半径的比例（钻头留下的平面）
const PIP_FLAT: f32 = 0.42;

/// 一颗骰子落地后停在哪（相对桌心）
const SPOT_A: Vec3 = Vec3::new(-0.075, 0.0, 0.075);
const SPOT_B: Vec3 = Vec3::new(0.075, 0.0, 0.075);
/// 抛掷起点高度
const TOSS_H: f32 = 0.42;
/// 整段动画：落下 0.42s、两次弹跳 0.34s、摆正 0.26s
const FALL: f32 = 0.42;
const BOUNCE: f32 = 0.34;
const SETTLE: f32 = 0.26;
/// 从开始抛到停稳
pub const TOSS_SECS: f32 = FALL + BOUNCE + SETTLE;
/// 骰子停稳后再等多久才开始发牌。
///
/// 骰子从牌墙升完那一刻开始抛，`TOSS_SECS` 后完全静止。原来这里还压着一段
/// 1.50 s 的镜头推近/停留（用户 2026-11-22 上午定的），当天下午试玩就砍了：
/// "推进是多余的"。**留 0.40 s 的静场**——骰子一停就立刻飞牌，眼睛来不及
/// 把点数读进脑子；0.40 s 刚好是"看一眼"的时间，不到一拍的迟钝。
pub const DICE_SETTLE_HOLD: f32 = 0.40;
/// 发牌前要等多久（`begin_deal` 的 lead-in）。
/// 发牌在"墙升完 + DEAL_GAP + 本常量"之后开始，所以要减掉 DEAL_GAP。
pub const DICE_WAIT: f32 = TOSS_SECS + DICE_SETTLE_HOLD - crate::deal::DEAL_GAP;

/// 六种点数在面内的位置（UV 0..1，居中对称）
const PIP_LAYOUT: [&[(f32, f32)]; 6] = [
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
    /// 已经砸到桌面（落地声响过一次；也用来标记"只响一次"）
    pub landed: bool,
    /// 骰子落地声（`sfx/dice.ogg`，CC0）
    pub sound: Option<Handle<AudioSource>>,
}

/// 点数是第几格（0..6）→ 那个面的法线方向。
///
/// 对面相加必须是 7：+X=1 / -X=6 / +Y=2 / -Y=5 / +Z=3 / -Z=4
fn face_axis(value: u8) -> Vec3 {
    match value {
        1 => Vec3::X,
        2 => Vec3::Y,
        3 => Vec3::Z,
        4 => Vec3::NEG_Z,
        5 => Vec3::NEG_Y,
        _ => Vec3::NEG_X,
    }
}

/// 轴 → 贴图里那一格（`face_axis` 的反查）
fn cell_for_axis(axis: Vec3) -> u32 {
    for cell in 0..6u32 {
        if face_axis(cell as u8 + 1) == axis {
            return cell;
        }
    }
    0
}

/// 把"面内 UV（0..1）"换成贴图里那一格（6 格竖条）的 UV
fn cell_uv(cell: u32, u: f32, v: f32) -> [f32; 2] {
    [u, (cell as f32 + v) / 6.0]
}

/// 一个面的凹坑高度场：给定面内坐标 `(a, b)`（米，面心为原点），
/// 返回 `(高度, ∂h/∂a, ∂h/∂b)`。没有点数的地方就是 `(0, 0, 0)`。
///
/// 剖面是一条 smoothstep：坑口与平面**相切**（导数为 0），坑底 42% 半径内是平的。
/// 这里原来还有一圈 0.5 mm 的坑口倒角，想做出"钻出来的"硬边 —— 结果 72×72 的
/// 网格一格 0.29 mm，倒角只有两格宽，采出来是一圈毛刺，放大看每个点数都像长了
/// 一圈瘊子（截图里那圈白亮边就是它）。相切的圆滑坑在同一分辨率下是干净的，
/// 100 px 一个面时根本分不出硬边和圆边。
fn pip_height(value: u8, a: f32, b: f32) -> (f32, f32, f32) {
    let r = PIP_R * SIDE;
    let rb = r * PIP_FLAT;
    let mut best = (0.0f32, 0.0f32, 0.0f32);
    for &(u, v) in PIP_LAYOUT[value as usize - 1] {
        let (da, db) = (a - (u - 0.5) * SIDE, b - (v - 0.5) * SIDE);
        let d = (da * da + db * db).sqrt();
        if d >= r {
            continue;
        }
        let k = ((r - d) / (r - rb)).clamp(0.0, 1.0);
        let step = k * k * (3.0 - 2.0 * k);
        let dstep = 6.0 * k * (1.0 - k) / (r - rb);
        let h = -PIP_DEPTH * step;
        if h < best.0 {
            // 坡度沿半径方向 → 换成 (a, b) 两个分量
            let slope = PIP_DEPTH * dstep;
            let (ga, gb) = if d > 1e-7 {
                (slope * da / d, slope * db / d)
            } else {
                (0.0, 0.0)
            };
            best = (h, ga, gb);
        }
    }
    best
}

/// 环境变量读一个 f32（骰子只有"反弹光强度"这一个调参口）
fn env_f32(key: &str, default: f32) -> f32 {
    std::env::var(key)
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(default)
}

/// 一个 2×2 超采样点用到的伪随机数（-1..1）：贴图上的骨料微斑用它，确定性
fn hash2(x: u32, y: u32) -> f32 {
    let h = (x.wrapping_mul(0x27d4_eb2d) ^ y.wrapping_mul(0x1656_67b1)).wrapping_mul(0x9e37_79b1);
    ((h >> 8) & 0xffff) as f32 / 32_767.5 - 1.0
}

/// 六面点数的贴图，返回 `(底色, 金属/粗糙度)` 两张。
///
/// 点数现在由几何凹坑负责形状和光影，底色贴图只画**漆**：1 点是红的（用户定的
/// "一点红"），其余墨黑；边缘 2×2 超采样，不然 26 mm 上就是一圈锯齿。
///
/// 第二张是粗糙度：**漆是哑光的（0.95），骰身是抛光的（0.34）**。这张图不做，
/// 每个坑底都朝上、清漆又亮，环境贴图会在坑底打出一块高光 —— 黑点变成"中间发亮
/// 的甜甜圈"（试过，就是那个样子）。
fn pip_textures(images: &mut Assets<Image>) -> (Handle<Image>, Handle<Image>) {
    use bevy::asset::RenderAssetUsages;
    use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};

    /// 每格 256 px：骰子面在 1440p 上约 100 px，1:1 采样，不糊
    const CELL: u32 = 256;
    /// 2×2 超采样
    const SS: u32 = 2;

    let extent = Extent3d {
        width: CELL,
        height: CELL * 6,
        depth_or_array_layers: 1,
    };
    let mut img = Image::new(
        extent,
        TextureDimension::D2,
        vec![0u8; (CELL * CELL * 6 * 4) as usize],
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::default(),
    );
    let mut mr = Image::new(
        extent,
        TextureDimension::D2,
        vec![0u8; (CELL * CELL * 6 * 4) as usize],
        // 数据贴图不能走 sRGB：粗糙度是要乘进 BRDF 的线性值
        TextureFormat::Rgba8Unorm,
        RenderAssetUsages::default(),
    );
    // 骨料色：吊灯是 4000K 的暖光，贴图这里就**不能再带黄**（牌面踩过一次：
    // 底色调暖 + 暖灯 = 发黄的塑料）。这里给中性偏冷一点，照亮后刚好回到象牙白。
    let ivory = [228u8, 228u8, 226];
    let ink = [14u8, 12u8, 11];
    let red = [168u8, 44u8, 36];
    let data = img.data.as_mut().expect("刚建好的图必然有 data");
    let mr_data = mr.data.as_mut().expect("刚建好的图必然有 data");
    for face in 0..6u32 {
        let pips = PIP_LAYOUT[face as usize];
        let paint = if face == 0 { red } else { ink };
        for y in 0..CELL {
            for x in 0..CELL {
                let mut acc = [0.0f32; 3];
                let mut covered = 0u32;
                for sy in 0..SS {
                    for sx in 0..SS {
                        let fx = (x as f32 + (sx as f32 + 0.5) / SS as f32) / CELL as f32;
                        let fy = (y as f32 + (sy as f32 + 0.5) / SS as f32) / CELL as f32;
                        // 漆填到坑口：投影半径就是 PIP_R
                        let in_pip = pips.iter().any(|&(px, py)| {
                            let (dx, dy) = (fx - px, fy - py);
                            (dx * dx + dy * dy).sqrt() < PIP_R
                        });
                        if in_pip {
                            covered += 1;
                        }
                        let base = if in_pip { paint } else { ivory };
                        // 骨料不是纯色：±2.5% 的微斑。越均匀越像塑料
                        let g = 1.0 + 0.025 * hash2(x * SS + sx, y * SS + sy + face * 977);
                        for (a, c) in acc.iter_mut().zip(base) {
                            *a += c as f32 * g;
                        }
                    }
                }
                let i = (((face * CELL + y) * CELL + x) * 4) as usize;
                let n = (SS * SS) as f32;
                for (k, v) in acc.iter().enumerate() {
                    data[i + k] = (v / n).round().clamp(0.0, 255.0) as u8;
                }
                data[i + 3] = 255;
                // R 未用，G=粗糙度，B=金属度（非金属）。覆盖率混合让漆和象牙的
                // 交界也有抗锯齿 —— 不然哑光/抛光的分界会是一圈硬齿
                let cov = covered as f32 / n;
                let rough = BODY_ROUGH + (PIP_ROUGH - BODY_ROUGH) * cov;
                mr_data[i] = 255;
                mr_data[i + 1] = (rough * 255.0).round().clamp(0.0, 255.0) as u8;
                mr_data[i + 2] = 0;
                mr_data[i + 3] = 255;
            }
        }
    }
    (images.add(img), images.add(mr))
}

/// 圆角骰子网格：6 个平面（带点数凹坑）+ 12 条棱的圆柱面 + 8 个角的球面。
///
/// 轴序 `(n, a, b)` 取右手系（`a × b = n`），平面的三角形才朝外；
/// 棱和角的绕向由符号组合决定，`flip` 就是那一位。
fn die_mesh() -> Mesh {
    use bevy::asset::RenderAssetUsages;
    use bevy::mesh::{Indices, PrimitiveTopology};

    let mut positions: Vec<[f32; 3]> = Vec::new();
    let mut normals: Vec<[f32; 3]> = Vec::new();
    let mut uvs: Vec<[f32; 2]> = Vec::new();
    let mut indices: Vec<u32> = Vec::new();

    // 6 个平面：法线 / 面内两条轴 / 贴图格子
    let faces: [(Vec3, Vec3, Vec3, u32); 6] = [
        (Vec3::X, Vec3::Y, Vec3::Z, 0),
        (Vec3::NEG_X, Vec3::Z, Vec3::Y, 5),
        (Vec3::Y, Vec3::Z, Vec3::X, 1),
        (Vec3::NEG_Y, Vec3::X, Vec3::Z, 4),
        (Vec3::Z, Vec3::X, Vec3::Y, 2),
        (Vec3::NEG_Z, Vec3::Y, Vec3::X, 3),
    ];
    let stride = FACE_SEG + 1;
    for (n, a_axis, b_axis, cell) in faces {
        let value = cell as u8 + 1;
        let base = positions.len() as u32;
        for j in 0..=FACE_SEG {
            for i in 0..=FACE_SEG {
                let a = -FLAT + 2.0 * FLAT * i as f32 / FACE_SEG as f32;
                let b = -FLAT + 2.0 * FLAT * j as f32 / FACE_SEG as f32;
                let (h, ga, gb) = pip_height(value, a, b);
                let p = n * (HALF + h) + a_axis * a + b_axis * b;
                positions.push(p.to_array());
                // 高度场的法线：面内斜率 (ga, gb) → 局部法线 (-ga, -gb, 1)
                let local = Vec3::new(-ga, -gb, 1.0).normalize();
                let world = a_axis * local.x + b_axis * local.y + n * local.z;
                normals.push(world.normalize().to_array());
                uvs.push(cell_uv(cell, 0.5 + a / SIDE, 0.5 + b / SIDE));
            }
        }
        for j in 0..FACE_SEG {
            for i in 0..FACE_SEG {
                let v00 = base + j * stride + i;
                let v10 = v00 + 1;
                let v01 = v00 + stride;
                let v11 = v01 + 1;
                indices.extend_from_slice(&[v00, v10, v11, v00, v11, v01]);
            }
        }
    }

    // 12 条棱：绕圆柱翻 90°，两端正好落在相邻两个平面的边上。
    // 棱上的 UV 一律落在那一格贴图的象牙边（点数图案离边还有 9%），倒角是纯象牙色。
    let axes = [Vec3::X, Vec3::Y, Vec3::Z];
    for ai in 0..3usize {
        let at = axes[ai];
        for s1 in [1.0f32, -1.0] {
            for s2 in [1.0f32, -1.0] {
                let bb = axes[(ai + 1) % 3] * s1;
                let nn = axes[(ai + 2) % 3] * s2;
                let cell = cell_for_axis(bb);
                let flip = s1 * s2 < 0.0;
                let base = positions.len() as u32;
                for j in 0..=BEVEL_SEG {
                    let phi = std::f32::consts::FRAC_PI_2 * j as f32 / BEVEL_SEG as f32;
                    let (c, s) = (phi.cos(), phi.sin());
                    let normal = bb * c + nn * s;
                    for i in 0..=FACE_SEG {
                        let t = -FLAT + 2.0 * FLAT * i as f32 / FACE_SEG as f32;
                        let p = at * t + bb * (FLAT + CORNER * c) + nn * (FLAT + CORNER * s);
                        positions.push(p.to_array());
                        normals.push(normal.to_array());
                        uvs.push(cell_uv(cell, 0.5 + t / SIDE, 0.5 + s2 * FLAT / SIDE));
                    }
                }
                for j in 0..BEVEL_SEG {
                    for i in 0..FACE_SEG {
                        let v00 = base + j * stride + i;
                        let v10 = v00 + 1;
                        let v01 = v00 + stride;
                        let v11 = v01 + 1;
                        if flip {
                            indices.extend_from_slice(&[v00, v11, v01, v00, v10, v11]);
                        } else {
                            indices.extend_from_slice(&[v00, v01, v11, v00, v11, v10]);
                        }
                    }
                }
            }
        }
    }

    // 8 个角：半径 CORNER 的球面八分之一。
    //
    // 用"球面三角形 + 重心坐标"而不是经纬度参数化：经纬度在极点会塌成一点，
    // 一批三角形面积为零（第一版就是这样，测试里的面积断言直接抓到了）。
    // 三个顶点是 (±CORNER,0,0)、(0,±CORNER,0)、(0,0,±CORNER) 方向，
    // 三条边正好是相邻三条棱的端头弧线，每条分 BEVEL_SEG 段 —— 接缝严丝合缝。
    let seg = BEVEL_SEG;
    for sx in [1.0f32, -1.0] {
        for sy in [1.0f32, -1.0] {
            for sz in [1.0f32, -1.0] {
                let center = Vec3::new(sx * FLAT, sy * FLAT, sz * FLAT);
                let cell = cell_for_axis(Vec3::new(sx, 0.0, 0.0));
                let flip = sx * sy * sz < 0.0;
                let uv = cell_uv(cell, 0.5 + sx * FLAT / SIDE, 0.5 + sy * FLAT / SIDE);
                let mut ids = [[0u32; BEVEL_SEG as usize + 1]; BEVEL_SEG as usize + 1];
                for i in 0..=seg {
                    for j in 0..=(seg - i) {
                        let w0 = (seg - i - j) as f32;
                        let dir = (Vec3::new(sx, 0.0, 0.0) * w0
                            + Vec3::new(0.0, sy, 0.0) * i as f32
                            + Vec3::new(0.0, 0.0, sz) * j as f32)
                            .normalize();
                        ids[i as usize][j as usize] = positions.len() as u32;
                        positions.push((center + dir * CORNER).to_array());
                        normals.push(dir.to_array());
                        // 角上一律采样到那一格的角：纯象牙
                        uvs.push(uv);
                    }
                }
                for i in 0..seg {
                    for j in 0..(seg - i) {
                        let a = ids[i as usize][j as usize];
                        let b = ids[i as usize + 1][j as usize];
                        let c = ids[i as usize][j as usize + 1];
                        if flip {
                            indices.extend_from_slice(&[a, c, b]);
                        } else {
                            indices.extend_from_slice(&[a, b, c]);
                        }
                        if i + j + 2 <= seg {
                            let d = ids[i as usize + 1][j as usize + 1];
                            // 这个小三角形的一条边是 ∂j、另一条是 ∂j-∂i，
                            // 绕向和上面那个正好相反，单独反一下
                            if flip {
                                indices.extend_from_slice(&[b, c, d]);
                            } else {
                                indices.extend_from_slice(&[b, d, c]);
                            }
                        }
                    }
                }
            }
        }
    }

    let mut mesh = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    );
    mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, positions);
    mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, normals);
    mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, uvs);
    mesh.insert_indices(Indices::U32(indices));
    mesh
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

/// 同一次掷骰永远得到同一个摆位（重放、截图都能复现）。
///
/// 返回 `(绕 Y 的偏转, x 抖动, z 抖动)`。真骰子不会两颗严丝合缝地并排、
/// 点数的方向也不会一模一样 —— 第一版是精确的 ±0.075 加精确的 `face_up`，
/// 看着像 CAD 摆的。
fn jitter(a: u8, b: u8, i: usize) -> (f32, f32, f32) {
    let seed = u32::from(a) * 97 + u32::from(b) * 31 + i as u32 * 13;
    let r = |k: u32| {
        let h = seed
            .wrapping_mul(1_664_525)
            .wrapping_add(k.wrapping_mul(1_013_904_223));
        ((h >> 9) & 0xffff) as f32 / 65_535.0
    };
    // 偏转 ±25°、位置 ±3 mm
    (
        (r(1) - 0.5) * 0.88,
        (r(2) - 0.5) * 0.006,
        (r(3) - 0.5) * 0.006,
    )
}

pub fn load_dice_assets(
    mut commands: Commands,
    server: Res<AssetServer>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut images: ResMut<Assets<Image>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    existing: Option<Res<DiceAssets>>,
) {
    // **只建一次。** 这个系统跑在每帧的牌局链里：不挡住的话，每秒往 `Assets` 里
    // 塞 60 份网格和 60 张 256×1536 的贴图 —— 内存一直涨，帧时间还白花。
    if existing.is_some() {
        return;
    }
    let mesh = meshes.add(die_mesh());
    let (tex, mr) = pip_textures(&mut images);
    let material = materials.add(StandardMaterial {
        base_color: Color::WHITE,
        base_color_texture: Some(tex),
        // 粗糙度贴图：点数的漆是哑光的，骰身是抛光的（见 `pip_textures`）
        metallic_roughness_texture: Some(mr),
        // 和牌身（象牙）同一套"抛光塑料"：低粗糙度打底 + 一层清漆。
        // 棱上一道顺光的高光带，就是"这是个立体的东西"和"一块色板"的分水岭。
        perceptual_roughness: 1.0,
        clearcoat: 0.30,
        clearcoat_perceptual_roughness: 0.18,
        // 一点点自发光当"骨料透光"的下限，别让暗面掉进纯黑（补光见 `load_dice_assets`）
        emissive: LinearRgba::rgb(0.012, 0.011, 0.010),
        ..default()
    });
    commands.insert_resource(DiceAssets {
        mesh,
        material,
        sound: server.load("sfx/dice.ogg"),
    });

    // —— 骰子脚下的"反弹光" ——
    //
    // 用户定版的光是"一盏吊灯罩着桌子"（主光/月光/补光全关），而吊灯在桌子正中央的
    // 正上方：骰子朝玩家的那一面，法线几乎没有朝上的分量，**一点直射都吃不到**，
    // 只反射到房间的暖色环境贴图 —— 整面发褐，和顶面的象牙白断层（实测亮度
    // 正面 76 / 顶面 149，差一倍）。
    //
    // 补光藏在**台面以下**：台呢顶面朝上，照不到它，所以台面上不会出现光池；
    // 这盏灯只从玩家这一侧、略低的角度把骰子的正面提回中性 —— 看上去就是
    // "台呢反上来的光"。`MJ3D_DICE_FILL=0` 可以关掉对比。
    let fill = env_f32("MJ3D_DICE_FILL", 220.0);
    if fill > 0.0 {
        commands.spawn((
            PointLight {
                intensity: fill,
                // 色温跟着吊灯走（4000K 附近）：冷一点点就会和顶面的暖白断层，
                // 变成"暖顶面 + 灰正面"的两截骰子（试过 0.88/0.92/1.0，正面直接发灰）
                color: Color::srgb(1.0, 0.94, 0.87),
                // 范围压到 0.28 m：最近的牌墙在 0.2 m 外，别让墙根也亮起来
                range: 0.28,
                shadow_maps_enabled: false,
                ..default()
            },
            Transform::from_xyz(0.0, TABLE_TOP_Y - 0.012, SPOT_A.z + 0.145),
        ));
    }
}

/// 生成两颗骰子（网格/材质/声音都来自 `DiceAssets`）
pub fn spawn_dice(commands: &mut Commands, dice: Dice, assets: &DiceAssets) {
    let mesh = assets.mesh.clone();
    let mat = assets.material.clone();
    for (i, value) in [dice.a, dice.b].into_iter().enumerate() {
        let (yaw, dx, dz) = jitter(dice.a, dice.b, i);
        let spot = (if i == 0 { SPOT_A } else { SPOT_B }) + Vec3::new(dx, 0.0, dz);
        commands.spawn((
            Die {
                value,
                spot,
                target: Quat::from_rotation_y(yaw) * face_up(value),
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
    old: Query<Entity, With<Die>>,
) {
    let Some(dice_assets) = dice_assets else {
        return;
    };
    let Some(table) = table.as_mut() else {
        return;
    };
    if table.dice_toss.is_none() {
        return;
    }
    // **等牌墙立起来再掷。**
    //
    // `begin_deal` 在 `start_round` 里就登记了骰子，可换局时中间还隔着"收桌"
    // （0.75 s × 动画倍率）——墙要等收桌演完、`sync_scene` 第一次拿到 `DealPlan`
    // 那一帧才开始升。倒计时若从登记那一刻起算，第 2 局起的骰子就早了一个收桌的
    // 时间：墙还没长到一半，骰子已经砸在桌上了（用户 2026-11-22 的要求是
    // "牌墙立好之后才掷"）。`table.deal` 被取走 = 墙开始升的那一帧。
    if table.deal.is_some() {
        return;
    }
    let Some(dice) = table.dice_toss.take() else {
        return;
    };
    // **上一局的骰子还摆在桌上，先收掉。**
    //
    // 牌是 `TileView`，每帧重建时整批 despawn；骰子不在这条链里（也不该在 ——
    // 它们只在开局活一次），而 `teardown_entities` 的 `RoundDebris` 也不含骰子。
    // 于是第 2 局起桌上就是"4 颗骰子叠在原来两个位置"——用户截图里那个
    // 长着两张脸的骰子就是这个：上一局的停在原地，这一局的又抛下来落在它身上。
    let stale: Vec<Entity> = old.iter().collect();
    if !stale.is_empty() {
        info!("收掉上一局留下的 {} 颗骰子", stale.len());
    }
    for entity in stale {
        commands.entity(entity).despawn();
    }
    spawn_dice(&mut commands, dice, &dice_assets);
    // 骰子在牌墙立起来之后才落下：计时从"墙升完"那一刻算 0
    // （`t = -WALL_RISE`：墙升满的那一刻 t 正好归零）
    roll.dice = Some(dice);
    roll.t = -crate::deal::WALL_RISE;
    roll.spawned = true;
    roll.touched = false;
    roll.landed = false;
    roll.sound = Some(dice_assets.sound.clone());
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
            roll.landed = true; // 第一次砸到桌面：响一声（只响这一下）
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
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::mesh::VertexAttributeValues;

    fn positions(mesh: &Mesh) -> Vec<Vec3> {
        match mesh.attribute(Mesh::ATTRIBUTE_POSITION) {
            Some(VertexAttributeValues::Float32x3(v)) => {
                v.iter().map(|p| Vec3::from_array(*p)).collect()
            }
            _ => panic!("骰子网格缺位置属性"),
        }
    }

    fn normals(mesh: &Mesh) -> Vec<Vec3> {
        match mesh.attribute(Mesh::ATTRIBUTE_NORMAL) {
            Some(VertexAttributeValues::Float32x3(v)) => {
                v.iter().map(|n| Vec3::from_array(*n)).collect()
            }
            _ => panic!("骰子网格缺法线"),
        }
    }

    fn indices(mesh: &Mesh) -> Vec<u32> {
        match mesh.indices() {
            Some(bevy::mesh::Indices::U32(v)) => v.clone(),
            _ => panic!("骰子网格缺索引"),
        }
    }

    /// 六个面的点数加起来对面是 7，且每个面的法线是正交的轴向。
    #[test]
    fn opposite_faces_sum_to_seven() {
        for v in 1..=6u8 {
            let a = face_axis(v);
            let o = face_axis(7 - v);
            assert!(
                (a + o).length() < 1e-6,
                "{v} 点和 {} 点不是对面：{a:?} / {o:?}",
                7 - v
            );
            assert!((a.length() - 1.0).abs() < 1e-6);
            assert_eq!(cell_for_axis(a), u32::from(v) - 1);
        }
    }

    /// 点数朝上的旋转：无论再加多少偏转，点数所在的那个面朝上。
    #[test]
    fn face_up_keeps_the_face_on_top() {
        for v in 1..=6u8 {
            for yaw in [-0.44f32, -0.2, 0.0, 0.17, 0.44] {
                let rot = Quat::from_rotation_y(yaw) * face_up(v);
                let up = rot * face_axis(v);
                assert!(
                    (up - Vec3::Y).length() < 1e-5,
                    "{v} 点偏转 {yaw} 后没朝上：{up:?}"
                );
            }
        }
    }

    /// 网格是凸的、尺寸对、法线朝外、三角形绕向朝外 ——
    /// 绕向错了会被背面剔除，屏幕上就是一个个黑洞。
    #[test]
    fn die_mesh_faces_outward() {
        let mesh = die_mesh();
        let pos = positions(&mesh);
        let nrm = normals(&mesh);
        assert!(pos.len() > 30_000, "顶点太少：{}", pos.len());
        assert_eq!(pos.len(), nrm.len());
        for (p, n) in pos.iter().zip(&nrm) {
            assert!(
                p.abs().max_element() <= HALF + 1e-6,
                "顶点出界：{p:?}（半边长 {HALF}）"
            );
            assert!(
                (n.length() - 1.0).abs() < 1e-4,
                "法线没归一化：{n:?}（长度 {}）",
                n.length()
            );
            // 法线整体朝外。**不能要求 n·p > 0**：点数是凹坑，坑壁上那段法线
            // 允许往侧面倒（这里最多 -0.6% 的投影），但整体一律朝外；
            // 哪个面写反了，这一条会给出接近 -1 的值。
            assert!(
                n.dot(p.normalize()) > -0.02,
                "法线朝内：p={p:?} n={n:?} 投影 {:.3}",
                n.dot(p.normalize())
            );
        }
        let idx = indices(&mesh);
        assert_eq!(idx.len() % 3, 0);
        for tri in idx.chunks(3) {
            let (p0, p1, p2) = (
                pos[tri[0] as usize],
                pos[tri[1] as usize],
                pos[tri[2] as usize],
            );
            let geo = (p1 - p0).cross(p2 - p0);
            let avg = nrm[tri[0] as usize] + nrm[tri[1] as usize] + nrm[tri[2] as usize];
            assert!(
                geo.dot(avg) > 0.0,
                "三角形绕向反了：{tri:?} 面积 {:.3e}",
                geo.length() * 0.5
            );
        }
    }

    /// 坑是真的挖下去了，而且六个面都有；坑口一圈倒角把高度从 0 拉到 -0.35 mm。
    #[test]
    fn pips_are_recessed() {
        let r = PIP_R * SIDE;
        for v in 1..=6u8 {
            let pips = PIP_LAYOUT[v as usize - 1];
            for &(u, w) in pips {
                let (cx, cy) = ((u - 0.5) * SIDE, (w - 0.5) * SIDE);
                // 坑心最深：正好 PIP_DEPTH
                let (h, _, _) = pip_height(v, cx, cy);
                assert!((h + PIP_DEPTH).abs() < 1e-6, "{v} 点的坑心深度不对：{h}");
                // 坑口和平面相切：离坑口只差 1% 半径时几乎已经回到原面
                let (rim, _, _) = pip_height(v, cx + r * 0.99, cy);
                assert!(
                    rim < 0.0 && rim > -PIP_DEPTH * 0.02,
                    "{v} 点的坑口不是相切收口：{rim}"
                );
                // 坑口外侧必须回到原面
                let (out, _, _) = pip_height(v, cx + r * 1.05, cy);
                assert_eq!(out, 0.0, "{v} 点的坑口外面还有坡度");
            }
            // 面的四角是纯平的
            let (corner, _, _) = pip_height(v, FLAT * 0.98, FLAT * 0.98);
            assert_eq!(corner, 0.0, "{v} 点的面角被坑波及了");
            // 点数图案必须落在平面区里（凹坑不能爬上圆角）
            for &(u, w) in pips {
                let far = ((u - 0.5) * SIDE).abs().max(((w - 0.5) * SIDE).abs()) + r;
                assert!(far <= FLAT, "点数伸出平面区：{far} > {FLAT}");
            }
        }
    }

    /// 换一局必须把上一局的两颗收掉，否则每局多留两颗叠在原位
    /// （用户看到的"两个骰子叠加"就是第 2 局起的样子）。
    ///
    /// 这里跑的是真的 `toss_on_deal`：世界是裸的 `World`，只装它要读的东西。
    #[test]
    fn a_new_round_sweeps_the_old_dice() {
        use bevy::ecs::system::RunSystemOnce;
        use majiang_core::engine::Game;
        use majiang_core::rules::Rules;

        let mut world = World::new();
        world.insert_resource(Assets::<Mesh>::default());
        world.insert_resource(DiceAssets {
            mesh: Handle::default(),
            material: Handle::default(),
            sound: Handle::default(),
        });
        world.insert_resource(DiceRoll::default());
        // 上一局留下的两颗
        for value in [2u8, 5] {
            world.spawn((
                Die {
                    value,
                    spot: SPOT_A,
                    target: face_up(value),
                    lag: 0.0,
                },
                Transform::default(),
            ));
        }
        let mut table = crate::play::Table::new(
            Game::new(Rules::shanxi(), 7, crate::play::seats(), 0),
            false,
            false,
        );
        table.dice_toss = Some(Dice::new(3, 6));
        world.insert_resource(table);

        world
            .run_system_once(toss_on_deal)
            .expect("toss_on_deal 跑不起来");

        let dice: Vec<u8> = world
            .query::<&Die>()
            .iter(&world)
            .map(|d| d.value)
            .collect();
        assert_eq!(dice.len(), 2, "桌上剩下的骰子数不对：{dice:?}");
        assert!(
            dice.contains(&3) && dice.contains(&6),
            "新的两颗没生成：{dice:?}"
        );
    }

    /// 摆位抖动：同一次掷骰可复现，范围有界，两颗不一样。
    #[test]
    fn jitter_is_deterministic() {
        for a in 1..=6u8 {
            for b in 1..=6u8 {
                let one = jitter(a, b, 0);
                let two = jitter(a, b, 1);
                assert_eq!(one, jitter(a, b, 0), "{a}+{b} 的摆位不确定");
                assert!(one.0.abs() <= 0.44 && two.0.abs() <= 0.44);
                assert!(one.1.abs() <= 0.003 && one.2.abs() <= 0.003);
                assert_ne!(one.0, two.0, "{a}+{b} 两颗骰子的偏转一样");
            }
        }
    }
}
