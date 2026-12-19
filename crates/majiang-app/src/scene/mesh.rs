//! 从 `scene.rs` 拆出来的部分（`use super::*` 拿类型和常量）。

use super::*;

/// 色温 → sRGB（黑体近似，Tanner Helland 的常用拟合）。
///
/// 场景主光、手牌层灯、以及手牌面的 unlit 提亮**共用这一个值**，三层色温才可能
/// 真的一致 —— 之前手牌是 5000K、场景主光是 4400K，手牌一眼就看得出"没被这盏灯照到"。
pub(crate) fn key_color() -> Color {
    kelvin_color(env_f32("MJ3D_KELVIN", 6000.0))
}

/// 任意色温 → sRGB。主光用自己的色温，桌上那盏吊灯用另一个（默认更暖）。
pub(crate) fn kelvin_color(kelvin: f32) -> Color {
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

/// 台呢这一帧实际铺几分。
///
/// 机关板（`mechanism::felt_uv`）和桌面材质都读这个 —— 以前一边读环境变量、
/// 一边读常量，`MJ3D_FELT_UV` 一调，机关的正面就跟台呢对不上了。
pub fn felt_uv_scale() -> f32 {
    env_f32("MJ3D_FELT_UV", FELT_UV_SCALE)
}

/// 从环境变量读一个 bool：认 `1` / `true` / `on` / `yes`（大小写不论）。
pub(crate) fn env_bool(key: &str, default: bool) -> bool {
    match std::env::var(key) {
        Ok(v) => matches!(
            v.trim().to_ascii_lowercase().as_str(),
            "1" | "true" | "on" | "yes"
        ),
        Err(_) => default,
    }
}

/// 从环境变量读一个 f32，读不到就用默认值。
pub(crate) fn env_f32(key: &str, default: f32) -> f32 {
    std::env::var(key)
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(default)
}

/// 把牌身网格沿 z 切成前后两段（真实麻将牌是两层：前面象牙、后面深绿）。
///
/// 牌身网格只有侧身（正/背面是独立网格），这里用 Sutherland–Hodgman 把每个三角形
/// 裁到切平面两侧，跨平面的三角形两边各留一份 —— 接缝严丝合缝，不会漏光。
pub(crate) fn split_body_z(mesh: &Mesh, cut: f32) -> (Mesh, Mesh) {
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


/// Merge two tile meshes (already clipped halves of the body) into one mesh,
/// giving every vertex of `a` / `b` a constant UV (into a tiny colour atlas).
pub(crate) fn merge_with_const_uv(
    a: &Mesh,
    uv_a: [f32; 2],
    b: &Mesh,
    uv_b: [f32; 2],
) -> Mesh {
    use bevy::mesh::VertexAttributeValues;
    fn parts(mesh: &Mesh, uv: [f32; 2]) -> (Vec<[f32; 3]>, Vec<[f32; 3]>, Vec<[f32; 2]>, Vec<u32>) {
        let Some(VertexAttributeValues::Float32x3(pos)) =
            mesh.attribute(Mesh::ATTRIBUTE_POSITION)
        else {
            panic!("牌身网格缺位置属性");
        };
        let n = match mesh.attribute(Mesh::ATTRIBUTE_NORMAL) {
            Some(VertexAttributeValues::Float32x3(v)) => v.clone(),
            _ => vec![[0.0, 0.0, 1.0]; pos.len()],
        };
        let idx = match mesh.indices() {
            Some(bevy::mesh::Indices::U32(v)) => v.clone(),
            _ => panic!("牌身网格缺 U32 索引"),
        };
        (pos.clone(), n, vec![uv; pos.len()], idx)
    }
    let (pa, na, ua, ia) = parts(a, uv_a);
    let (pb, nb, ub, ib) = parts(b, uv_b);
    let base = pa.len() as u32;
    let mut pos = pa;
    pos.extend(pb);
    let mut nor = na;
    nor.extend(nb);
    let mut uvs = ua;
    uvs.extend(ub);
    let mut idx = ia;
    idx.extend(ib.into_iter().map(|i| i + base));
    let mut mesh = Mesh::new(
        bevy::mesh::PrimitiveTopology::TriangleList,
        bevy::asset::RenderAssetUsages::default(),
    );
    mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, pos);
    mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, nor);
    mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, uvs);
    mesh.insert_indices(bevy::mesh::Indices::U32(idx));
    mesh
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

/// 网格在 x / y 方向的跨度（牌面网格是按法线拆出来的一块平面）。
pub(crate) fn mesh_extent(mesh: &Mesh) -> Vec2 {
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
pub(crate) fn mesh_uv_bounds(mesh: &Mesh) -> (Vec2, Vec2) {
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
pub(crate) fn face_shift(id: usize) -> Affine2 {
    let (dx, dy) = crate::face_offsets::FACE_OFFSETS[id];
    Affine2::from_translation(Vec2::new(dx, dy))
}

/// 留象牙边：把"采样窗口"绕图像中心放大 `FACE_INSET` 倍。
///
/// 窗口放大 → 图案相对牌面变小 → 四周多出一圈象牙色（牌面图像边缘本身就是象牙色，
/// 采样越界由 ClampToEdge 延拓）。必须绕中心缩放，否则图案会被推偏。
pub(crate) fn face_inset() -> Affine2 {
    Affine2::from_translation(Vec2::splat(0.5))
        * Affine2::from_scale(Vec2::splat(FACE_INSET))
        * Affine2::from_translation(Vec2::splat(-0.5))
}

pub(crate) fn face_uv_transform(mesh: &Mesh) -> Affine2 {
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

/// 造一个"木纹按世界尺度铺、且顺着木条长度方向"的方盒网格。
///
/// Bevy 自带 `Cuboid` 的 UV 是每面 0..1 —— 1 m 长的桌沿和 45 mm 宽的窄面
/// 都用同一张图，木纹必然被拉成长条。这里按法线选投影面、用世界坐标当 UV，
/// 并且让贴图的 u 轴始终对齐 `grain` 轴：左右两根桌沿沿 z，木纹就顺着 z，
/// 不会出现"竖直边的木纹是横着的"。
pub(crate) fn wood_box_mesh(size: Vec3, tile: f32, grain: GrainAxis) -> Mesh {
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
pub(crate) fn load_texture(path: &std::path::Path, srgb: bool, repeat: bool) -> Image {
    let bytes =
        std::fs::read(path).unwrap_or_else(|err| panic!("读不到贴图 {}: {err}", path.display()));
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
    .unwrap_or_else(|err| panic!("解码贴图 {} 失败: {err}", path.display()))
}

/// 从 `assets/ibl/*.bin` 装一张立方体贴图。
///
/// 文件是我们自己的 `tools/gen-ibl.py` 烘的原始 RGBA8（6 面依次排列），
/// 读进来直接当 `TextureDimension::Cube` 用，不需要 KTX2 工具链。
pub(crate) fn load_env_cube(
    images: &mut Assets<Image>,
    path: &std::path::Path,
    size: u32,
) -> Handle<Image> {
    let bytes = std::fs::read(path)
        .unwrap_or_else(|err| panic!("读不到 IBL 贴图 {}: {err}", path.display()));
    let expected = (size * size * 4 * 6) as usize;
    assert_eq!(
        bytes.len(),
        expected,
        "IBL 贴图尺寸对不上: {}",
        path.display()
    );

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
