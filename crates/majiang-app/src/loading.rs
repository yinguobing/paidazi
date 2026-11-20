//! 加载界面：一颗 3D 麻将牌在空中翻滚，下面是进度，最后淡出/淡入到主菜单。
//!
//! 为什么要有这一屏、以及为什么要"准备好了再露"：
//!
//! 以前加载界面只等 `BootAssets` 那几样（字体/牌面/音效），而主菜单那间屋子的贴图
//! （壁画、木纹、纸、暗角）是 `menu::enter` 里当场 `load` 的。于是加载层一撤，
//! 头几帧菜单只有"一间空屋 + 一张桌子"，壁画随后才"啪"地出现 —— 用户看到的就是
//! "壁画突然闪出""桌面场景一闪而过"。
//!
//! 现在两层保险：
//! 1. 菜单贴图也进了 `BootAssets` 的等待清单（`MENU_TEXTURES`），撤加载层时它们已经解码完；
//! 2. 就绪之后不直接撤，而是**先淡到黑**（这一屏还在 Boot 态，所以 3D 牌是清楚的，
//!    没有主菜单的景深/辉光干扰）→ 黑的那一刻切状态、建菜单 → 再把黑淡掉露出菜单。
//!
//! 3D 部分故意只用**主相机**：之前踩过"主相机开着 HDR + 第二台相机同时写一个窗口"
//! 的坑（整帧冻住），而主菜单会给主相机挂 HDR/景深/辉光。所以牌和挡板都摆在主相机
//! 前面、挂在同一台相机下，不多开相机。
//!
//! 验收开关：`MJ3D_LOAD_HOLD=3` 把这一屏按住 3 秒（截图用）；`MJ3D_FAST`/`MJ3D_SHOT`
//! 这类自动开局路径**整段跳过**（不改变验收脚本的时机）。

use bevy::prelude::*;

use crate::scene::{TILE_SCALE, TILE_T};

/// 加载层（UI）的根：文字 + 进度条
#[derive(Component)]
pub struct LoadingScreen;

/// 加载层上的字。现在只有一行进度（3D 牌是主角，标题就省了）
#[derive(Component, Clone, Copy, PartialEq, Eq)]
pub enum LoadingText {
    Progress,
    /// 进度下面那行小字：现在到底在等什么（"念牌音 120/156 · 牌面 34/34"）。
    Detail,
}

/// 进度条里那根绿条
#[derive(Component)]
pub struct LoadingBar;

/// 挡板：把主菜单/牌局的场景整个挡住，只看得到牌
#[derive(Component)]
pub struct LoadingBackdrop;

/// 空中翻滚的那张牌（根实体，子实体是牌身/牌面/牌背）
#[derive(Component)]
pub struct LoadingTile {
    /// 初始朝向（牌面朝向相机）
    pub base: Transform,
}

/// 打在牌上的那盏灯（跟挡板一起删）
#[derive(Component)]
pub struct LoadingLight;

/// 全屏黑场。`FadeAlpha` 一张 0..1 的透明度，写进它的底色
#[derive(Component)]
pub struct LoadingFade;

/// 黑场当前透明度（0 = 透明，1 = 全黑）。
///
/// **初始是 1**：窗口一出来是一块黑，等 3D 真的画出东西了再把加载界面淡进来 ——
/// 用户 2026-11-19 提醒："loading 界面的出现也需要时间，所以 loading 本身也要淡入"。
/// 否则第一帧就是"啪"地出现一块完整的加载屏。
#[derive(Resource)]
pub struct FadeAlpha(pub f32);

impl Default for FadeAlpha {
    fn default() -> Self {
        FadeAlpha(1.0)
    }
}

/// 收尾动画：`Some(开始时刻)` 表示"正在把牌转正"
#[derive(Resource, Default)]
pub struct ExitAnim(pub Option<f32>);

/// 牌的尺寸放大倍数：牌本身是 31×43×24 mm，放大后 ≈ 8×11 cm，
/// 摆在离眼睛 0.42 m 处正好占画面高度四成左右
const TILE_ZOOM: f32 = 2.6;
/// 牌离眼睛多远（米）
const TILE_DIST: f32 = 0.42;
/// 挡板离眼睛多远
const BACKDROP_DIST: f32 = 0.9;

