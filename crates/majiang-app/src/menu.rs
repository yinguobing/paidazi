//! 主菜单：一组**电影式**的标题画面。
//!
//! 用户 2026-11-18 定的形制（推翻了"菜单也摆在牌桌上"那一版）：
//!
//! > 就用夜间的室内场景，但是我们故意营造"看不清"，视角是平视，看到的是墙壁，
//! > 左侧有打开的窗户——这些都用景深模糊掉，能看清的，是桌子上的一盏灯以及被它
//! > 照亮的部分桌面——这是视觉主元素。
//!
//! 所以这一屏的规则和牌局**不一样**：
//!
//! - 牌局守"UI 是桌上的实物"；主菜单是**电影式的叠加层**（文字菜单压在景深虚化
//!   过的背景上）。两屏是一间屋子的两个时刻：在外围看它，和坐进去打。
//! - 字色仍只用现有三种墨（象牙 / 铜 / 朱），这样两屏还是一个游戏。
//! - "看不清"是**故意**的：墙、窗、远处的家具全在焦外，没人会盯着它们看，
//!   所以我们不需要把它们做到经得起看 —— 这是这版最大的省力处。
//!
//! 视觉主角是桌上那盏灯：灯本身做成可见的实物（灯罩 + 灯芯），配辉光；
//! 桌面被它照出一块亮区；其余压暗。

use bevy::prelude::*;

use bevy::post_process::bloom::Bloom;
use bevy::post_process::dof::DepthOfField;

use crate::tuning::tuning;

// --- 机位 ---------------------------------------------------------------

/// 平视机位：站在桌边、眼高约 1.08 m，看向桌面另一头。
///
/// 为什么不是"更高的俯角"：俯角一大就变成"牌局的机位"，也就没有"站在屋子里"的感觉了。
/// 现在这个角度里，桌面只占画面下三分之一，上面是墙，左边是窗 —— 跟用户描述的一致。
fn env_vec3(key: &str, default: Vec3) -> Vec3 {
    let Ok(text) = std::env::var(key) else {
        return default;
    };
    let nums: Vec<f32> = text
        .split(',')
        .filter_map(|v| v.trim().parse().ok())
        .collect();
    if nums.len() == 3 {
        Vec3::new(nums[0], nums[1], nums[2])
    } else {
        default
    }
}

/// 灯罩下沿半径（`frustum(0.072, 0.128, ..)` 的下口）
const SHADE_R: f32 = 0.128;



/// 那盏聚光灯（吊灯）的高度。
///
/// `scene::LAMP_HEIGHT` 是私有的，这里按同一套换算再写一次：地板 -0.72 + 1.95。
/// 灯罩就罩在它上面，罩口正好和灯头齐平 —— 光从罩口往下打。
const LAMP_LIGHT_Y: f32 = -0.72 + 1.95;

/// 墙：桌子后面一面、左边一面（带窗）。
///
/// 2026-11-20 换构图：机位从桌子**另一头**往回看（桌沿在下、灯在上、壁画在中间），
/// 所以挂壁画的那面墙挪到了桌子远端 `WALL_FRONT_Z`。
const WALL_BACK_Z: f32 = -1.55;
const WALL_FRONT_Z: f32 = 2.60;
const WALL_LEFT_X: f32 = -3.10;
const WALL_H: f32 = 3.8;

/// 圆台（截头圆锥）：灯罩就是这个形状 —— 上窄下宽。
///
/// Bevy 没有现成的截头圆锥（`Cone` 是尖顶的），手搓一圈四边形就够了。
/// 两端开口（灯罩本来就是通的）；UV 给一圈 u、上下两档 v，贴织纹用。
fn frustum(r_top: f32, r_bottom: f32, h: f32, segments: usize) -> Mesh {
    use bevy::asset::RenderAssetUsages;
    use bevy::mesh::{Indices, PrimitiveTopology};

    let mut positions = Vec::new();
    let mut normals = Vec::new();
    let mut uvs = Vec::new();
    let mut indices = Vec::new();
    let slope = (r_bottom - r_top) / h;
    for i in 0..=segments {
        let a = i as f32 / segments as f32 * std::f32::consts::TAU;
        let (s, c) = a.sin_cos();
        positions.push([c * r_bottom, -h / 2.0, s * r_bottom]);
        positions.push([c * r_top, h / 2.0, s * r_top]);
        let n = Vec3::new(c, slope, s).normalize();
        normals.push([n.x, n.y, n.z]);
        normals.push([n.x, n.y, n.z]);
        let u = i as f32 / segments as f32;
        uvs.push([u, 1.0]);
        uvs.push([u, 0.0]);
    }
    for i in 0..segments as u32 {
        let b = i * 2;
        indices.extend([b, b + 1, b + 2, b + 1, b + 3, b + 2]);
    }
    Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default())
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals)
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uvs)
        .with_inserted_indices(Indices::U32(indices))
}

// --- 组件 / 资源 ---------------------------------------------------------

/// 主菜单这一屏的实体（离场时一起删）
#[derive(Component)]
pub struct MenuProp;

/// 菜单那一层屏幕文字（离场时删；它不跟 `MenuProp` 一起沉，是 UI）
#[derive(Component)]
pub struct MenuUi;

/// 手调时的读数（按 `T` 显隐；按 `P` 把当前值打进日志）
#[derive(Component)]
pub struct MenuHud;

/// 读数是否显示。默认关 —— 最终画面不该挂着一排调试字。
#[derive(Resource, Default)]
pub struct TuneHud {
    pub shown: bool,
}

/// 屏幕上的标题/条目字号（逻辑像素）
const TITLE_PX: f32 = 92.0;
const ITEM_PX: f32 = 34.0;

/// 菜单的选择（规矩、页码）。**跨菜单会话保留**，所以是全局资源。
#[derive(Resource, Default)]
pub struct MenuChoice {
    pub rule: usize,
    pub page: u8,
}

