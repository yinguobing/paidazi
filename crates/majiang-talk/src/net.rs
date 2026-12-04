//! 说话的两个后端接口：LLM 写字、TTS 出声。
//!
//! 只包一层 [`Transport`] 的原因：**测试里要能演"网络挂了"**。
//! 生产实现 [`Http`] 用 `ureq`（阻塞、rustls，不引 tokio），
//! 测试实现 [`Fake`] 直接返回脚本化的结果 —— 超时、审核拒绝、返回废话，
//! 都能在 `cargo test` 里稳定复现，不用真的等网络。
//!
//! 接口规格（2026-11-23 实测）：
//!
//! ```text
//! POST https://api.deepseek.com/chat/completions
//!   {"model":"deepseek-flash","thinking":{"type":"disabled"},
//!    "response_format":{"type":"json_object"},"max_tokens":64,...}
//!   → {"choices":[{"message":{"content":"{\"say\":\"...\"}"}}]}
//!
//! POST https://api.deepseek.com/v1/tools/tts
//!   {"text":"...","voice_id":"tide","format":"pcm"}
//!   → 裸 PCM，24 kHz / 16 bit / 单声道（响应头 audio/pcm; rate=24000; ...）
//! ```
//!
//! 注意 `format`：`wav` 回来的是**流式 WAV**，数据长度字段是 0；一律用 `pcm`
//! 自己拼头（[`crate::cache::wav`]）。

use std::time::Duration;

use crate::prompt::Messages;

/// 说话这条线上可能出的错。全部都可以"就这么算了"。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    /// 连不上 / 传输出错
    Network(String),
    /// 非 2xx（401 没 key、429 并发超限、503 忙 …）
    Status(u16, String),
    /// 内容审核没过（TTS 的 400 `Content Exists Risk`）—— 重试没有意义
    Rejected(String),
    /// 拼不出请求（理论上不会有）
    Bad(String),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Network(s) => write!(f, "网络：{s}"),
            Error::Status(c, s) => write!(f, "HTTP {c}：{s}"),
            Error::Rejected(s) => write!(f, "审核：{s}"),
            Error::Bad(s) => write!(f, "请求：{s}"),
        }
    }
}

/// 一段 PCM（裸数据 + 采样率）。24 kHz 单声道 16 位是 DeepSeek 的固定输出。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pcm {
    pub bytes: Vec<u8>,
    pub rate: u32,
}

impl Pcm {
    pub fn seconds(&self) -> f32 {
        crate::cache::seconds(&self.bytes, self.rate)
    }
}

/// 两个能力，一个 trait。测试实现见 [`Fake`]。
pub trait Transport: Send + Sync + 'static {
    /// 写一句话（返回模型给的原始文本，JSON 由收口层解析）。
    fn chat(&self, messages: &Messages) -> Result<String, Error>;
    /// 念一句话（返回裸 PCM）。`hints` 是方言（阿里云 `language_hints`）。
    fn tts(&self, text: &str, voice: &str, hints: Option<&str>) -> Result<Pcm, Error>;
    /// 把一段 WAV 听成文字（玩家按住 `V` 说的那句）。
    fn asr(&self, wav: &[u8]) -> Result<String, Error>;
}

// --- 生产实现 ---------------------------------------------------------

/// 真接口。`key` 是 DeepSeek API Key。
pub struct Http {
    #[cfg(feature = "net")]
    agent: ureq::Agent,
    #[cfg_attr(not(feature = "net"), allow(dead_code))]
    key: String,
    base: String,
}

impl Http {
    pub fn new(key: String) -> Self {
        // 超时是设计的一部分：说话迟到就别说，宁可不开口也不拖着一个请求。
        // 实测 LLM 0.8~1.3 s、TTS 1.1~1.9 s，给到 6 s 已经很宽容了。
        #[cfg(feature = "net")]
        let agent = ureq::AgentBuilder::new()
            .timeout_connect(Duration::from_millis(800))
            .timeout(Duration::from_secs(6))
            .user_agent(concat!("paidazi/", env!("CARGO_PKG_VERSION")))
            .build();
        Http {
            #[cfg(feature = "net")]
            agent,
            key,
            base: "https://api.deepseek.com".to_string(),
        }
    }