/// 牌转一整圈要多久（秒）
pub const TUMBLE_SECS: f32 = 2.6;

/// 从"看见画面"起，至少露这么久（秒）。
///
/// 用户反馈"加载一闪而过，牌的正面都没转过来" —— 素材就绪只要 0.6 s，
/// 这点时间牌才转了 80°，所以给一个下限。
pub const MIN_SHOW_SECS: f32 = 1.8;

/// 收尾那一下：约 0.4 s 内把牌**转到正面朝镜头**并停住，同时黑场淡出。
///
/// 与其"等牌自己转到正面"（要等到下一个整圈，运气差要等 2.6 s），
/// 不如主动把它转正：时间可控，而且用户最后看到的一定是正面。
pub const EXIT_SETTLE_SECS: f32 = 0.4;

/// 搭这一屏：挡板 + 一张牌 + 一盏灯 + 进度文字 + 黑场
/// 这一屏展示哪张牌：用种子在 34 种里挑一张。
///
/// 抽出来做纯函数是为了能测：34 个种子必须能覆盖到全部 34 种（不能只在那几张里打转）。
pub fn loading_face(seed: u32) -> &'static str {
    // 用 splitmix 那种"乘完再搅"的哈希：mulberry32 的**第一个**输出和种子强相关，
    // 拿相邻种子直接喂它只会落到二十几种（测试抓到的）。这里要的是"每次启动不一样"，
    // 不需要可复现，所以不走引擎那套 RNG。
    let mut x = (seed as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    x ^= x >> 29;
    x = x.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x ^= x >> 32;
    let pick = (x % 34) as usize;
    crate::scene::FACE_FILES[pick]
}

