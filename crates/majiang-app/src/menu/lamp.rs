//! 吊灯的手感：**鼠标划过时，它像被人碰了一下那样晃**（用户 2026-11-20 提的）。
//!
//! 做法是真的当单摆算，不是播一段动画：
//!
//! - 挂点在灯绳顶端（`LampPivot`），整盏灯都是它的子实体 —— 一晃，罩子、灯泡、
//!   罩内那盏点光、铜箍、灯绳一起动，桌面那块亮区也跟着挪；
//! - 状态是**摆锤在世界 XZ 平面上的位移**（`u`）和速度（`v`），弹簧-阻尼：
//!   `v += (-k·u - c·v)·dt`，`u += v·dt`；
//! - 鼠标在灯上扫过时，按**这一帧的移动方向**给 `v` 一个冲量：往右扫 → 摆锤往右，
//!   往下扫 → 往镜头这边。冲量只跟"手划过的速度"有关，所以快扫晃得大、慢移几乎不晃；
//! - 画出来是绕"垂直于摆动方向"的那根水平轴转 `|u|/L`。
//!
//! 为什么不用动画片段：动画片段没法响应"鼠标往哪个方向划"，而且打断/续播要另写一套状态。
//! 一个欠阻尼振子天然就有"碰一下、晃几下、停住"的手感，参数还都是物理量（周期、衰减）。

use bevy::prelude::*;
use bevy::window::PrimaryWindow;

/// 吊灯的挂点（灯绳顶端）：鼠标碰的是它下面那盏灯，晃是绕它转。
#[derive(Component)]
pub struct LampPivot;

/// 菜单这盏灯自己的光（罩内点光 + 朝下的聚光）。
///
/// 存着基准强度：进出菜单时按镜头推移的进度淡入/淡出 —— 直接 `despawn` 会"啪"地
/// 关掉，桌面亮度闪一下（用户 2026-11-20："聚光在镜头结束移动对准桌面时会瞬间熄灭"）。
#[derive(Component)]
pub struct MenuLampLight {
    pub base: f32,
}

/// 菜单那两套"会整体改变画面观感"的东西各自现在该有多强（0..1）：
/// `overlay` = 暗角 + 压暗层，`post` = 辉光 + 景深。
///
/// **必须记住上一帧的值**：离场演完（`leave.active` 变 false）到状态切进 Play 之间还有
/// 一帧 —— 那一帧如果按"不在离场、不在返场"直接推回 1.0，叠加层会整屏盖一下、
/// 景深会虚一下，正好落在用户盯着的"镜头停住"那一瞬（这就是"还是会闪"的真凶）。
#[derive(Resource)]
pub struct MenuFadeLevels {
    pub overlay: f32,
    pub post: f32,
}

impl Default for MenuFadeLevels {
    fn default() -> Self {
        Self {
            overlay: 1.0,
            post: 1.0,
        }
    }
}

/// 菜单这盏灯当前该有多亮（0..1）。**记住上一帧的值**，不能每帧从 `leave/enter`
/// 重新推 —— 离场演完（`leave.active` 变 false）到状态切进 Play 之间还有一帧，
/// 那一帧两个标志都是 false，直接推就会把灯"啪"地弹回全亮（用户 2026-11-20 看到的
/// 那一闪就是这么来的：截到 206 帧整屏偏亮、207 帧正常）。
#[derive(Resource)]
pub struct MenuLampLevel(pub f32);

impl Default for MenuLampLevel {
    fn default() -> Self {
        Self(1.0)
    }
}

/// 灯罩：判定"鼠标是不是在灯上"用它当球心。
#[derive(Component)]
pub struct LampShade;

/// 摆锤状态（世界 XZ 平面上的位移与速度，米 / 米每秒）。
#[derive(Resource, Default)]
pub struct LampSway {
    u: Vec2,
    v: Vec2,
    /// 上一帧光标：冲量要用"这一帧划了多少"，不是光标到灯心的位置
    last_cursor: Option<Vec2>,
}