/// 四套规矩：`(引擎里的键, 菜单上的字)`
pub const RULES: [(&str, &str); 4] = [
    ("shanxi", "山西"),
    ("taiyuan", "太原"),
    ("yuci", "榆次"),
    ("changzhi", "长治"),
];

impl MenuChoice {
    /// 选中那套规矩在 `Rules::preset` 里的键
    pub fn rule_key(&self) -> &'static str {
        RULES[self.rule.min(RULES.len() - 1)].0
    }
}

/// 菜单用到的资源：字体
#[derive(Resource)]
pub struct MenuAssets {
    font: Handle<Font>,
}

/// 主菜单这一屏**可现场手调**的参数（用户 2026-11-20：「开放参数，我来手动调」）。
///
/// 全部有按键（见 `tune_keys`），屏幕左上角实时显示读数，按 `P` 把当前值打到日志里。
#[derive(Resource, Clone, Debug)]
pub struct MenuTune {
    pub eye: Vec3,
    pub look: Vec3,
    /// 对焦距离（米，沿视线方向的深度）
    pub focal: f32,
    /// 光圈 f 值：越小越浅
    pub fstop: f32,
    /// 弥散圆上限（像素）
    pub coc: f32,
    /// 辉光强度
    pub bloom: f32,
}

impl Default for MenuTune {
    fn default() -> Self {
        // 桌上那盏灯在 (0, 1.28, 0)，桌子 0.9 m 见方、桌面 y=0。
        // 站在桌子这头往后看：桌沿在下三分之一，灯在上三分之一，壁画在中间。
        let eye = env_vec3("MJ3D_MENU_EYE", Vec3::new(0.14, 1.34, -2.30));
        let look = env_vec3("MJ3D_MENU_LOOK", Vec3::new(0.00, 0.72, 0.30));
        let param = |key: &str, default: f32| {
            std::env::var(key)
                .ok()
                .and_then(|v| v.parse().ok())
                .unwrap_or(default)
        };
        // 对焦：用户 2026-11-20 手调定的 0.622（按几何算出来是 0.662，
        // 他往近处收了 4 cm —— 以他调出来的为准）
        let forward = (look - eye).normalize();
        let right_edge = Vec3::new(SHADE_R, LAMP_LIGHT_Y + 0.04, 0.0);
        let geometric = (right_edge - eye).dot(forward).max(0.05);
        let default_focal = geometric * 0.94;
        MenuTune {
            eye,
            look,
            focal: param("MJ3D_MENU_FOCAL", default_focal),
            fstop: param("MJ3D_MENU_FSTOP", 3.11),
            coc: param("MJ3D_MENU_COC", 20.0),
            bloom: param("MJ3D_MENU_BLOOM", 0.14),
        }
    }
}

pub fn setup_assets(mut commands: Commands, server: Res<AssetServer>) {
    commands.insert_resource(MenuAssets {
        // 朱雀仿宋（OFL 1.1，版权 JadeFoci）：只给主菜单这一层文字用
        font: server.load("fonts/ZhuqueFangsong-Regular.ttf"),
    });
    let mut choice = MenuChoice::default();
    if let Some(rule) = tuning().menu_rule {
        choice.rule = rule.min(RULES.len() - 1);
    }
    if let Some(page) = tuning().menu_page {
        choice.page = page.min(1);
    }
    commands.insert_resource(choice);
    commands.init_resource::<MenuTune>();
    commands.init_resource::<TuneHud>();
    commands.init_resource::<MenuBackdrop>();
}

/// 场景里那些"离场要删掉"的东西记在这里，省得再查一遍 Query
#[derive(Resource, Default)]
pub struct MenuBackdrop {
    pub props: Vec<Entity>,
    pub ui: Vec<Entity>,
}

// --- 摆景 ---------------------------------------------------------------

