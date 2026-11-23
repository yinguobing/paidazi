//! 录音：**按住 V 说话，松手识别**。
//!
//! 为什么单独一个模块：`cpal::Stream` 不是 `Send`（它挂着音频回调），
//! 而 Bevy 的资源必须 `Send + Sync`。所以设备流关在一个线程里，
//! 外面只留一个命令通道和一块共享缓冲 —— 主线程永远不碰音频设备。
//!
//! 格式：设备给什么就录什么（一般是 48 kHz 单声道 f32），回调里直接转成
//! 16 位、只取第一声道。ASR 接受 8k~48k 的 16 位 PCM WAV，不需要重采样。
//!
//! 隐私：**只在按住的那几秒录**，松手就交给 ASR，不落盘、不后台监听。

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender};
use std::sync::{Arc, Mutex};

use bevy::prelude::*;

/// 说一句话的最短时长（秒）：短于这个就当"按错了"，不浪费一次 ASR。
const MIN_SECONDS: f32 = 0.35;

#[derive(Resource)]
pub struct Recorder {
    tx: Sender<Cmd>,
    buf: Arc<Mutex<Vec<i16>>>,
    recording: Arc<AtomicBool>,
    pub rate: u32,
    /// 设备打开了吗（没有麦克风时，按 V 只会弹一句提示）
    pub ready: bool,
}

#[derive(Debug)]
enum Cmd {
    Start,
    Stop,
}

impl Recorder {
    /// 起一个录音线程。设备打不开（没麦克风、没权限）时返回 `ready = false` 的实例 ——
    /// **游戏照常能玩**，只是按 V 不响应。
    pub fn new() -> Self {
        let (tx, rx) = std::sync::mpsc::channel::<Cmd>();
        let buf = Arc::new(Mutex::new(Vec::new()));
        let recording = Arc::new(AtomicBool::new(false));
        let (rate_tx, rate_rx) = std::sync::mpsc::channel::<Option<u32>>();

        let buf2 = buf.clone();
        let rec2 = recording.clone();
        std::thread::Builder::new()
            .name("voice-in".into())
            .spawn(move || {
                match open_stream(buf2, rec2, &rx) {
                    Ok((rate, stream)) => {
                        let _ = rate_tx.send(Some(rate));
                        // 流必须活到线程结束：把它留在这个作用域里
                        let _keep = stream;
                        // 通道关掉（进程退出）就结束；其余命令在 `start/stop`
                        // 里已经通过共享缓冲生效，这里只是把流"钉"在这个线程里
                        while rx.recv().is_ok() {}
                    }
                    Err(err) => {
                        let _ = rate_tx.send(None);
                        eprintln!("[voice-in] 打不开麦克风：{err}（按 V 不会有反应）");
                    }
                }
            })
            .ok();

        // 给设备一点时间；拿不到就当作没有麦克风
        let rate = rate_rx
            .recv_timeout(std::time::Duration::from_millis(500))
            .ok()
            .flatten();
        Recorder {
            tx,
            buf,
            recording,
            rate: rate.unwrap_or(48_000),
            ready: rate.is_some(),
        }
    }

    pub fn start(&self) {
        if !self.ready {
            return;
        }
        if let Ok(mut b) = self.buf.lock() {
            b.clear();
        }
        self.recording.store(true, Ordering::SeqCst);
        let _ = self.tx.send(Cmd::Start);
    }

    /// 松手：把这一句封成 WAV。太短（按错）返回 `None`。
    pub fn stop(&self) -> Option<Vec<u8>> {
        if !self.ready {
            return None;
        }
        self.recording.store(false, Ordering::SeqCst);
        let _ = self.tx.send(Cmd::Stop);
        let samples = self.buf.lock().ok()?.clone();
        let seconds = samples.len() as f32 / self.rate as f32;
        if seconds < MIN_SECONDS {
            return None;
        }
        let mut pcm = Vec::with_capacity(samples.len() * 2);
        for s in samples {
            pcm.extend_from_slice(&s.to_le_bytes());
        }
        Some(majiang_talk::cache::wav(&pcm, self.rate))
    }

    /// 正在录吗（界面上可以显示一个红点，先不做）。
    pub fn recording(&self) -> bool {
        self.recording.load(Ordering::SeqCst)
    }
}

impl Default for Recorder {
    fn default() -> Self {
        Recorder::new()
    }
}

/// 在这个线程里开设备、跑回调。返回采样率和流本身（流必须活着）。
fn open_stream(
    buf: Arc<Mutex<Vec<i16>>>,
    recording: Arc<AtomicBool>,
    rx: &Receiver<Cmd>,
) -> Result<(u32, cpal::Stream), String> {
    use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};

    let host = cpal::default_host();
    let device = host
        .default_input_device()
        .ok_or_else(|| "没有默认输入设备".to_string())?;
    let config = device
        .default_input_config()
        .map_err(|e| format!("读不到默认输入配置（{e}）"))?;
    let rate = config.sample_rate();
    let channels = config.channels() as usize;

    let err_fn = |e: cpal::StreamError| eprintln!("[voice-in] 设备出错：{e}");

    let stream = match config.sample_format() {
        cpal::SampleFormat::F32 => {
            let b = buf.clone();
            let r = recording.clone();
            device
                .build_input_stream(
                    &config.into(),
                    move |data: &[f32], _: &_| {
                        if r.load(Ordering::Relaxed)
                            && let Ok(mut b) = b.lock()
                        {
                            for frame in data.chunks(channels) {
                                let v = (frame[0].clamp(-1.0, 1.0) * i16::MAX as f32) as i16;
                                b.push(v);
                            }
                        }
                    },
                    err_fn,
                    None,
                )
                .map_err(|e| format!("建流失败（{e}）"))?
        }
        cpal::SampleFormat::I16 => {
            let b = buf.clone();
            let r = recording.clone();
            device
                .build_input_stream(
                    &config.into(),
                    move |data: &[i16], _: &_| {
                        if r.load(Ordering::Relaxed)
                            && let Ok(mut b) = b.lock()
                        {
                            for frame in data.chunks(channels) {
                                b.push(frame[0]);
                            }
                        }
                    },
                    err_fn,
                    None,
                )
                .map_err(|e| format!("建流失败（{e}）"))?
        }
        other => return Err(format!("不支持的采样格式 {other:?}")),
    };
    stream.play().map_err(|e| format!("启动失败（{e}）"))?;
    let _ = rx;
    Ok((rate, stream))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// WAV 头 + 16 位样本：ASR 那边认的是这个格式。
    #[test]
    fn 封出来的_wav_是_16_位单声道() {
        let pcm: Vec<i16> = vec![0, 100, -100, 32767, -32768];
        let mut bytes = Vec::new();
        for s in &pcm {
            bytes.extend_from_slice(&s.to_le_bytes());
        }
        let wav = majiang_talk::cache::wav(&bytes, 24_000);
        assert_eq!(&wav[0..4], b"RIFF");
        assert_eq!(u16::from_le_bytes(wav[20..22].try_into().unwrap()), 1); // channels
        assert_eq!(u32::from_le_bytes(wav[24..28].try_into().unwrap()), 24_000);
        assert_eq!(u16::from_le_bytes(wav[34..36].try_into().unwrap()), 16);
        assert_eq!(wav.len(), 44 + pcm.len() * 2);
    }
}
