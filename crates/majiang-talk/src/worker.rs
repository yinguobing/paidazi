//! 两个线程：一个写字，一个念。
//!
//! ```text
//! 主线程 ──Job──► [W1 LLM] ──text──► [W2 TTS] ──Ready──► 主线程（try_recv）
//! ```
//!
//! 为什么是两个而不是一个：TTS 念第 N 句的时候，LLM 已经在写第 N+1 句。
//! 碰完接报听这种连发，串行会白等一整轮。
//!
//! 为什么不是 async：这两件事都是"发一个请求、收一个结果"，两个阻塞线程
//! （各一个 `recv`）就够。引 tokio 要多编二十几个 crate，还会让"谁在等"变模糊。
//!
//! **主线程只做 `poll()`（非阻塞 `try_recv`）。** 这条是这个模块存在的理由：
//! 牌局一秒都不能等这几句话。

use std::sync::Arc;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, Sender};
use std::time::Duration;

use crate::beat::Beat;
use crate::cache::Cache;
use crate::net::{Pcm, Transport};
use crate::persona::Persona;
use crate::prompt::{self, Facts};
use crate::{MAX_SECONDS, sanitize};

/// 这一句是"牌桌上的事"还是"回玩家的话"。
#[derive(Clone, Debug)]
pub enum Kind {
    /// 节拍（碰/杠/胡/荒庄…）
    Beat,
    /// 接话：玩家说了 `heard`，这个座位回一句
    Reply { heard: String },
    /// 判定器已经写好的一句话：**只念、不再问模型**。
    ///
    /// 判定驱动那套（`MJ3D_GATE=judge`）里，"说什么"已经由看局势的那一层定了；
    /// 这里再过一遍收口（脏话、听口、字数）就送去合成。再问一次模型只会得到
    /// 另一句话，把判定器的判断作废。
    Verdict { text: String },
}

/// 一次"要说的话"。
#[derive(Clone, Debug)]
pub struct Job {
    pub kind: Kind,
    pub beat: Beat,
    pub persona: Persona,
    pub facts: Facts,
    /// 最近说过的两三句（防复读）
    pub recent: Vec<String>,
    /// 桌上有人报听了吗（报了，聊"听"就不算泄露）
    pub declared_any: bool,
    /// 代次：换局之后旧的一律作废
    pub epoch: u32,
}

/// 音频准备好了。
#[derive(Clone, Debug)]
pub struct Ready {
    pub beat: Beat,
    /// 实际要说的话（已经在收口层过了一遍）
    pub text: String,
    pub pcm: Pcm,
    /// 这句从哪来：缓存命中还是现合成（日志要分得清，否则"为什么这么快"没法解释）
    pub source: Source,
}

impl Ready {
    pub fn seconds(&self) -> f32 {
        self.pcm.seconds()
    }

    /// 超过 3 秒就得靠播放端提速压回来。
    pub fn too_long(&self) -> bool {
        self.seconds() > MAX_SECONDS
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    Cache,
    Live,
}

impl Source {
    pub fn name(self) -> &'static str {
        match self {
            Source::Cache => "缓存",
            Source::Live => "合成",
        }
    }
}

/// 计数器（`MJ3D_TALK_LOG=1` 时随手能打出来）。
#[derive(Debug, Default)]
pub struct TalkStats {
    pub asked: AtomicU64,
    pub written: AtomicU64,
    pub silent: AtomicU64,
    pub rejected: AtomicU64,
    pub failed: AtomicU64,
    pub cache_hits: AtomicU64,
    /// 端到端毫秒数之和 / 计数（用来算平均"想"多久）
    pub ms_sum: AtomicU64,
    pub ms_count: AtomicU64,
}

impl TalkStats {
    pub fn inc(c: &AtomicU64) {
        c.fetch_add(1, Ordering::Relaxed);
    }

    pub fn get(c: &AtomicU64) -> u64 {
        c.load(Ordering::Relaxed)
    }

    /// 平均端到端延迟（秒）。一条都没说成时是 0。
    pub fn avg_seconds(&self) -> f32 {
        let n = Self::get(&self.ms_count);
        if n == 0 {
            0.0
        } else {
            Self::get(&self.ms_sum) as f32 / n as f32 / 1000.0
        }
    }
}