impl LampSway {
    /// 给摆锤一个横向冲量（世界 XZ 方向 + 速度，米/秒）。菜单换焦点时用它轻轻碰一下。
    pub fn nudge(&mut self, dir_xz: Vec2, speed: f32) {
        if dir_xz.length_squared() > 1e-9 {
            self.v += dir_xz.normalize() * speed;
        }
    }
}

/// 弹簧刚度：ω0 = √k ≈ 4.5 rad/s → 一个来回约 1.4 s（老吊灯就是这个节奏）
const SPRING: f32 = 20.0;
/// 阻尼比 ζ ≈ 0.15：晃两三个来回就停住（4 秒后不到 1%），不拖泥带水
const DAMPING: f32 = 1.35;
/// 摆长（挂点到摆锤）：挂点 3.54 m、灯罩中心 1.275 m 左右，取整 2.26 m
const ARM: f32 = 2.26;
/// 摆动上限：0.075 m ≈ 1.9°（灯离挂点 2.26 m），再大就不像"微微晃动"了
const MAX_SWING: f32 = 0.075;
/// 每像素的冲量（米每秒）：手快扫过 ~100 px 时摆速 ~0.35 m/s
const IMPULSE_PER_PX: f32 = 0.006;
/// 单帧鼠标位移的上限（像素）：再大就不是手划出来的，是窗口/光标跳变
const MAX_DELTA_PX: f32 = 120.0;
/// 灯罩的命中半径（米）：罩口 0.128 m，稍微给宽一点好点中
const SHADE_HIT_R: f32 = 0.17;