    /// 换 base（测试桩、代理、或者以后换自建网关）。
    pub fn with_base(mut self, base: impl Into<String>) -> Self {
        self.base = base.into();
        self
    }

    #[cfg(not(feature = "net"))]
    fn post_json(&self, _path: &str, _body: serde_json::Value) -> Result<Vec<u8>, Error> {
        // wasm / 无网络构建：说话链路整块关掉，调用方拿到的是"网络不可用"，
        // 跟真的断网走同一条错误处理路径（不 panic、不阻塞）。
        Err(Error::Network("这个构建没有联网能力".to_string()))
    }

    #[cfg(feature = "net")]
    fn post_json(&self, path: &str, body: serde_json::Value) -> Result<Vec<u8>, Error> {
        let url = format!("{}{path}", self.base);
        let payload = serde_json::to_string(&body).map_err(|e| Error::Bad(e.to_string()))?;
        let res = self
            .agent
            .post(&url)
            .set("Authorization", &format!("Bearer {}", self.key))
            .set("Content-Type", "application/json")
            .send_string(&payload);
        match res {
            Ok(r) => {
                let mut out = Vec::new();
                use std::io::Read;
                r.into_reader()
                    .read_to_end(&mut out)
                    .map_err(|e| Error::Network(e.to_string()))?;
                Ok(out)
            }
            Err(ureq::Error::Status(code, r)) => {
                let body = r.into_string().unwrap_or_default();
                // TTS 的内容审核是 400 + "Content Exists Risk"：重试同一个结果
                if code == 400 && body.contains("Content Exists Risk") {
                    return Err(Error::Rejected(body));
                }
                Err(Error::Status(code, body))
            }
            Err(ureq::Error::Transport(t)) => Err(Error::Network(t.to_string())),
        }
    }
}

impl Transport for Http {
    fn chat(&self, m: &Messages) -> Result<String, Error> {
        // 真正的多轮：system 一条 + 逐条 user/assistant（历史由调用方攒）
        let mut messages = vec![serde_json::json!({"role": "system", "content": m.system})];
        for t in &m.turns {
            let mut msg = serde_json::json!({"role": t.role.key(), "content": t.content});
            if let Some(name) = &t.name {
                msg["name"] = serde_json::json!(name);
            }
            messages.push(msg);
        }
        let body = serde_json::json!({
            "model": "deepseek-flash",
            // **必须显式关掉**：思考模式默认是开的、effort=high。
            // 不关的话每句台词先烧几百个 reasoning token，延迟翻几倍。
            "thinking": {"type": "disabled"},
            "response_format": {"type": "json_object"},
            // 64 会被"一句台词 + 二十字理由"顶满：2026-11-25 实测结算那一问
            // 回的是 {"say": "…还得补补。", "why": "摊牌后自嘲…还没成  ← 断在这里，
            // 整段不是合法 JSON，连已经说完的那句话都一起丢了。256 够写满一屏。
            "max_tokens": 256,
            "temperature": 1.0,
            "messages": messages,
        });
        let raw = self.post_json("/chat/completions", body)?;
        let v: serde_json::Value =
            serde_json::from_slice(&raw).map_err(|e| Error::Bad(e.to_string()))?;
        v.pointer("/choices/0/message/content")
            .and_then(|c| c.as_str())
            .map(|s| s.to_string())
            .ok_or_else(|| Error::Bad("回复里没有 content".to_string()))
    }

    #[cfg(not(feature = "net"))]
    fn asr(&self, _wav: &[u8]) -> Result<String, Error> {
        Err(Error::Network("这个构建没有联网能力".to_string()))
    }