/// 进菜单：摆墙、窗、灯，把镜头拉到平视，挂上景深。
#[allow(clippy::too_many_arguments)]
pub fn enter(
    mut commands: Commands,
    assets: Option<Res<MenuAssets>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    server: Res<AssetServer>,
    mut backdrop: ResMut<MenuBackdrop>,
    mut camera: Query<(Entity, &mut Transform), With<crate::scene::MainCamera>>,
    mut main_bloom: Query<&mut Bloom, With<crate::scene::MainCamera>>,
    tune: Res<MenuTune>,
) {
    let Some(assets) = assets else {
        return;
    };
    let Ok((cam, mut tf)) = camera.single_mut() else {
        bevy::log::warn!("菜单：找不到主相机");
        return;
    };
    let tune = tune.clone();
    *tf = Transform::from_translation(tune.eye).looking_at(tune.look, Vec3::Y);
    bevy::log::info!("菜单：镜头到位 {:?}，参数 {:?}", tf.translation, tune);

    // ---- 景深 + 辉光 ----
    //
    // 景深是这一版的**主角**：焦点落在桌面那块亮区上，墙面/窗/远处的家具自然虚掉。
    // 光圈开得很大（f/1.4）：浅景深、虚得干净，也顺便把"我们没做细节"这件事盖住。
    if std::env::var("MJ3D_NO_DOF").is_ok() {
        bevy::log::info!("菜单：跳过景深/辉光（MJ3D_NO_DOF）");
    } else {
    // **辉光**：这一屏终于能开了 —— 条件是把"手牌层相机"停掉。
    //
    // 那只相机（order 1、`ClearColorConfig::None`、叠在同一窗口上）跟辉光打架：
    // 两个相机同帧写一个窗口时，辉光的中间纹理 + MSAA writeback 会把整帧卡住
    // （实测：`MJ3D_NO_HAND=1` 时辉光正常出图，带着手牌相机就卡）。
    // 主菜单本来就不需要手牌，停掉它，辉光就能给"灯在发光"这口气。
    if let Ok(mut bloom) = main_bloom.single_mut() {
        // 亮度交给 `MJ3D_MENU_BLOOM`（默认 0.35）；**改强度是安全的**，
        // 加/删组件不是 —— 那个会把整帧卡死。
        bloom.intensity = tune.bloom;
    } else {
        // 没有预先挂 `Bloom`（没开 MJ3D_BLOOM）就现场加 —— 会卡，所以只加景深
    }
    commands.entity(cam).insert(DepthOfField {
        focal_distance: tune.focal,
        aperture_f_stops: tune.fstop,
        max_circle_of_confusion_diameter: tune.coc,
        max_depth: 12.0,
        ..default()
    });

    }

    // ---- 墙 ----
    //
    // **只做镜头看得见的两面**，而且不做细节：它们在焦外，木纹 + 一点暗就够了。
    // 注意 `Plane3d` 是躺在 XZ 平面（法线 +Y）的 —— 当墙用必须立起来：
    // 后墙绕 X 转 +90°（法线 +Z，正对镜头），左墙再绕 Y 转 +90°（法线 +X）。
    // 后墙：**整面墙就是永乐宫《朝元图》**（用户："要不把壁画铺满？"）。
    //
    // 之前是"在木墙上挂一幅板"：板边是一道硬边，墙又太暗，看上去壁画浮在虚空里。
    // 铺满以后就没有"边框"这件事了 —— 整面墙就是一堂壁画，人站在壁画前打牌。
    let envf = |key: &str, default: f32| {
        std::env::var(key)
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(default)
    };
    // 壁画的亮度与上下位置（`uv` 平移）：夜里最适合的亮度因人而异，留给现场调
    let mural_gain = envf("MJ3D_MURAL_GAIN", 0.72);
    let mural_shift = envf("MJ3D_MURAL_SHIFT", 0.10);
    let mural_wall = materials.add(StandardMaterial {
        base_color_texture: Some(server.load("textures/mural_shanxi.jpg")),
        base_color: Color::srgb(0.78 * mural_gain, 0.76 * mural_gain, 0.72 * mural_gain),
        // 一点点自发光：夜里靠窗光不够，整面墙会黑成一块
        emissive: LinearRgba::new(
            0.055 * mural_gain,
            0.048 * mural_gain,
            0.040 * mural_gain,
            1.0,
        ),
        perceptual_roughness: 0.94,
        // 贴图整体往下挪 0.22：可见区间（墙面上 0.6~2.2 m）正对壁画的**中段**，
        // 看到的是完整的人形；不挪的话镜头只切到头顶和光环，人显得特别大
        uv_transform: bevy::math::Affine2::from_scale_angle_translation(
            Vec2::ONE,
            0.0,
            Vec2::new(0.0, mural_shift),
        ),
        ..default()
    });
    // 左墙（带窗）还是木饰面：一面墙是画、一面是木头，才像屋子。
    // 不能压太黑 —— 太黑的话墙角那条线会看成"壁画被割开"（用户说的就是这个）
    let wall_mat = materials.add(StandardMaterial {
        base_color_texture: Some(server.load("textures/floor_planks.jpg")),
        base_color: Color::srgb(0.42, 0.40, 0.38),
        uv_transform: bevy::math::Affine2::from_scale(Vec2::splat(3.0)),
        perceptual_roughness: 0.82,
        ..default()
    });
    let wall_mesh = meshes.add(Plane3d::default().mesh().size(5.0, WALL_H));
    let upright = Quat::from_rotation_x(std::f32::consts::FRAC_PI_2);
    // 后墙
    backdrop.props.push(
        commands
            .spawn((
                MenuProp,
                Mesh3d(wall_mesh.clone()),
                MeshMaterial3d(mural_wall),
                Transform::from_xyz(0.0, WALL_H / 2.0 - 1.4, WALL_BACK_Z).with_rotation(upright),
            ))
            .id(),
    );
    // 左墙（转过来正对 +x，也就是朝着镜头）
    backdrop.props.push(
        commands
            .spawn((
                MenuProp,
                Mesh3d(wall_mesh),
                MeshMaterial3d(wall_mat.clone()),
                Transform::from_xyz(WALL_LEFT_X, WALL_H / 2.0 - 1.4, -0.4)
                    .with_rotation(Quat::from_rotation_y(std::f32::consts::FRAC_PI_2) * upright),
            ))
            .id(),
    );

    // 远端那面墙（镜头正对的那面）：整面《朝元图》。
    // 和 `WALL_BACK_Z` 那面同尺寸，只是摆在桌子另一头。
    let mural_wall = materials.add(StandardMaterial {
        base_color_texture: Some(server.load("textures/mural_shanxi.jpg")),
        base_color: Color::srgb(0.78 * mural_gain, 0.76 * mural_gain, 0.72 * mural_gain),
        emissive: LinearRgba::new(
            0.055 * mural_gain,
            0.048 * mural_gain,
            0.040 * mural_gain,
            1.0,
        ),
        perceptual_roughness: 0.94,
        uv_transform: bevy::math::Affine2::from_scale_angle_translation(
            Vec2::ONE,
            0.0,
            Vec2::new(0.0, -mural_shift),
        ),
        ..default()
    });
    backdrop.props.push(
        commands
            .spawn((
                MenuProp,
                Mesh3d(meshes.add(Plane3d::default().mesh().size(9.0, WALL_H))),
                MeshMaterial3d(mural_wall),
                // 面朝 -z（朝着镜头）
                Transform::from_xyz(0.0, WALL_H / 2.0 - 1.4, WALL_FRONT_Z)
                    .with_rotation(Quat::from_rotation_x(-std::f32::consts::FRAC_PI_2)),
            ))
            .id(),
    );

    // 墙角压条：木饰面（左墙）和壁画（后墙）直接对撞时，那条线像"画被切断"。
    // 一根 5 cm 的木条压在角上，屋里就有了"这是两个面"的解释。
    let corner_mat = materials.add(StandardMaterial {
        base_color: Color::srgb(0.20, 0.13, 0.09),
        perceptual_roughness: 0.55,
        ..default()
    });
    backdrop.props.push(
        commands
            .spawn((
                MenuProp,
                Mesh3d(meshes.add(Cuboid::new(0.05, WALL_H, 0.05))),
                MeshMaterial3d(corner_mat.clone()),
                Transform::from_xyz(WALL_LEFT_X, WALL_H / 2.0 - 1.4, WALL_BACK_Z),
            ))
            .id(),
    );

    // 新构图这一侧的墙角（桌子远端那面墙 × 左墙）也要一根压条
    backdrop.props.push(
        commands
            .spawn((
                MenuProp,
                Mesh3d(meshes.add(Cuboid::new(0.05, WALL_H, 0.05))),
                MeshMaterial3d(corner_mat.clone()),
                Transform::from_xyz(WALL_LEFT_X, WALL_H / 2.0 - 1.4, WALL_FRONT_Z),
            ))
            .id(),
    );

    // ---- 窗：左墙上的一扇"打开"的窗 ----
    //
    // 不挖洞：墙**内侧**放一块暖光面（就是"外面"），前面压一层窗棂。
    // 焦外看不见细节，看得见的是"左边有一片暖光" —— 这正是用户要的。
    let glass = materials.add(StandardMaterial {
        base_color: Color::srgb(1.0, 0.86, 0.62),
        emissive: LinearRgba::new(2.4, 1.7, 0.95, 1.0),
        ..default()
    });
    let (win_w, win_h) = (1.05, 1.15);
    backdrop.props.push(
        commands
            .spawn((
                MenuProp,
                Mesh3d(meshes.add(Plane3d::default().mesh().size(win_w, win_h))),
                MeshMaterial3d(glass.clone()),
                // 贴在左墙上、朝 +x（往屋里），往屋里挪 2 mm 免得跟墙打架
                Transform::from_xyz(WALL_LEFT_X + 0.02, 1.18, -0.10)
                    .with_rotation(Quat::from_rotation_y(std::f32::consts::FRAC_PI_2) * upright),
                bevy::light::NotShadowCaster,
            ))
            .id(),
    );
    // 窗棂：两根竖、两根横（"打开"的窗只做一层格，不做第二层扇）
    let frame_mat = materials.add(StandardMaterial {
        base_color: Color::srgb(0.30, 0.18, 0.10),
        perceptual_roughness: 0.72,
        ..default()
    });
    let win_x = WALL_LEFT_X + 0.04;
    for dy in [-0.36f32, 0.36] {
        backdrop.props.push(
            commands
                .spawn((
                    MenuProp,
                    Mesh3d(meshes.add(Cuboid::new(0.03, 0.03, win_w))),
                    MeshMaterial3d(frame_mat.clone()),
                    Transform::from_xyz(win_x, 1.18 + dy, -0.10),
                    bevy::light::NotShadowCaster,
                ))
                .id(),
        );
    }
    for dz in [-0.34f32, 0.0, 0.34] {
        backdrop.props.push(
            commands
                .spawn((
                    MenuProp,
                    Mesh3d(meshes.add(Cuboid::new(0.03, win_h, 0.03))),
                    MeshMaterial3d(frame_mat.clone()),
                    Transform::from_xyz(win_x, 1.18, -0.10 + dz),
                    bevy::light::NotShadowCaster,
                ))
                .id(),
        );
    }

    // 窗外透进来的那点光：墙要是纯黑，窗就成了"挂在虚空里的一块亮片"。
    // 一盏很弱的暖光，从窗口方向斜打进屋里（不投影，纯粹给墙一点轮廓）。
    backdrop.props.push(
        commands
            .spawn((
                MenuProp,
                SpotLight {
                    color: Color::srgb(1.0, 0.84, 0.62),
                    intensity: 38_000.0,
                    range: 7.0,
                    inner_angle: 0.35,
                    outer_angle: 0.85,
                    shadow_maps_enabled: false,
                    ..default()
                },
                // 灯在窗外，斜着打进屋（照到后墙和地面，给画面一块"这不是纯黑"的亮）
                Transform::from_xyz(WALL_LEFT_X - 0.35, 1.30, 0.15)
                    .looking_at(Vec3::new(0.2, 0.25, -1.2), Vec3::Y),
            ))
            .id(),
    );

    // 右墙 + 右窗：**居中构图要对称**。左边有窗、右边空着的话，画面会往右沉。
    let right_x = -WALL_LEFT_X;
    backdrop.props.push(
        commands
            .spawn((
                MenuProp,
                Mesh3d(meshes.add(Plane3d::default().mesh().size(5.0, WALL_H))),
                MeshMaterial3d(wall_mat.clone()),
                Transform::from_xyz(right_x, WALL_H / 2.0 - 1.4, -0.4)
                    .with_rotation(Quat::from_rotation_y(-std::f32::consts::FRAC_PI_2) * upright),
            ))
            .id(),
    );
    backdrop.props.push(
        commands
            .spawn((
                MenuProp,
                Mesh3d(meshes.add(Plane3d::default().mesh().size(win_w, win_h))),
                MeshMaterial3d(glass.clone()),
                Transform::from_xyz(right_x - 0.02, 1.30, -0.10)
                    .with_rotation(Quat::from_rotation_y(-std::f32::consts::FRAC_PI_2) * upright),
                bevy::light::NotShadowCaster,
            ))
            .id(),
    );

    // ---- 桌上那盏灯：**可见的实物** ----
    //
    // 灯本身是视觉主角，得看得见：一个直筒灯罩（罩口朝下）+ 里面一颗发光的灯芯
    // + 一根吊到画面外的灯绳。聚光灯（`LAMP_HEIGHT` = 1.23 m）就在罩口那一圈里。
    // 灯罩是**纸糊的罩子，自己不发光**（用户 2026-11-18 晚上纠正）：
    // 它是被**上面那盏灯**照亮的 —— 所以上半截亮、往下渐暗，罩口里面是暗的。
    // 之前那版让它内壁自发光，看着像"一盏发光的灯"，方向就错了。
    // 纸罩：**是灯，自己在发光**（用户 2026-11-18 深夜纠正）。
    //
    // 工程上要分两件事，别混：
    //   1. **看起来在发光** —— 材质自发光（Bevy 的自发光面**不会照亮别的东西**，
    //      这是实时渲染的通例，不是 Bevy 的毛病）；
    //   2. **真的照亮周围** —— 罩子里放一盏点光（灯芯那颗），墙、灯绳、纸罩内壁靠它照。
    // 只做 1 会像一块塑料发光板；只做 2 纸罩本身是暗的。两样一起才有"纸灯"。
    let paper_outer = materials.add(StandardMaterial {
        base_color_texture: Some(server.load("textures/paper.jpg")),
        base_color: Color::srgb(0.96, 0.90, 0.80),
        perceptual_roughness: 0.92,
        // **法线图**：灯罩离镜头 0.6 m，纸的纤维和搭接的那道缝只有法线才看得见；
        // 只给 albedo 的话，近看就是一块从亮到暗的渐变（"灯质感差"的一半原因）
        normal_map_texture: Some(server.load("textures/paper_normal.jpg")),
        // 纸透光：整块纸暖着亮起来（自发光只负责"看起来在发光"，
        // 真正的照明靠罩子里那盏点光）。薄纸在灯下就是这个亮度，太暗就成纸板
        // 纸纹只在 uv 铺一次的时候被拉成一片糊 —— 绕一圈铺 5 次，纤维才看得见
        uv_transform: bevy::math::Affine2::from_scale(Vec2::new(5.0, 2.0)),
        // 灯必须是画面最亮的东西。之前量过：壁画均值 67、灯罩 90 —— 太接近了，
        // 观众第一眼会落在壁画上。抬到 1.35。
        emissive: LinearRgba::new(1.35, 0.96, 0.55, 1.0),
        // **单面**（剔除背面）：双面的话它自己的远侧背面会挡在"内壁"前面，
        // 罩口里看到的就是一块没被照亮的暗背面（染色验证过：内壁一直是黑的）
        cull_mode: Some(bevy::render::render_resource::Face::Back),
        ..default()
    });
    // 收口用的纸：比罩身稍暗一档（顶面朝上，不直接对着灯泡）
    let paper_cap = materials.add(StandardMaterial {
        base_color_texture: Some(server.load("textures/paper.jpg")),
        base_color: Color::srgb(0.86, 0.80, 0.70),
        perceptual_roughness: 0.94,
        emissive: LinearRgba::new(0.62, 0.44, 0.25, 1.0),
        ..default()
    });
    // 灯芯：罩子里那颗发光的灯泡
    let bulb_mat = materials.add(StandardMaterial {
        base_color: Color::srgb(1.0, 0.93, 0.78),
        emissive: LinearRgba::new(6.0, 4.4, 2.6, 1.0),
        ..default()
    });
    let brass = materials.add(StandardMaterial {
        base_color: Color::srgb(0.70, 0.56, 0.32),
        metallic: 0.85,
        perceptual_roughness: 0.35,
        ..default()
    });
    let shade_h = 0.13;
    // 灯整体平移（`MJ3D_LAMP_DX/DZ`）：构图要挪灯的时候不用改常量
    let lamp_dx = envf("MJ3D_LAMP_DX", 0.0);
    let lamp_dz = envf("MJ3D_LAMP_DZ", 0.0);
    let lamp_gain = envf("MJ3D_LAMP_I", 1.0);
    let lamp_at = |y: f32| Vec3::new(lamp_dx, y, lamp_dz);
    backdrop.props.push(
        commands
            .spawn((
                MenuProp,
                Mesh3d(meshes.add(frustum(0.072, 0.128, shade_h, 48))),
                MeshMaterial3d(paper_outer),
                Transform::from_translation(lamp_at(LAMP_LIGHT_Y - 0.02 + shade_h / 2.0)),
                // 罩子不投影：聚光灯就在罩口里，罩子投影会在桌上扣一个黑圈
                bevy::light::NotShadowCaster,
            ))
            .id(),
    );
    // 上口收口：纸罩顶上一块圆片（比上口径略大一点，像折边）
    backdrop.props.push(
        commands
            .spawn((
                MenuProp,
                Mesh3d(meshes.add(Circle::new(0.074).mesh())),
                MeshMaterial3d(paper_cap),
                Transform::from_translation(lamp_at(LAMP_LIGHT_Y - 0.02 + shade_h))
                    .with_rotation(Quat::from_rotation_x(-std::f32::consts::FRAC_PI_2)),
                bevy::light::NotShadowCaster,
            ))
            .id(),
    );

    // 灯泡：罩口里露出来的那一小颗
    backdrop.props.push(
        commands
            .spawn((
                MenuProp,
                Mesh3d(meshes.add(Sphere::new(0.026).mesh())),
                MeshMaterial3d(bulb_mat),
                Transform::from_translation(lamp_at(LAMP_LIGHT_Y + 0.03)),
                bevy::light::NotShadowCaster,
            ))
            .id(),
    );
    // **罩子里那盏灯**：它才是"照亮周围"的那一个（纸罩的亮靠材质自发光，
    // 自发光不照明，见上面那段注释）。不投影 —— 罩子自己就在它上面。
    backdrop.props.push(
        commands
            .spawn((
                MenuProp,
                PointLight {
                    color: Color::srgb(1.0, 0.84, 0.60),
                    // 用户 2026-11-18：外表面比内表面还亮，把罩内这盏灯翻一倍看看
                    // 罩内那盏点光：照亮墙、吊线、周围。实测它对台呢的贡献很小
                    // （台呢主要是头顶那盏聚光在照），所以别指望靠它提亮桌面
                    intensity: 1800.0 * lamp_gain,
                    range: 6.0,
                    shadow_maps_enabled: false,
                    ..default()
                },
                Transform::from_translation(lamp_at(LAMP_LIGHT_Y + 0.03)),
            ))
            .id(),
    );

    // ---- 电线和拉绳：**没有这两根，灯就是飘在空中的**（用户 2026-11-20）----
    let cord_mat = materials.add(StandardMaterial {
        // 老式编织线：近黑的褐，粗糙，不吃高光
        base_color: Color::srgb(0.10, 0.082, 0.068),
        perceptual_roughness: 0.95,
        ..default()
    });
    // 吊线：从罩顶一直吊到画面上方
    backdrop.props.push(
        commands
            .spawn((
                MenuProp,
                Mesh3d(meshes.add(Cylinder::new(0.0032, 2.2).mesh())),
                MeshMaterial3d(cord_mat.clone()),
                Transform::from_translation(lamp_at(LAMP_LIGHT_Y + 0.11 + 1.1)),
                bevy::light::NotShadowCaster,
            ))
            .id(),
    );
    // 吊线跟罩顶之间那段**灯头**（黄铜的，灯罩就卡在它上面）
    backdrop.props.push(
        commands
            .spawn((
                MenuProp,
                Mesh3d(meshes.add(Cylinder::new(0.0105, 0.035).mesh())),
                MeshMaterial3d(brass.clone()),
                Transform::from_translation(lamp_at(LAMP_LIGHT_Y + 0.128)),
                bevy::light::NotShadowCaster,
            ))
            .id(),
    );
    // 上下两道铜箍：近看时是"这盏灯有做工"的唯一暗示
    for (y, r) in [
        (LAMP_LIGHT_Y - 0.02 + shade_h, 0.074),
        (LAMP_LIGHT_Y - 0.02, 0.130),
    ] {
        backdrop.props.push(
            commands
                .spawn((
                    MenuProp,
                    Mesh3d(meshes.add(Cylinder::new(r, 0.008).mesh())),
                    MeshMaterial3d(brass.clone()),
                    Transform::from_translation(lamp_at(y)),
                    bevy::light::NotShadowCaster,
                ))
                .id(),
        );
    }

    // ---- 文字菜单 ----
    spawn_text(&mut commands, &assets, &server, &mut backdrop);
}