/// 鼠标划过吊灯 → 灯晃一下。
#[allow(clippy::too_many_arguments)]
pub fn sway_lamp(
    time: Res<Time>,
    windows: Query<&Window, With<PrimaryWindow>>,
    camera: Query<(&Camera, &GlobalTransform), With<crate::scene::MainCamera>>,
    mut pivot: Query<(&GlobalTransform, &mut Transform), With<LampPivot>>,
    shade: Query<&GlobalTransform, (With<LampShade>, Without<LampPivot>)>,
    mut sway: ResMut<LampSway>,
    mut log_at: Local<f32>,
    mut demo: Local<i32>,
) {
    let dt = time.delta_secs().clamp(0.0, 0.1);
    let Ok((pivot_gt, mut pivot_tf)) = pivot.single_mut() else {
        return;
    };

    // ---- 冲量：鼠标在灯上扫过的那一帧 ----
    let mut cursor = windows.single().ok().and_then(|w| w.cursor_position());
    // 验收用：`MJ3D_LAMP_SWEEP=1` 拿合成光标在灯罩上横扫一遍（进菜单后第 20~50 帧，
    // 约每秒 1500 px）—— 没有它就没法在无人值守的截图里验证"灯会不会晃"。
    if std::env::var("MJ3D_LAMP_SWEEP").is_ok() {
        *demo += 1;
        let t = ((*demo - 20) as f32 / 30.0).clamp(0.0, 1.0);
        cursor = Some(Vec2::new(900.0 + 760.0 * t, 300.0));
    }
    if let (Some(cursor), Ok((cam, cam_tf))) = (cursor, camera.single())
        && let Ok(ray) = cam.viewport_to_world(cam_tf, cursor)
    {
        // 灯罩和灯绳都算"灯"：罩子一个球，绳子一串小球
        let center = shade
            .single()
            .map(|gt| gt.translation())
            .unwrap_or_else(|_| pivot_gt.translation() - Vec3::Y * ARM);
        let mut on_lamp = ray_hits_sphere(&ray, center, SHADE_HIT_R);
        if !on_lamp {
            for i in 1..6 {
                let k = i as f32 / 6.0;
                let p = center + (pivot_gt.translation() - center) * k;
                if ray_hits_sphere(&ray, p, 0.05) {
                    on_lamp = true;
                    break;
                }
            }
        }
        // 光标在灯上：把这一帧的位移方向换算成世界方向，给摆锤一个冲量
        if on_lamp && let Some(prev) = sway.last_cursor {
            // 单帧位移封顶：窗口刚拿到焦点/光标被系统挪过去时，位移可能有上千像素，
            // 那不是"手划过"，不该给灯这么大的冲量（2026-11-20 实测会一进场就摆到上限）
            let mut delta = cursor - prev;
            if delta.length() > MAX_DELTA_PX {
                delta = delta.normalize() * MAX_DELTA_PX;
            }
            if delta.length_squared() > 0.25 {
                // 屏幕右 → 世界"镜头右"；屏幕下 → 世界"朝镜头"（-forward）
                let dir = cam_tf.right().as_vec3() * delta.x - cam_tf.forward().as_vec3() * delta.y;
                let planar = Vec2::new(dir.x, dir.z);
                if planar.length_squared() > 1e-9 {
                    sway.v += planar.normalize() * delta.length() * IMPULSE_PER_PX;
                }
            }
        }
    }
    sway.last_cursor = cursor;

    // ---- 弹簧-阻尼（半隐式欧拉：先改速度，再改位置，不会发散）----
    let (u0, v0) = (sway.u, sway.v);
    let v1 = v0 + (-SPRING * u0 - DAMPING * v0) * dt;
    let u1 = u0 + v1 * dt;
    sway.u = u1;
    sway.v = v1;
    if sway.u.length() > MAX_SWING {
        sway.u = sway.u.normalize() * MAX_SWING;
        // 撞到上限就把沿法向的速度吃掉，免得贴着极限抖
        let n = sway.u.normalize();
        let v = sway.v;
        sway.v = v - n * v.dot(n);
    }
    if sway.u.length() < 1e-5 && sway.v.length() < 1e-5 {
        sway.u = Vec2::ZERO;
        sway.v = Vec2::ZERO;
    }

    // ---- 画出来：绕"垂直于摆动方向"的水平轴转 |u|/L ----
    let angle = sway.u.length() / ARM;
    let axis = if angle > 1e-6 {
        let d = sway.u.normalize();
        Vec3::new(-d.y, 0.0, d.x).normalize()
    } else {
        Vec3::Y
    };
    let want = Quat::from_axis_angle(axis, angle);
    if pivot_tf.rotation != want {
        pivot_tf.rotation = want;
    }
    // 摆动期间每秒最多打 5 行（`MJ3D_TRACE` 才开），够看出"碰一下 → 衰减"的包络
    if crate::tuning::tuning().trace && sway.u.length() > 1e-4 {
        *log_at += dt;
        if *log_at >= 0.2 {
            *log_at = 0.0;
            info!(
                "吊灯摆动：位移 {:.4} m（{:.2}°）速度 {:.3} m/s",
                sway.u.length(),
                angle.to_degrees(),
                sway.v.length()
            );
        }
    }
}