    #[cfg(feature = "net")]
    fn asr(&self, wav: &[u8]) -> Result<String, Error> {
        // **multipart 得自己拼**：ureq 没有表单封装，而 ASR 是文件上传。
        // 边界串固定即可（一次请求一个 body，不会撞）。
        const BOUNDARY: &str = "----paidazi7x9f2c";
        let mut body: Vec<u8> = Vec::with_capacity(wav.len() + 256);
        body.extend_from_slice(format!("--{BOUNDARY}\r\n").as_bytes());
        body.extend_from_slice(
            b"Content-Disposition: form-data; name=\"file\"; filename=\"speech.wav\"\r\n",
        );
        body.extend_from_slice(b"Content-Type: audio/wav\r\n\r\n");
        body.extend_from_slice(wav);
        body.extend_from_slice(format!("\r\n--{BOUNDARY}--\r\n").as_bytes());

        let url = format!("{}/v1/tools/asr", self.base);
        let res = self
            .agent
            .post(&url)
            .set("Authorization", &format!("Bearer {}", self.key))
            .set(
                "Content-Type",
                &format!("multipart/form-data; boundary={BOUNDARY}"),
            )
            .send_bytes(&body);
        let raw = match res {
            Ok(r) => {
                let mut out = Vec::new();
                use std::io::Read;
                r.into_reader()
                    .read_to_end(&mut out)
                    .map_err(|e| Error::Network(e.to_string()))?;
                out
            }
            Err(ureq::Error::Status(code, r)) => {
                return Err(Error::Status(code, r.into_string().unwrap_or_default()));
            }
            Err(ureq::Error::Transport(t)) => return Err(Error::Network(t.to_string())),
        };
        let v: serde_json::Value =
            serde_json::from_slice(&raw).map_err(|e| Error::Bad(e.to_string()))?;
        let text = v
            .get("text")
            .and_then(|t| t.as_str())
            .unwrap_or_default()
            .trim()
            .to_string();
        if text.is_empty() {
            return Err(Error::Bad("没听清".to_string()));
        }
        Ok(text)
    }

    fn tts(&self, text: &str, voice: &str, _hints: Option<&str>) -> Result<Pcm, Error> {
        let body = serde_json::json!({
            "text": text,
            "voice_id": voice,
            // 不用 wav：流式 WAV 的长度字段是 0，自己拼头更稳
            "format": "pcm",
        });
        let bytes = self.post_json("/v1/tools/tts", body)?;
        if bytes.is_empty() {
            return Err(Error::Bad("TTS 回了 0 字节".to_string()));
        }
        Ok(Pcm {
            bytes,
            rate: 24_000,
        })
    }
}

// --- 阿里云 DashScope（TTS） -------------------------------------------

/// 阿里云百炼 `qwen-audio-3.1-tts-flash`。**只负责念**，写词仍然交给 DeepSeek。
///
/// 为什么换：DeepSeek TTS 只有两把嗓子，而阿里云这套有 83 个中文音色、支持方言
/// （老炮要太原话 `zh-shan`），而且同输入即同输出 —— 短词不会每次重新采样。
pub struct Dashscope {
    #[cfg(feature = "net")]
    agent: ureq::Agent,
    #[cfg_attr(not(feature = "net"), allow(dead_code))]
    key: String,
    base: String,
}

impl Dashscope {
    pub fn new(key: String) -> Self {
        #[cfg(feature = "net")]
        let agent = ureq::AgentBuilder::new()
            .timeout_connect(Duration::from_millis(800))
            .timeout(Duration::from_secs(20))
            .user_agent(concat!("paidazi/", env!("CARGO_PKG_VERSION")))
            .build();
        Dashscope {
            #[cfg(feature = "net")]
            agent,
            key,
            base: "https://dashscope.aliyuncs.com".to_string(),
        }
    }

    pub fn with_base(mut self, base: impl Into<String>) -> Self {
        self.base = base.into();
        self
    }
}

impl Transport for Dashscope {
    fn chat(&self, _m: &Messages) -> Result<String, Error> {
        Err(Error::Bad(
            "DashScope 只做 TTS，写词走 DeepSeek".to_string(),
        ))
    }

    fn asr(&self, _wav: &[u8]) -> Result<String, Error> {
        Err(Error::Bad("DashScope 只做 TTS".to_string()))
    }

    #[cfg(not(feature = "net"))]
    fn tts(&self, _text: &str, _voice: &str, _hints: Option<&str>) -> Result<Pcm, Error> {
        Err(Error::Network("这个构建没有联网能力".to_string()))
    }

