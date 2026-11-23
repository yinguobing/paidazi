//! 把渲染出来的帧**直接 pipe 给 ffmpeg**（不落 PNG、不经过合成器）。
//!
//! 为什么不用截屏工具：
//! - `wf-recorder` 在本机不可用（compositor 不支持 wlr-screencopy）；
//! - 引擎的 `save_to_disk` 每帧要压 PNG（1920x1440 约 3.3 MB、吞吐掉到 ~1 帧/秒）；
//! - 而**裸读回**（`Screenshot` 收到 `ScreenshotCaptured` 直接拿 RGBA）实测能跑满
//!   60 帧/秒（1920x1440×4 = 11 MB/帧，约 660 MB/s）。瓶颈是 PNG 编码，不是读回。
//!
//! 用法：
//!   MJ3D_PIPE=/tmp/06.mp4 MJ3D_PIPE_FRAMES=420 ./majiang-app
//!
//! 说明：这里只出**画面**。声音走 `tools/shoot.sh` 里的 parec（同一段时间），
//! 或者干脆整片静音——合成器那一层拿不到，引擎里也没有"离线混音"的出口。

use bevy::prelude::*;
use bevy::render::view::screenshot::{Screenshot, ScreenshotCaptured};
use std::collections::BTreeMap;
use std::io::Write;
use std::process::{Command, Stdio};
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};
use std::thread::JoinHandle;

/// 录制状态：ffmpeg 子进程、待写的帧、已请求/已写出的编号。
#[derive(Resource)]
pub struct FramePipe {
    out: String,
    /// 写线程：拿到一帧就写 ffmpeg，**绝不在渲染线程上阻塞**
    tx: Option<SyncSender<Vec<u8>>>,
    writer: Option<JoinHandle<()>>,
    /// 最多请求多少帧（0 = 不限，直到进程退出）
    limit: u64,
    /// 开头的帧丢掉：前几帧是黑屏/首帧管线，录进去就是"闪黑"
    skip: u64,
    /// 已经请求过的帧数
    requested: u64,
    /// 下一个该写进 ffmpeg 的编号（保证顺序）
    next_write: u64,
    /// 已经收到但还不能写的帧（等前面的）
    buffered: BTreeMap<u64, Vec<u8>>,
    wrote: u64,
    /// 收尾过了（管道已关、ffmpeg 已退出）
    closed: bool,
    /// 因为队列满被丢掉的帧（录制跟不上渲染）
    dropped: u64,
    /// 参数自相矛盾（`FRAMES <= SKIP`）：一帧都不会写，直接收尾退出
    broken: bool,
    /// ffmpeg 挂了（写线程置位，主线程据此不再傻等）
    failed: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

impl FramePipe {
    pub fn from_env() -> Option<FramePipe> {
        let out = std::env::var("MJ3D_PIPE").ok()?;
        let limit = std::env::var("MJ3D_PIPE_FRAMES")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(0);
        let skip: u64 = std::env::var("MJ3D_PIPE_SKIP")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(6);
        // `MJ3D_PIPE_FRAMES` 比 `MJ3D_PIPE_SKIP` 还小：要的帧全在"丢掉的头部"里，
        // `push` 每一帧都在 `id < skip` 处早退，`next_write` 永远不前进 ——
        // 进程挂在那儿，外面等视频的脚本也跟着挂。这种参数直接当失败处理。
        let broken = limit > 0 && limit <= skip;
        if broken {
            bevy::log::error!(
                "录制参数矛盾：MJ3D_PIPE_FRAMES={limit} ≤ MJ3D_PIPE_SKIP={skip}，一帧都不会写（不会有文件）"
            );
        }
        Some(FramePipe {
            out,
            broken,
            failed: std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
            tx: None,
            writer: None,
            limit,
            skip,
            requested: 0,
            // 开头要丢掉的帧不会进队列，所以写指针得从 skip 开始，
            // 否则永远在等 id=0 那帧（它被丢了）——第一次录制就卡在这儿
            next_write: skip,
            buffered: BTreeMap::new(),
            wrote: 0,
            closed: broken,
            dropped: 0,
        })
    }

