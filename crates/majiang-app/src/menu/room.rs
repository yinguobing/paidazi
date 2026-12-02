//! 从 `menu.rs` 拆出来的部分（`use super::*` 拿类型和常量）。

use super::*;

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
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals)
    .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uvs)
    .with_inserted_indices(Indices::U32(indices))
}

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
    mut nav: ResMut<MenuNav>,
    mut leave: ResMut<MenuLeave>,
    mut enter_anim: ResMut<MenuEnter>,
    rig: Res<crate::scene::CameraRig>,
    mut came: ResMut<crate::session::CameFromPlay>,
    session: Option<Res<crate::play::Table>>,
    saved: Option<Res<crate::session::PendingResume>>,
) {
    let Some(assets) = assets else {
        return;
    };
    let Ok((cam, mut tf)) = camera.single_mut() else {
        bevy::log::warn!("菜单：找不到主相机");
        return;
    };
    nav.history.clear();
    // **不重置 `focus` / `page`**：Esc 回牌局、再 Esc 开菜单，光标应该还在原来那一项
    // （用户 2026-11-19 定："下次开菜单光标还停在「设置」上，不用每次从第一条按"）。
    // 但把光标记忆清掉：进菜单的第一帧不让"悬停"抢焦点（见 `menu_input`）。
    nav.last_cursor = None;
    leave.active = false;
    leave.t = 0.0;

    // 从牌局回来：**反向过渡** —— 镜头先停在坐姿，再退到菜单机位，文字同时淡入
    let came_from_play = came.0;
    came.0 = false;
    bevy::log::info!("主菜单：光标在第 {} 项（页 {}）", nav.focus, nav.page);
    bevy::log::info!(
        "主菜单：从牌局回来 = {came_from_play}，内存里有局 = {}（{}），磁盘上有存档 = {}",
        session.is_some(),
        session
            .as_ref()
            .map(|t| format!("第 {} 局", t.series.round_no + 1))
            .unwrap_or_default(),
        // 这一条以前只在日志里看 `session`，于是"关掉程序再进"时写着"没有局"，
        // 主菜单却显示「继续对局」—— 两个判据不一致，正是这次的 bug
        saved.as_ref().is_some_and(|p| p.0.is_some()),
    );
    if came_from_play {
        *tf = crate::scene::camera_transform(rig.pitch_deg, rig.height, rig.back, rig.overhead);
        nav.fade = 0.0;
        enter_anim.active = true;
        enter_anim.t = 0.0;
    } else {
        nav.fade = 1.0;
        enter_anim.active = false;
    }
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
        // 主相机在这一屏才带 HDR + 辉光（牌局里它们会跟手牌层相机打架）
        commands.entity(cam).insert((
            bevy::camera::Hdr,
            Bloom {
                intensity: tune.bloom,
                ..Bloom::NATURAL
            },
        ));
        if let Ok(mut bloom) = main_bloom.single_mut() {
            bloom.intensity = tune.bloom;
        } else {
            // 主相机上本来就有 `Bloom`（预热阶段挂的）：把强度改成这一屏要的值。
            // 没有的话上面那句 `insert` 已经补上了 —— 2026-12-02 盘点：
            // 这条注释原来写"没开 MJ3D_BLOOM 就现场加"，那个变量早就不存在了。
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
    // （原来还有一面 z=-1.55 的"后墙"。机位翻到 +z 以后，它正好夹在镜头和壁画之间，
    //   是多余的，删掉。）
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
                // 9 × 5.4 m：比例 1.67，跟源图的 1.27 差得少 —— 竖着裁掉的少，
                // 人物就不会被放大成特写（比例还是 1:1，不拉伸）
                Mesh3d(meshes.add(Plane3d::default().mesh().size(9.0, 5.4))),
                MeshMaterial3d(mural_wall),
                // 面朝 +z（朝着坐在 +z 这侧的玩家）
                Transform::from_xyz(0.0, WALL_H / 2.0 - 1.4, WALL_FRONT_Z)
                    .with_rotation(Quat::from_rotation_x(std::f32::consts::FRAC_PI_2)),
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
    // 壁画墙两侧的墙角各一根压条：木饰面和壁画直接对撞，那条线像"画被切断"
    for side in [WALL_LEFT_X, -WALL_LEFT_X] {
        backdrop.props.push(
            commands
                .spawn((
                    MenuProp,
                    Mesh3d(meshes.add(Cuboid::new(0.05, WALL_H, 0.05))),
                    MeshMaterial3d(corner_mat.clone()),
                    Transform::from_xyz(side, WALL_H / 2.0 - 1.4, WALL_FRONT_Z),
                ))
                .id(),
        );
    }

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
    // 老式编织线：近黑的褐，粗糙，不吃高光
    let cord_mat = materials.add(StandardMaterial {
        base_color: Color::srgb(0.10, 0.082, 0.068),
        perceptual_roughness: 0.95,
        ..default()
    });
    // 吊灯挂点：灯绳顶端。整盏灯（罩、灯泡、罩内点光、铜箍、灯头、灯绳）都是它的子实体 ——
    // 鼠标蹭过灯罩时按这个点摆一下（`menu::sway_lamp`），灯是"从房顶吊下来的"，
    // 不是几块各自飘着的零件（用户 2026-11-20：划过要像被碰了一下）。
    let pivot_y = LAMP_LIGHT_Y + 0.11 + 2.2;
    let pivot = commands
        .spawn((
            MenuProp,
            crate::menu::LampPivot,
            Transform::from_xyz(lamp_dx, pivot_y, lamp_dz),
            // **父实体也要有 Visibility**：子实体（网格、灯）都带 Visibility，
            // 父实体没有的话 Bevy 每帧刷 B0004（"parent without Visibility"）。
            // 挂点时漏了这一条，日志里就一直报错（用户 2026-11-20 看到的）。
            Visibility::default(),
        ))
        .id();
    backdrop.props.push(pivot);
    // 子实体用**相对挂点**的坐标（挂点的 xz 已经带上了构图平移）
    let local = |y: f32| Vec3::new(0.0, y - pivot_y, 0.0);

    commands.entity(pivot).with_children(|lamp| {
        // 罩身（`LampShade`：鼠标命中判定拿它当球心）
        lamp.spawn((
            crate::menu::LampShade,
            Mesh3d(meshes.add(frustum(0.072, 0.128, shade_h, 48))),
            MeshMaterial3d(paper_outer),
            Transform::from_translation(local(LAMP_LIGHT_Y - 0.02 + shade_h / 2.0)),
            // 罩子不投影：聚光灯就在罩口里，罩子投影会在桌上扣一个黑圈
            bevy::light::NotShadowCaster,
        ));
        // 上口收口：纸罩顶上一块圆片（比上口径略大一点，像折边）
        lamp.spawn((
            Mesh3d(meshes.add(Circle::new(0.074).mesh())),
            MeshMaterial3d(paper_cap),
            Transform::from_translation(local(LAMP_LIGHT_Y - 0.02 + shade_h))
                .with_rotation(Quat::from_rotation_x(-std::f32::consts::FRAC_PI_2)),
            bevy::light::NotShadowCaster,
        ));
        // 灯泡：罩口里露出来的那一小颗
        lamp.spawn((
            Mesh3d(meshes.add(Sphere::new(0.026).mesh())),
            MeshMaterial3d(bulb_mat),
            Transform::from_translation(local(LAMP_LIGHT_Y + 0.03)),
            bevy::light::NotShadowCaster,
        ));
        // **罩子里那盏灯**：它才是"照亮周围"的那一个（纸罩的亮靠材质自发光，
        // 自发光不照明，见上面那段注释）。不投影 —— 罩子自己就在它上面。
        // 挂在吊灯底下，灯一晃光跟着晃，桌面上那块亮区也就跟着動。
        let point_base = 1800.0 * lamp_gain;
        lamp.spawn((
            crate::menu::MenuLampLight { base: point_base },
            PointLight {
                color: Color::srgb(1.0, 0.84, 0.60),
                intensity: point_base,
                range: 6.0,
                shadow_maps_enabled: false,
                ..default()
            },
            Transform::from_translation(local(LAMP_LIGHT_Y + 0.03)),
        ));
        // **吊灯照下来的那束光**：这是"能看清的是灯和它照亮的那块桌面"里缺的另一半。
        // 以前菜单里只有罩内那盏点光（照亮墙和吊线），桌面落在画面最下方、几乎是黑的 ——
        // 用户 2026-11-20："底部桌子还是要的"。挂成兜灯的子实体：灯一晃，桌面上的光池跟着挪。
        let spot_base = envf("MJ3D_MENU_LAMP_I", 220_000.0);
        lamp.spawn((
            crate::menu::MenuLampLight { base: spot_base },
            SpotLight {
                color: Color::srgb(1.0, 0.79, 0.55),
                intensity: spot_base,
                range: 3.2,
                // 光锥比牌局那套**收窄**：牌局要罩满整张桌子，而菜单要的是
                // "灯照出的那一块"，边缘得暗下去（用户 2026-11-20："底部桌子还是要的"）
                inner_angle: envf("MJ3D_MENU_LAMP_IN", 0.30),
                outer_angle: envf("MJ3D_MENU_LAMP_OUT", 0.62),
                // 菜单这一屏不需要第二套阴影（灯罩本身就不投影）
                shadow_maps_enabled: false,
                ..default()
            },
            Transform::from_translation(local(LAMP_LIGHT_Y + 0.01))
                .with_rotation(Quat::from_rotation_x(-std::f32::consts::FRAC_PI_2)),
        ));
        // 吊线：从罩顶一直吊到画面上方（顶端就是挂点）
        lamp.spawn((
            Mesh3d(meshes.add(Cylinder::new(0.0032, 2.2).mesh())),
            MeshMaterial3d(cord_mat.clone()),
            Transform::from_translation(local(LAMP_LIGHT_Y + 0.11 + 1.1)),
            bevy::light::NotShadowCaster,
        ));
        // 吊线跟罩顶之间那段**灯头**（黄铜的，灯罩就卡在它上面）
        lamp.spawn((
            Mesh3d(meshes.add(Cylinder::new(0.0105, 0.035).mesh())),
            MeshMaterial3d(brass.clone()),
            Transform::from_translation(local(LAMP_LIGHT_Y + 0.128)),
            bevy::light::NotShadowCaster,
        ));
        // 上下两道铜箍：近看时是"这盏灯有做工"的唯一暗示
        for (y, r) in [
            (LAMP_LIGHT_Y - 0.02 + shade_h, 0.074),
            (LAMP_LIGHT_Y - 0.02, 0.130),
        ] {
            lamp.spawn((
                Mesh3d(meshes.add(Cylinder::new(r, 0.008).mesh())),
                MeshMaterial3d(brass.clone()),
                Transform::from_translation(local(y)),
                bevy::light::NotShadowCaster,
            ));
        }
    });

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
                crate::menu::MenuOverlay,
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
                crate::menu::MenuOverlay,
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
    // 居中的文字块：整宽一列，内容居中，落在画面下方
    let root = commands
        .spawn((
            MenuUi,
            MenuRootBox,
            // 整屏一列，高度由内容决定，**靠 `top`/`bottom` 切换锚点**：
            // 首页底对齐（压在桌面亮区上），二级页顶端对齐（条目往下长）。
            //
            // 别用 `padding: percent(..)` 做垂直定位：Bevy 的百分比内边距按
            // 包含块的**宽度**算（CSS 同此），在 16:9 的窗口里会凭空多出 600 多像素 ——
            // 2026-11-20 试过，整个块被顶到画面上半截。
            Node {
                position_type: PositionType::Absolute,
                left: percent(0.0),
                bottom: percent(26.0),
                width: percent(100.0),
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::Center,
                row_gap: px(6),
                ..default()
            },
        ))
        .id();
    backdrop.ui.push(root);

    // 标题 + 铜线（三页共用，不参与换页）
    commands.entity(root).with_children(|root| {
        root.spawn((
            MenuTitle,
            Text::new("牌搭子"),
            TextFont {
                font: font.clone(),
                font_size: FontSize::Px(TITLE_PX),
                ..default()
            },
            TextColor(TEXT),
            TextLayout::new(Justify::Left, LineBreak::WordBoundary),
        ));
        // 标题下面那道铜线。**必须带 `MenuDeco`**：文字是按 `nav.fade` 淡的，
        // 这道线以前什么都不带，于是字没了它还在（用户 2026-11-22 报的）。
        root.spawn((
            MenuDeco(1.0),
            Node {
                width: px(150),
                height: px(1),
                margin: UiRect::vertical(px(10)),
                ..default()
            },
            BackgroundColor(BRASS),
        ));
    });

    // 每一页一个子容器；条目都带 `MenuItem{page}`，换页只切显隐
    for page in 0..crate::menu::PAGE_COUNT {
        let list = commands
            .spawn((
                MenuPageRoot(page),
                // 换页用 `Display::None`：`Visibility::Hidden` 仍然占布局，
                // 三个页的条目会互相顶，整块字就跑到画面顶上去了
                Node {
                    flex_direction: FlexDirection::Column,
                    align_items: AlignItems::Center,
                    row_gap: px(4),
                    display: if page == 0 {
                        Display::Flex
                    } else {
                        Display::None
                    },
                    ..default()
                },
            ))
            .id();
        // 挂在 root 底下 **就够** 了：`despawn()` 是连子实体一起删的，
        // 这里再把 `list` 记进 `backdrop.ui`，离场时就会先随 root 删掉一次、
        // 再按记录删一次 —— 后 4 条命令轰在同一次 apply 里，就是那 4 条
        // `Entity despawned` 警告（2026-11-19 查实）。四页正好四条。
        commands.entity(root).add_child(list);
        // 这一页的条目。**一行一个容器**（整行都是按钮）+ 行内若干块：
        //
        // - 首页/关于/规矩：容器里只有一块居中文字，跟以前一样；
        // - 设置页：`›`（焦点标记）| 项目名 | 刻度条 | 当前值 —— 一项一行，
        //   值不再占用一整行（以前"- 牌声 100%"/"+ 牌声 100%"两行一项，十行像调试列表）。
        //
        // **整行都是按钮**：只有文字当命中区的话，光标从一项移到下一项时会经过空白、
        // 悬停状态中途丢掉（用户实测）；**行与行之间不留缝**，留缝光标落进去就"空"。
        commands.entity(list).with_children(|list_cmd| {
            for (idx, (label, act)) in page_items(page).into_iter().enumerate() {
                // 作者页：返回之前插一张微信二维码卡片
                if page == 5 && idx + 1 == page_items(5).len() {
                    list_cmd.spawn((
                        Node {
                            width: px(190.0),
                            height: px(243.0),
                            margin: UiRect::bottom(px(12)),
                            ..default()
                        },
                        ImageNode::new(server.load("labels/wechat.png"))
                            .with_mode(bevy::ui::widget::NodeImageMode::Stretch),
                    ));
                }
                let idx = idx as u8;
                let small = TextFont {
                    font: font.clone(),
                    font_size: FontSize::Px(22.0),
                    ..default()
                };
                list_cmd
                    .spawn((
                        MenuItem {
                            act,
                            page,
                            row: idx,
                            label,
                        },
                        Node {
                            width: px(match page {
                                _ if crate::menu::is_settings_page(page) => 600,
                                3 => 760,
                                _ => 420,
                            }),
                            height: px(if page == 0 { 46 } else { 32 }),
                            justify_content: JustifyContent::Center,
                            align_items: AlignItems::Center,
                            column_gap: px(12),
                            ..default()
                        },
                    ))
                    .with_children(|row| {
                        // 没有"值"的行（分组入口 / 恢复默认 / 返回）：只放一块居中文字。
                        // 三栏版式给它们留了空的条和空的右栏，字就偏左、右边一大片空
                        // （用户 2026-11-27："去掉数字后，项目要居中，现在不好看"）。
                        let plain =
                            matches!(act, MenuAct::Page(_) | MenuAct::ResetAll | MenuAct::Back);
                        if crate::menu::is_settings_page(page) && plain {
                            row.spawn((
                                MenuRowPart {
                                    page,
                                    row: idx,
                                    kind: RowPart::Label,
                                },
                                Text::new(label),
                                small.clone(),
                                TextColor(DIM),
                                TextLayout::new(Justify::Center, LineBreak::WordBoundary),
                            ));
                        } else if crate::menu::is_settings_page(page) {
                            // 焦点标记：固定宽度，免得选中时整行文字左右跳
                            row.spawn((
                                MenuRowPart {
                                    page,
                                    row: idx,
                                    kind: RowPart::Caret,
                                },
                                Text::new(""),
                                small.clone(),
                                TextColor(DIM),
                                Node {
                                    width: px(18),
                                    ..default()
                                },
                            ));
                            row.spawn((
                                MenuRowPart {
                                    page,
                                    row: idx,
                                    kind: RowPart::Label,
                                },
                                Text::new(label),
                                small.clone(),
                                TextColor(DIM),
                                TextLayout::new(Justify::Left, LineBreak::WordBoundary),
                                Node {
                                    // 六个字的行也要放得下（"恢复默认设置"），
                                    // 否则会折成两行、把整页撑歪
                                    width: px(150),
                                    ..default()
                                },
                            ));
                            // 刻度条：底槽 + 填充。没有条的行（听牌提示/规矩/返回）槽透明、填充 0
                            row.spawn((
                                MenuTrack { page, row: idx },
                                Node {
                                    width: px(190),
                                    height: px(6),
                                    ..default()
                                },
                                BackgroundColor(BRASS.with_alpha(0.0)),
                            ))
                            .with_children(|track| {
                                track.spawn((
                                    MenuFill { page, row: idx },
                                    Node {
                                        width: percent(0.0),
                                        height: percent(100.0),
                                        ..default()
                                    },
                                    BackgroundColor(BRASS),
                                ));
                                // 100% 刻度线：音量上限是 150%，没这根线 100% 看着像"没满"
                                track.spawn((
                                    MenuDeco(0.55),
                                    Node {
                                        position_type: PositionType::Absolute,
                                        left: percent(66.67),
                                        width: px(1),
                                        height: percent(100.0),
                                        ..default()
                                    },
                                    BackgroundColor(BRASS.with_alpha(0.55)),
                                ));
                            });
                            // 右栏 = **固定 130 px 的一个盒子**：里面先放图标（只有
                            // 「电脑难度」那一行显示）再放读数。
                            //
                            // 为什么要有这个盒子：整行是 `justify_content: Center` 的，
                            // 行内容一变宽，**整行就跟着左移** —— 难度行多出一个图标，
                            // 「电脑难度」这四个字就比别的行左了 22 px（用户 2026-11-23 报的）。
                            // 把图标塞进这个定宽盒子里，行内容的宽度对所有行都一样了。
                            row.spawn(Node {
                                width: px(130),
                                height: percent(100.0),
                                align_items: AlignItems::Center,
                                column_gap: px(6),
                                ..default()
                            })
                            .with_children(|value| {
                                value.spawn((
                                    MenuRowIcon { page, row: idx },
                                    ImageNode::new(assets.difficulty[1].clone()),
                                    Node {
                                        width: px(26),
                                        height: px(26),
                                        display: Display::None,
                                        ..default()
                                    },
                                ));
                                value.spawn((
                                    MenuRowPart {
                                        page,
                                        row: idx,
                                        kind: RowPart::Value,
                                    },
                                    Text::new(""),
                                    small.clone(),
                                    TextColor(DIM),
                                    TextLayout::new(Justify::Left, LineBreak::WordBoundary),
                                    Node {
                                        flex_grow: 1.0,
                                        ..default()
                                    },
                                ));
                            });
                        } else {
                            row.spawn((
                                MenuRowPart {
                                    page,
                                    row: idx,
                                    kind: RowPart::Label,
                                },
                                Text::new(label),
                                TextFont {
                                    font: font.clone(),
                                    font_size: FontSize::Px(if page == 0 { ITEM_PX } else { 22.0 }),
                                    ..default()
                                },
                                TextColor(DIM),
                                TextLayout::new(Justify::Center, LineBreak::WordBoundary),
                            ));
                        }
                    });
            }
        });
    }

    // 页脚：操作提示（跟着页变，见 `sync_menu`）。放最底下，压得很淡 —— 常驻可见
    // 但不该抢镜；新手第一眼找不到键位时它是唯一能救命的地方。
    let footer = commands
        .spawn((
            MenuUi,
            MenuFooter,
            Node {
                position_type: PositionType::Absolute,
                left: percent(0.0),
                bottom: percent(3.0),
                width: percent(100.0),
                justify_content: JustifyContent::Center,
                ..default()
            },
            Text::new(""),
            TextFont {
                font: font.clone(),
                font_size: FontSize::Px(15.0),
                ..default()
            },
            TextColor(Color::srgba(0.93, 0.90, 0.83, 0.34)),
            TextLayout::new(Justify::Center, LineBreak::WordBoundary),
        ))
        .id();
    backdrop.ui.push(footer);

    // 右下角版本号：小、暗，只在首页显示（跟页脚一起随 `nav.fade` 淡出）。
    // 玩到一半想报 bug，抬眼就知道是哪个版本（用户 2026-11-20 要的）。
    backdrop.ui.push(
        commands
            .spawn((
                MenuUi,
                crate::menu::MenuVersion,
                Node {
                    position_type: PositionType::Absolute,
                    right: px(22),
                    bottom: px(16),
                    ..default()
                },
                Text::new(crate::menu::version_label()),
                TextFont {
                    font: font.clone(),
                    font_size: FontSize::Px(13.0),
                    ..default()
                },
                TextColor(Color::srgba(0.93, 0.90, 0.83, 0.30)),
            ))
            .id(),
    );

    // 手调读数（默认隐藏）
    let hud = commands
        .spawn((
            MenuUi,
            MenuHud,
            Visibility::Hidden,
            Node {
                position_type: PositionType::Absolute,
                left: px(16),
                top: px(12),
                width: px(460),
                ..default()
            },
            Text::new(""),
            TextFont {
                font,
                font_size: FontSize::Px(15.0),
                ..default()
            },
            TextColor(Color::srgba(0.93, 0.90, 0.83, 0.55)),
        ))
        .id();
    backdrop.ui.push(hud);
}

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
        // 牌局不要辉光和景深（牌面的字必须清楚）。这两个值在离场那 0.9 s 里已经
        // 被 `fade_menu_post` 淡到 0 了，所以这里摘掉组件是"无感"的 ——
        // 直接摘会让最后那一帧从虚变实、从亮变暗，正好落在"镜头停住"上。
        // **`Hdr` 必须一起摘掉**：主相机带着 HDR 的时候，手牌层相机（order 1，
        // 往同一个窗口叠加）会把牌画两遍 —— 每张牌旁边多出半张，手牌一动画就是
        // 一串残影（用户 2026-11-20 报的"所有手牌动画都会留残影"）。
        // 这条以前写过，2026-11-20 查"镜头停住闪一下"时被我临时去掉忘了还回来。
        commands
            .entity(entity)
            .remove::<DepthOfField>()
            .remove::<Bloom>()
            .remove::<bevy::camera::Hdr>();
        // **镜头要交回牌局机位**：菜单把它拉到平视了，不还回去的话开局是"盯着墙打球"。
        // `camera_control` 只在顶视过渡时写镜头，平时不写，所以这里得显式还原。
        *tf = crate::scene::camera_transform(rig.pitch_deg, rig.height, rig.back, rig.overhead);
    }
}
