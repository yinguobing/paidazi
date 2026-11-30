//! 近景特效：杠的那一下，镜头往前探。
//!
//! 为什么是"推"不是"切"：切镜是电影语法，玩家会觉得"我在看一段动画"；推入是
//! **人探身去看**的动作，牌桌的空间连续不断。而且推入随时能被任意输入打断 ——
//! 打牌的人是主角，镜头只是替他把牌看近一点。
//!
//! 只给**罕见 + 有信息 + 是一个拍子**的事件用（按 11 局自播实测：出牌 38 次/局、
//! 碰 1.7、杠 0.64、胡 0.55 —— 只有杠和胡值得切注意力，见 docs/PLAN.md §50）。
//!
//! 取景距离 0.24 m：一张牌（43 mm）占画面高度约 1/3，正好是刻痕、牌面哑光/抛光、
//! 牌底接触这些细节开始兑现的距离。
//!
//! 验收开关：`MJ3D_CLOSEUP_DEMO=1` 在开局第 90 帧强推一次（截图用）；
//! `MJ3D_NO_CLOSEUP=1` 关掉。

use bevy::prelude::*;

use crate::play::Table;
use crate::scene::{self, MainCamera};

/// 推入 / 停留 / 回位（秒）
const PUSH_IN: f32 = 0.45;
const HOLD: f32 = 0.80;
const PUSH_OUT: f32 = 0.50;

/// 镜头离目标多远、高多少（米）。`EYE_BACK` 是往玩家这一侧退。
const EYE_HEIGHT: f32 = 0.20;
const EYE_BACK: f32 = 0.24;

/// 碰的微推：往前 5 cm，几乎察觉不到，只给一点重量。
const MICRO_PUSH: f32 = 0.05;

/// 这是哪一种镜头。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Shot {
    /// 杠：推到手前，看清四张
    Kong,
    /// 碰：不切，只往前探 5 cm 再回来（几乎察觉不到，只给一点重量）
    Pong,
}

/// 一次近景的状态机。
#[derive(Resource, Default)]
pub struct CloseUp {
    /// 已经演了多久；`None` = 没在演
    pub elapsed: Option<f32>,
    /// 看哪里（世界坐标）
    pub target: Vec3,
    /// 演到哪一阶段（只用来打日志）
    pub stage: &'static str,
    /// 这一笔是哪种镜头
    pub shot: Option<Shot>,
}

impl CloseUp {
    pub fn active(&self) -> bool {
        self.elapsed.is_some()
    }
}

/// 离开牌局：把状态机清掉（否则回菜单再进来会接着演上一次没演完的镜头）。
pub fn reset(mut close: ResMut<CloseUp>) {
    *close = CloseUp::default();
}

/// 触发：日志里新出现一个「杠」。
///
/// 目标是那组副露的中心 —— 用 `scene::meld_pose` 重新算一遍，不依赖实体查询
/// （牌可能正在飞，实体位置还没落定）。
pub fn trigger_closeups(
    mut close: ResMut<CloseUp>,
    table: Option<Res<Table>>,
    mut seen: Local<usize>,
    // 上一次看到的"桌子的代次"（`Table.scene`）。换了代次说明是新一局/刚进牌局
    mut seen_scene: Local<Option<u32>>,
    mut demo_done: Local<bool>,
    frames: Option<Res<crate::FpsMeter>>,
) {
    if std::env::var("MJ3D_NO_CLOSEUP").is_ok_and(|v| v != "0") {
        return;
    }
    let Some(table) = table else {
        return;
    };
    let log = &table.game.log;
    // 刚进牌局 / 换了一局：游标直接推到日志末尾，**不重演历史**。
    //
    // 从存档继续时日志里已经有碰/杠，而 `seen` 是从 0 起算的 ——
    // 第一帧就把最后一次副露当成"刚发生"，镜头一进牌局就推过去（玩家还没摸牌）。
    if *seen_scene != Some(table.scene) {
        *seen_scene = Some(table.scene);
        *seen = log.len();
        return;
    }
    if *seen > log.len() {
        *seen = log.len();
    }
    // 只看新增的事件
    // 剪片用：近景什么时候推、推给谁。日志是唯一不用猜的时间轴。
    let mut latest: Option<(Shot, usize)> = None;
    for event in &log[*seen..] {
        latest = match event.kind {
            majiang_core::engine::EventKind::Kong => event.seat.map(|s| (Shot::Kong, s)).or(latest),
            majiang_core::engine::EventKind::Pong => event.seat.map(|s| (Shot::Pong, s)).or(latest),
            _ => latest,
        };
    }
    *seen = log.len();

    if let Some((shot, seat)) = latest
        && let Some(at) = meld_center(&table, seat)
    {
        {
            close.elapsed = Some(0.0);
            close.target = at;
            close.shot = Some(shot);
            close.stage = "in";
            info!(
                "近景：{:?}（座位 {seat}）目标 {at:?} 第 {} 帧",
                shot,
                frames.as_ref().map(|f| f.total_frames()).unwrap_or(0)
            );
        }
    }

    // 验收：没有真杠可等的时候，Demo 开关在第 90 帧强推一次
    if !*demo_done
        && std::env::var("MJ3D_CLOSEUP_DEMO").is_ok_and(|v| v != "0")
        && frames.as_ref().is_some_and(|f| f.total_frames() >= 90)
    {
        *demo_done = true;
        close.elapsed = Some(0.0);
        close.target = meld_center(&table, 1)
            .or_else(|| meld_center(&table, 0))
            .unwrap_or(Vec3::ZERO);
        close.shot = Some(Shot::Kong);
        close.stage = "in";
        info!("近景：demo 强推，目标 {:?}", close.target);
    }
}