    #[cfg(feature = "net")]
    fn tts(&self, text: &str, voice: &str, hints: Option<&str>) -> Result<Pcm, Error> {
        let mut input = serde_json::json!({
            "text": text,
            "voice": voice,
            "format": "wav",
            "sample_rate": 24_000,
        });
        if let Some(h) = hints {
            input["language_hints"] = serde_json::json!([h]);
        }
        let body = serde_json::json!({
            "model": "qwen-audio-3.1-tts-flash",
            "input": input,
        });
        let url = format!("{}/api/v1/services/audio/tts/SpeechSynthesizer", self.base);
        let payload = serde_json::to_string(&body).map_err(|e| Error::Bad(e.to_string()))?;
        let res = self
            .agent
            .post(&url)
            .set("Authorization", &format!("Bearer {}", self.key))
            .set("Content-Type", "application/json")
            .send_string(&payload);
        let raw = match res {
            Ok(r) => r.into_string().map_err(|e| Error::Network(e.to_string()))?,
            Err(ureq::Error::Status(code, r)) => {
                return Err(Error::Status(code, r.into_string().unwrap_or_default()));
            }
            Err(ureq::Error::Transport(t)) => return Err(Error::Network(t.to_string())),
        };
        let v: serde_json::Value =
            serde_json::from_str(&raw).map_err(|e| Error::Bad(e.to_string()))?;
        let audio = v
            .pointer("/output/audio/url")
            .and_then(|u| u.as_str())
            .ok_or_else(|| Error::Bad(format!("没有音频地址：{}", &raw[..raw.len().min(200)])))?;
        // 返回的是 24 小时有效的 URL，得再取一次
        let mut bytes = Vec::new();
        {
            use std::io::Read;
            self.agent
                .get(audio)
                .call()
                .map_err(|e| Error::Network(e.to_string()))?
                .into_reader()
                .read_to_end(&mut bytes)
                .map_err(|e| Error::Network(e.to_string()))?;
        }
        Ok(strip_wav(bytes))
    }
}

/// 把 WAV 拆成裸 PCM。阿里云返回的 WAV 数据长度字段有时是占位值（0x7fffff…），
/// 交给 rodio 解会各说各话，所以统一剥掉头、自己按 24k 单声道重封。
#[cfg_attr(not(feature = "net"), allow(dead_code))]
fn strip_wav(bytes: Vec<u8>) -> Pcm {
    const RATE: u32 = 24_000;
    if bytes.len() > 44
        && &bytes[0..4] == b"RIFF"
        && let Some(pos) = bytes.windows(4).position(|w| w == b"data")
    {
        let start = pos + 8; // "data" + 4 字节长度
        if start < bytes.len() {
            return Pcm {
                bytes: bytes[start..].to_vec(),
                rate: RATE,
            };
        }
    }
    Pcm { bytes, rate: RATE }
}

/// 写词和听音用 DeepSeek，念用阿里云。
pub struct Cloud {
    pub llm: Http,
    pub tts: Dashscope,
}

impl Transport for Cloud {
    fn chat(&self, m: &Messages) -> Result<String, Error> {
        self.llm.chat(m)
    }
    fn asr(&self, wav: &[u8]) -> Result<String, Error> {
        self.llm.asr(wav)
    }
    fn tts(&self, text: &str, voice: &str, hints: Option<&str>) -> Result<Pcm, Error> {
        self.tts.tts(text, voice, hints)
    }
}

// --- 测试实现 ---------------------------------------------------------

/// 脚本化的假后端：第 N 次调用返回脚本里第 N 条。
///
/// 用法上故意做成"先写好期待"，测试里就能演：
/// 第一次 LLM 超时 → 降级；第二次正常 → 出话。
pub struct Fake {
    chats: std::sync::Mutex<Vec<Result<String, Error>>>,
    ttss: std::sync::Mutex<Vec<Result<Pcm, Error>>>,
    asrs: std::sync::Mutex<Vec<Result<String, Error>>>,
    /// 每次调用先睡一会儿：测试"请求还在路上就被作废"时要用。
    delay: std::sync::Mutex<Duration>,
    pub chat_calls: std::sync::atomic::AtomicUsize,
    pub tts_calls: std::sync::atomic::AtomicUsize,
}

