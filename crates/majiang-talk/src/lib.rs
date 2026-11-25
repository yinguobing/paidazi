//! 牌搭子的嘴：局势 → 一句话 → 一段声音。
//!
//! 这个 crate 只回答三件事：
//!
//! 1. **什么时候该说**（[`judge`]：每件事问一次"此刻值不值得说"，沉默是默认）
//! 2. **跟谁说话、怎么说**（[`persona`] 的角色卡 + [`prompt`] 拼出来的提示词）
//! 3. **怎么念**（[`net`] 调 DeepSeek 的 chat / tts，[`cache`] 落盘，[`worker`] 两个线程）
//!
//! 2026-11-25：**"事件触发 → 从预录池抽一句"那套已经删了**。池子里的句子必须对
//! 任何局势都成立，所以只能是空话；现在一句话要么是看局势现场写的，要么不说。
//! 念牌音（碰/杠/胡/报听）不归这里管 —— 它们是规则驱动的，见 `assets/voice`。
//!
//! 有一条纪律贯穿全部：**台词是气氛，不是玩法**。所以任何一步失败都可以直接放弃，
//! 任何一句话都可以晚到、截断、丢掉 —— 牌局不该知道这里出了事。
//!
//! 不依赖 Bevy：这一整块能用 `cargo test -p majiang-talk` 在无窗口环境里跑完，
//! `[`net::Fake`]` 让"网络超时""审核拒绝""返回一坨废话"都能在测试里演出来。

pub mod beat;
pub mod cache;
pub mod judge;
pub mod net;
pub mod persona;
pub mod prompt;
pub mod sanitize;
pub mod worker;

pub use beat::{Beat, BeatKind};
pub use net::{Cloud, Dashscope, Error, Http, Transport};
pub use persona::Persona;
pub use prompt::{Facts, Messages, Role, SeatFact, Turn};
pub use worker::{Ready, Source, Talk, TalkStats};

/// 一句话的"理想上限"（秒）。用户当初定的：每次最多说 3 秒。
///
/// 2026-11-25 调试期**不再拿它掐音频**（用户："去除 MAX_SECONDS 的限制"）：
/// 播放端念完为止，也不再用变速把长句压回来（变速会变调）。
/// 现在只剩 [`worker::Ready::too_long`] 这一个"参考判断"在读它。
pub const MAX_SECONDS: f32 = 3.0;

/// 迟到多久就不说了（秒，从**事件发生**算起）。
///
/// 实测端到端（LLM 0.8~1.2 s + TTS 1.1~1.9 s）是 2.0~2.6 s，所以红线定 3.0 s：
/// 再晚就说明网络出了事，说出来的也是上一巡的话。
/// 联网音频迟到多久就作废（秒）。
///
/// 2026-11-25：实测 LLM 0.8~1.3s + TTS 1.0~1.5s + 下载，端到端 2~3.5s，
/// 3 秒太紧 —— 日志里 `节拍 1 的音频迟到 3.25s，过期不说` 一条接一条，
/// 听起来就是"联网模式从来不出声"。放到 5 秒，仍然挡得住卡死的请求。
pub const STALE_SECONDS: f32 = 5.0;

/// 同一桌最短间隔（秒）：三档密度。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Density {
    /// 少：一局 3 句，间隔 15 秒
    #[default]
    Low,
    /// 中：一局 8 句，间隔 6 秒
    Mid,
    /// 多：一局 16 句，间隔 3 秒
    High,
}

impl Density {
    /// (最短间隔秒数, 每局上限)
    pub fn budget(self) -> (f32, u32) {
        match self {
            // 这是**事件句**（碰/杠/报听/胡）的额度，不是短评的。
            //
            // 2026-11-25：用户日志里 `节拍 Declare seat=1 被密度压住（已说 3/3）`
            // —— 低密度一局只给 3 句事件台词，开局用完，后面碰杠胡全哑。
            // 事件句是"牌局信息"，不该跟闲聊抢额度：间隔压到 3 秒、额度翻倍。
            Density::Low => (3.0, 6),
            Density::Mid => (3.0, 12),
            Density::High => (3.0, 20),
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Density::Low => "少",
            Density::Mid => "中",
            Density::High => "多",
        }
    }

    /// 循环切换（设置页 ←→ 用）。
    pub fn next(self) -> Self {
        match self {
            Density::Low => Density::Mid,
            Density::Mid => Density::High,
            Density::High => Density::Low,
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "low" => Some(Density::Low),
            "mid" => Some(Density::Mid),
            "high" => Some(Density::High),
            _ => None,
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Density::Low => "low",
            Density::Mid => "mid",
            Density::High => "high",
        }
    }
}

/// 说话这一层怎么工作。
///
/// 2026-11-25：**预录台词这一档删掉了**。牌搭子的话只有一路 —— 判定器看局势
/// 现场写、TTS 现场合成；写不出来就不说。预录池子里的句子必须对任何局势都成立，
/// 所以只能是空话，留着它等于留着一个"永远说不相关的话"的后门。
/// 念牌音（碰/杠/胡/报听）不走这里，它们是规则驱动的，见 `assets/voice`。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Mode {
    /// 关：一句都不说
    Off,
    /// 联网：判定器写词 + TTS 念
    #[default]
    Live,
}

impl Mode {
    pub fn name(self) -> &'static str {
        match self {
            Mode::Off => "关",
            Mode::Live => "联网",
        }
    }

    pub fn next(self) -> Self {
        match self {
            Mode::Off => Mode::Live,
            Mode::Live => Mode::Off,
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "off" => Some(Mode::Off),
            // 旧存档里的"预录"已经没有这一档了：当成联网（没 key 会吼一声并静音）
            "templates" | "bake" | "llm" | "live" | "on" => Some(Mode::Live),
            _ => None,
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Mode::Off => "off",
            Mode::Live => "llm",
        }
    }
}