/// 文字层：标题 + 四个条目 + 规矩（横排，用户定的：先横排，后面再打磨）
fn spawn_text(
    commands: &mut Commands,
    assets: &MenuAssets,
    server: &AssetServer,
    backdrop: &mut MenuBackdrop,
) {
    let font: FontSource = assets.font.clone().into();
    // 暗角：四角压下去，眼睛才会落在灯上（也顺手把画面边缘的"没做完"盖住）
    backdrop.ui.push(
        commands
        .spawn((
            MenuUi,
            Node {
                position_type: PositionType::Absolute,
                left: px(0),
                top: px(0),
                width: percent(100.0),
                height: percent(100.0),
                ..default()
            },
            ImageNode::new(server.load("labels/vignette.png"))
                .with_mode(bevy::ui::widget::NodeImageMode::Stretch),
        ))
            .id(),
    );

    // 压暗层：壁画再好看，也不能跟字抢。整屏铺一条"左透明、右压黑"的渐变
    let scrim = server.load("labels/scrim.png");
    backdrop.ui.push(
        commands
            .spawn((
                MenuUi,
                Node {
                    position_type: PositionType::Absolute,
                    left: px(0),
                    top: px(0),
                    width: percent(100.0),
                    height: percent(100.0),
                    ..default()
                },
                ImageNode::new(scrim).with_mode(bevy::ui::widget::NodeImageMode::Stretch),
            ))
            .id(),
    );
    // 一块从左下角数起的竖排区域：标题在上，条目在下 —— 传统菜单的排法，
    // 但整体压在画面左下，给灯和桌面让出中间
    let root = commands
        .spawn((
            MenuUi,
            Node {
                position_type: PositionType::Absolute,
                // **纯粹的居中**：整宽一行，内容居中，落在画面下方
                left: percent(0.0),
                width: percent(100.0),
                bottom: percent(30.0),
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::Center,
                row_gap: px(6),
                ..default()
            },
        ))
        .with_children(|root| {
            root.spawn((
                Text::new("麻将"),
                TextFont {
                    font: font.clone(),
                    font_size: FontSize::Px(TITLE_PX),
                    ..default()
                },
                TextColor(TEXT),
                TextLayout::new(Justify::Left, LineBreak::WordBoundary),
            ));
            // 标题下面一道极细的铜线：菜单的"版口"
            root.spawn((
                Node {
                    width: px(150),
                    height: px(1),
                    margin: UiRect::vertical(px(10)),
                    ..default()
                },
                BackgroundColor(BRASS),
            ));
            for (label, dim) in [
                ("开始一将", false),
                ("设置", true),
                ("关于", true),
                ("退出", true),
            ] {
                root.spawn((
                    Text::new(label),
                    TextFont {
                        font: font.clone(),
                        font_size: FontSize::Px(ITEM_PX),
                        ..default()
                    },
                    TextColor(if dim { DIM } else { TEXT }),
                    TextLayout::new(Justify::Left, LineBreak::WordBoundary),
                ));
            }
            // 手调读数（左上角，小字）
            root.spawn((
                MenuHud,
                Visibility::Hidden,
                Node {
                    position_type: PositionType::Absolute,
                    left: px(0),
                    top: px(-210),
                    width: px(420),
                    ..default()
                },
                Text::new(""),
                TextFont {
                    font: font.clone(),
                    font_size: FontSize::Px(15.0),
                    ..default()
                },
                TextColor(Color::srgba(0.93, 0.90, 0.83, 0.55)),
            ));
            // 规矩：一行小字，选中的那颗是亮的
            root.spawn((
                Node {
                    margin: UiRect::top(px(18)),
                    ..default()
                },
                Text::new("山西　太原　榆次　长治"),
                TextFont {
                    font: font.clone(),
                    font_size: FontSize::Px(20.0),
                    ..default()
                },
                TextColor(DIM),
            ));
        })
        .id();
    backdrop.ui.push(root);
}

