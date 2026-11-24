//! 把三条人声的预录台词烘出来（一次性，开发机上跑）。
//!
//! ```text
//! DEEPSEEK_API_KEY=... cargo run --release -p majiang-talk --example bake -- /tmp/talk
//! ```
//!
//! 为什么要有这一步：**家里那台电脑不会有 API key，也可能没网**。所以每类节拍
//! 至少要有两句现成的、跟联网时说的一模一样的音色的台词，随包发出去。
//! 这 44 条音频就是"牌搭子"的出厂嗓子。
//!
//! 台词本身在 `persona::SEATS[*].lines` 里 —— 不是这个例子里的字符串：
//! 那样两边会各说各的，测试也守不住"每类节拍都有预录"。
//!
//! 输出是 24 kHz / 16 bit / 单声道的 WAV（PCM，不是流式 WAV），
//! 由 `tools/bake-talk.sh` 转 ogg 并生成清单。

use std::path::PathBuf;

use majiang_talk::cache::wav;
use majiang_talk::net::{Http, Transport};
use majiang_talk::persona::SEATS;

fn main() {
    let out: PathBuf = std::env::args()
        .nth(1)
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/tmp/mj3d-talk"));
    let key = std::env::var("DEEPSEEK_API_KEY").expect("要么给 DEEPSEEK_API_KEY，要么别烘");
    std::fs::create_dir_all(&out).expect("建不了输出目录");
    let http = Http::new(key);

    let mut total = 0usize;
    let mut secs = 0.0f32;
    for p in SEATS {
        // 陈老师不走云端：他的短评是 qwen3 烘的（tools/bake-talk-chen.py）
        if p.seat == 3 {
            continue;
        }
        for (kind_key, lines) in p.lines {
            // 键不一定是节拍：出牌短评（danger/safe/late）也在这张表里，
            // 所以这里不再要求 `BeatKind::from_key` 认得出来（以前会直接 panic）
            // 键有两类：节拍（pong/kong/…）和"桶"（danger/hit/settle/tic/…）。
            // 只要不是空字符串就烘 —— 键的合法性由 `persona.rs` 的测试守。
            assert!(!kind_key.is_empty(), "台词表里有空键");
            for (i, line) in lines.iter().enumerate() {
                let pcm = match http.tts(line, p.voice, p.hints) {
                    Ok(p) => p,
                    Err(e) => {
                        eprintln!("{kind_key}「{line}」失败：{e}");
                        continue;
                    }
                };
                let file = out.join(format!("{}-{}-{}.wav", p.seat, kind_key, i));
                std::fs::write(&file, wav(&pcm.bytes, pcm.rate)).expect("写不了文件");
                let s = pcm.seconds();
                secs += s;
                total += 1;
                println!("{} {} {} {:.2}s {}", p.seat, kind_key, i, s / p.speed, line);
                assert!(
                    s / p.speed <= 3.0,
                    "这条念完超过 3 秒，字数上限没守住：{line}"
                );
                // 免费账号也有并发上限（50），一条一条来就不会 429
                std::thread::sleep(std::time::Duration::from_millis(120));
            }
        }
    }
    println!("共 {total} 条，原始总长 {secs:.1}s");
}