    fn ensure_ffmpeg(&mut self, w: u32, h: u32) {
        if self.tx.is_some() {
            return;
        }
        let fps = std::env::var("MJ3D_PIPE_FPS").unwrap_or_else(|_| "60".into());
        // 默认走 NVENC（GPU 编码）：x264 realtime 在 1440p60 上很容易跟不上，
        // 一跟不上写管道就阻塞，整个渲染线程卡住 —— 第一次拍摄就卡在画面上。
        let encoder = std::env::var("MJ3D_PIPE_ENCODER").unwrap_or_else(|_| "nvenc".into());
        let mut cmd = Command::new("ffmpeg");
        cmd.args([
            "-y",
            "-hide_banner",
            "-loglevel",
            "error",
            "-f",
            "rawvideo",
            "-pix_fmt",
            "rgba",
            "-s",
            &format!("{w}x{h}"),
            "-r",
            &fps,
            "-i",
            "-",
            "-an",
        ]);
        if encoder == "x264" {
            cmd.args(["-c:v", "libx264", "-preset", "veryfast", "-crf", "16"]);
        } else {
            cmd.args([
                "-c:v",
                "h264_nvenc",
                "-preset",
                "p5",
                "-rc",
                "vbr",
                "-cq",
                "19",
                "-b:v",
                "0",
            ]);
        }
        cmd.args(["-pix_fmt", "yuv420p", "-movflags", "+faststart", &self.out]);
        let mut child = cmd
            .stdin(Stdio::piped())
            .spawn()
            .expect("起不了 ffmpeg（PATH 里没有？）");
        let mut stdin = child.stdin.take().expect("ffmpeg stdin");
        // 有界队列：渲染线程只 try_send，满了就这一帧不要（宁可丢帧也不卡画面）
        let (tx, rx): (SyncSender<Vec<u8>>, Receiver<Vec<u8>>) = sync_channel(16);
        let failed = self.failed.clone();
        let writer = std::thread::spawn(move || {
            let mut wrote = 0u64;
            let mut pipe_broke = false;
            while let Ok(frame) = rx.recv() {
                if stdin.write_all(&frame).is_err() {
                    pipe_broke = true;
                    break;
                }
                wrote += 1;
            }
            drop(stdin); // EOF → ffmpeg 收尾
            // **退出码不能丢**：ffmpeg 起来就死（没有 nvenc、参数写错、路径不可写）
            // 的时候，以前这里什么都不看，脚本拿到的是一句"录制完成"和一个 0 字节文件。
            match child.wait() {
                Ok(status) if status.success() => {
                    bevy::log::info!("录制管道：写线程收工，共 {wrote} 帧");
                }
                Ok(status) => {
                    failed.store(true, std::sync::atomic::Ordering::Relaxed);
                    bevy::log::error!(
                        "录制管道：ffmpeg 退出码 {status}（只写了 {wrote} 帧，视频不完整）"
                    );
                }
                Err(err) => {
                    failed.store(true, std::sync::atomic::Ordering::Relaxed);
                    bevy::log::error!("录制管道：等不到 ffmpeg 退出（{err}）");
                }
            }
            if pipe_broke {
                failed.store(true, std::sync::atomic::Ordering::Relaxed);
                bevy::log::error!("录制管道：写 ffmpeg 的 stdin 断了（只写了 {wrote} 帧）");
            }
        });
        self.tx = Some(tx);
        self.writer = Some(writer);
        info!("录制管道：ffmpeg {w}x{h} · {encoder} → {}", self.out);
    }

