//! 环境声：月夜里一段院子底噪。
//!
//! 三层素材（虫鸣 / 风叶 / 溪流）各自是无缝循环（`tools/ambience-build.py` 交叉淡化
//! 拼出来的），叠在一起时再用三条**周期互不通约**的慢包络各自起伏 —— 单独循环的
//! 7~9 s 周期被这几条 17~31 s 的包络盖住，听不出"又转回来了"。
//!
//! 每层再叠两份同样的循环、速度差 0.35%（±6 音分），一份是原调一份微高：
//! 两份之间的相位每 2500 s 才转一圈，等价于把循环周期打散到听者察觉不到的尺度。
//!
//! 电平：每层都按 EBU R128 归一化到 -26 LUFS，层间只差 `gain_db`（虫鸣 0、风叶 -5、
//! 溪流 -11）；总音量由玩家调（`Mix::ambience`，默认 0.62）。三层叠加实测 -31.6 LUFS，
//! 比念牌音（约 -20 LUFS）低 11 dB —— 是"背景里有虫"而不是"虫在室内"。
//!
//! 念牌音一响，环境声让路 4 dB（`DUCK_DEPTH`）：说话时缩底噪是广播里的老规矩，
//! 不然"碰"字会被蛐蛐糊住。

use bevy::audio::{AudioSink, AudioSinkPlayback, PlaybackSettings, Volume};
use bevy::prelude::*;

use crate::ambience_manifest::LAYERS;
use crate::audio::Mix;

/// 每层的慢包络：(周期 s, 相位 rad, 深度)。顺序跟 `ambience_manifest::LAYERS` 一致。
///
/// 三个周期刻意选成互不通约（23.7 / 31.3 / 17.1）：合起来的起伏在十几分钟里都不会
/// 重新对齐，而各自循环的 8.8 / 7.6 / 6.8 s 就被埋在这层呼吸里了。
pub const LAYER_TUNE: [(f32, f32, f32); 3] = [
    // 虫鸣：最抓耳的一层，浅一点，不然蛐蛐忽大忽小像信号不好
    (23.7, 0.0, 0.22),
    // 风叶：垫底的宽频，起伏最深（风本来就不均匀）
    (31.3, 2.1, 0.32),
    // 溪流：几乎不动 —— 水声是"一直在那儿"的东西
    (17.1, 4.0, 0.26),
];

/// 第二份循环的速度。0.35% ≈ 6 音分，噪声上听不出音高差，但两份的相位
/// 每 `1/0.0035` 倍循环时长才转一圈（约 42 分钟），周期被打散。
const DETUNE: f32 = 1.0035;
/// 每层叠几份循环。
const VOICES: usize = 2;
/// 每份的增益。两份相加的能量跟一份满增益相同（0.5² + 0.5² = 0.5）。
const VOICE_SPLIT: f32 = 0.5;

/// 淡入时长（秒）。一开局就"嗡"一下进来最假，让人以为是客厅在放白噪音。
pub const FADE_IN: f32 = 3.2;
/// 念牌音响起时环境声压下去多少（线性，0.63 ≈ -4 dB）。
const DUCK_DEPTH: f32 = 0.63;
/// 让路的速度：攻击 0.25 s、释放 0.9 s（时间常数）。收得比放得快，听着才像"让"。
const DUCK_ATTACK: f32 = 0.25;
const DUCK_RELEASE: f32 = 0.9;

/// 环境声这一层的状态。
#[derive(Resource)]
pub struct Ambience {
    handles: Vec<Handle<AudioSource>>,
    /// 已经起来了（否则 `start_bed` 不动）
    started: bool,
    /// 起来的时刻：淡入和慢包络都从这个时刻算
    start_at: f32,
    /// 念牌音念到什么时候（`Time::elapsed_secs`）；在此之前环境声让路
    voice_until: f32,
    /// 当前让路系数（平滑过的），0.63~1.0
    duck: f32,
    /// `MJ3D_NO_AMBIENCE`：整层关掉（A/B 验收用）
    pub enabled: bool,
}

impl Ambience {
    pub fn load(server: &AssetServer) -> Self {
        Ambience {
            handles: LAYERS.iter().map(|b| server.load(b.path)).collect(),
            started: false,
            start_at: 0.0,
            voice_until: 0.0,
            duck: 1.0,
            enabled: !crate::tuning::tuning().no_ambience,
        }
    }

    /// 加载界面数进度用。
    pub fn handles(&self) -> &[Handle<AudioSource>] {
        &self.handles
    }

    /// "有人要念牌了，念到 `until` 为止"。
    pub fn note_voice(&mut self, until: f32) {
        self.voice_until = self.voice_until.max(until);
    }
}

/// 某层在某一刻的呼吸系数：1 附近，范围 `1 ± depth`。
pub fn breathe(layer: usize, elapsed: f32) -> f32 {
    let (period, phase, depth) = LAYER_TUNE[layer];
    1.0 + depth * (std::f32::consts::TAU * elapsed / period + phase).sin()
}

