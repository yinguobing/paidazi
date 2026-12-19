//! 从 `scene.rs` 拆出来的部分（`use super::*` 拿类型和常量）。

use super::*;

pub(crate) fn spawn_cameras(
    commands: &mut Commands,
    rig: &CameraRig,
    aspect: f32,
    env: EnvMaps,
    boot_cam: Option<&BootCamera>,
) {
    // 相机：眼高 1200 mm（桌面在 720 mm，所以比桌面高 480 mm）、
    // 距近边 380 mm、FOV 58°（PLAN §3）。
    //
    // 俯角：PLAN 写的是 18°（抬头看三家那一端）。实机摆下来会发现 18° 时
    // 自己的手牌和近侧牌墙都在画面下沿之外 —— 这正是 PLAN §3 警告的那个坑。
    // 默认给 35°（坐下低头看牌），M6 用鼠标/按键在 18°~50° 之间调。
    // 视角只在这一处定义（camera_transform），启动与运行时调整共用
    // 开机第一帧：要进主菜单就先站在菜单机位（不然会闪一帧打牌场景再跳过去），
    // 自动开局（`MJ3D_AUTOSTART`，验收脚本用）才用牌局的坐姿机位。
    // 不开自动开局时，出生就在主菜单机位（`scene::BootCamera` 由 `lib.rs` 在 App
    // 构建时放进世界 —— **不能**在 Startup 里用 Commands 塞，那样建相机时读不到）；
    // 拿不到就退回牌局坐姿
    let initial_transform = match boot_cam {
        Some(boot) if !crate::tuning::tuning().autostart => boot.0,
        _ => camera_transform(rig.pitch_deg, rig.height, rig.back, rig.overhead),
    };
    // PLAN 的 58° 按**水平**视野理解；Bevy 的 fov 是垂直的，按**设计基准 16:9** 换算。
    //
    // 这里**故意不看实际窗口比例**：竖直方向取景（桌面在画面里的上下位置、手牌层
    // 跟桌沿的贴合、远处墙根露不露）全是按 16:9 调好的。改成按实际比例换算过一版，
    // 4:3 时竖直视野从 34.6° 变成 45°，墙根和木框都冒出来、手牌看着浮空
    // （用户 2026-11-21 一眼看出）。窗口更窄时只该**横向裁**，不该改竖直取景。
    let hfov = env_f32("MJ3D_HFOV", 58.0).to_radians();
    let design_aspect = 16.0 / 9.0;
    let _ = aspect;
    let vfov = 2.0 * (hfov / 2.0).tan().atan2(design_aspect);

    // 诊断开关：逐项关掉相机上的特效，用来二分"谁把影子吃掉了"
    let mut camera_entity = commands.spawn((
        Camera3d::default(),
        Projection::Perspective(PerspectiveProjection {
            fov: vfov,
            ..default()
        }),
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
    // egui 的"主上下文"（三步引导 / 改名字）必须挂在画窗口的主相机上（0.16.2）。
    // OHOS 没有 bevy_egui，也不需要它。
    #[cfg(not(target_env = "ohos"))]
    camera_entity.insert(bevy_egui::PrimaryEguiContext);
    // OHOS lite: drop the IBL env map entirely (saves shader work); menu
    // lighting is darker without it, see host defaults.
    if std::env::var("MJ3D_NO_IBL").is_err() {
        // 环境光贴图：房间的真实光照信息（漫反射 + 柔和镜面），
        // 让牌面、木框、台呢之间开始"互相照亮"，而不是靠一盏聚光烘出来
        camera_entity.insert(EnvironmentMapLight {
            diffuse_map: env.diffuse,
            specular_map: env.specular,
            intensity: env_f32("MJ3D_IBL", 220.0),
            ..default()
        });
    }
    // AcesFitted 会把正对灯光的牌面顶到纯白；TonyMcMapface 的高光过渡柔和得多
    if std::env::var("MJ3D_NO_TONEMAP").is_ok() {
        camera_entity.insert(Tonemapping::None);
    } else {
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
    if std::env::var("MJ3D_NO_FXAA").is_err() {
        camera_entity.insert(bevy::anti_alias::fxaa::Fxaa::default());
    }
    // 电影镜头模式（`MJ3D_CINE=1`）：HDR + 景深 + 运动模糊，三样一起开。
    //
    // 为什么要绑在一起：
    //   - 没有运动模糊，60fps 横移是一顿一顿的（观众第一反应是"掉帧"）；
    //   - 没有景深，远近一样清楚，一眼就是"游戏录像"而不是"镜头"；
    //   - HDR 是景深那条后处理链路的输入。
    //
    // **必须配 `MJ3D_HAND_LAYER=0`**：手牌层是贴在屏幕下方的一块拟真 UI，
    // 自由镜头飞起来它挡在最前面；而且主相机带 HDR 时手牌层会画两遍（见上）。
    //
    // 对焦距离由 `cine::drive_cine` 每帧写（跟着看点走），这里只给起点和光圈。
    if super::mesh::env_bool("MJ3D_CINE", false) {
        camera_entity.insert((
            bevy::camera::Hdr,
            bevy::post_process::dof::DepthOfField {
                mode: bevy::post_process::dof::DepthOfFieldMode::Bokeh,
                focal_distance: 0.6,
                aperture_f_stops: env_f32("MJ3D_DOF_STOP", 5.6),
                max_circle_of_confusion_diameter: 40.0,
                max_depth: 24.0,
                ..default()
            },
            bevy::post_process::motion_blur::MotionBlur {
                // Bevy 的 `shutter_angle` 是**归一化**的：1.0 = 360°。文档里写得很清楚，
                // 60fps 想接近胶片的 180° 快门，等效值是 60/24 × 0.5 = **1.25**；
                // 大于 1 就是"非物理"的拖尾（拖得比实际位移还长）。
                //
                // 这里原来是 3.0 —— 那是 6 倍于 180° 快门，等于每帧拖出去六个帧长。
                // 慢速推轨看不出来，一旦镜头快起来（绕桌、跟拍掉牌）就是一片糊。
                // 定回 1.25，跟文档给的胶片等效值对齐；`MJ3D_MBLUR` 可以现场改。
                shutter_angle: env_f32("MJ3D_MBLUR", 1.25),
                samples: 2,
            },
        ));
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
    env: &super::EnvMaps,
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
    if std::env::var("MJ3D_NO_IBL").is_err() {
        // 跟主相机同一份 IBL：手牌的清漆/塑料感全靠它（没有环境反射，
        // 受光的牌面也只是一块均匀的哑光板）
        commands.entity(hand_camera).insert(EnvironmentMapLight {
            diffuse_map: env.diffuse.clone(),
            specular_map: env.specular.clone(),
            intensity: env_f32("MJ3D_HAND_IBL", 260.0),
            ..default()
        });
    }
    bevy::log::info!("建手牌层相机 {hand_camera:?}");
    commands.insert_resource(HandCameraEntity(hand_camera));
}

/// 进牌局：建手牌层相机（主菜单里它是没有的，见 `spawn_hand_camera` 的说明）
pub fn enter_play_camera(
    mut commands: Commands,
    windows: Query<&Window, With<PrimaryWindow>>,
    env: Res<super::EnvMaps>,
) {
    spawn_hand_camera(&mut commands, &windows, &env);
}

/// 离牌局：删手牌层相机
pub fn leave_play_camera(
    mut commands: Commands,
    cam: Res<HandCameraEntity>,
    mut came: ResMut<crate::session::CameFromPlay>,
    table: Option<Res<crate::play::Table>>,
) {
    // 退出写盘：这一局的牌谱 + 系列赛的账。关掉程序再开，主菜单会显示「继续对局」。
    bevy::log::info!(
        "离场：有 Table = {}，日志 {} 条，阶段 {:?}",
        table.is_some(),
        table.as_deref().map(|t| t.game.log.len()).unwrap_or(0),
        table.as_deref().map(|t| t.game.phase),
    );
    crate::session::save_session(table.as_deref());
    despawn_hand_camera(&mut commands, cam.0);
    // 记一笔"刚从牌局出来"：主菜单据此把**反向过渡**演一遍（从坐姿退出来）
    came.0 = true;
}

/// 删掉手牌层相机（离场时）
pub fn despawn_hand_camera(commands: &mut Commands, cam: Entity) {
    if cam != Entity::PLACEHOLDER {
        commands.entity(cam).despawn();
    }
    commands.insert_resource(HandCameraEntity(Entity::PLACEHOLDER));
}

/// 手牌层视口尺寸（米）：**永远等比**，牌不会被拉成椭圆。
///
/// 以前用的是 `ScalingMode::Fixed { width, height }` —— 它把这片世界尺寸硬拉满整个
/// 窗口，窗口一改宽高比，图案（比如 1 筒的圆）就跟着变成椭圆。改成按比例算：
/// 宽度先满足手牌行，不够高再按高度下限补。
pub(crate) fn hand_view(aspect: f32) -> (f32, f32) {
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

/// 顶视的相机变换：正上方、垂直向下、**桌上沿朝屏幕外**（`up = -Z`）。
///
/// 垂直向下时不能用 `up = Y`（和视线平行，`looking_at` 会退化）。
pub fn peek_transform() -> Transform {
    Transform::from_xyz(0.0, PEEK_EYE, 0.0).looking_at(Vec3::new(0.0, 0.0, 0.001), Vec3::NEG_Z)
}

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