/// 进出菜单时把菜单这盏灯的光**跟文字一起渐变**。
///
/// 为什么必须渐变：这盏光是菜单场景的一部分（`MenuProp`），`menu::exit` 时连同墙、
/// 灯一起被删。删的那一帧正好是镜头推到坐姿、玩家盯着桌面的那一刻 —— 桌面亮度直接
/// 掉一截，看着就是"聚光瞬间熄灭"。
///
/// 为什么跟**文字**一起淡（用户 2026-11-20 提的）：灯是菜单这套布景的一部分，
/// 菜单收起来，灯就该跟着收。于是淡出的窗口就是文字淡出的那 0.4 s；接下来的 0.9 s
/// 镜头推进，桌面上只剩牌局自己的灯 —— 到站那一刻亮度本来就是连续的，没有跳变。
/// 返场反过来：镜头先退回菜单机位（这时灯是灭的），再跟文字一起淡回来。
pub fn fade_menu_lamp(
    leave: Res<crate::menu::MenuLeave>,
    enter: Res<crate::menu::MenuEnter>,
    mut level: ResMut<MenuLampLevel>,
    mut lights: Query<(
        &MenuLampLight,
        Option<&mut SpotLight>,
        Option<&mut PointLight>,
    )>,
) {
    use crate::timeline::{MENU_FADE, MENU_LEAVE};
    let ease = |t: f32| {
        let t = t.clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    };
    // 0 = 没光，1 = 全亮。**只在"正在演"的时候改**：别的时候保持上一帧的值，
    // 否则离场演完那一帧会弹回全亮（见 `MenuLampLevel` 的注释）。
    if leave.active {
        // 离场：文字淡出的同一段里把灯淡掉
        level.0 = 1.0 - ease(leave.t / MENU_FADE);
    } else if enter.active {
        // 返场：镜头往回退的那 0.9 s 灯是灭的，退回菜单机位后再跟文字一起淡起来
        level.0 = if enter.t < MENU_LEAVE {
            0.0
        } else {
            1.0 - ease((enter.t - MENU_LEAVE) / MENU_FADE)
        };
    }
    let k = level.0;
    for (own, spot, point) in &mut lights {
        let want = own.base * k;
        if let Some(mut spot) = spot
            && spot.intensity != want
        {
            spot.intensity = want;
        }
        if let Some(mut point) = point
            && point.intensity != want
        {
            point.intensity = want;
        }
    }
}

/// 进出菜单时把**辉光 + 景深**淡掉/淡回来。
///
/// 牌局不要这两个（辉光跟手牌层相机打架，景深会把牌面糊掉），所以 `menu::exit` 会把
/// 它们摘掉。直接摘就等于"镜头停住那一帧，画面从虚变实、亮度也变一下" —— 又一处
/// 台阶。让它们在离场那 0.9 s 里降到 0，摘的时候就没有可见变化了。
pub fn fade_menu_post(
    leave: Res<crate::menu::MenuLeave>,
    enter: Res<crate::menu::MenuEnter>,
    tune: Res<crate::menu::MenuTune>,
    mut levels: ResMut<MenuFadeLevels>,
    mut cam: Query<
        (
            &mut bevy::post_process::bloom::Bloom,
            &mut bevy::post_process::dof::DepthOfField,
        ),
        With<crate::scene::MainCamera>,
    >,
) {
    use crate::timeline::{MENU_FADE, MENU_LEAVE};
    let ease = |t: f32| {
        let t = t.clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    };
    // 1 = 菜单那套（有辉光/虚化），0 = 牌局那套。只在演的时候改，别的时候保持。
    if leave.active {
        levels.post = 1.0 - ease(leave.t / (MENU_FADE + MENU_LEAVE));
    } else if enter.active {
        levels.post = ease(enter.t / MENU_LEAVE);
    }
    let k = levels.post;
    for (mut bloom, mut dof) in &mut cam {
        let want_bloom = tune.bloom * k;
        if (bloom.intensity - want_bloom).abs() > 1e-4 {
            bloom.intensity = want_bloom;
        }
        let want_coc = tune.coc * k;
        if (dof.max_circle_of_confusion_diameter - want_coc).abs() > 1e-3 {
            dof.max_circle_of_confusion_diameter = want_coc;
        }
    }
}