/// 某家最后一组副露的中心（世界坐标）。
fn meld_center(table: &Table, seat: usize) -> Option<Vec3> {
    let melds = &table.game.players.get(seat)?.melds;
    let last = melds.last()?;
    let tiles = last.kind.visible_tiles() as usize;
    let leading: usize = melds[..melds.len() - 1]
        .iter()
        .map(|m| m.kind.visible_tiles() as usize + 1)
        .sum();
    let mut sum = Vec3::ZERO;
    for k in 0..tiles {
        sum += scene::meld_pose(seat, leading, k, tiles).translation;
    }
    Some(sum / tiles as f32)
}

/// 每帧把镜头推到近景，再退回来。
pub fn drive_closeup(
    time: Res<Time>,
    mut close: ResMut<CloseUp>,
    rig: Option<Res<scene::CameraRig>>,
    mut camera: Query<&mut Transform, With<MainCamera>>,
    keys: Res<ButtonInput<KeyCode>>,
    mouse: Res<ButtonInput<MouseButton>>,
    mut hand_cam: Query<&mut Camera, (With<scene::HandCamera>, Without<MainCamera>)>,
) {
    let Some(mut t) = close.elapsed else {
        return;
    };
    let shot = close.shot.unwrap_or(Shot::Kong);
    // `MJ3D_CLOSEUP_HOLD=<秒>`：杠的**停留**时长。拍片用 —— 宣传片里这一镜
    // 要"从副露的特写开始"，0.8 秒的停留不够剪一个镜头，拉长到 2 秒才站得住。
    let hold_env: f32 = std::env::var("MJ3D_CLOSEUP_HOLD")
        .ok()
        .and_then(|v| v.trim().parse::<f32>().ok())
        .filter(|v| *v >= 0.0)
        .unwrap_or(HOLD);
    let (pin, hold, pout) = match shot {
        Shot::Kong => (PUSH_IN, hold_env, PUSH_OUT),
        Shot::Pong => (0.08, 0.05, 0.12),
    };
    let dt = time.delta_secs();
    // 任意输入 = 我想自己看，立刻收回（碰的微推太短，不打断）
    if shot == Shot::Kong
        && t < pin + hold
        && (keys.get_just_pressed().next().is_some() || mouse.get_just_pressed().next().is_some())
    {
        t = pin + hold;
        close.stage = "skip";
    }
    t += dt;
    close.elapsed = Some(t);

    let total = pin + hold + pout;
    // **收尾必须先做，再做镜头**：以前这段写在"w > 0 才走到"的后面，
    // 而 w 一归零就 `return` 了 —— 于是 `close.elapsed` 永远清不掉、手牌层相机
    // 永远停在 `is_active = false`。用户："对家杠了，镜头推过去又回来，我的手牌消失了。"
    let finished = t > total;
    if finished {
        close.elapsed = None;
        close.shot = None;
        close.stage = "done";
        if let Ok(mut cam) = hand_cam.single_mut() {
            cam.is_active = true;
        }
        if let Ok(mut tf) = camera.single_mut() {
            *tf = match rig.as_deref() {
                // 收尾这一帧也得走 `camera_control` 那条"基础机位 + 顶视插值"，
                // 否则按住 Shift 顶视时来个碰/杠，收尾一帧镜头跳回斜视、下一帧再荡回去
                // （`camera_control` 在本帧更早跑过，它写的是插值后的机位）。
                Some(rig) => {
                    let base =
                        scene::camera_transform(rig.pitch_deg, rig.height, rig.back, rig.overhead);
                    if rig.peek_t > 0.0 {
                        let t = scene::smooth01(rig.peek_t);
                        let peek = scene::peek_transform();
                        let mut blended = base;
                        blended.translation = base.translation.lerp(peek.translation, t);
                        blended.rotation = base.rotation.slerp(peek.rotation, t);
                        blended
                    } else {
                        base
                    }
                }
                None => *tf,
            };
        }
        return;
    }

    let w = push_weight(t, pin, hold, pout);
    if let Ok(mut tf) = camera.single_mut() {
        // **基准机位每帧从 rig 重新算**，不是在当前 transform 上累加：
        // 碰可以连着来，累加会让镜头一步一步往前爬，而 `camera_control` 只在
        // "用户动了"时才写回，没人把它拉回去。
        let base = match rig.as_deref() {
            Some(rig) => scene::camera_transform(rig.pitch_deg, rig.height, rig.back, rig.overhead),
            None => *tf,
        };
        match shot {
            Shot::Kong => {
                let target = close.target;
                let eye = target + Vec3::new(0.0, EYE_HEIGHT, EYE_BACK);
                let want = Transform::from_translation(eye).looking_at(target, Vec3::Y);
                tf.translation = base.translation.lerp(want.translation, w);
                tf.rotation = base.rotation.slerp(want.rotation, w);
            }
            Shot::Pong => {
                // 往前探一点点：从基准位沿视线方向推 MICRO_PUSH 米，不改变朝向
                let forward = base.forward();
                tf.translation = base.translation + *forward * (MICRO_PUSH * w);
            }
        }
    }

    // 近景期间关掉手牌层：那一层是"屏幕下方的一排牌"，会挡在近景前面
    if matches!(shot, Shot::Kong)
        && let Ok(mut cam) = hand_cam.single_mut()
        && cam.is_active
    {
        cam.is_active = false;
    }
}

