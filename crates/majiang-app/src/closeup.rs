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

/// 触发：日志里新出现一个「杠」。
///
/// 目标是那组副露的中心 —— 用 `scene::meld_pose` 重新算一遍，不依赖实体查询
/// （牌可能正在飞，实体位置还没落定）。
pub fn trigger_closeups(
    mut close: ResMut<CloseUp>,
    table: Option<Res<Table>>,
    mut seen: Local<usize>,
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
    if *seen > log.len() {
        *seen = log.len();
    }
    // 只看新增的事件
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
    let (pin, hold, pout) = match shot {
        Shot::Kong => (PUSH_IN, HOLD, PUSH_OUT),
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

    let w = push_weight(t, pin, hold, pout);
    if let Ok(mut tf) = camera.single_mut() {
        // **基准机位每帧从 rig 重新算**，不是在当前 transform 上累加：
        // 碰可以连着来（一局好几碰），累加会让镜头一步一步往前爬，
        // 而且 `camera_control` 只在"用户动了"时才写回，没人把它拉回去。
        let base = match rig.as_deref() {
            Some(rig) => scene::camera_transform(rig.pitch_deg, rig.height, rig.back, rig.overhead),
            None => *tf,
        };
        if w <= 0.0 {
            // 收完了：把机位**明确写回** rig 的基准位。
            // `camera_control` 只在"用户动了"的时候才写，不还原的话镜头会停在上一次
            // 混出来的位置（推入的最后几帧只剩千分之几，肉眼看不出来，但那不是基准位）
            if t > pin + hold + pout {
                *tf = base;
            }
            return;
        }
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
    if shot == Shot::Kong {
        let hide = w > 0.0;
        if let Ok(mut cam) = hand_cam.single_mut()
            && cam.is_active == hide
        {
            cam.is_active = !hide;
        }
    }

    if t > pin + hold + pout {
        close.elapsed = None;
        close.shot = None;
        close.stage = "done";
        if let Ok(mut cam) = hand_cam.single_mut() {
            cam.is_active = true;
        }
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
