//! 语音缓存：同一句话第二次出现直接读盘，几乎零延迟。
//!
//! 为什么值得存：实测一次 TTS 要 1.1~1.9 秒，而牌桌上的话术是有限的
//! （预录台词 44 句 + 常说的那些"这张我要了"）。第一次慢，之后白给。
//! JS 版当年就靠这一层把"每句 TTS 1.5 秒"压成了"听起来不卡"。
//!
//! 缓存键是 `音色 + 文本` 的哈希 —— 改了文案自然换新文件，不需要手动清。
//! 存的是**裸 PCM**（24 kHz / 16 bit / 单声道），不放 WAV 头：
//! 头是播放时现拼的（[`crate::net::wav`]），省 44 字节也省得两处格式不一致。

use std::path::PathBuf;

use sha2::{Digest, Sha256};

#[derive(Clone, Debug, Default)]
pub struct Cache {
    dir: Option<PathBuf>,
}

impl Cache {
    /// 没有目录 = 关掉缓存（测试、或者 HOME 都找不到的时候）。
    pub fn new(dir: Option<PathBuf>) -> Self {
        if let Some(d) = &dir {
            let _ = std::fs::create_dir_all(d);
        }
        Cache { dir }
    }

    pub fn default_dir() -> Option<PathBuf> {
        crate::worker::data_dir().map(|d| d.join("talk"))
    }

    pub fn enabled(&self) -> bool {
        self.dir.is_some()
    }

    pub fn key(text: &str, voice: &str) -> String {
        let mut h = Sha256::new();
        h.update(voice.as_bytes());
        h.update([0u8]);
        h.update(text.as_bytes());
        let digest = h.finalize();
        digest.iter().take(8).map(|b| format!("{b:02x}")).collect()
    }

    fn path(&self, text: &str, voice: &str) -> Option<PathBuf> {
        self.dir
            .as_ref()
            .map(|d| d.join(format!("{}.pcm", Self::key(text, voice))))
    }

    pub fn get(&self, text: &str, voice: &str) -> Option<Vec<u8>> {
        let p = self.path(text, voice)?;
        std::fs::read(p).ok().filter(|b| !b.is_empty())
    }

    pub fn put(&self, text: &str, voice: &str, pcm: &[u8]) -> Option<()> {
        let p = self.path(text, voice)?;
        std::fs::write(p, pcm).ok()?;
        Some(())
    }

    /// 超量就按"最老的先删"清一批（不引 LRU 库，够用了）。
    pub fn prune(&self, keep: usize) {
        let Some(dir) = &self.dir else { return };
        let Ok(rd) = std::fs::read_dir(dir) else {
            return;
        };
        let mut files: Vec<(std::time::SystemTime, PathBuf)> = rd
            .flatten()
            .filter(|e| e.path().extension().is_some_and(|x| x == "pcm"))
            .filter_map(|e| {
                let t = e.metadata().ok()?.modified().ok()?;
                Some((t, e.path()))
            })
            .collect();
        if files.len() <= keep {
            return;
        }
        files.sort_by_key(|(t, _)| *t);
        let drop = files.len() - keep;
        for (_, p) in files.into_iter().take(drop) {
            let _ = std::fs::remove_file(p);
        }
    }
}

/// 把 WAV 头拼在裸 PCM 前面（44 字节，标准线性 PCM）。
///
/// TTS 的 `format=pcm` 只回裸数据，`format=wav` 回的是**流式 WAV**：数据长度
/// 字段写 0（sox 会警告 "data length is unspecified"）。Bevy 的解码器读这种头
/// 各说各话，所以一律走 PCM + 自己拼头。
pub fn wav(pcm: &[u8], rate: u32) -> Vec<u8> {
    let channels: u16 = 1;
    let bits: u16 = 16;
    let byte_rate = rate * channels as u32 * bits as u32 / 8;
    let block_align = channels * bits / 8;
    let data_len = pcm.len() as u32;
    let mut out = Vec::with_capacity(44 + pcm.len());
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data_len).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes()); // PCM
    out.extend_from_slice(&channels.to_le_bytes());
    out.extend_from_slice(&rate.to_le_bytes());
    out.extend_from_slice(&byte_rate.to_le_bytes());
    out.extend_from_slice(&block_align.to_le_bytes());
    out.extend_from_slice(&bits.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_len.to_le_bytes());
    out.extend_from_slice(pcm);
    out
}

/// 这段 PCM 有多长（秒）。
pub fn seconds(pcm: &[u8], rate: u32) -> f32 {
    if rate == 0 {
        return 0.0;
    }
    pcm.len() as f32 / (rate as f32 * 2.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 存得下读得回() {
        let dir = std::env::temp_dir().join(format!("mj3d-cache-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let c = Cache::new(Some(dir.clone()));
        assert!(c.get("这张我要了", "tide").is_none());
        c.put("这张我要了", "tide", &[1, 2, 3, 4]).unwrap();
        assert_eq!(c.get("这张我要了", "tide").unwrap(), vec![1, 2, 3, 4]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// 键必须跟音色走：同一句话老炮和老陈的声音是两个文件。
    #[test]
    fn 键跟音色走() {
        assert_ne!(Cache::key("要", "tide"), Cache::key("要", "stella"));
        assert_eq!(Cache::key("要", "tide"), Cache::key("要", "tide"));
    }

    /// WAV 头要能被 sox/rodio 认出来：长度字段必须是真实值（不是 0）。
    #[test]
    fn wav_头写对了长度() {
        let pcm = vec![0u8; 4800]; // 0.1 秒 @ 24k 单声道 16 位
        let w = wav(&pcm, 24_000);
        assert_eq!(&w[0..4], b"RIFF");
        assert_eq!(&w[8..12], b"WAVE");
        assert_eq!(
            u32::from_le_bytes(w[4..8].try_into().unwrap()) as usize,
            36 + 4800
        );
        assert_eq!(
            u32::from_le_bytes(w[40..44].try_into().unwrap()) as usize,
            4800
        );
        assert_eq!(w.len(), 44 + 4800);
        assert!((seconds(&pcm, 24_000) - 0.1).abs() < 1e-6);
    }

    #[test]
    fn 没目录就是关掉缓存() {
        let c = Cache::new(None);
        assert!(!c.enabled());
        assert!(c.get("要", "tide").is_none());
        c.prune(10);
    }
}