/// 象牙：字的主色（跟牌局同一套墨）
const TEXT: Color = Color::srgba(0.93, 0.90, 0.83, 0.96);
/// 没选中的条目
const DIM: Color = Color::srgba(0.93, 0.90, 0.83, 0.52);
/// 铜：分隔线
const BRASS: Color = Color::srgba(0.690, 0.541, 0.275, 0.8);

/// 离场：删掉景、删掉文字、撤掉景深，把镜头交回牌局。
pub fn exit(
    mut commands: Commands,
    mut backdrop: ResMut<MenuBackdrop>,
    rig: Res<crate::scene::CameraRig>,
    mut camera: Query<(Entity, &mut Transform), With<crate::scene::MainCamera>>,
    mut main_bloom: Query<&mut Bloom, With<crate::scene::MainCamera>>,
) {
    let props: Vec<Entity> = std::mem::take(&mut backdrop.props);
    let ui: Vec<Entity> = std::mem::take(&mut backdrop.ui);
    for e in props.into_iter().chain(ui) {
        commands.entity(e).despawn();
    }
    if let Ok(mut bloom) = main_bloom.single_mut() {
        bloom.intensity = 0.0;
    }
    if let Ok((entity, mut tf)) = camera.single_mut() {
        // 牌局不要景深（牌面的字必须清楚）
        commands.entity(entity).remove::<DepthOfField>();
        // **镜头要交回牌局机位**：菜单把它拉到平视了，不还回去的话开局是"盯着墙打球"。
        // `camera_control` 只在顶视过渡时写镜头，平时不写，所以这里得显式还原。
        *tf = crate::scene::camera_transform(rig.pitch_deg, rig.height, rig.back, rig.overhead);
    }
}