/// 说话的把手。`spawn` 之后主线程只有 `say` / `poll` 两个动作。
pub struct Talk {
    tx: Option<Sender<Job>>,
    /// `mpsc::Receiver` 不是 `Sync`，而 Bevy 的资源必须 `Send + Sync`。
    /// 这里加一把锁不是为了并发 —— 只有一个读者（主线程），只是满足类型要求。
    rx: std::sync::Mutex<Receiver<Ready>>,
    /// "听成了什么" 单独一条通道：它比音频先回来（ASR 不合成）
    heard_rx: std::sync::Mutex<Receiver<String>>,
    heard_tx: Sender<String>,
    transport: Arc<dyn Transport>,
    epoch: Arc<AtomicU32>,
    stats: Arc<TalkStats>,
}

impl Talk {
    /// 起两个线程。`transport` 负责网络，`cache` 负责"第二次白给"。
    pub fn spawn(transport: Arc<dyn Transport>, cache: Cache) -> Self {
        let (job_tx, job_rx) = std::sync::mpsc::channel::<Job>();
        let (text_tx, text_rx) = std::sync::mpsc::channel::<(Job, String, std::time::Instant)>();
        let (ready_tx, ready_rx) = std::sync::mpsc::channel::<Ready>();
        let (heard_tx, heard_rx) = std::sync::mpsc::channel::<String>();
        let epoch = Arc::new(AtomicU32::new(0));
        let stats = Arc::new(TalkStats::default());

        // W1：写字
        {
            let epoch = epoch.clone();
            let stats = stats.clone();
            let transport = transport.clone();
            std::thread::Builder::new()
                .name("talk-llm".into())
                .spawn(move || {
                    while let Ok(job) = job_rx.recv() {
                        if job.epoch != epoch.load(Ordering::Relaxed) {
                            continue;
                        }
                        let started = std::time::Instant::now();
                        // 判定器写好的句子：不过模型，直接收口 → 合成
                        if let Kind::Verdict { text } = &job.kind {
                            let max = job.beat.chars.max(1);
                            match sanitize::check_reply(text, max, job.declared_any) {
                                Ok(t) => {
                                    TalkStats::inc(&stats.written);
                                    if text_send(&text_tx, job, t, started).is_err() {
                                        break;
                                    }
                                }
                                Err(sanitize::Reject::Silent) => {
                                    TalkStats::inc(&stats.silent);
                                }
                                Err(rej) => {
                                    TalkStats::inc(&stats.rejected);
                                    eprintln!("[talk] 收口拦下一句判定：{rej:?} {text}");
                                }
                            }
                            continue;
                        }
                        let msgs = match &job.kind {
                            Kind::Beat => {
                                prompt::build(&job.persona, &job.beat, &job.facts, &job.recent)
                            }
                            Kind::Reply { heard } => {
                                prompt::build_reply(&job.persona, heard, &job.facts, &job.recent)
                            }
                            Kind::Verdict { .. } => unreachable!("上面已经处理过"),
                        };
                        match transport.chat(&msgs) {
                            Ok(raw) => {
                                let checked = match &job.kind {
                                    Kind::Beat => sanitize::check(
                                        &raw,
                                        job.beat.chars,
                                        &job.beat,
                                        job.declared_any,
                                    ),
                                    Kind::Reply { .. } => sanitize::check_reply(
                                        &raw,
                                        job.beat.chars,
                                        job.declared_any,
                                    ),
                                    Kind::Verdict { .. } => unreachable!("上面已经处理过"),
                                };
                                match checked {
                                    Ok(text) => {
                                        TalkStats::inc(&stats.written);
                                        if text_send(&text_tx, job, text, started).is_err() {
                                            break;
                                        }
                                    }
                                    Err(sanitize::Reject::Silent) => {
                                        TalkStats::inc(&stats.silent);
                                    }
                                    Err(_) => {
                                        TalkStats::inc(&stats.rejected);
                                        eprintln!("[talk] 收口拦下一句：{raw}");
                                    }
                                }
                            }
                            Err(err) => {
                                TalkStats::inc(&stats.failed);
                                eprintln!("[talk] 写字失败：{err}");
                            }
                        }
                    }
                })
                .expect("起不了 talk-llm 线程");
        }

        // W2：念
        {
            let epoch = epoch.clone();
            let stats = stats.clone();
            let transport = transport.clone();
            std::thread::Builder::new()
                .name("talk-tts".into())
                .spawn(move || {
                    while let Ok((job, text, started)) = text_rx.recv() {
                        if job.epoch != epoch.load(Ordering::Relaxed) {
                            continue;
                        }
                        let voice = job.persona.voice;
                        let cached = cache.get(&text, voice);
                        let (pcm, source) = match cached {
                            Some(bytes) => {
                                TalkStats::inc(&stats.cache_hits);
                                (
                                    Pcm {
                                        bytes,
                                        rate: 24_000,
                                    },
                                    Source::Cache,
                                )
                            }
                            None => match transport.tts(&text, voice, job.persona.hints) {
                                Ok(pcm) => {
                                    cache.put(&text, voice, &pcm.bytes);
                                    (pcm, Source::Live)
                                }
                                Err(err) => {
                                    TalkStats::inc(&stats.failed);
                                    eprintln!("[talk] 念不出来：{err}");
                                    continue;
                                }
                            },
                        };
                        if job.epoch != epoch.load(Ordering::Relaxed) {
                            continue;
                        }
                        stats
                            .ms_sum
                            .fetch_add(started.elapsed().as_millis() as u64, Ordering::Relaxed);
                        stats.ms_count.fetch_add(1, Ordering::Relaxed);
                        let ready = Ready {
                            beat: job.beat.clone(),
                            text,
                            pcm,
                            source,
                        };
                        if ready_tx.send(ready).is_err() {
                            break;
                        }
                    }
                })
                .expect("起不了 talk-tts 线程");
        }

        Talk {
            tx: Some(job_tx),
            rx: std::sync::Mutex::new(ready_rx),
            heard_rx: std::sync::Mutex::new(heard_rx),
            heard_tx,
            transport,
            epoch,
            stats,
        }
    }