/// 进出菜单时把两层全屏叠加（暗角 + 压暗层）淡掉/淡回来。
///
/// 它们也是"菜单这套布景"的一部分：`menu::exit` 里跟墙、灯一起被删。删的那一帧
/// 正好是镜头停住、玩家盯着桌面的那一刻 —— 叠加一没，整屏亮度台阶式亮一截
/// （用户 2026-11-20 反复提到的"还是会闪"）。淡的窗口铺满整段离场（文字 0.4 +
/// 镜头 0.9），到站时它们已经是 0 了。
pub fn fade_menu_overlay(
    leave: Res<crate::menu::MenuLeave>,
    enter: Res<crate::menu::MenuEnter>,
    mut levels: ResMut<MenuFadeLevels>,
    mut overlays: Query<&mut ImageNode, With<crate::menu::MenuOverlay>>,
) {
    use crate::timeline::{MENU_FADE, MENU_LEAVE};
    let ease = |t: f32| {
        let t = t.clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    };
    if leave.active {
        levels.overlay = 1.0 - ease(leave.t / (MENU_FADE + MENU_LEAVE));
    } else if enter.active {
        // 返场：镜头往回退的那 0.9 s 里淡回来（到菜单机位时正好全亮）
        levels.overlay = ease(enter.t / MENU_LEAVE);
    }
    let a = levels.overlay;
    for mut image in &mut overlays {
        let mut c = image.color;
        if (c.alpha() - a).abs() > 1e-4 {
            c.set_alpha(a);
            image.color = c;
        }
    }
}

/// 射线与球的相交（只看"打没打中"，不要交点）。
fn ray_hits_sphere(ray: &Ray3d, center: Vec3, radius: f32) -> bool {
    let oc = center - ray.origin;
    let t = oc.dot(*ray.direction);
    if t < 0.0 {
        return false;
    }
    (oc - *ray.direction * t).length_squared() <= radius * radius
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 球命中：正对着算中，偏出去不算，背对着不算。
    #[test]
    fn 射线打中灯罩() {
        let ray = Ray3d::new(Vec3::new(0.0, 0.0, 2.0), Dir3::NEG_Z);
        assert!(ray_hits_sphere(&ray, Vec3::ZERO, 0.1), "正对着该中");
        assert!(
            ray_hits_sphere(&ray, Vec3::new(0.05, 0.0, 0.0), 0.1),
            "擦边也算"
        );
        assert!(
            !ray_hits_sphere(&ray, Vec3::new(0.3, 0.0, 0.0), 0.1),
            "偏出去不算"
        );
        assert!(
            !ray_hits_sphere(&ray, Vec3::new(0.0, 0.0, 3.0), 0.1),
            "在射线后面（相机这一侧）不算"
        );
    }

    /// 单摆：被推一下 → 先离开原点、再晃回来，且越来越小（欠阻尼），不会发散。
    #[test]
    fn 碰一下会晃几下再停住() {
        let mut sway = LampSway {
            v: Vec2::new(0.35, 0.0), // 手快扫一下给的冲量
            ..Default::default()
        };
        let dt = 1.0 / 60.0;
        let mut peak = 0.0f32;
        let mut crossings = 0;
        let mut last = 0.0f32;
        for _ in 0..240 {
            sway.v += (-SPRING * sway.u - DAMPING * sway.v) * dt;
            sway.u += sway.v * dt;
            if sway.u.length() > MAX_SWING {
                sway.u = sway.u.normalize() * MAX_SWING;
            }
            let x = sway.u.x;
            peak = peak.max(x.abs());
            if last <= 0.0 && x > 0.0 {
                crossings += 1;
            }
            last = x;
        }
        assert!(peak > 0.01, "推这一下该看得见（峰值 {peak:.3} m）");
        assert!(peak <= MAX_SWING + 1e-6, "不许超过上限");
        assert!(
            sway.u.length() < 0.01,
            "4 秒后该基本停住（还剩 {:.4} m）",
            sway.u.length()
        );
        assert!(crossings >= 2, "该来回摆几下（过零 {crossings} 次）");
    }

    /// 摆动角度换算：|u| 给 0.06 m、摆长 2.26 m 时约 1.5°，不会像"甩鞭子"。
    #[test]
    fn 晃动的角度很小() {
        let angle = MAX_SWING / ARM;
        assert!(angle < 0.040, "上限角度 {angle:.4} rad 太大了");
        assert!(angle > 0.015, "上限角度 {angle:.4} rad 又太平了");
    }
}