/// 菜单这一屏的"呼吸"：镜头极轻微地飘（幅度 3~4 mm），灯下的桌面也就不死。
///
/// 静态画面一眼假。这个幅度小到不会晕，但截图对比能看出来"这是活的"。
pub fn idle_sway(
    time: Res<Time>,
    mut camera: Query<&mut Transform, With<crate::scene::MainCamera>>,
    mut once: Local<bool>,
    tune: Res<MenuTune>,
) {
    if !*once {
        *once = true;
        bevy::log::info!("idle_sway 开始跑，当前镜头 {:?}", camera.single().map(|t| t.translation).ok());
    }
    let t = time.elapsed_secs();
    let offset = Vec3::new(
        (t * 0.21).sin() * 0.004,
        (t * 0.17).sin() * 0.003,
        (t * 0.13).cos() * 0.003,
    );
    if let Ok(mut tf) = camera.single_mut() {
        let want = tune.eye + offset;
        if tf.translation != want {
            tf.translation = want;
            // 目标也跟着挪一点，镜头才不"晃头"
            tf.look_at(tune.look + offset * 0.6, Vec3::Y);
        }
    }
}

/// 桌沿/名牌那些东西在主菜单里该收起来（还没开局）
pub fn sync_sideboard(
    state: Res<State<crate::AppState>>,
    mut boards: Query<&mut Visibility, With<crate::sideboard::SideBoard>>,
) {
    let want = if *state.get() == crate::AppState::Menu {
        Visibility::Hidden
    } else {
        Visibility::Inherited
    };
    for mut vis in &mut boards {
        if *vis != want {
            *vis = want;
        }
    }
}