impl Default for Fake {
    fn default() -> Self {
        Fake::new(vec![], vec![])
    }
}

impl Fake {
    pub fn new(chats: Vec<Result<String, Error>>, ttss: Vec<Result<Pcm, Error>>) -> Self {
        Fake {
            chats: std::sync::Mutex::new(chats),
            ttss: std::sync::Mutex::new(ttss),
            asrs: std::sync::Mutex::new(vec![]),
            delay: std::sync::Mutex::new(Duration::ZERO),
            chat_calls: Default::default(),
            tts_calls: Default::default(),
        }
    }

    /// 给这个假后端配一段"听到的话"。
    pub fn with_asr(self, text: &str) -> Self {
        *self.asrs.lock().unwrap() = vec![Ok(text.to_string())];
        self
    }

    /// 让每次调用都先睡一会儿（模拟真实网络）。
    pub fn with_delay(self, d: Duration) -> Self {
        *self.delay.lock().unwrap() = d;
        self
    }

    fn nap(&self) {
        let d = *self.delay.lock().unwrap();
        if !d.is_zero() {
            std::thread::sleep(d);
        }
    }

    /// 一句话能正常出声的假后端：`{"say":"要"}` + 0.5 秒静音 PCM。
    pub fn ok(line: &str) -> Self {
        Fake::new(
            vec![Ok(format!(r#"{{"say":"{line}"}}"#))],
            vec![Ok(Pcm {
                bytes: vec![0u8; 24_000],
                rate: 24_000,
            })],
        )
    }
}

impl Transport for Fake {
    fn chat(&self, _m: &Messages) -> Result<String, Error> {
        self.nap();
        let n = self
            .chat_calls
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let mut q = self.chats.lock().unwrap();
        if q.is_empty() {
            return Err(Error::Network("脚本用完了".to_string()));
        }
        let i = n.min(q.len() - 1);
        q.remove(i)
    }

    fn asr(&self, _wav: &[u8]) -> Result<String, Error> {
        self.nap();
        let mut q = self.asrs.lock().unwrap();
        if q.is_empty() {
            return Err(Error::Network("没配 ASR 脚本".to_string()));
        }
        q.remove(0)
    }

    fn tts(&self, _text: &str, _voice: &str, _hints: Option<&str>) -> Result<Pcm, Error> {
        self.nap();
        let n = self
            .tts_calls
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let mut q = self.ttss.lock().unwrap();
        if q.is_empty() {
            return Err(Error::Network("脚本用完了".to_string()));
        }
        let i = n.min(q.len() - 1);
        q.remove(i)
    }
}

/// 拼一个能直接塞进 `AudioSource { bytes }` 的 WAV。
pub fn to_wav(p: &Pcm) -> Vec<u8> {
    crate::cache::wav(&p.bytes, p.rate)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 假后端能演失败() {
        let f = Fake::new(
            vec![Err(Error::Status(401, "Authentication Fails".into()))],
            vec![],
        );
        let m = Messages::one(String::new(), String::new());
        assert_eq!(
            f.chat(&m),
            Err(Error::Status(401, "Authentication Fails".into()))
        );
    }

    #[test]
    fn 假后端正常时给的是_json() {
        let f = Fake::ok("要");
        let m = Messages::one(String::new(), String::new());
        assert_eq!(f.chat(&m).unwrap(), r#"{"say":"要"}"#);
        let pcm = f.tts("要", "tide", None).unwrap();
        assert!((pcm.seconds() - 0.5).abs() < 1e-3);
    }

    /// WAV 头 + PCM 能被 ffmpeg/sox 认出（这里只验长度字段和魔数）。
    #[test]
    fn wav_拼得出来() {
        let p = Pcm {
            bytes: vec![0u8; 4800],
            rate: 24_000,
        };
        let w = to_wav(&p);
        assert_eq!(&w[0..4], b"RIFF");
        assert_eq!(w.len(), 44 + 4800);
    }
}