    /// 收到一帧：按编号排队，凑齐连续的才写出去（读回是异步的，可能乱序）。
    fn push(&mut self, id: u64, w: u32, h: u32, data: Vec<u8>) {
        if self.failed() {
            // ffmpeg 已经死了：收尾（报错 + 让进程退出），别再往队列里塞
            if !self.closed {
                self.finish();
            }
            return;
        }
        if id < self.skip {
            return; // 开头的黑帧不要
        }
        self.ensure_ffmpeg(w, h);
        if id == self.skip && self.wrote == 0 {
            // 给外面的脚本一个"开始录了"的信号：录音要跟这一帧对齐
            info!("录制开始：第一帧已写入");
        }
        self.buffered.insert(id, data);
        while let Some(frame) = self.buffered.remove(&self.next_write) {
            let sent = self
                .tx
                .as_ref()
                .is_some_and(|tx| tx.try_send(frame).is_ok());
            if !sent {
                // 队列满了：丢掉这一帧（渲染继续，画面不卡）
                self.dropped += 1;
            } else {
                self.wrote += 1;
            }
            self.next_write += 1;
        }
        // 收尾看"请求过的帧都处理完了"，不是"写出去的帧数"：
        // 队列满时丢帧会让 wrote 永远追不上 limit，进程就永远不退出。
        if self.limit > 0 && self.next_write >= self.limit {
            self.finish();
        }
    }

    /// ffmpeg 已经挂了？（写线程置的位）
    fn failed(&self) -> bool {
        self.failed.load(std::sync::atomic::Ordering::Relaxed)
    }

    /// 收工：关掉 stdin，ffmpeg 会自己收尾写 moov。
    fn finish(&mut self) {
        if self.tx.is_none() {
            return;
        }
        self.tx = None; // drop 掉发送端 → 写线程退出 → 关 stdin
        if let Some(writer) = self.writer.take() {
            let _ = writer.join();
        }
        if self.failed() {
            bevy::log::error!(
                "录制管道：ffmpeg 中途失败，{} 没有写完成（发出 {} 帧、丢弃 {} 帧）",
                self.out,
                self.wrote,
                self.dropped
            );
        } else {
            info!(
                "录制管道：发出 {} 帧，丢弃 {} 帧（队列满）→ {}",
                self.wrote, self.dropped, self.out
            );
        }
        self.closed = true;
    }
}

/// 拍够了就自己退出：`MJ3D_PIPE_FRAMES` 是"这一条镜头多少帧"，
/// 拍完让进程退出，外面的脚本才知道什么时候停录音、收工。
pub fn exit_when_done(pipe: Option<Res<FramePipe>>, mut exit: MessageWriter<AppExit>) {
    if let Some(pipe) = pipe
        && pipe.closed
    {
        // 录制失败就用**非 0 退出码**退：`tools/shoot.sh` 这类脚本靠它判断
        // "这一条到底录成了没有"。以前一律 Success，ffmpeg 起来就死也照样报成功，
        // 拿到的是 0 字节文件。
        if pipe.broken || pipe.failed() {
            bevy::log::error!("录制失败：{} 不可用，退出码 1", pipe.out);
            exit.write(AppExit::error());
        } else {
            exit.write(AppExit::Success);
        }
    }
}

/// 每帧要一张截图；读回来的数据交给 `FramePipe` 排队写盘。
pub fn request_frames(mut commands: Commands, pipe: Option<ResMut<FramePipe>>) {
    let Some(mut pipe) = pipe else {
        return;
    };
    if pipe.limit > 0 && pipe.requested >= pipe.limit {
        return;
    }
    // 积压太多就先别请求（读回比编码快时会发生）
    if pipe.buffered.len() > 24 {
        return;
    }
    let id = pipe.requested;
    pipe.requested += 1;
    commands.spawn(Screenshot::primary_window()).observe(
        move |ev: On<ScreenshotCaptured>, mut pipe: ResMut<FramePipe>| {
            let Some(bytes) = ev.image.data.as_ref() else {
                return;
            };
            let (w, h) = (ev.image.width(), ev.image.height());
            pipe.push(id, w, h, bytes.clone());
        },
    );
}