/// 现场手调：焦距 / 光圈 / 弥散圆 / 辉光 / 机位，全部有按键，读数在左上角。
///
/// | 键 | 作用 |
/// |---|---|
/// | `[` `]` | 对焦距离 ∓ 2 cm |
/// | `-` `=` | 光圈 f 值 ÷/× 1.15 |
/// | `;` `'` | 弥散圆上限 ∓ 2 px |
/// | `,` `.` | 辉光强度 ∓ 0.02 |
/// | `W` `S` `A` `D` `Q` `E` | 机位（前后 / 左右 / 高低） |
/// | `I` `K` `J` `L` | 看向哪里（前后 / 左右） |
/// | `R` | 回到默认 | 
/// | `P` | 把当前值打印到日志 |
#[allow(clippy::too_many_arguments)]
pub fn tune_keys(
    keys: Res<ButtonInput<KeyCode>>,
    mut tune: ResMut<MenuTune>,
    mut hud_state: ResMut<TuneHud>,
    mut hud_vis: Query<&mut Visibility, With<MenuHud>>,
    mut camera: Query<&mut Transform, With<crate::scene::MainCamera>>,
    mut dof: Query<&mut DepthOfField, With<crate::scene::MainCamera>>,
    mut bloom: Query<&mut Bloom, With<crate::scene::MainCamera>>,
    mut hud: Query<&mut Text, With<MenuHud>>,
    mut dirty: Local<bool>,
) {
    let step = |keys: &ButtonInput<KeyCode>, lo: KeyCode, hi: KeyCode, amount: f32| {
        let mut d = 0.0;
        if keys.pressed(lo) {
            d -= amount;
        }
        if keys.pressed(hi) {
            d += amount;
        }
        d
    };
    let mut changed = false;
    let df = step(&keys, KeyCode::BracketLeft, KeyCode::BracketRight, 0.02);
    let dn = step(&keys, KeyCode::Minus, KeyCode::Equal, 1.0);
    let dc = step(&keys, KeyCode::Semicolon, KeyCode::Quote, 2.0);
    let db = step(&keys, KeyCode::Comma, KeyCode::Period, 0.02);
    if df != 0.0 {
        tune.focal = (tune.focal + df).clamp(0.05, 4.0);
        changed = true;
    }
    if dn != 0.0 {
        tune.fstop = (tune.fstop * if dn > 0.0 { 1.15 } else { 1.0 / 1.15 }).clamp(0.5, 22.0);
        changed = true;
    }
    if dc != 0.0 {
        tune.coc = (tune.coc + dc).clamp(2.0, 80.0);
        changed = true;
    }
    if db != 0.0 {
        tune.bloom = (tune.bloom + db).clamp(0.0, 2.0);
        changed = true;
    }
    // 机位
    let mv = 0.01;
    let dx = step(&keys, KeyCode::KeyA, KeyCode::KeyD, mv);
    let dz = step(&keys, KeyCode::KeyW, KeyCode::KeyS, mv);
    let dy = step(&keys, KeyCode::KeyQ, KeyCode::KeyE, mv);
    if dx != 0.0 || dy != 0.0 || dz != 0.0 {
        tune.eye += Vec3::new(dx, dy, dz);
        changed = true;
    }
    // 看向
    let dlx = step(&keys, KeyCode::KeyJ, KeyCode::KeyL, mv * 2.0);
    let dlz = step(&keys, KeyCode::KeyI, KeyCode::KeyK, mv * 2.0);
    if dlx != 0.0 || dlz != 0.0 {
        tune.look += Vec3::new(dlx, 0.0, dlz);
        changed = true;
    }
    if keys.just_pressed(KeyCode::KeyR) {
        *tune = MenuTune::default();
        changed = true;
    }
    if keys.just_pressed(KeyCode::KeyT) {
        hud_state.shown = !hud_state.shown;
        if let Ok(mut v) = hud_vis.single_mut() {
            *v = if hud_state.shown {
                Visibility::Inherited
            } else {
                Visibility::Hidden
            };
        }
        info!("手调读数：{}", if hud_state.shown { "显示" } else { "隐藏" });
    }
    if keys.just_pressed(KeyCode::KeyP) || (changed && *dirty) {
        info!(
            "菜单参数 eye={:?} look={:?} focal={:.3} fstop={:.2} coc={:.1} bloom={:.2}",
            tune.eye, tune.look, tune.focal, tune.fstop, tune.coc, tune.bloom
        );
    }
    *dirty = changed;
    if changed {
        if let Ok(mut tf) = camera.single_mut() {
            *tf = Transform::from_translation(tune.eye).looking_at(tune.look, Vec3::Y);
        }
        if let Ok(mut d) = dof.single_mut() {
            d.focal_distance = tune.focal;
            d.aperture_f_stops = tune.fstop;
            d.max_circle_of_confusion_diameter = tune.coc;
        }
        if let Ok(mut b) = bloom.single_mut() {
            b.intensity = tune.bloom;
        }
    }
    if hud_state.shown
        && let Ok(mut text) = hud.single_mut()
    {
        let want = format!(
            "对焦 {:.2}  f/{:.1}  圈 {:.0}  辉光 {:.2}\n\
             [ ]  对焦    − =  光圈    ; '  圈    , .  辉光\n\
             WASD/QE 机位    IJKL 看向    R 复位    P 打印    T 收起",
            tune.focal, tune.fstop, tune.coc, tune.bloom
        );
        if text.0 != want {
            text.0 = want;
        }
    }
}