pub fn setup(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    server: &AssetServer,
    eye: Vec3,
    look: Vec3,
) {
    let forward = (look - eye).normalize();
    let right = forward.cross(Vec3::Y).normalize();
    let up = right.cross(forward).normalize();

    // ---- 挡板：一块"黑板"，把后面的屋子挡住 ----
    //
    // 用长方体而不是平面：平面有朝向，长方体怎么转都行，unlit 的深色跟加载界面
    // 原来的底色一致（0.035, 0.04, 0.045），看不出边界
    commands.spawn((
        LoadingBackdrop,
        Mesh3d(meshes.add(Cuboid::new(4.0, 3.0, 0.02))),
        MeshMaterial3d(materials.add(StandardMaterial {
            base_color: Color::srgb(0.035, 0.04, 0.045),
            unlit: true,
            ..default()
        })),
        Transform::from_translation(eye + forward * BACKDROP_DIST)
            .looking_at(eye, Vec3::Y),
        bevy::light::NotShadowCaster,
    ));

    // ---- 牌后面一点暖光：纯黑底上有个"光晕"，牌才不像是贴在黑纸上的贴纸 ----
    //
    // 用现成的萤火虫光斑贴图（径向衰减），大尺寸 + 低透明度：看不出是张图，
    // 只觉得牌后面有盏灯
    commands.spawn((
        LoadingBackdrop,
        Mesh3d(meshes.add(Plane3d::default().mesh().size(3.0, 3.0))),
        MeshMaterial3d(materials.add(StandardMaterial {
            base_color_texture: Some(server.load("textures/firefly_glow.png")),
            base_color: Color::srgba(1.0, 0.86, 0.62, 0.12),
            alpha_mode: AlphaMode::Blend,
            unlit: true,
            cull_mode: None,
            ..default()
        })),
        Transform::from_translation(eye + forward * (TILE_DIST + 0.22))
            .looking_at(eye, Vec3::Y)
            .with_rotation(
                Quat::from_rotation_z(std::f32::consts::PI)
                    * Quat::from_rotation_x(std::f32::consts::PI / 2.0),
            ),
        bevy::light::NotShadowCaster,
    ));

    // ---- 一张牌：牌身 + 牌面 + 牌背 ----
    //
    // 牌面**每次启动随机一张**（用户 2026-11-20："换成随机的，每次打开都不一样"）。
    // 34 种里抽，不用可复现的种子 —— 这一屏就是要每次不一样。
    let zoom = Vec3::splat(TILE_SCALE * TILE_ZOOM);
    // **牌身分两段**：前面 2/3 象牙、后面 1/3 深绿 —— 和桌上那张牌同一套切法。
    // 用户 2026-11-20："loading 界面的牌，牌身不是两段的，和游戏界面的不一样。"
    let body_scaled = crate::scene::scaled_mesh(crate::tile_mesh::body_mesh(), zoom);
    let thick = crate::scene::TILE_T / TILE_SCALE * zoom.x; // 放大后的牌厚
    let (body_front, body_back) =
        crate::scene::split_body_z(&body_scaled, -thick / 6.0);
    let body_front = meshes.add(body_front);
    let body_back = meshes.add(body_back);
    // 牌面要切线 + 法线图：这一屏的牌放大 2.6 倍、又被一盏主光和一盏轮廓光夹着打，
    // 是**唯一能看清牌面刻痕的地方**（手牌在屏幕上只有 90 px，刻槽不到 2 px）
    let seed = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| (d.as_secs() as u32) ^ d.subsec_nanos())
        .unwrap_or(0);
    let face_file = loading_face(seed);
    let face = meshes.add(
        crate::scene::scaled_mesh(crate::tile_mesh::face_mesh(), zoom)
            .with_generated_tangents()
            .expect("加载牌的牌面网格生成切线失败"),
    );
    let back = meshes.add(crate::scene::scaled_mesh(crate::tile_mesh::back_mesh(), zoom));
    let _ = TILE_T;

    let ivory = materials.add(StandardMaterial {
        base_color: Color::srgb(0.93, 0.90, 0.83),
        perceptual_roughness: 0.38,
        ..default()
    });
    // 跟桌面上那张牌**同一支绿**（`scene` 里的 `green_color`），否则加载界面
    // 和牌局里的牌背不像同一副牌
    let green_color = Color::srgb(0.090, 0.280, 0.200);
    let green = materials.add(StandardMaterial {
        base_color: green_color,
        emissive: LinearRgba::from(green_color) * 0.05,
        perceptual_roughness: 0.34,
        clearcoat: 0.12,
        ..default()
    });
    let face_mat = materials.add(StandardMaterial {
        base_color_texture: Some(server.load(format!("faces/png/{face_file}"))),
        normal_map_texture: Some(
            server
                .load_builder()
                .with_settings(|settings: &mut bevy::image::ImageLoaderSettings| {
                    settings.is_srgb = false;
                })
                .load(format!("faces/normal/{face_file}")),
        ),
        // 墨哑光 / 象牙抛光：这一屏是唯一看得清材质的地方，跟手牌同一套图
        metallic_roughness_texture: Some(
            server
                .load_builder()
                .with_settings(|settings: &mut bevy::image::ImageLoaderSettings| {
                    settings.is_srgb = false;
                })
                .load(format!("faces/mr/{face_file}")),
        ),
        perceptual_roughness: 1.0,
        ..default()
    });

    // 牌背的背板：**这一屏专用**的金色团花（`tools/gen-tile-back.py --loading`）。
    //
    // 牌局里那套刻纹在屏幕上不足 1 px，只能当纹理；这一屏的牌放大 2.6 倍、又被两盏灯
    // 夹着打，团花才有 1~2 cm 的尺幅 —— 用户 2026-11-20 点名"loading 界面可以加上"。
    let linear_img = |path: &str| -> Handle<Image> {
        server
            .load_builder()
            .with_settings(|settings: &mut bevy::image::ImageLoaderSettings| {
                settings.is_srgb = false;
            })
            .load(path.to_string())
    };
    let back_mat = materials.add(StandardMaterial {
        base_color: Color::WHITE,
        base_color_texture: Some(server.load("textures/tile_back_load_albedo.png")),
        normal_map_texture: Some(linear_img("textures/tile_back_load_normal.png")),
        metallic_roughness_texture: Some(linear_img("textures/tile_back_load_mr.png")),
        perceptual_roughness: 1.0,
        clearcoat: 0.12,
        ..default()
    });

    // 位置：**正对视线中心**（屏幕正中）。
    //
    // 以前这里减了 `up * 0.02`（想给下面的进度字让地方），在 0.42 m 处那等于把牌
    // 压低画面高度的 3.8%（1440p 下 55 px）—— 用户一眼看出"牌偏下"。
    // 进度字本来就在下方 16%，牌居中才是对的。
    let tile_at = eye + forward * TILE_DIST;
    // 牌面朝相机：`looking_at` 让 -Z 指向目标，所以目标点放在**视线前方**时，
    // +Z（牌面法线）正好朝回相机 —— 不用再翻 180°（翻了就是把牌背给人看）
    let base = Transform::from_translation(tile_at).looking_at(tile_at + forward, Vec3::Y);
    commands
        .spawn((
            LoadingTile { base },
            base,
            Visibility::default(),
            bevy::light::NotShadowCaster,
        ))
        .with_children(|tile| {
            tile.spawn((
                Mesh3d(body_front),
                MeshMaterial3d(ivory.clone()),
                bevy::light::NotShadowCaster,
            ));
            tile.spawn((
                Mesh3d(body_back),
                MeshMaterial3d(green.clone()),
                bevy::light::NotShadowCaster,
            ));
            tile.spawn((
                Mesh3d(face),
                MeshMaterial3d(face_mat),
                bevy::light::NotShadowCaster,
            ));
            tile.spawn((
                Mesh3d(back),
                MeshMaterial3d(back_mat),
                bevy::light::NotShadowCaster,
            ));
        });

    // ---- 灯：一盏正面主光 + 一盏背后轮廓光 ----
    //
    // **主光必须在相机与牌之间**（`forward` 距离比牌的 0.42 m 小）：以前这盏放在
    // 0.55 m，等于从牌背后打 —— 牌面是背光面，所以"牌面有点暗"（用户 2026-11-19）。
    // 现在贴在相机这一侧、左上方，牌面被照亮；背后那盏弱一些、偏冷，
    // 只负责勾出一圈轮廓，把牌从黑底上"揭"出来。
    commands.spawn((
        LoadingLight,
        PointLight {
            intensity: 5_400.0,
            range: 2.0,
            color: Color::srgb(1.0, 0.95, 0.86),
            shadow_maps_enabled: false,
            ..default()
        },
        Transform::from_translation(eye + forward * 0.16 + up * 0.20 + right * -0.20),
    ));
    commands.spawn((
        LoadingLight,
        PointLight {
            intensity: 2_600.0,
            range: 2.0,
            color: Color::srgb(0.72, 0.82, 1.0),
            shadow_maps_enabled: false,
            ..default()
        },
        Transform::from_translation(eye + forward * 0.80 + up * 0.32 + right * 0.26),
    ));

    // ---- 进度文字（下半屏）----
    commands.spawn((
        LoadingScreen,
        GlobalZIndex(100),
        Node {
            position_type: PositionType::Absolute,
            left: px(0),
            bottom: percent(16.0),
            width: percent(100),
            flex_direction: FlexDirection::Column,
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            row_gap: px(14),
            ..default()
        },
        children![
            (
                LoadingText::Progress,
                Text::new("正在准备素材"),
                TextFont {
                    font_size: FontSize::Px(22.0),
                    ..default()
                },
                TextColor(Color::srgba(0.90, 0.86, 0.74, 0.92)),
            ),
            (
                LoadingText::Detail,
                Text::new(""),
                TextFont {
                    font_size: FontSize::Px(14.0),
                    ..default()
                },
                TextColor(Color::srgba(0.78, 0.74, 0.64, 0.55)),
            ),
            (
                Node {
                    width: px(320),
                    height: px(3),
                    ..default()
                },
                BackgroundColor(Color::srgba(0.12, 0.13, 0.14, 0.9)),
                children![(
                    LoadingBar,
                    Node {
                        width: percent(0),
                        height: percent(100),
                        ..default()
                    },
                    BackgroundColor(Color::srgba(0.62, 0.54, 0.28, 0.95)),
                )],
            ),
        ],
    ));

    // ---- 黑场（默认透明，就绪后才拉起来）----
    commands.spawn((
        LoadingFade,
        GlobalZIndex(150),
        Node {
            position_type: PositionType::Absolute,
            left: px(0),
            top: px(0),
            width: percent(100),
            height: percent(100),
            ..default()
        },
        BackgroundColor(Color::srgba(0.0, 0.0, 0.0, 0.0)),
    ));
}

