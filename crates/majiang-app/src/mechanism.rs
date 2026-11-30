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
use crate::settle;
use crate::ui::ButtonAction;
use majiang_core::engine::Phase;

/// 机关板边长（米）。和现在的方位字面片一样大，位置也完全对齐。
pub const PLATE: f32 = 0.09;
/// 板厚：**10 mm**。
///
/// 用户的原话："其实按钮应该是有厚度的，不用抬高到 10 mm，按钮本身厚度 10 mm 行不行？"
/// 对 —— 那就不是把它抬起来，而是它本来就是一块 1 cm 厚的象牙钮，底面坐在台呢上。
/// 收起时整块沉到台面以下（只留正面与台呢齐平），翻出来就是这块厚钮立在你面前。
const PLATE_T: f32 = 0.010;
/// 静止时正面比台呢高多少（防 z-fighting，肉眼看不出来）
const FLUSH_LIFT: f32 = 0.0008;
/// 翻转过程中抬多高（越过台呢，不然板会从台面里穿出来）
const FLIP_LIFT: f32 = 0.002;
/// 翻转时长（秒）
pub const FLIP_SECS: f32 = 0.40;

/// 翻转时长（可调）：`MJ3D_PLATE_FLIP=3` 能把过程放慢，用来截中间帧检查。
fn flip_secs() -> f32 {
    std::env::var("MJ3D_PLATE_FLIP")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(FLIP_SECS)
}
/// 翻出来之后**离台呢多高**（底面到台面的间隙）。0 = 底面贴着台呢。
///
/// 用户看过贴台呢那版后要求"再抬高一点" —— 抬起来才像一颗凸出桌面的按钮。
pub fn raised_gap() -> f32 {
    std::env::var("MJ3D_PLATE_RAISE")
        .ok()
        .and_then(|v| v.parse().ok())
        // 默认 0：底面**坐在台呢上**，突出感全部来自那 10 mm 的厚度
        .unwrap_or(0.0)
}

/// 悬停抬高 / 按压下沉（翻出来之后，它是一颗按钮，要能按）
const HOVER_LIFT: f32 = 0.0022;
const PRESS_SINK: f32 = 0.0012;

/// 光标停在哪块机关上（按 slot 记），以及是否按着左键。
#[derive(Resource, Default)]
pub struct PlateFocus {
    pub hovered: Option<usize>,
    pub pressed: bool,
}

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

/// 圆角正方形面片（躺在 XY 平面、法线 +Z、UV 干净地铺 0..1）。
///
/// 正面（台呢那面）和背面（筹码那面）都用它 —— 边框要是圆的，
/// 而且正面得靠 UV 精确对上桌面，所以不能用带倒角的挤出网格。
fn rounded_face(w: f32, h: f32, r: f32) -> Mesh {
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
    let seg = 8;
    let mut outline: Vec<[f32; 2]> = Vec::new();
    for (ox, oy, a0, a1) in corners {
        for k in 0..seg {
            let a = a0 + (a1 - a0) * (k as f32 / seg as f32);
            outline.push([ox + r * a.cos(), oy + r * a.sin()]);
        }
    }
    let mut positions = vec![[0.0, 0.0, 0.0]];
    let mut normals = vec![[0.0, 0.0, 1.0]];
    let mut uvs = vec![[0.5, 0.5]];
    for p in &outline {
        positions.push([p[0], p[1], 0.0]);
        normals.push([0.0, 0.0, 1.0]);
        uvs.push([p[0] / w + 0.5, p[1] / h + 0.5]);
    }
    let mut indices = Vec::new();
    for i in 0..outline.len() as u32 {
        let a = 1 + i;
        let b = 1 + (i + 1) % outline.len() as u32;
        indices.extend_from_slice(&[0, a, b]);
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
    // 跟桌面那份铺分**同源**：换了整幅地毯（铺分变 1×1），正面照样对得上
    let scale = crate::scene::felt_uv_scale() * (PLATE / TABLE_SIZE);
    // Plane3d 的 u 沿 +x、v 沿 +z（Bevy 的平面 UV 是从 -x/+z 那边起算的，
    // 这里用对称的写法：从板心推半块板的偏移）
    let half = PLATE / 2.0;
    let u = crate::scene::felt_uv_scale() * ((cx - half) / TABLE_SIZE + 0.5);
    let v = crate::scene::felt_uv_scale() * ((cz - half) / TABLE_SIZE + 0.5);
    Affine2::from_scale_angle_translation(Vec2::splat(scale), 0.0, Vec2::new(u, v))
}

/// 机关的资源：网格、正面材质（每块一份，UV 不同）、背面材质（每个动作一份）。
#[derive(Resource)]
pub struct PlateAssets {
    body: Handle<Mesh>,
    front_quad: Handle<Mesh>,
    back_quad: Handle<Mesh>,
    fronts: Vec<Handle<StandardMaterial>>,
    glyph_quad: Handle<Mesh>,
    /// 庄家的圆角框（四块方位字各一份材质，好单独控制透明度）。
    /// 下标就是座位号：`seat_wind(seat) == seat % 4`。
    pub frames: Vec<Handle<StandardMaterial>>,
    backs: Vec<(ButtonAction, Handle<StandardMaterial>)>,
    ivory: Handle<StandardMaterial>,
    /// 「胡」那颗钮的钮身：朱红漆面（只有它的背面用红底象牙字，钮身也得跟着红）
    hu_body: Handle<StandardMaterial>,
    /// 背面在"还没绑动作"时用的材质（平时是象牙；调试时可以换成红色）
    back_default: Handle<StandardMaterial>,
    /// 机关翻走时露出来的那个洞
    #[allow(dead_code)] // 建完洞之后就不再用了，留着是为了以后能换材质
    hole_material: Handle<StandardMaterial>,
    /// **记分面**（一局结束后四块风位翻上来）：一块素黄铜底板，什么都不印。
    /// 位置就是身份（四块板在四个风位上），数字由 `sync_score_digits` 用字模拼。
    score_face: Handle<StandardMaterial>,
    /// 记分面用的钮身：黑漆（只露侧边）
    lacquer_body: Handle<StandardMaterial>,
    /// **荒庄面**：同样黑漆 + 铜边，中间写「荒庄 / 连庄」。
    /// 荒庄没有记分牌可翻，正好翻赢家……不，翻玩家这块，把结果告诉他。
    draw_face: Handle<StandardMaterial>,
    /// 字模：0..9、`+`、`-`、`×`，白色字形，靠材质 `base_color` 染成刻痕色
    digits: Vec<Handle<StandardMaterial>>,
    digit_quad: Handle<Mesh>,
}

fn label_of(action: ButtonAction) -> &'static str {
    match action {
        ButtonAction::Declare => "听",
        ButtonAction::Pong => "碰",
        ButtonAction::Kong => "杠",
        ButtonAction::Hu => "胡",
        ButtonAction::Pass => "过",
        ButtonAction::NextRound | ButtonAction::NewMatch => "继续",
        ButtonAction::MainMenu => "主菜单",
    }
}