/// 时间 → 推入权重（0 = 原机位，1 = 完全近景），两端缓入缓出。
fn push_weight(t: f32, pin: f32, hold: f32, pout: f32) -> f32 {
    if t < pin {
        smooth(t / pin)
    } else if t < pin + hold {
        1.0
    } else if t < pin + hold + pout {
        smooth(1.0 - (t - pin - hold) / pout)
    } else {
        0.0
    }
}

fn smooth(x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::ecs::system::RunSystemOnce;
    use std::time::Duration;

    /// 近景演完必须把**手牌层相机**还回来，状态机也要复位。
    ///
    /// 这条盯的是用户报的那个 bug："对家杠了，镜头推过去又回来，我的手牌消失了。"
    /// 原因是"收尾"那段写在了 `w > 0` 的分支后面，w 一归零就 `return` ——
    /// 手牌层相机永远停在 `is_active = false`。
    #[test]
    fn 近景结束要把手牌层还回来() {
        let mut app = App::new();
        app.init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<ButtonInput<MouseButton>>()
            .insert_resource(Time::<()>::default())
            .init_resource::<CloseUp>();
        app.world_mut()
            .spawn((MainCamera, Transform::from_xyz(0.0, 1.2, 2.0)));
        let hand = app
            .world_mut()
            .spawn((
                crate::scene::HandCamera,
                Camera {
                    is_active: true,
                    ..default()
                },
            ))
            .id();
        {
            let mut close = app.world_mut().resource_mut::<CloseUp>();
            close.elapsed = Some(0.0);
            close.shot = Some(Shot::Kong);
            close.target = Vec3::new(0.3, 0.0, -0.2);
        }
        // 16 ms 一帧，跑满 3 秒（推入 0.45 + 停 0.8 + 回位 0.5）
        for _ in 0..190 {
            app.world_mut()
                .resource_mut::<Time<()>>()
                .advance_by(Duration::from_millis(16));
            let _ = app.world_mut().run_system_once(drive_closeup);
        }
        let cam = app.world().get::<Camera>(hand).expect("手牌相机还在");
        assert!(
            cam.is_active,
            "近景结束后手牌层相机必须恢复（否则手牌从屏幕上消失）"
        );
        assert!(
            app.world().resource::<CloseUp>().elapsed.is_none(),
            "状态机没有复位：会一直停在收尾那一帧"
        );
    }
}