/// 牌在空中翻滚：绕一条斜轴慢慢转，再叠一点上下浮动。
///
/// 用解析的绕轴旋转（不是欧拉角累加）：三个轴一起转的时候欧拉角会"扭"，牌会突然
/// 翻一下方向；绕固定斜轴匀速转最简单、也最像"在空中翻"。
pub fn animate_tile(
    time: Res<Time>,
    exit: Res<ExitAnim>,
    mut tiles: Query<(&LoadingTile, &mut Transform)>,
) {
    let t = time.elapsed_secs();
    let axis = Vec3::new(0.32, 1.0, 0.12).normalize();
    let rate = std::f32::consts::TAU / TUMBLE_SECS;
    // 收尾进度 0..1（没在收尾就是 0）
    let settle = exit
        .0
        .map(|at| ((t - at) / EXIT_SETTLE_SECS).clamp(0.0, 1.0))
        .map(|k| k * k * (3.0 - 2.0 * k))
        .unwrap_or(0.0);
    let still = crate::tuning::tuning().load_still;
    for (tile, mut tf) in &mut tiles {
        if still {
            // 验收：定格在正面，两版法线才有可比性（翻滚角度每次跑都不一样）
            *tf = Transform::from_translation(tile.base.translation)
                .with_rotation(tile.base.rotation);
            continue;
        }
        let spin = Quat::from_axis_angle(axis, t * rate);
        let bob = Quat::from_rotation_x((t * 0.7).sin() * 0.12);
        let tumbling = spin * bob * tile.base.rotation;
        // 收尾时插值回"正面朝镜头"（`base` 就是牌面朝向相机的姿态），同时不再浮动
        let rotation = tumbling.slerp(tile.base.rotation, settle);
        let bob_y = Vec3::Y * (t * 0.9).sin() * 0.012 * (1.0 - settle);
        *tf = Transform {
            translation: tile.base.translation + bob_y,
            rotation,
            ..default()
        };
    }
}