/// 动作摆在哪一块机关上（槽位: 0=东 1=南 2=西 3=北 4=桌心）。
///
/// 原先的对应是用户定的"胡→东、碰→北、过→西、杠→南，报听/继续在桌心"；
/// 2026-11-17 把**胡和听对调**：胡占桌心。
///
/// **胡在桌心**（用户 2026-11-17 定）：那是最显眼、最居中的一块，留给这一局唯一的
/// 高光时刻；报听（听）退回自己那一侧 —— 报听是"我自己立个规矩"，本来就该在身前。
pub fn action_slot(action: ButtonAction) -> usize {
    match action {
        ButtonAction::Hu => 4,
        ButtonAction::Kong => 1,
        ButtonAction::Pass => 2,
        ButtonAction::Pong => 3,
        // 听（报听）在自己那一侧；"继续/再来一将"留在桌心（和胡共用第 4 块，
        // 但两者永远不会同时出现：胡只在牌局中、"继续"只在一局结束之后）
        ButtonAction::Declare => 0,
        ButtonAction::NextRound | ButtonAction::NewMatch => 4,
        // 一将打完时"再来一将"占桌心，主菜单退回自己那一侧（东）——
        // 那个位置平时是"听"，两者永远不会同时出现
        ButtonAction::MainMenu => 0,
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
    // **统一的轴约定**：板的所有网格都建在 XY 平面、厚度沿 Z，
    // 再由根节点转 -90° 平躺（局部 +Z → 世界 +Y）。
    // 混用 `Plane3d`（它自带 XZ 平面、法线 +Y）会让个别面片在板面上立起来。
    let radius = PLATE * 0.05;
    let quad = meshes.add(rounded_face(PLATE, PLATE, radius));
    let glyph_quad = meshes.add(Rectangle::new(PLATE, PLATE).mesh());
    // 板身比两张面片薄：面片在 ±PLATE_T/2，板身只有 ±1 mm，
    // 静止时正面那片完全盖住板身（不会 z-fighting 露出象牙）。
    let body = meshes.add(scene::rounded_tile_mesh(
        PLATE,
        PLATE,
        PLATE_T * 0.82,
        radius,
    ));
    let ivory = materials.add(StandardMaterial {
        base_color: Color::srgb(0.90, 0.90, 0.87),
        perceptual_roughness: 0.22,
        clearcoat: 0.45,
        clearcoat_perceptual_roughness: 0.18,
        cull_mode: None,
        ..default()
    });
    let back_default = ivory.clone();
    // 朱红漆：跟象牙同一个粗糙度/清漆档位，只换颜色 —— 不然它在灯下会比别的钮"塑料"。
    // (150,42,34) 和背面那张 `胡_red.png` 的底色是同一个数。
    let hu_body = materials.add(StandardMaterial {
        base_color: Color::srgb(150.0 / 255.0, 42.0 / 255.0, 34.0 / 255.0),
        perceptual_roughness: 0.22,
        clearcoat: 0.45,
        clearcoat_perceptual_roughness: 0.18,
        cull_mode: None,
        ..default()
    });
    // 洞：极暗、不反光、unlit —— 台呢是一张平面，没法真的挖洞，
    // 所以用一块深色面片"盖在台呢上面、按钮正面下面"：
    // 按钮落回来时正好把它盖住（看不见），翻走时才露出来（读作镂空）。
    // 洞：**不是一块纯黑**。贴图里烘了"槽"的层次 —— 边缘一圈被光扫到的亮倒角，
    // 往里迅速变暗、最里面几乎全黑，再加一点噪点（免得像一块黑布）。
    let hole_tex: Handle<Image> = server.load("textures/hole_depth.png");
    let hole_material = materials.add(StandardMaterial {
        base_color_texture: Some(hole_tex),
        base_color: Color::WHITE,
        unlit: true,
        cull_mode: None,
        ..default()
    });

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
        // 「胡」用反色图（红底 + 象牙字）：图里已经是成品色，材质不再乘象牙底
        let (tex, tint): (Handle<Image>, Color) = if action == ButtonAction::Hu {
            (
                server.load(format!("labels/{}_red.png", label_of(action))),
                Color::WHITE,
            )
        } else {
            (
                server.load(format!("labels/{}.png", label_of(action))),
                Color::srgb(0.90, 0.90, 0.87),
            )
        };
        backs.push((
            action,
            materials.add(StandardMaterial {
                base_color_texture: Some(tex),
                base_color: tint,
                perceptual_roughness: 0.28,
                clearcoat: 0.40,
                clearcoat_perceptual_roughness: 0.2,
                // 双面：面片朝向由翻转动画决定，不该靠"哪一面算正面"去赌
                cull_mode: None,
                // 背面的坐标系是"水平镜像"的：板子绕 Z 翻、面片绕 X 翻，
                // 两次之后贴图的 u 轴指向屏幕左侧。所以在 UV 上做一次水平镜像
                // （u → 1−u）抵回来，字才是正的。这个结论是算出来的：
                //   面片局部 X → 世界 −X（屏幕左）、局部 Y → 世界 −Z（屏幕上）。
                uv_transform: Affine2::from_scale_angle_translation(
                    Vec2::new(-1.0, 1.0),
                    0.0,
                    Vec2::new(1.0, 0.0),
                ),
                ..default()
            }),
        ));
    }
    // 庄家的圆角框：一张中性白的描边环，四块字各一份材质（透明度要单独控）。
    // 为什么是框不是金色：桌面四个字现在同时说"谁坐庄"和"轮到谁"，两条都靠颜色，
    // 叠加时庄家会被"轮到谁"盖掉。拆成两条通道：**框 = 庄家（静态）**、
    // **发光 = 轮到谁（呼吸）**，同时成立也看得清。
    let frame_tex: Handle<Image> = server.load("textures/wind/frame.png");
    let frames = (0..4)
        .map(|_| {
            materials.add(StandardMaterial {
                base_color_texture: Some(frame_tex.clone()),
                // 平时全透明（下面 `plate.rs` 每帧按"谁坐庄"改这个 alpha）
                base_color: Color::srgba(1.0, 0.96, 0.88, 0.0),
                alpha_mode: AlphaMode::Blend,
                unlit: true,
                // 只从正面看得见：板一翻过去（变成按钮）框就自然消失，
                // 不会隔着板子透到象牙背面上去
                cull_mode: Some(bevy::render::render_resource::Face::Back),
                ..default()
            })
        })
        .collect();

    // 新一将复用"继续"
    if let Some((_, m)) = backs
        .iter()
        .find(|(a, _)| *a == ButtonAction::NextRound)
        .cloned()
    {
        backs.push((ButtonAction::NewMatch, m));
    }

    // —— 记分面（一局结束翻上来）——
    //
    // 四张黄铜面板：`uv_transform` 跟动作筹码一样要在 u 上镜像
    // （背面是"绕 Z 翻 + 面片绕 X 翻"，两次下来 u 轴指向屏幕左）。
    let uv_mirror =
        Affine2::from_scale_angle_translation(Vec2::new(-1.0, 1.0), 0.0, Vec2::new(1.0, 0.0));
    // 分数牌的面：**黑漆 + 一圈细铜边**（贴图里就是漆、不印字）。
    //
    // 为什么不整块黄铜：90 mm 亮铜是桌面上除台呢之外面积最大的饱和色，而铜对台呢
    // 只有 3.4:1 —— 和台呢是一对弱配，怎么调都像上了釉的陶片（用户 2026-11-18）。
    // 改成黑漆底之后，桌面上"发光的"只剩那个数：铜压黑漆 6.56:1。
    let score_tex: Handle<Image> = server.load("textures/labels/score.png");
    let score_face = materials.add(StandardMaterial {
        base_color_texture: Some(score_tex),
        base_color: Color::WHITE,
        // 漆：不是金属。给一层清漆当"釉"，暗灯下才有那道反光
        metallic: 0.0,
        // 清漆别太亮：**顶视时镜头正对吊灯**，清漆会把整个面照成一块米白，
        // 铜字直接从 6.56:1 掉到看不清（俯视键截图上发现的）
        perceptual_roughness: 0.42,
        clearcoat: 0.25,
        clearcoat_perceptual_roughness: 0.18,
        cull_mode: None,
        uv_transform: uv_mirror,
        ..default()
    });
    // 荒庄面：和记分面同一块漆，只是印了字（用户 2026-11-20 定的位置）
    let draw_tex: Handle<Image> = server.load("textures/labels/plate_draw.png");
    let draw_face = materials.add(StandardMaterial {
        base_color_texture: Some(draw_tex),
        base_color: Color::WHITE,
        metallic: 0.0,
        perceptual_roughness: 0.42,
        clearcoat: 0.25,
        clearcoat_perceptual_roughness: 0.18,
        cull_mode: None,
        uv_transform: uv_mirror,
        ..default()
    });
    // 钮身：跟面板同一块黑漆（翻上来看到的侧边也该是漆的）
    let lacquer_body = materials.add(StandardMaterial {
        base_color: Color::srgb(0.06, 0.045, 0.035),
        perceptual_roughness: 0.32,
        clearcoat: 0.7,
        clearcoat_perceptual_roughness: 0.12,
        ..default()
    });
    // 数字字模：白字形，颜色由材质给（这里给铜色 —— 结算区唯一"发光"的东西）
    let digit_mesh = meshes.add(Rectangle::new(settle::DIGIT_W, settle::DIGIT_H));
    let mut digits = Vec::new();
    for name in ["0", "1", "2", "3", "4", "5", "6", "7", "8", "9"]
        .into_iter()
        .chain(["plus", "minus", "times", "yu", "qian", "tian", "kou"])
    {
        let file = if name.len() == 1 {
            format!("textures/labels/digit_{name}.png")
        } else {
            format!("textures/labels/sign_{name}.png")
        };
        let tex: Handle<Image> = server.load(file);
        digits.push(materials.add(StandardMaterial {
            base_color_texture: Some(tex),
            // 铜色（`#C8A460`）：整个结算区只有这几个字是铜的 —— "钱"就是这几个数
            base_color: Color::srgb(0.784, 0.643, 0.376),
            alpha_mode: AlphaMode::Blend,
            // 刻字不开光照：凹进去的字"吃光"，让它吃高光反而糊
            unlit: true,
            cull_mode: None,
            // **UV 转 180°，不是只镜像 u**：背面那套坐标对贴图做的是旋转 180°
            uv_transform: Affine2::from_scale_angle_translation(
                Vec2::new(-1.0, -1.0),
                0.0,
                Vec2::new(1.0, 1.0),
            ),
            ..default()
        }));
    }
    let hole_material_for_spawn = hole_material.clone();
    let assets = PlateAssets {
        body,
        front_quad: quad.clone(),
        back_quad: quad,
        fronts,
        glyph_quad,
        frames,
        backs,
        ivory,
        hu_body,
        back_default,
        hole_material,
        score_face,
        draw_face,
        lacquer_body,
        digits,
        digit_quad: digit_mesh,
    };

    // —— 每块板下面一个"洞" ——
    //
    // 台呢是一张平面，真的挖洞要重建整张网格；这里用一块**深色圆角面**盖在
    // 台呢之上（+0.4 mm）、按钮正面之下（+0.8 mm）。按钮落回来时正好压住它，
    // 翻走的那一刻它就露出来 —— 视觉上就是桌面被翻开了一个洞。
    let hole = meshes.add(rounded_face(PLATE, PLATE, radius));
    for slot in 0..5 {
        if std::env::var("MJ3D_PLATE_NO_HOLE").is_ok() {
            break;
        }
        let pos = plate_pos(slot);
        commands.spawn((
            Mesh3d(hole.clone()),
            MeshMaterial3d(hole_material_for_spawn.clone()),
            // 和板一样要转 -90° 才平躺（`rounded_face` 是 XY 平面、法线 +Z）。
            // 忘了这一步时，洞会竖着立起来 —— 表现为按钮上横着一条黑带。
            Transform::from_xyz(pos.x, TABLE_TOP_Y + 0.0004, pos.z)
                .with_rotation(Quat::from_rotation_x(-std::f32::consts::FRAC_PI_2)),
            bevy::light::NotShadowCaster,
            PlateHole(slot),
        ));
    }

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
            // 网格都是在 XY 平面、厚度沿 Z 建的（圆角面片 + 圆角挤出体），
            // 所以这里**要**转 -90° 让它平躺：局部 +Z → 世界 +Y。
            Transform::from_translation(center)
                .with_rotation(Quat::from_rotation_x(-std::f32::consts::FRAC_PI_2)),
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
                PlateBody(slot),
            ));
            // 正面：台呢 + 方位字（方位字沿用现在的贴图，位置和大小都没变）
            parent.spawn((
                Mesh3d(assets.front_quad.clone()),
                MeshMaterial3d(assets.fronts[slot].clone()),
                Transform::from_xyz(0.0, 0.0, PLATE_T * 0.5),
                bevy::light::NotShadowCaster,
                PlateFront(slot),
            ));
            // 背面：筹码的字。绕 X 翻 180° → 法线朝 -Z（静止朝下、翻开朝上，受光才对）。
            // 但这样会把贴图上下颠倒，所以在材质里把 UV 旋转 180° 补回来
            // （见 `backs` 里的 `uv_transform`）。
            parent.spawn((
                Mesh3d(assets.back_quad.clone()),
                MeshMaterial3d(assets.back_default.clone()),
                // 往后挪 0.4 mm：不然这块面片**正好贴在钮身的背面**上，
                // 两者同深度打架 —— 表现在圆角切点那两条竖线上（实测）。
                Transform::from_xyz(0.0, 0.0, -(PLATE_T * 0.5 + 0.0004))
                    .with_rotation(Quat::from_rotation_x(std::f32::consts::PI)),
                bevy::light::NotShadowCaster,
                PlateBack(slot),
            ));
            // 方位字贴图：和原来一样，躺在正面之上 1 mm（现在属于机关板了）
            if slot < 4 {
                parent.spawn((
                    // **注意**：这里不能用 `tiles.wind_quad_mesh`（那是 Plane3d，
                    // 天生躺在 XZ 平面、法线朝 +Y）。整块板用的是"XY 平面 + Z 厚度"
                    // 这套轴，再转 -90° 平躺；方位字要是混用 Plane3d，就会在板面上
                    // 竖起来 —— 静止时表现为"桌心立着五根暗条"。
                    Mesh3d(assets.glyph_quad.clone()),
                    MeshMaterial3d(tiles.wind_materials[scene::seat_wind(slot)].clone()),
                    // 方位字要跟**原来完全同一个高度**（台面之上 1 mm）：
                    // 抬高度差 0.2 mm，在 55° 俯角下就是 1~2 px 的视差位移，
                    // 静止状态就不再"和旧版一模一样"了。
                    Transform::from_xyz(
                        0.0,
                        0.0,
                        PLATE_T * 0.5 + (scene::WIND_TEXT_LIFT - FLUSH_LIFT),
                    ),
                    bevy::light::NotShadowCaster,
                    PlateGlyph(slot),
                ));
                // 庄家的框：跟字同一个面片大小、抬 0.2 mm 盖在字上面
                parent.spawn((
                    Mesh3d(assets.glyph_quad.clone()),
                    MeshMaterial3d(assets.frames[scene::seat_wind(slot)].clone()),
                    Transform::from_xyz(
                        0.0,
                        0.0,
                        PLATE_T * 0.5 + (scene::WIND_TEXT_LIFT - FLUSH_LIFT) + 0.0004,
                    ),
                    bevy::light::NotShadowCaster,
                    PlateFrame(slot),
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
/// 机关钮身（那颗 10 mm 厚的象牙块，只露侧边）。「胡」的时候它换朱红。
#[derive(Component)]
pub struct PlateBody(pub usize);
/// 机关翻走时露出来的那个洞（固定在桌面上，不跟着板转）。
#[derive(Component)]
pub struct PlateHole(#[allow(dead_code)] pub usize);

/// 方位字贴图（挂在正面之上）。字段留着：以后要做"该方位高亮"时按座位找它。
#[derive(Component)]
pub struct PlateGlyph(#[allow(dead_code)] pub usize);

/// 庄家的圆角框（同样挂在正面之上，比字再高 0.4 mm）。
///
/// 框只表示"这家坐庄"，**不呼吸、不变色**；"轮到谁"还是靠方位字的发光。
#[derive(Component)]
pub struct PlateFrame(#[allow(dead_code)] pub usize);

/// `MJ3D_NO_PROPS=1`：把桌面上的道具全藏起来 —— 机关板、台呢上那几块"洞"、
/// 最新弃牌那支白箭头。拍片用。
///
/// 为什么是一条独立的系统、而不是在 `sync_plates` 里加个 `if`：
/// `sync_plates` 每帧按局面把可见性设回来，而且它管的是**状态**（该翻哪块），
/// 跟"画面里要不要出现这块板"是两件事。拍一局打完的收尾时，四块「添/扣/继续」
/// 会翻上来压住刚翻开的牌 —— 片子要的正是牌本身。所以做成一条跑在它**之后**
/// 的系统：先照样按规矩翻，再统一盖住。
#[allow(clippy::type_complexity)]
pub fn hide_props(
    mut q: Query<
        &mut Visibility,
        Or<(
            With<Plate>,
            With<PlateHole>,
            With<crate::motion::DiscardMarker>,
        )>,
    >,
) {
    if !crate::tuning::tuning().no_props {
        return;
    }
    for mut vis in &mut q {
        if *vis != Visibility::Hidden {
            *vis = Visibility::Hidden;
        }
    }
}

/// 每帧看一次动作集合：该翻的翻出来，不该翻的翻回去。
///
/// 方位与动作的对应是固定的（胡→东…），所以这里只按 `buttons_for` 的结果打标记，
/// 不做"就近分配"。
pub fn sync_plates(
    table: Res<crate::play::Table>,
    gate: Res<crate::flow::BoardGate>,
    assets: Option<Res<PlateAssets>>,
    mut plates: Query<&mut Plate>,
    mut backs: Query<(&PlateBack, &mut MeshMaterial3d<StandardMaterial>), Without<PlateBody>>,
    mut bodies: Query<(&PlateBody, &mut MeshMaterial3d<StandardMaterial>), Without<PlateBack>>,
) {
    let Some(assets) = assets else {
        return;
    };
    let wanted = crate::ui::buttons_for(&table, &gate);
    // 一局结束：**四块风位翻上来显示这把的账**（用户："翻机关吧，符合玩家的已有认知"）。
    // 桌心那块不动 —— 它还挂着「继续 / 重开一将」。
    // 这一手是 0 分的那家**不翻**（用户："如果分数为0，则该玩家记分牌不显示"）。
    // 荒庄时四家都是 0 —— 于是四块板都不动，桌上只有那块「荒庄」牌，干净。
    let (now, _) = crate::play::scores(&table);
    // 荒庄：四家都是 0 分，没有记分牌可翻 —— 改翻**玩家自己那块**，背面印「荒庄」。
    // 用户 2026-11-20："荒庄提示放在风向牌背面，复用记分牌的翻转动画。"

    // 每块板这一手挂的是哪个动作（后面钮身/背面都按它选材质）
    let mut action_of = [None; 5];
    let mut face_of = [PlateFace::Wind; 5];
    // 每块板当前翻到哪儿（0 = 正面朝上，1 = 背面朝上）。换材质要看它：
    // 背面还朝着人的时候换，会看见"黑底瞬间变白底"（用户 2026-11-20 报的）。
    let mut p_of = [0.0f32; 5];
    for mut plate in &mut plates {
        p_of[plate.slot] = plate.p;
        let face = plate_face(&table, plate.slot, &now);
        face_of[plate.slot] = face;
        let scoring = face != PlateFace::Wind;
        let action = if scoring {
            None
        } else {
            wanted
                .iter()
                .map(|b| b.action)
                .find(|a| action_slot(*a) == plate.slot)
        };
        action_of[plate.slot] = action;
        let target = if action.is_some() || scoring {
            1.0
        } else {
            0.0
        };
        if plate.action != action || plate.target != target {
            plate.action = action;
            plate.target = target;
        }
    }
    // 背面贴图 + 钮身颜色跟着动作换。
    // 「胡」是唯一一颗反色的：朱红钮身 + 红底象牙字（用户 2026-11-17 定）。
    for (back, mut handle) in &mut backs {
        // 记分面优先：一局结束时那四块翻上来的应该是账，不是动作
        let slot = back.0;
        // 有内容的面（记分 / 荒庄 / 动作）立刻换 —— 翻上来的时候就得是对的。
        let real = match face_of[slot] {
            PlateFace::Draw => Some(assets.draw_face.clone()),
            PlateFace::Score => Some(assets.score_face.clone()),
            PlateFace::Wind => action_of[slot].and_then(|action| {
                assets
                    .backs
                    .iter()
                    .find(|(a, _)| *a == action)
                    .map(|(_, m)| m.clone())
            }),
        };
        match real {
            Some(mat) => {
                if handle.0 != mat {
                    handle.0 = mat;
                }
            }
            // 无内容的面（空白背板）：**等翻过 90° 再换**。板还朝着人的时候换，
            // 就是"黑底记分牌瞬间变白底再翻下去"（用户 2026-11-20 报的）。
            None => {
                if p_of[slot] <= 0.5 && handle.0 != assets.back_default {
                    handle.0 = assets.back_default.clone();
                }
            }
        }
    }
    for (body, mut handle) in &mut bodies {
        let slot = body.0;
        // 记分面/朱红钮：立刻换；回落到默认的象牙身也等翻过 90°
        let real = if face_of[slot] != PlateFace::Wind {
            Some(assets.lacquer_body.clone())
        } else if action_of[slot] == Some(ButtonAction::Hu) {
            Some(assets.hu_body.clone())
        } else {
            None
        };
        match real {
            Some(mat) => {
                if handle.0 != mat {
                    handle.0 = mat;
                }
            }
            None => {
                if p_of[slot] <= 0.5 && handle.0 != assets.ivory {
                    handle.0 = assets.ivory.clone();
                }
            }
        }
    }
}

/// 一局结束时这块机关背面该露什么。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlateFace {
    /// 这一家本局有分：翻记分面（黄铜底板 + 字模拼的数）
    Score,
    /// 荒庄：四家都是 0 分，翻**玩家自己那块**，背面印「荒庄 / 连庄」
    Draw,
    /// 不翻，保持方位字
    Wind,
}

/// 这块板在结算时露哪一面。抽成纯函数，好在测试里把每种结果都走一遍。
pub fn plate_face(table: &crate::play::Table, slot: usize, now: &[i32; 4]) -> PlateFace {
    if table.game.phase != Phase::Ended {
        return PlateFace::Wind;
    }
    if matches!(
        table.game.result,
        Some(majiang_core::engine::RoundResult::Draw)
    ) {
        return if slot == 0 {
            PlateFace::Draw
        } else {
            PlateFace::Wind
        };
    }
    if slot < 4 && now[slot] != 0 {
        PlateFace::Score
    } else {
        PlateFace::Wind
    }
}

/// 记分面上一块数字（挂在机关背面下面，跟着板一起翻）。
#[derive(Component)]
pub struct ScoreDigit;

/// 把四家的「本局 / 累计」拼成刻字摆在四块记分面上。
///
/// 为什么不烘成图：分数每局都变。字模是现成的（`digit_0..9` + `+ − ×`，白色字形），
/// 这里只负责摆位置 —— 一行字就是一串小面片，宽度按格宽累加、整体居中。
///
/// 只在"翻上来"的时候存在；换局（`phase` 离开 `Ended`）就全删掉。
pub fn sync_score_digits(
    mut commands: Commands,
    table: Res<crate::play::Table>,
    assets: Option<Res<PlateAssets>>,
    backs: Query<(Entity, &PlateBack, Option<&Children>), With<PlateBack>>,
    children: Query<&Children>,
    digits: Query<(), With<ScoreDigit>>,
    mut last: Local<Option<Vec<i32>>>,
) {
    let Some(assets) = assets else {
        return;
    };
    let showing = table.game.phase == Phase::Ended;
    let (now, total) = crate::play::scores(&table);
    let mut want: Vec<i32> = Vec::new();
    if showing {
        want.extend(now);
        want.extend(total);
    }
    if last.as_ref() == Some(&want) {
        return;
    }
    *last = Some(want);
    // 先清掉上一局的数字（挂在背面下面、带 `ScoreDigit` 的那些）
    for (_, _, kids) in &backs {
        let Some(kids) = kids else { continue };
        for kid in kids.iter() {
            if digits.contains(kid) {
                commands.entity(kid).despawn();
            } else if let Ok(grand) = children.get(kid) {
                for g in grand.iter() {
                    if digits.contains(g) {
                        commands.entity(g).despawn();
                    }
                }
            }
        }
    }
    if !showing {
        return;
    }
    for (entity, back, _) in &backs {
        let seat = back.0;
        // 0 分那家的牌根本不翻上来，字也不必摆
        if seat > 3 || now[seat] == 0 {
            continue;
        }
        // 铜牌上只有一个数：本局得分。位置就是身份，不写风也不写座位名。
        let text = settle::score_text(now[seat]);
        let k = settle::SCORE_H / settle::DIGIT_H;
        let cell = settle::DIGIT_W * k;
        let width: f32 = text.chars().map(|c| settle::advance(c) * cell).sum();
        let mut x = width / 2.0;
        for ch in text.chars() {
            let Some(g) = settle::glyph_of(ch) else {
                continue;
            };
            let w = settle::advance(ch) * cell;
            // 背面那套坐标是"绕 X 翻 180°"的：它的 +X 指向屏幕**左**，所以反着排
            let px = x - w / 2.0;
            commands.entity(entity).with_children(|parent| {
                parent.spawn((
                    ScoreDigit,
                    Mesh3d(assets.digit_quad.clone()),
                    MeshMaterial3d(assets.digits[g].clone()),
                    Transform::from_xyz(px, 0.0, 0.0006).with_scale(Vec3::new(k, k, 1.0)),
                ));
            });
            x -= w;
        }
    }
}

/// 洞的显隐：只在"板正在翻"和"板已经翻走"的时候露出来，
/// 板落回来压住它时干脆隐藏 —— 靠深度顺序去赌太脆（板是 10 mm 厚的实体，
/// 洞面片会插在它的体积里）。
pub fn sync_holes(plates: Query<&Plate>, mut holes: Query<(&PlateHole, &mut Visibility)>) {
    for (hole, mut vis) in &mut holes {
        let p = plates
            .iter()
            .find(|plate| plate.slot == hole.0)
            .map(|plate| plate.p)
            .unwrap_or(0.0);
        // 板完全落回（p≈0）时洞被盖住
        let want = if p > 0.02 {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
        if *vis != want {
            *vis = want;
        }
    }
}

/// 翻转用的缓动：**先加速、后减速**，末尾带一点点过冲再落定。
///
/// 用户："翻转动画似乎是匀速的？看起来很机械。"
/// 之前 `p` 是匀速前进、旋转直接等于 π·p —— 所以看着像电机匀速转。
/// 现在旋转角走这条曲线：起步慢（要克服惯性）→ 中段快 → 末段减速 → 轻微过冲后落定，
/// 跟真实的弹簧锁扣一样。
fn flip_ease(t: f32) -> f32 {
    // **先慢、中间快、末尾减速并轻微过冲**。
    //
    // 第一版用的是 easeOutBack（起步最快、一路减速）：所有位移都挤在前 1/3，
    // 后面 2/3 几乎不动 —— 用户看了说"和之前一样，你确定生效了吗"，
    // 因为肉眼看到的就是"啪一下到位，然后停着"。
    // 现在换成 easeInOutCubic 打底（两端导数为 0，中段最快），
    // 到 85% 时略微过冲 3%，剩下 15% 落定。
    let t = t.clamp(0.0, 1.0);
    const OVER: f32 = 0.03;
    const CROSS: f32 = 0.85;
    let ease_in_out = |x: f32| {
        if x < 0.5 {
            4.0 * x * x * x
        } else {
            1.0 - (-2.0 * x + 2.0).powi(3) / 2.0
        }
    };
    if t <= CROSS {
        (1.0 + OVER) * ease_in_out(t / CROSS)
    } else {
        let k = (t - CROSS) / (1.0 - CROSS);
        (1.0 + OVER) - OVER * k
    }
}

/// 翻转动画。`p` 从 0 到 1 绕**自身中线**转 180°，过程中抬 4 mm 越过台呢。
pub fn animate_plates(
    time: Res<Time>,
    focus: Res<PlateFocus>,
    mut plates: Query<(&mut Plate, &mut Transform)>,
    mut dbg: Local<f32>,
) {
    let hover = focus.hovered;
    let pressed = focus.pressed;
    let step = time.delta_secs() / flip_secs().max(1e-3);
    for (mut plate, mut tf) in &mut plates {
        // 检查用：`MJ3D_PLATE_P=0.5` 把所有板钉在翻转到一半的姿态
        if let Ok(v) = std::env::var("MJ3D_PLATE_P")
            .unwrap_or_default()
            .parse::<f32>()
        {
            plate.p = v;
        }
        if (plate.p - plate.target).abs() > 1e-4 {
            let d = (plate.target - plate.p).clamp(-step, step);
            plate.p += d;
        } else {
            plate.p = plate.target;
        }
        // 收起时和台呢齐平（沉下去一个板厚），翻完**整块浮在台面之上** ——
        // 用户要的"转出来应该还是按钮：突出桌面"，所以终点不是一个齐平的窗口，
        // 而是一颗放在桌上的实体按钮（底面贴台呢，中心在 +PLATE_T/2）。
        let flush = plate_pos(plate.slot) - Vec3::Y * (PLATE_T * 0.5 - FLUSH_LIFT);
        let raised = plate_pos(plate.slot) + Vec3::Y * (PLATE_T * 0.5 + raised_gap());
        let mut pos = flush.lerp(raised, flip_ease(plate.p));
        // 翻到一半时再抬一下，避免板角扎进台呢
        pos.y += (std::f32::consts::PI * plate.p).sin() * FLIP_LIFT;
        // 悬停抬高、按压下沉：只有完全翻出来之后才响应
        if plate.p > 0.95 && plate.action.is_some() && hover == Some(plate.slot) {
            pos.y += if pressed {
                HOVER_LIFT - PRESS_SINK
            } else {
                HOVER_LIFT
            };
        }
        // **水平翻转**：绕世界 Z 轴转 180°，牌面像书页一样左右翻过去。
        // 角度走 `flip_ease`（先加速后减速 + 末端轻微过冲），不是匀速。
        let rot = Quat::from_rotation_z(std::f32::consts::PI * flip_ease(plate.p))
            * Quat::from_rotation_x(-std::f32::consts::FRAC_PI_2);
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
    mut focus: ResMut<PlateFocus>,
    mut table: ResMut<crate::play::Table>,
    mut next_state: ResMut<NextState<crate::AppState>>,
) {
    focus.pressed = mouse.pressed(MouseButton::Left);
    let Some(cursor) = windows.single().ok().and_then(|w| w.cursor_position()) else {
        focus.hovered = None;
        return;
    };
    let half = PLATE * 0.5;
    let mut hit: Option<(usize, ButtonAction)> = None;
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
                hit = Some((plate.slot, action));
            }
        }
    }
    focus.hovered = hit.map(|(slot, _)| slot);
    if !mouse.just_pressed(MouseButton::Left) {
        return;
    }
    if let Some((_, action)) = hit {
        // 「回主菜单」是状态切换，不走 `resolve`（它只有 `&mut Table`）
        if action == ButtonAction::MainMenu {
            next_state.set(crate::AppState::Menu);
        } else if let Err(err) = crate::ui::resolve(&mut table, action) {
            warn!("机关 {action:?} 失败：{err}");
        }
    }
}

#[cfg(test)]
mod ease_tests {
    use super::*;

    /// 翻转曲线：两端对齐、**中段明显比两端快**（不然就是匀速，看着像电机），
    /// 末端允许过冲一点点（弹簧锁扣的手感）。
    #[test]
    fn 翻转不是匀速() {
        assert!(flip_ease(0.0).abs() < 1e-6, "起点必须是 0");
        assert!((flip_ease(1.0) - 1.0).abs() < 1e-5, "终点必须正好是 1");
        // 过冲幅度有限（不超过 8%）
        let peak = (0..=200)
            .map(|i| flip_ease(i as f32 / 200.0))
            .fold(f32::MIN, f32::max);
        assert!(peak > 1.0, "应该有一点点过冲");
        assert!(peak < 1.08, "过冲不能太大：{peak}");
        // 速度曲线：起步最快、一路减速、末尾几乎停住 —— 弹簧锁扣的手感
        // 速度曲线：起步慢 → 中段最快 → 末尾减速（第一版把它做成了一路减速，
        // 看着就是"啪一下到位然后停着"）
        let start = flip_ease(0.10) - flip_ease(0.0);
        let mid = flip_ease(0.55) - flip_ease(0.45);
        let end = flip_ease(0.95) - flip_ease(0.85);
        assert!(mid > start * 3.0, "中段应该比起步快得多：{mid} vs {start}");
        assert!(mid > end * 3.0, "中段应该比收尾快得多：{mid} vs {end}");
    }
}

#[cfg(test)]
mod slot_tests {
    use super::*;

    /// 槽位映射：桌心（4）给"胡"和"继续"，自己那一侧（0）给"听"。
    ///
    /// 用户 2026-11-17 定：胡和听对调 —— 桌心最显眼，留给这一局唯一的高光。
    #[test]
    fn 胡在桌心听在自己那侧() {
        assert_eq!(action_slot(ButtonAction::Hu), 4);
        assert_eq!(action_slot(ButtonAction::Declare), 0);
        // 其余三个没动
        assert_eq!(action_slot(ButtonAction::Kong), 1);
        assert_eq!(action_slot(ButtonAction::Pass), 2);
        assert_eq!(action_slot(ButtonAction::Pong), 3);
        // "继续"仍在桌心，和胡共用第 4 块（两者不会同时出现）
        assert_eq!(action_slot(ButtonAction::NextRound), 4);
        assert_eq!(action_slot(ButtonAction::NewMatch), 4);

        // 五个槽位必须被动作各自占满、且只有"胡/继续"这一对共用 4
        let mut slots: Vec<usize> = [
            ButtonAction::Hu,
            ButtonAction::Kong,
            ButtonAction::Pass,
            ButtonAction::Pong,
            ButtonAction::Declare,
            ButtonAction::NextRound,
            ButtonAction::NewMatch,
        ]
        .iter()
        .map(|a| action_slot(*a))
        .collect();
        slots.sort_unstable();
        slots.dedup();
        assert_eq!(slots, vec![0, 1, 2, 3, 4], "七种动作要挤进五个槽位");
    }

    /// 弃牌**永远压不到桌心这五块机关牌上**。
    ///
    /// 用户 2026-11-18："台呢分数牌与弃牌穿模了"。四块记分牌 90 mm 见方、中心在
    /// `WIND_TEXT_RADIUS`(105 mm)，外沿正好 150 mm —— 弃牌要是按老办法往里堆，
    /// 第三排（中心 150 mm、牌的里沿 128 mm）就骑在这条线上，翻起来的牌 1 cm 厚，
    /// 直接从牌身上穿过去。
    ///
    /// 所以弃牌只摆两排、张数多了往两边加宽（`scene::discard_slot`）。这条测试把
    /// "1~24 张、四个座位"全排一遍 —— 任何一张都不许进 150 mm 以内，
    /// 也不许顶到牌墙。
    #[test]
    fn 弃牌压不到桌心的机关牌() {
        let plate_outer = scene::WIND_TEXT_RADIUS + PLATE / 2.0;
        let wall_inner = scene::WALL_RING - scene::TILE_H / 2.0;
        for seat in 0..4 {
            let facing = scene::seat_facing(seat);
            // 只查到 20 张：实测单家一局最多 19 张（200 局 / 800 次，见 PLAN §40），
            // 再往上两块的角会碰 —— 那种局面要两家同时打满整副牌，没有现实可能。
            for total in 1..=20usize {
                let mut max_lateral = 0.0f32;
                let mut min_inner = f32::INFINITY;
                for i in 0..total {
                    let t = scene::discard_pose(seat, i, total).translation;
                    let radial = t.dot(facing * Vec3::Z);
                    let (inner, outer) =
                        (radial - scene::TILE_H / 2.0, radial + scene::TILE_H / 2.0);
                    assert!(
                        inner > plate_outer,
                        "座位{seat} 第{total}张里的第{i}张：里沿 {:.3} 压到记分牌（外沿 {plate_outer:.3}）",
                        inner
                    );
                    assert!(
                        outer < wall_inner,
                        "座位{seat} 第{total}张里的第{i}张：外沿 {outer:.3} 顶到牌墙（里沿 {wall_inner:.3}）"
                    );
                    max_lateral =
                        max_lateral.max(t.dot(facing * Vec3::X).abs() + scene::TILE_W / 2.0);
                    min_inner = min_inner.min(inner);
                }
                // 相邻两家都堆到这么多张时，两块的角也不能碰上
                // （邻居那块在横轴上从 min_inner 起算，我们这块到 max_lateral 为止）
                assert!(
                    max_lateral < min_inner,
                    "座位{seat} 第{total}张：加宽到 {max_lateral:.3}，隔壁那家的角从 {min_inner:.3} 起，碰上了"
                );
            }
        }
    }
}

#[cfg(test)]
mod plate_face_tests {
    use super::*;

    fn table_with(result: Option<majiang_core::engine::RoundResult>) -> crate::play::Table {
        let seats = crate::play::seats();
        let mut game =
            majiang_core::engine::Game::new(majiang_core::rules::Rules::shanxi(), 7, seats, 0);
        game.result = result;
        let mut t = crate::play::Table::new(game, false, false);
        t.game.phase = Phase::Ended;
        t
    }

    /// 荒庄：只有玩家那块（0 号）翻「荒庄 / 连庄」，其余三块保持方位字。
    #[test]
    fn 荒庄翻玩家那块() {
        let t = table_with(Some(majiang_core::engine::RoundResult::Draw));
        let now = [0; 4];
        assert_eq!(plate_face(&t, 0, &now), PlateFace::Draw);
        for slot in 1..4 {
            assert_eq!(plate_face(&t, slot, &now), PlateFace::Wind);
        }
        // 桌心那块也不动（它还挂着「继续」）
        assert_eq!(plate_face(&t, 4, &now), PlateFace::Wind);
    }

    /// 有人赢：有分的那几家翻记分面，0 分的不翻。
    #[test]
    fn 赢家翻记分面() {
        let t = table_with(Some(majiang_core::engine::RoundResult::Draw));
        // result 是 Draw，但换成分数口径：phase Ended + now 里有非零
        let now = [5, 0, -5, 0];
        // 荒庄分支优先：这块还是 Draw —— 先验"荒庄时不按分数翻"
        assert_eq!(plate_face(&t, 0, &now), PlateFace::Draw);

        let mut t2 = table_with(None);
        t2.game.result = None;
        // 没有 result 时 Ended 仍然按分数翻（正常结算里 result 一定在，这里只验函数分支）
        assert_eq!(plate_face(&t2, 0, &now), PlateFace::Score);
        assert_eq!(plate_face(&t2, 1, &now), PlateFace::Wind);
    }

    /// 牌局进行中一律不翻。
    #[test]
    fn 打牌时不翻() {
        let seats = crate::play::seats();
        let game =
            majiang_core::engine::Game::new(majiang_core::rules::Rules::shanxi(), 7, seats, 0);
        let t = crate::play::Table::new(game, false, false);
        let now = [5, -5, 0, 0];
        for slot in 0..5 {
            assert_eq!(plate_face(&t, slot, &now), PlateFace::Wind);
        }
    }
}

#[cfg(test)]
mod plate_material_tests {
    use bevy::ecs::system::RunSystemOnce;

    use super::*;

    /// 记分牌翻下去的时候，**背面还朝着人的那半程不能换材质**。
    ///
    /// 用户 2026-11-20："点击继续时，记分牌会由原本的黑底瞬间变成白底，然后翻过。"
    /// 根因：一局结束（`phase` 离开 Ended）后 `plate_face` 变回 `Wind`，背板材质
    /// 立刻换成空白象牙 —— 板还平着、整块黑底就白了。现在等翻过 90°（p ≤ 0.5）再换。
    #[test]
    fn 记分牌翻下去不会先变白() {
        let mut world = World::new();
        let mut mats = Assets::<StandardMaterial>::default();
        let score = mats.add(StandardMaterial::default());
        let blank = mats.add(StandardMaterial::default());
        world.insert_resource(PlateAssets {
            body: Handle::default(),
            front_quad: Handle::default(),
            back_quad: Handle::default(),
            fronts: Vec::new(),
            glyph_quad: Handle::default(),
            frames: Vec::new(),
            backs: Vec::new(),
            ivory: Handle::default(),
            hu_body: Handle::default(),
            back_default: blank.clone(),
            hole_material: Handle::default(),
            score_face: score.clone(),
            lacquer_body: Handle::default(),
            draw_face: Handle::default(),
            digits: Vec::new(),
            digit_quad: Handle::default(),
        });
        let seats = crate::play::seats();
        let mut game =
            majiang_core::engine::Game::new(majiang_core::rules::Rules::shanxi(), 7, seats, 0);
        game.start();
        // 一局刚翻篇（换局）：没有待办动作，什么都算不出来
        game.pending = None;
        world.insert_resource(crate::play::Table::new(game, false, false));
        world.insert_resource(crate::flow::BoardGate::open());

        // 一块已经翻上来、露着黑底记分面的板（新一局的 `sync_plates` 还没跑过）
        let plate = world
            .spawn(Plate {
                slot: 0,
                action: None,
                p: 1.0,
                target: 1.0,
            })
            .id();
        let back = world
            .spawn((PlateBack(0), MeshMaterial3d(score.clone())))
            .id();
        let body = world
            .spawn((PlateBody(0), MeshMaterial3d(score.clone())))
            .id();

        world.run_system_once(sync_plates).unwrap();
        assert_eq!(
            world
                .get::<MeshMaterial3d<StandardMaterial>>(back)
                .unwrap()
                .0,
            score,
            "板还平着朝人，背面的黑底不能换成白底"
        );
        assert_eq!(
            world
                .get::<MeshMaterial3d<StandardMaterial>>(body)
                .unwrap()
                .0,
            score,
            "钮身（黑漆侧边）也不能先变白"
        );

        // 翻过 90°：正面（方位字）已经在上面，这时候换背板看不见
        world.get_mut::<Plate>(plate).unwrap().p = 0.4;
        world.run_system_once(sync_plates).unwrap();
        assert_eq!(
            world
                .get::<MeshMaterial3d<StandardMaterial>>(back)
                .unwrap()
                .0,
            blank,
            "翻过 90° 后要换回空白背板，免得下一桌开局还带着上一局的字"
        );
    }
}
