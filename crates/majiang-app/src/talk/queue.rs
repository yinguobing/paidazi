//! 说话队列的数据结构与判定常数。
//!
//! 从 `talk.rs` 拆出来（2026-11-26 检视 P1-11）：这块以前和提示词、网络、按键
//! 挤在一个文件里，队列一条测试都没有。

use super::*;

/// 正在播的那一句。
pub(crate) struct Playing {
    pub(crate) entity: Entity,
    pub(crate) since: f64,
    pub(crate) until: f64,
    pub(crate) prio: u8,
}

/// 已经发出去、还在路上的一句。
pub(crate) struct Fired {
    pub(crate) beat: Beat,
    /// 事件 / 开口请求的时刻（过期判定从这里算）
    pub(crate) event_at: f64,
    /// 交给后台合成的时刻（判断 + 合成 两段耗时拆开看）
    pub(crate) sent_at: f64,
    /// 判定器现场写的（不是"回玩家的话"）
    pub(crate) judged: bool,
    /// 这是"整桌一起说"的一句（开局 / 结算）：三家都要轮到，播不下就排队。
    ///
    /// 2026-11-26 用户："开头也会丢语音。" 开局和结算是一个性质：三句话同时回来，
    /// TTS 一次只念一句，后面的必须排队而不是判死。
    pub(crate) queue: bool,
}

/// 排队等着播的一句（结算专用）。
pub(crate) struct Pending {
    pub(crate) id: u32,
    pub(crate) handle: Handle<AudioSource>,
    pub(crate) secs: f32,
    pub(crate) seat: usize,
    pub(crate) prio: u8,
    pub(crate) text: String,
    /// 进队列的时刻（等太久就作废）
    pub(crate) queued_at: f64,
}

/// 两句台词之间的最小反应时间（秒）。
pub(crate) const REACT_MIN: f64 = 0.9;

/// 每批最多让几句判定排队合成（TTS 一条通道）。
pub(crate) const SYNTH_QUEUE_MAX: usize = 2;

/// 判断器想多久还没回来就作废（秒）：这是网络，不是语义。
pub(crate) const VERDICT_FRESH: f64 = 2.2;

/// 结算那一问的宽限：三家都要说一句，慢一点没关系。
pub(crate) const VERDICT_FRESH_SETTLE: f64 = 5.0;

/// 开局 / 结算那几句的寿命：三家排队，前一句可能就有 9 秒，不能按 5 秒判死。
pub(crate) const SETTLE_STALE: f64 = 60.0;

/// 这一句允许等多久（秒）。行牌 5 秒；开局 / 结算 60 秒（三家排队说话）。
pub(crate) fn stale_limit(queue: bool) -> f64 {
    if queue {
        SETTLE_STALE
    } else {
        STALE_SECONDS as f64
    }
}

/// 判定句从"事情发生"到"能播"最多允许多久（秒）。
pub(crate) const JUDGE_LATE: f64 = 4.5;

/// 这一问的答案还认不认（判断花了多久）。
///
/// 开局/结算都是"整桌一起说"，判断器可能排在别人后面：只给 2.2 秒会把
/// 开场白误杀（2026-11-26 检视 P1-4）。
pub(crate) fn fresh_window(stage: Stage) -> f64 {
    if matches!(stage, Stage::Settle | Stage::Opening) {
        VERDICT_FRESH_SETTLE
    } else {
        VERDICT_FRESH
    }
}

/// 同时在合成队列里的上限：整桌一起说的那几句放宽到三家全进。
pub(crate) fn synth_cap(stage: Stage) -> usize {
    if matches!(stage, Stage::Settle | Stage::Opening) {
        3
    } else {
        SYNTH_QUEUE_MAX
    }
}

/// 这一句在路上太久了（按事件时刻算）。
pub(crate) fn expired(event_at: f64, now: f64, queue: bool) -> bool {
    now - event_at > stale_limit(queue)
}

/// 判断 + 合成合起来超了红线（行牌中才判；整桌一起说的句子本来就排队）。
pub(crate) fn too_late(judged: bool, queue: bool, event_at: f64, now: f64) -> bool {
    judged && !queue && now - event_at > JUDGE_LATE
}

/// 排队里这一句是不是放太久了（牌都翻过去了）。
pub(crate) fn pending_expired(queued_at: f64, now: f64) -> bool {
    now - queued_at > SETTLE_STALE
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 判断窗按阶段分档() {
        assert_eq!(fresh_window(Stage::Step), VERDICT_FRESH);
        assert_eq!(fresh_window(Stage::Opening), VERDICT_FRESH_SETTLE);
        assert_eq!(fresh_window(Stage::Settle), VERDICT_FRESH_SETTLE);
        assert!(
            fresh_window(Stage::Opening) > fresh_window(Stage::Step),
            "开场白要多等一会"
        );
    }

    #[test]
    fn 合成队列上限分档() {
        assert_eq!(synth_cap(Stage::Step), SYNTH_QUEUE_MAX);
        assert_eq!(synth_cap(Stage::Opening), 3, "三家一起说：都得进");
        assert_eq!(synth_cap(Stage::Settle), 3);
    }

    #[test]
    fn 行牌五秒结算六十秒() {
        assert!(!expired(0.0, 4.9, false));
        assert!(expired(0.0, 5.1, false));
        assert!(!expired(0.0, 59.0, true), "结算要排队，不能按五秒判死");
        assert!(expired(0.0, 60.5, true));
    }

    #[test]
    fn 迟到只拦行牌句() {
        assert!(
            !too_late(true, true, 0.0, 30.0),
            "整桌一起说的句子是排队等轮到的"
        );
        assert!(
            !too_late(false, false, 0.0, 30.0),
            "没让判定器写过的不按迟到算"
        );
        assert!(too_late(true, false, 0.0, JUDGE_LATE + 0.1));
        assert!(!too_late(true, false, 0.0, JUDGE_LATE - 0.1));
    }

    #[test]
    fn 排队的句子过期() {
        assert!(!pending_expired(0.0, 59.9));
        assert!(pending_expired(0.0, 60.1));
    }
}