    /// 交给后台。返回 false 表示线程已经没了（说话功能降级，不影响牌局）。
    pub fn say(&self, mut job: Job) -> bool {
        job.epoch = self.epoch.load(Ordering::Relaxed);
        TalkStats::inc(&self.stats.asked);
        match &self.tx {
            Some(tx) => tx.send(job).is_ok(),
            None => false,
        }
    }

    /// 主线程每帧调一次：拿到一句能播的就拿去播，拿不到就算了。
    pub fn poll(&self) -> Option<Ready> {
        self.rx.lock().ok()?.try_recv().ok()
    }

    /// 换局/换将/回主菜单：把正在写、正在念的通通作废。
    pub fn bump(&self) {
        self.epoch.fetch_add(1, Ordering::Relaxed);
    }

    pub fn stats(&self) -> &TalkStats {
        &self.stats
    }

    /// 把一段 WAV 丢给 ASR（开一个小线程，主线程不等）。
    ///
    /// 为什么不在 worker 线程里排队：ASR 是"玩家刚说完"这一件事，
    /// 排队等于让玩家等前面的台词写完。
    pub fn listen(&self, wav: Vec<u8>) -> bool {
        let transport = self.transport.clone();
        let sender = self.heard_tx.clone();
        std::thread::Builder::new()
            .name("talk-asr".into())
            .spawn(move || match transport.asr(&wav) {
                Ok(text) => {
                    let _ = sender.send(text);
                }
                Err(err) => eprintln!("[talk] 没听清：{err}"),
            })
            .is_ok()
    }

    /// 听成了什么（主线程每帧问一次）。
    pub fn poll_heard(&self) -> Option<String> {
        self.heard_rx.lock().ok()?.try_recv().ok()
    }
}

fn text_send(
    tx: &Sender<(Job, String, std::time::Instant)>,
    job: Job,
    text: String,
    started: std::time::Instant,
) -> Result<(), ()> {
    tx.send((job, text, started)).map_err(|_| ())
}

/// 数据目录（和 App 的 `paths::data` 同一个位置）。
///
/// 这里自己实现一遍而不是依赖 `majiang-app`：这个 crate 要能在没 Bevy 的环境里测。
pub fn data_dir() -> Option<std::path::PathBuf> {
    #[cfg(windows)]
    {
        let v = std::env::var_os("LOCALAPPDATA")?;
        return Some(std::path::PathBuf::from(v).join("majiang-3d"));
    }
    #[cfg(not(windows))]
    {
        if let Some(v) = std::env::var_os("XDG_DATA_HOME") {
            return Some(std::path::PathBuf::from(v).join("majiang-3d"));
        }
        let home = std::env::var_os("HOME")?;
        Some(std::path::PathBuf::from(home).join(".local/share/majiang-3d"))
    }
}

