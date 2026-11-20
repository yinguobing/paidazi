//! 从 `menu.rs` 拆出来的部分（`use super::*` 拿类型和常量）。

use super::*;

/// 菜单这一屏的"呼吸"：镜头极轻微地飘（幅度 3~4 mm），灯下的桌面也就不死。
///
/// 静态画面一眼假。这个幅度小到不会晕，但截图对比能看出来"这是活的"。
pub fn idle_sway(
    time: Res<Time>,
    mut camera: Query<&mut Transform, With<crate::scene::MainCamera>>,
    mut once: Local<bool>,
    tune: Res<MenuTune>,
    leave: Res<MenuLeave>,
    enter: Res<MenuEnter>,
) {
    if !*once {
        *once = true;
        bevy::log::info!(
            "idle_sway 开始跑，当前镜头 {:?}",
            camera.single().map(|t| t.translation).ok()
        );
    }
    let t = time.elapsed_secs();
    let offset = Vec3::new(
        (t * 0.21).sin() * 0.004,
        (t * 0.17).sin() * 0.003,
        (t * 0.13).cos() * 0.003,
    );
    // 任何过渡在演的时候，镜头都归 `leave_anim` / `enter_anim` 管，这里让位
    if leave.active || enter.active {
        return;
    }
    if let Ok(mut tf) = camera.single_mut() {
        let want = tune.eye + offset;
        if tf.translation != want {
            tf.translation = want;
            // 目标也跟着挪一点，镜头才不"晃头"
            tf.look_at(tune.look + offset * 0.6, Vec3::Y);
        }
    }
}

/// 镜头过渡：菜单机位 → 牌局坐姿，0.9 s，缓入缓出。
///
/// 两端都从"参数"算出来：起点是菜单的 `MenuTune`，终点是牌局的 `scene::camera_transform`。
/// 位置线性插值、朝向用 `look_at` 各自算 —— 直接插四元数会在中间扭一下。
pub fn leave_anim(
    time: Res<Time>,
    mut leave: ResMut<MenuLeave>,
    tune: Res<MenuTune>,
    rig: Res<crate::scene::CameraRig>,
    mut nav: ResMut<MenuNav>,
    mut next: ResMut<NextState<crate::AppState>>,
    mut camera: Query<&mut Transform, With<crate::scene::MainCamera>>,
) {
    if !leave.active {
        return;
    }
    leave.t += time.delta_secs();
    use crate::timeline::{MENU_FADE, MENU_LEAVE};
    // **第一段：文字淡出，镜头不动** —— 字始终衬在壁画上（用户 2026-11-20）
    let fade = (leave.t / MENU_FADE).clamp(0.0, 1.0);
    nav.fade = 1.0 - fade;
    // 第二段：字没了，镜头再推过去
    let k = ((leave.t - MENU_FADE) / MENU_LEAVE).clamp(0.0, 1.0);
    let e = k * k * (3.0 - 2.0 * k);

    let from = tune.eye;
    let to = crate::scene::camera_transform(rig.pitch_deg, rig.height, rig.back, rig.overhead);
    let eye = from.lerp(to.translation, e);
    // 起点朝 tune.look，终点朝牌局机位的正前方
    let to_fwd = to.translation + to.forward().as_vec3() * 3.0;
    let look = tune.look.lerp(to_fwd, e);
    if let Ok(mut tf) = camera.single_mut() {
        *tf = Transform::from_translation(eye).looking_at(look, Vec3::Y);
    }
    if leave.t >= MENU_FADE + MENU_LEAVE {
        leave.active = false;
        // **不要把 fade 弹回 1**：弹回去那一帧文字会重新不透明地闪一下，
        // 要等下一帧 `menu::exit` 才消失。复位放到下次进菜单（`enter`）里做。
        nav.fade = 0.0;
        next.set(crate::AppState::Play);
    }
}

/// 反向过渡：牌局坐姿 → 菜单机位，0.9 s，文字淡入。
///
/// 由 `menu::enter` 在"刚从牌局出来"时启动（`JustLeftPlay`）。
pub fn enter_anim(
    time: Res<Time>,
    mut anim: ResMut<MenuEnter>,
    tune: Res<MenuTune>,
    rig: Res<crate::scene::CameraRig>,
    mut nav: ResMut<MenuNav>,
    mut camera: Query<&mut Transform, With<crate::scene::MainCamera>>,
) {
    if !anim.active {
        return;
    }
    anim.t += time.delta_secs();
    use crate::timeline::{MENU_FADE, MENU_LEAVE};
    // 反向：**先推镜头**（这时文字还是透明的），推到位再淡入文字
    let k = (anim.t / MENU_LEAVE).clamp(0.0, 1.0);
    let e = k * k * (3.0 - 2.0 * k);
    let from = crate::scene::camera_transform(rig.pitch_deg, rig.height, rig.back, rig.overhead);
    let eye = from.translation.lerp(tune.eye, e);
    let from_fwd = from.translation + from.forward().as_vec3() * 3.0;
    let look = from_fwd.lerp(tune.look, e);
    if let Ok(mut tf) = camera.single_mut() {
        *tf = Transform::from_translation(eye).looking_at(look, Vec3::Y);
    }
    nav.fade = ((anim.t - MENU_LEAVE) / MENU_FADE).clamp(0.0, 1.0);
    if anim.t >= MENU_LEAVE + MENU_FADE {
        anim.active = false;
        nav.fade = 1.0;
    }
}