/// 把 `FadeAlpha` 写进黑场的底色
pub fn apply_fade(alpha: Res<FadeAlpha>, mut fades: Query<&mut BackgroundColor, With<LoadingFade>>) {
    let a = alpha.0.clamp(0.0, 1.0);
    let want = BackgroundColor(Color::srgba(0.0, 0.0, 0.0, a));
    for mut bg in &mut fades {
        let same = matches!(bg.0, Color::Srgba(c) if (c.alpha - a).abs() < 1e-4);
        if !same {
            *bg = want;
        }
    }
}

/// 开始收尾：把"从这一刻起把牌转正"记下来。
///
/// 用资源而不是给实体加组件：这一屏只有一个牌，而且 `boot_gate` 手里没有牌实体
/// （只有 Transform 查询），写资源最省事。
pub fn exit_start(commands: &mut Commands, now: f32) {
    commands.insert_resource(ExitAnim(Some(now)));
}

/// 撤掉这一屏的 3D 部分（挡板/牌/灯）
pub fn despawn_3d(
    commands: &mut Commands,
    backdrop: &Query<Entity, With<LoadingBackdrop>>,
    tiles: &Query<Entity, With<LoadingTile>>,
    lights: &Query<Entity, With<LoadingLight>>,
) {
    for e in backdrop.iter().chain(tiles.iter()).chain(lights.iter()) {
        commands.entity(e).despawn();
    }
}

#[cfg(test)]
mod loading_face_tests {
    use super::*;
    use std::collections::BTreeSet;

    /// 200 个连续种子要能覆盖全部 34 种牌 —— 否则"随机"就只是在那几张里打转。
    #[test]
    fn 随机牌面覆盖全部三十四种() {
        let mut seen = BTreeSet::new();
        for seed in 0..200u32 {
            seen.insert(loading_face(seed));
        }
        assert_eq!(seen.len(), 34, "只抽到 {} 种", seen.len());
        // 而且都必须是真实存在的牌面文件
        for file in &seen {
            assert!(
                crate::scene::FACE_FILES.contains(file),
                "{file} 不在 FACE_FILES 里"
            );
        }
    }

    /// 不同种子得给出不同结果（哪怕是相邻的种子）。
    #[test]
    fn 相邻种子不总是同一张() {
        let a = loading_face(1);
        let b = loading_face(2);
        assert_ne!(a, b, "相邻种子给了同一张牌");
    }
}