/// 等一句话出来（只给测试和 `talk-bench` 用 —— 游戏主循环里绝不许这样等）。
pub fn wait(talk: &Talk, timeout: Duration) -> Option<Ready> {
    let deadline = std::time::Instant::now() + timeout;
    while std::time::Instant::now() < deadline {
        if let Some(r) = talk.poll() {
            return Some(r);
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::beat::{Beat, BeatKind};
    use crate::net::{Error, Fake};
    use crate::prompt::SeatFact;
    use majiang_core::tile::Tile;

    fn facts() -> Facts {
        Facts {
            round: 1,
            circle: "东圈",
            dealer: 0,
            wall: 40,
            seats: std::array::from_fn(|i| SeatFact {
                name: ["你", "老炮", "苏苏", "老陈"][i],
                declared: false,
                melds: 0,
                score: 0,
            }),
        }
    }

    fn job(seat: usize) -> Job {
        let p = Persona::of(seat).unwrap();
        let mut beat = Beat::new(BeatKind::Pong, seat, 0.0, p.chars(BeatKind::Pong));
        beat.tile = Some(Tile::new(14));
        beat.chars = 8;
        Job {
            kind: Kind::Beat,
            beat,
            persona: p,
            facts: facts(),
            recent: vec![],
            declared_any: false,
            epoch: 0,
        }
    }

    /// 判定器写好的句子：**不再问模型**，直接合成。
    ///
    /// 这一条是判定驱动那套的地基 —— 如果它又去问一次模型，
    /// "值不值得说"的判断和"说什么"就分裂成两次独立生成。
    #[test]
    fn 判定的句子只念不再问模型() {
        let fake = Arc::new(Fake::ok("不该被用到的剧本"));
        let talk = Talk::spawn(fake.clone(), Cache::new(None));
        let mut j = job(1);
        j.kind = Kind::Verdict {
            text: "这巡还敢打生张".to_string(),
        };
        j.beat.kind = BeatKind::Reply;
        j.beat.chars = 20;
        assert!(talk.say(j));
        let ready = wait(&talk, Duration::from_secs(2)).expect("该念出来");
        assert_eq!(ready.text, "这巡还敢打生张");
        assert_eq!(
            fake.chat_calls.load(Ordering::SeqCst),
            0,
            "判定器定好的话不许再问模型"
        );
        assert_eq!(fake.tts_calls.load(Ordering::SeqCst), 1);
    }

    /// 判定器的句子照样过收口：没报听之前不许提别人的听口。
    #[test]
    fn 判定的句子也要过收口() {
        let fake = Arc::new(Fake::ok("不该被用到"));
        let talk = Talk::spawn(fake.clone(), Cache::new(None));
        let mut j = job(1);
        j.kind = Kind::Verdict {
            text: "他在等三六万".to_string(),
        };
        j.beat.kind = BeatKind::Reply;
        j.beat.chars = 20;
        j.declared_any = false;
        talk.say(j);
        assert!(wait(&talk, Duration::from_millis(300)).is_none());
        assert_eq!(fake.tts_calls.load(Ordering::SeqCst), 0);
        assert_eq!(TalkStats::get(&talk.stats().rejected), 1);
    }

    #[test]
    fn 一句话能说出口() {
        let talk = Talk::spawn(Arc::new(Fake::ok("要")), Cache::new(None));
        assert!(talk.say(job(1)));
        let ready = wait(&talk, Duration::from_secs(2)).expect("该出一句");
        assert_eq!(ready.text, "要");
        assert!((ready.seconds() - 0.5).abs() < 1e-3);
        assert_eq!(ready.source, Source::Live);
        assert_eq!(TalkStats::get(&talk.stats().written), 1);
    }

    /// 内容审核没过：不发音频，记一次 failed —— 但牌局照常。
    #[test]
    fn 审核拒绝就不出声() {
        let talk = Talk::spawn(
            Arc::new(Fake::new(
                vec![Ok(r#"{"say":"要"}"#.to_string())],
                vec![Err(Error::Rejected("Content Exists Risk".into()))],
            )),
            Cache::new(None),
        );
        talk.say(job(1));
        assert!(wait(&talk, Duration::from_millis(300)).is_none());
        std::thread::sleep(Duration::from_millis(50));
        assert_eq!(TalkStats::get(&talk.stats().failed), 1);
    }

    /// 换局之后，上一局的音频不许漏到新局里。
    #[test]
    fn 换局会清台() {
        // 慢后端：让请求"在路上"停一会儿，好在飞行中把它作废
        let slow = Arc::new(Fake::ok("要").with_delay(Duration::from_millis(120)));
        let talk = Talk::spawn(slow, Cache::new(None));
        talk.say(job(1));
        talk.bump();
        assert!(
            wait(&talk, Duration::from_millis(500)).is_none(),
            "上一次局的音频不许漏到新局里"
        );
    }

    /// 同一句话第二次直接读缓存，不再调 TTS。
    #[test]
    fn 第二次走缓存() {
        let dir = std::env::temp_dir().join(format!("mj3d-talk-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let fake = Arc::new(Fake::new(
            vec![
                Ok(r#"{"say":"要"}"#.to_string()),
                Ok(r#"{"say":"要"}"#.to_string()),
            ],
            vec![Ok(Pcm {
                bytes: vec![0u8; 24_000],
                rate: 24_000,
            })],
        ));
        let talk = Talk::spawn(fake.clone(), Cache::new(Some(dir.clone())));
        talk.say(job(1));
        let first = wait(&talk, Duration::from_secs(2)).expect("第一句");
        assert_eq!(first.source, Source::Live);
        // 给写盘一点时间
        std::thread::sleep(Duration::from_millis(50));
        talk.say(job(1));
        let second = wait(&talk, Duration::from_secs(2)).expect("第二句");
        assert_eq!(second.source, Source::Cache);
        assert_eq!(fake.tts_calls.load(Ordering::SeqCst), 1, "TTS 只该被调一次");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// 玩家说一句 → ASR 听成文字 → 这个座位接一句。
    ///
    /// 整条链都在后台：主线程只会依次拿到"听到了什么"和"音频"。
    #[test]
    fn 玩家说话_ai_接一句() {
        let fake = Arc::new(
            Fake::new(
                vec![Ok(r#"{"say":"我偏要碰"}"#.to_string())],
                vec![Ok(Pcm {
                    bytes: vec![0u8; 48_000],
                    rate: 24_000,
                })],
            )
            .with_asr("老炮你别碰"),
        );
        let talk = Talk::spawn(fake, Cache::new(None));
        assert!(talk.listen(vec![0u8; 3200]));

        // 先听到文字
        let deadline = std::time::Instant::now() + Duration::from_secs(2);
        let heard = loop {
            if let Some(t) = talk.poll_heard() {
                break t;
            }
            assert!(std::time::Instant::now() < deadline, "ASR 没回");
            std::thread::sleep(Duration::from_millis(5));
        };
        assert_eq!(heard, "老炮你别碰");

        // 再用这句话组一个"接话"任务
        let mut j = job(2);
        j.kind = Kind::Reply {
            heard: heard.clone(),
        };
        j.beat.kind = BeatKind::Reply;
        j.beat.chars = 11;
        assert!(talk.say(j));
        let ready = wait(&talk, Duration::from_secs(2)).expect("该接一句");
        assert_eq!(ready.text, "我偏要碰");
        assert!((ready.seconds() - 1.0).abs() < 1e-3);
    }

    /// 收口拦下来的句子不会送到 TTS（省一次钱，也省 1.5 秒）。
    #[test]
    fn 拦下来的句子不合成() {
        let fake = Arc::new(Fake::new(
            vec![Ok(r#"{"say":"他在等六万"}"#.to_string())],
            vec![],
        ));
        let talk = Talk::spawn(fake.clone(), Cache::new(None));
        talk.say(job(1));
        assert!(wait(&talk, Duration::from_millis(300)).is_none());
        assert_eq!(fake.tts_calls.load(Ordering::SeqCst), 0);
        assert_eq!(TalkStats::get(&talk.stats().rejected), 1);
    }
}