/// `MJ3D_MENU_BACK=帧号`：进牌局若干帧之后自动回主菜单（验收用）。
pub fn auto_back(
    state: Res<State<crate::AppState>>,
    mut frames: Local<u32>,
    mut next: ResMut<NextState<crate::AppState>>,
) {
    if *state.get() != crate::AppState::Play {
        return;
    }
    *frames += 1;
    if tuning().menu_back == Some(*frames) {
        info!("自动回主菜单（第 {} 帧）", *frames);
        next.set(crate::AppState::Menu);
    }
}

/// `MJ3D_MENU_CLICK=start`：进菜单第 5 帧替玩家点「开始一将」。
///
/// 文字菜单的鼠标交互还没接（下一步），但验收要一条"从菜单真的进得去"的路。
pub fn scripted_click(
    mut frames: Local<u32>,
    mut next: ResMut<NextState<crate::AppState>>,
) {
    *frames += 1;
    if *frames != 5 {
        return;
    }
    if tuning().menu_click.as_deref() == Some("start") {
        info!("菜单：脚本点击「开始一将」");
        next.set(crate::AppState::Play);
    }
}

/// `MJ3D_MENU_CLICK` → 动作（交互接上以后用；现在只有测试在用）
#[allow(dead_code)]
pub fn scripted_action(name: &str) -> Option<MenuAction> {
    match name {
        "start" => Some(MenuAction::Start),
        "settings" => Some(MenuAction::Settings),
        "quit" => Some(MenuAction::Quit),
        other => other.strip_prefix("rule").and_then(|n| n.parse::<usize>().ok()).map(MenuAction::Rule),
    }
}

/// 菜单里能点的一个动作（交互还没接，先给脚本点击和测试用）
#[allow(dead_code)]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum MenuAction {
    Start,
    Settings,
    Quit,
    Rule(usize),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 四套规矩都有键和字() {
        assert_eq!(RULES.len(), 4);
        for (key, name) in RULES {
            assert!(!key.is_empty() && !name.is_empty());
            assert!(
                majiang_core::rules::Rules::preset(key).is_some(),
                "{key} 不是合法的预设键"
            );
        }
    }

    #[test]
    fn 默认选第一套() {
        let c = MenuChoice::default();
        assert_eq!(c.rule, 0);
        assert_eq!(c.rule_key(), "shanxi");
        assert_eq!(c.page, 0);
    }

    #[test]
    fn 脚本点击认得这些名字() {
        assert_eq!(scripted_action("start"), Some(MenuAction::Start));
        assert_eq!(scripted_action("rule3"), Some(MenuAction::Rule(3)));
        assert_eq!(scripted_action("nope"), None);
    }
}