/// 淡入曲线（smoothstep）：0 → 1 之间平滑过渡，两端导数为 0。
pub fn fade_in(elapsed: f32) -> f32 {
    let t = (elapsed / FADE_IN).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// 这一刻环境声该让到多少：念牌期间 `DUCK_DEPTH`，念完回到 1。
pub fn duck_target(now: f32, voice_until: f32) -> f32 {
    if now < voice_until {
        DUCK_DEPTH
    } else {
        1.0
    }
}

/// 一阶平滑（指数趋近）：`dt` 秒里朝 `target` 走 `1-e^(-dt/tau)`。
pub fn approach(current: f32, target: f32, dt: f32, tau: f32) -> f32 {
    if tau <= 0.0 {
        return target;
    }
    current + (target - current) * (1.0 - (-dt / tau).exp())
}

/// 某层真正该用的音量：清单里的相对增益 × 总音量 × 淡入 × 让路 × 呼吸 × 每份的份额。
pub fn layer_level(layer: usize, elapsed: f32, master: f32, fade: f32, duck: f32) -> f32 {
    let rel_db = LAYERS[layer].gain_db;
    let rel = 10f32.powf(rel_db / 20.0);
    master * fade * duck * rel * breathe(layer, elapsed) * VOICE_SPLIT
}

/// 挂在环境声实体上：这是第几层。
#[derive(Component)]
pub struct AmbienceVoice {
    pub layer: usize,
}

/// 开局那一屏撤掉、开始发牌时把三层铺上。
///
/// 不挂在 `BootPhase` 上，是因为"什么时候该有声"跟"画面出来了"是同一件事，
/// 而 `Table::hold` 正好就是那个开关（发牌前一直是 true）。
pub fn start_bed(
    mut commands: Commands,
    time: Res<Time>,
    table: Res<crate::play::Table>,
    mut amb: ResMut<Ambience>,
) {
    if amb.started || table.hold || !amb.enabled || amb.handles.is_empty() {
        return;
    }
    amb.started = true;
    amb.start_at = time.elapsed_secs();
    for (layer, handle) in amb.handles().iter().enumerate() {
        for voice in 0..VOICES {
            let speed = if voice == 0 { 1.0 } else { DETUNE };
            commands.spawn((
                AudioPlayer::new(handle.clone()),
                // 从 0 起：`update_bed` 一帧一帧把它推到目标音量，等于淡入
                PlaybackSettings::LOOP
                    .with_volume(Volume::Linear(0.0))
                    .with_speed(speed),
                AmbienceVoice { layer },
            ));
        }
    }
    info!(
        "环境声：三层起来了（{}），{} s 淡入",
        LAYERS
            .iter()
            .map(|b| format!(
                "{} {:.2}s {:.1} LUFS {:+.0} dB",
                b.path.rsplit('/').next().unwrap_or("?"),
                b.loop_secs,
                b.lufs,
                b.gain_db
            ))
            .collect::<Vec<_>>()
            .join(" / "),
        FADE_IN
    );
}

/// 每帧把音量推到该有的值。
///
/// 必须每帧写：慢包络、淡入、让路都是时间的函数，只在"事件发生时"写一次的话，
/// 听到的是一条直线。
pub fn update_bed(
    time: Res<Time>,
    mix: Res<Mix>,
    mut amb: ResMut<Ambience>,
    mut sinks: Query<(&AmbienceVoice, &mut AudioSink)>,
    mut trace_at: Local<f32>,
) {
    if !amb.started {
        return;
    }
    let now = time.elapsed_secs();
    let elapsed = now - amb.start_at;
    let fade = fade_in(elapsed);
    let target = if amb.enabled {
        duck_target(now, amb.voice_until)
    } else {
        0.0
    };
    let tau = if target < amb.duck { DUCK_ATTACK } else { DUCK_RELEASE };
    amb.duck = approach(amb.duck, target, time.delta_secs(), tau);

    let mut levels = [0.0f32; 3];
    for (voice, mut sink) in &mut sinks {
        if voice.layer >= LAYERS.len() {
            continue;
        }
        let level = layer_level(voice.layer, elapsed, mix.ambience, fade, amb.duck);
        levels[voice.layer] = level;
        sink.set_volume(Volume::Linear(level));
    }

    // 每 5 s 打一行：音量是一串数字在动，不打出来就只剩"我觉得听起来对"。
    // 用 Local 记时刻而不是另开资源：这一行只有诊断用。
    if crate::tuning::tuning().trace && elapsed - *trace_at >= 5.0 {
        *trace_at = elapsed;
        info!(
            "环境声 淡入 {fade:.2} 让路 {:.2}｜虫鸣 {:.3} 风叶 {:.3} 溪流 {:.3}（总音量 {:.2}）",
            amb.duck, levels[0], levels[1], levels[2], mix.ambience
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 每条循环的长度都该落在"够长、不重复"的区间里。
    #[test]
    fn 三层的循环长度各不相同() {
        assert_eq!(LAYERS.len(), LAYER_TUNE.len(), "调参数跟清单对不上");
        for b in LAYERS {
            assert!(
                (6.0..12.0).contains(&b.loop_secs),
                "{} 的循环 {:.2}s 不在预期范围",
                b.path,
                b.loop_secs
            );
            assert!(
                (b.lufs + 26.0).abs() < 0.15,
                "{} 的响度 {:.1} LUFS 没落到 -26",
                b.path,
                b.lufs
            );
        }
        // 三条长度一样的话，循环的"图案"会一起重复
        let mut secs: Vec<f32> = LAYERS.iter().map(|b| b.loop_secs).collect();
        secs.sort_by(f32::total_cmp);
        for pair in secs.windows(2) {
            assert!(pair[1] - pair[0] > 0.5, "两条循环太接近：{pair:?}");
        }
    }

    /// 素材得真的在 `assets/` 里 —— 清单是生成的，路径拼错了只有运行时才哑。
    #[test]
    fn 素材文件都在() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets");
        for b in LAYERS {
            let path = root.join(b.path);
            let len = std::fs::metadata(&path)
                .unwrap_or_else(|e| panic!("{} 读不到：{e}", path.display()))
                .len();
            assert!(len > 40_000, "{} 只有 {len} 字节，像是没生成", path.display());
        }
    }

    /// 淡入：起点是 0、中点是 0.5、`FADE_IN` 之后是 1，而且单调。
    #[test]
    fn 淡入是渐进的() {
        assert_eq!(fade_in(0.0), 0.0);
        assert!((fade_in(FADE_IN / 2.0) - 0.5).abs() < 1e-5);
        assert_eq!(fade_in(FADE_IN), 1.0);
        assert_eq!(fade_in(FADE_IN * 3.0), 1.0, "过了淡入就该稳住");
        let mut last = -1.0;
        for i in 0..=32 {
            let v = fade_in(i as f32 * FADE_IN / 32.0);
            assert!(v >= last, "淡入不能回头：{v} < {last}");
            last = v;
        }
    }

    /// 念牌期间让路，念完 1.0；平滑之后不会一步跳过去。
    #[test]
    fn 念牌时让路() {
        let now = 10.0;
        assert_eq!(duck_target(now, now + 0.5), DUCK_DEPTH);
        assert_eq!(duck_target(now, now), 1.0);
        // 0.25 s 里：压下去走了大半，抬起来才走两成 —— 攻击得比释放快
        let span = 1.0 - DUCK_DEPTH;
        let down = (1.0 - approach(1.0, DUCK_DEPTH, 0.25, DUCK_ATTACK)) / span;
        let up = (approach(DUCK_DEPTH, 1.0, 0.25, DUCK_RELEASE) - DUCK_DEPTH) / span;
        assert!(down > 0.6, "0.25 s 该压下六成以上：{down:.2}");
        assert!(up < 0.3, "0.25 s 只该抬起三成以内：{up:.2}");
        assert!(down > up * 1.5, "攻击要比释放快一倍以上：{down:.2} vs {up:.2}");
    }

    /// 慢包络的周期互不通约 —— 不然三层会一起涨落，等于有了一个新的、更明显的周期。
    #[test]
    fn 三个呼吸周期不共振() {
        for (i, a) in LAYER_TUNE.iter().enumerate() {
            for b in &LAYER_TUNE[i + 1..] {
                let ratio = a.0 / b.0;
                for k in 1..=8 {
                    let near = |target: f32| (ratio - target).abs() / target < 0.02;
                    assert!(
                        !near(k as f32) && !near(1.0 / k as f32),
                        "周期 {:.1}s 和 {:.1}s 的比值 {ratio:.3} 太接近整数比",
                        a.0,
                        b.0
                    );
                }
            }
        }
    }

    /// 呼吸不越界，叠起来的最大音量也别大过设计值。
    #[test]
    fn 呼吸有界且总量不超设计() {
        let mut peak: f32 = 0.0;
        for i in 0..2000 {
            let t = i as f32 * 0.05;
            let mut total = 0.0;
            for (layer, tune) in LAYER_TUNE.iter().enumerate() {
                let b = breathe(layer, t);
                let depth = tune.2;
                assert!(
                    (b - 1.0).abs() <= depth + 1e-5,
                    "第 {layer} 层的呼吸越界：{b} （深度 {depth}）"
                );
                total += layer_level(layer, t, 0.62, 1.0, 1.0);
            }
            peak = peak.max(total);
        }
        // 三层的峰值不会同时出现（周期不通约），但连"同时顶到最高"这种最坏情况
        // 也只到 0.72 —— 给后面留出念牌音和牌声的余量，不会互相削顶
        assert!(peak < 0.75, "三层同时顶到最高也不该超过 0.75：{peak}");
    }

    /// 层与层的相对音量就是清单里写的那样：虫鸣最响，溪流最轻。
    #[test]
    fn 三层的相对音量() {
        let at = |layer: usize| layer_level(layer, 0.0, 1.0, 1.0, 1.0) / breathe(layer, 0.0);
        assert!(at(0) > at(1) && at(1) > at(2));
        // 风叶比虫鸣低 5 dB、溪流低 11 dB（照清单）
        assert!((20.0 * (at(1) / at(0)).log10() + 5.0).abs() < 0.01);
        assert!((20.0 * (at(2) / at(0)).log10() + 11.0).abs() < 0.01);
    }
}
