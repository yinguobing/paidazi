//! 玩家自己调出来的设置，重启以后还在。
//!
//! 为什么要有这个：AI 的思考时长以前只能靠环境变量（`MJ3D_AI_DELAY_MS`），
//! 那东西对"给家里人玩"是不存在的 —— 谁会开终端敲环境变量？所以做成
//! 游戏里按键调整 + 存到用户配置目录。
//!
//! 格式故意用最土的 `key=value`：不引 serde，文件坏了也不会崩（认不出就忽略）。

use bevy::log::warn;
use std::path::PathBuf;

/// 玩家自己调过的几项。都是 `Option`：`None` = 没调过、用环境变量/默认值。
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Settings {
    /// AI 思考的基准时长（毫秒）
    pub ai_delay_ms: Option<f32>,
    /// 牌声/念牌音的总音量（0..1.5）
    pub sfx_volume: Option<f32>,
    pub voice_volume: Option<f32>,
    pub ambience_volume: Option<f32>,
    /// 听牌提示档位（`off` / `tenpai` / `full`）
    pub hint: Option<crate::hint::Hint>,
    /// 帧率上限（60 / 120 / 0 = 不封顶）。笔记本上封住能明显降温。
    pub fps_cap: Option<f32>,
    /// 电脑难度（兔子 / 狐狸 / 鹰）。`None` = 没调过，用 `MJ3D_DIFFICULTY` 或默认（狐狸）。
    pub difficulty: Option<majiang_ai::Difficulty>,
    /// 上次窗口模式下的尺寸（物理像素）。`None` = 第一次打开，按屏幕算。
    pub window: Option<(u32, u32)>,
    /// 上次窗口位置（物理像素）。`None` = 居中。
    pub window_pos: Option<(i32, i32)>,
    /// 全屏与否。`None` = 没切过，看 `MJ3D_FULLSCREEN`（录屏用）。
    pub fullscreen: Option<bool>,
    /// 牌搭子说话（`off` / `templates` / `llm`）。`None` = 看 `MJ3D_TALK`，再不行「预录」。
    pub talk: Option<majiang_talk::Mode>,
    /// 说话密度（少 / 中 / 多）。
    pub talk_density: Option<majiang_talk::Density>,
    /// 牌搭子的音量（0..1.5）。
    pub talk_volume: Option<f32>,
    /// 台词字幕（`Some(false)` = 关）。`None` = 开。
    pub subtitles: Option<bool>,
    /// 出牌短评（danger/safe/late）。`Some(false)` = 关。`None` = 开。
    /// 缺门这一项（`off` / `hard` / `bonus`）。`None` = 用预设自己的。
    ///
    /// 扣点子（忻州）默认不限；这里是给"别家亲戚那套必须缺一门"留的入口，
    /// 以后要在设置页开一行直接读这个字段。
    pub quemen: Option<majiang_core::rules::Quemen>,
}

impl Settings {
    /// 从文本解析。认不出的行直接跳过 —— 手改坏了不该让游戏起不来。
    pub fn parse(text: &str) -> Settings {
        let mut s = Settings::default();
        for line in text.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            let value = value.trim();
            match key.trim() {
                "ai_delay_ms" => s.ai_delay_ms = Self::number(value),
                "sfx_volume" => s.sfx_volume = Self::number(value),
                "voice_volume" => s.voice_volume = Self::number(value),
                "ambience_volume" => s.ambience_volume = Self::number(value),
                "hint" => s.hint = Some(crate::hint::Hint::parse(Some(value))),
                "fps_cap" => s.fps_cap = Self::number(value),
                "difficulty" => s.difficulty = majiang_ai::Difficulty::from_key(value),
                "window" => s.window = Self::pair(value),
                "window_pos" => s.window_pos = Self::pair(value),
                "fullscreen" => s.fullscreen = Self::flag(value),
                "quemen" => s.quemen = crate::tuning::parse_quemen(value),
                "talk" => s.talk = majiang_talk::Mode::parse(value),
                "talk_density" => s.talk_density = majiang_talk::Density::parse(value),
                "subtitles" => s.subtitles = Some(value != "off"),
                "talk_volume" => s.talk_volume = Self::number(value).filter(|v| *v >= 0.0),
                _ => {}
            }
        }
        s
    }

    /// 手写的数字：只收**有限**值。
    ///
    /// `"NaN".parse::<f32>()` 和 `"inf".parse::<f32>()` 都是 `Ok` —— 照收的话
    /// `fps_cap=NaN` 会让帧率上限那边 `Duration::from_secs_f32(1.0 / NaN)` 直接
    /// panic（NaN 参与比较永远 false，`fps <= 0.0` 那道闸门关不上）。
    /// 模块开头的承诺是"手改坏了不该让游戏起不来"，NaN 是反例。
    fn number(value: &str) -> Option<f32> {
        value.parse::<f32>().ok().filter(|v| v.is_finite())
    }

    /// `2560x1440` 这种两元组。写坏了当没写。
    fn pair<T>(value: &str) -> Option<(T, T)>
    where
        T: std::str::FromStr,
    {
        let (a, b) = value
            .trim()
            .split_once(['x', 'X', '*', ','])
            .map(|(a, b)| (a.trim(), b.trim()))?;
        Some((a.parse().ok()?, b.parse().ok()?))
    }

    /// `on` / `off`（也认 `1` / `0` / `true` / `false`）。
    fn flag(value: &str) -> Option<bool> {
        match value.trim().to_ascii_lowercase().as_str() {
            "on" | "1" | "true" | "yes" => Some(true),
            "off" | "0" | "false" | "no" => Some(false),
            _ => None,
        }
    }

    /// 写成文本。只写非空项。
    pub fn to_text(self) -> String {
        let mut out = String::from("# 麻将 3D 的设置。删了就是默认值。\n");
        if let Some(ms) = self.ai_delay_ms {
            out.push_str(&format!("ai_delay_ms={ms:.0}\n"));
        }
        if let Some(v) = self.sfx_volume {
            out.push_str(&format!("sfx_volume={v:.2}\n"));
        }
        if let Some(v) = self.voice_volume {
            out.push_str(&format!("voice_volume={v:.2}\n"));
        }
        if let Some(v) = self.ambience_volume {
            out.push_str(&format!("ambience_volume={v:.2}\n"));
        }
        if let Some(v) = self.fps_cap {
            out.push_str(&format!("fps_cap={v:.0}\n"));
        }
        if let Some(d) = self.difficulty {
            out.push_str(&format!("difficulty={}\n", d.key()));
        }
        if let Some((w, h)) = self.window {
            out.push_str(&format!("window={w}x{h}\n"));
        }
        if let Some((x, y)) = self.window_pos {
            out.push_str(&format!("window_pos={x},{y}\n"));
        }
        if let Some(t) = self.talk {
            out.push_str(&format!("talk={}\n", t.key()));
        }
        // 默认是开 —— 只有"关"才写进文件，免得老设置文件多出一行没必要的
        if self.subtitles == Some(false) {
            out.push_str("subtitles=off\n");
        }
        if let Some(d) = self.talk_density {
            out.push_str(&format!("talk_density={}\n", d.key()));
        }
        if let Some(v) = self.talk_volume {
            out.push_str(&format!("talk_volume={v:.2}\n"));
        }
        if let Some(q) = self.quemen {
            let name = match q {
                majiang_core::rules::Quemen::Off => "off",
                majiang_core::rules::Quemen::Hard => "hard",
                majiang_core::rules::Quemen::Bonus => "bonus",
            };
            out.push_str(&format!("quemen={name}\n"));
        }
        if let Some(full) = self.fullscreen {
            out.push_str(&format!("fullscreen={}\n", if full { "on" } else { "off" }));
        }
        if let Some(hint) = self.hint {
            let name = match hint {
                crate::hint::Hint::Off => "off",
                crate::hint::Hint::Tenpai => "tenpai",
                crate::hint::Hint::Full => "full",
            };
            out.push_str(&format!("hint={name}\n"));
        }
        out
    }
}

/// 玩家名字（`name=` 一行）。读不出来就是 `None`，调用方自己回默认值。
///
/// 为什么不放进 [`Settings`]：那个结构体是 `Copy` 的，塞一个 `String` 会牵一大圈。
/// 名字单独一行、单独读写，互不干扰。
pub fn player_name() -> Option<String> {
    player_name_at(&path()?)
}

/// 从指定文件读名字（测试用这个，免得动真的用户配置）。
pub fn player_name_at(path: &std::path::Path) -> Option<String> {
    let text = std::fs::read_to_string(path).ok()?;
    for line in text.lines() {
        let line = line.trim();
        if let Some(v) = line.strip_prefix("name=") {
            let v = v.trim();
            if !v.is_empty() {
                return Some(v.to_string());
            }
        }
    }
    None
}

/// 记住玩家的名字。其它行原样保留（设置文件的作者是用户，不是我们）。
pub fn save_player_name(name: &str) {
    let Some(p) = path() else { return };
    write_name_at(&p, name);
}

/// 把名字写进指定文件：其它行原样保留。
pub fn write_name_at(p: &std::path::Path, name: &str) {
    if let Some(dir) = p.parent()
        && std::fs::create_dir_all(dir).is_err()
    {
        return;
    }
    let old = std::fs::read_to_string(p).unwrap_or_default();
    let keep: Vec<&str> = old
        .lines()
        .filter(|l| !l.trim_start().starts_with("name="))
        .collect();
    let mut out = String::new();
    for l in keep {
        out.push_str(l);
        out.push('\n');
    }
    out.push_str(&format!("name={name}\n"));
    let _ = crate::paths::write_atomic(p, out.as_bytes());
}

/// 三步引导做完了没有（`onboarded=1`）。
pub fn onboarded() -> bool {
    let Some(p) = path() else { return false };
    std::fs::read_to_string(p)
        .map(|t| t.lines().any(|l| l.trim() == "onboarded=1"))
        .unwrap_or(false)
}

/// 记下"引导做完了"，以后不再弹。
pub fn mark_onboarded() {
    let Some(p) = path() else { return };
    if let Some(dir) = p.parent()
        && std::fs::create_dir_all(dir).is_err()
    {
        return;
    }
    let old = std::fs::read_to_string(&p).unwrap_or_default();
    let keep: Vec<&str> = old
        .lines()
        .filter(|l| !l.trim_start().starts_with("onboarded="))
        .collect();
    let mut out = keep.join("\n");
    if !out.is_empty() {
        out.push('\n');
    }
    out.push_str("onboarded=1\n");
    let _ = crate::paths::write_atomic(p.as_path(), out.as_bytes());
}

/// 把 key 写到 `~/.config/majiang-3d/<name>.key`，权限 600。
///
/// 以前只有"自己放文件"这一条路，对把游戏装给朋友来说等于没有。
pub fn save_key(file: &str, value: &str) {
    let Some(dir) = crate::paths::config() else {
        warn!("没有配置目录，{file} 没存成");
        return;
    };
    if let Err(err) = std::fs::create_dir_all(&dir) {
        warn!("建不了配置目录 {}：{err}", dir.display());
        return;
    }
    let path = dir.join(file);
    // **创建的时候就 0600**：`fs::write` 先按 umask 建文件再 chmod，
    // 中间崩掉就会留一个 644 的 key（2026-11-26 检视 P2-10）。用临时文件 + rename，
    // 顺便避免写到一半留下半截 key。
    let tmp = dir.join(format!("{file}.tmp"));
    let result = (|| -> std::io::Result<()> {
        use std::io::Write;
        let mut opts = std::fs::OpenOptions::new();
        opts.write(true).create(true).truncate(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        let mut f = opts.open(&tmp)?;
        f.write_all(format!("{}\n", value.trim()).as_bytes())?;
        f.sync_all()?;
        std::fs::rename(&tmp, &path)
    })();
    if let Err(err) = result {
        warn!("存不了 {file}：{err}");
        let _ = std::fs::remove_file(&tmp);
    }
}

/// 配置文件路径：`$XDG_CONFIG_HOME/majiang-3d/settings.conf`；Windows 上是
/// `%APPDATA%\majiang-3d\settings.conf`（见 `paths`：以前只认 `HOME`，Windows 上直接没有路径）。
pub fn path() -> Option<PathBuf> {
    #[cfg(test)]
    {
        // 测试进程里**没显式指定配置目录 = 不许碰磁盘**（2026-11-26 检视 P0-1）。
        // 以前菜单测试每跑一次就把玩家真实设置清一次。
        crate::paths::test_config().map(|dir| dir.join("settings.conf"))
    }
    #[cfg(not(test))]
    {
        crate::paths::config().map(|dir| dir.join("settings.conf"))
    }
}

/// 读设置。文件不存在/读不动 = 默认值。
pub fn load() -> Settings {
    path()
        .and_then(|p| std::fs::read_to_string(p).ok())
        .map(|text| Settings::parse(&text))
        .unwrap_or_default()
}

/// 存设置。失败就算了（比如只读目录）—— 游戏照常玩，只是下次记不住。
pub fn save(settings: &Settings) {
    // 测试进程里谁调 `save` 都不许碰磁盘：这条路上会顺带写入默认名字
    // （`save_to` 补 `name=` 那一段），并行测试跑起来会把别人临时目录里的
    // 文件覆盖掉（2026-11-27 抓到的偶发红）。要验写入的测试走 `save_to`。
    #[cfg(test)]
    {
        let _ = settings;
    }
    #[cfg(not(test))]
    {
        if let Some(p) = path() {
            save_to(&p, settings);
        }
    }
}

/// 存到指定路径（测试用这个，免得动真的用户配置）。
pub fn save_to(path: &std::path::Path, settings: &Settings) {
    if let Some(dir) = path.parent()
        && std::fs::create_dir_all(dir).is_err()
    {
        return;
    }
    // 这个名字/引导标记都是这个文件里的行，但它们不在 `Settings` 里
    // （那个结构体是 `Copy` 的，塞不进 `String`）。整份重写时必须补回来，
    // 否则**每次关游戏存设置都会把它们抹掉** —— 名字和"引导做完了"都踩过。
    //
    // 引导标记从**磁盘上现读**，不从内存里的 `Settings` 拿：向导刚写完这一行，
    // 内存那份还是旧的，用它就会把刚做的引导又抹掉。
    let old = std::fs::read_to_string(path).unwrap_or_default();
    let onboarded = old.lines().any(|l| l.trim() == "onboarded=1");
    // 文件里已经有名字就以文件为准（全局那份来自启动时的读取；万一没读成，
    // 这里也不会把玩家填过的名字覆盖成默认值）
    let name = old
        .lines()
        .find_map(|l| l.trim().strip_prefix("name=").map(|v| v.trim().to_string()))
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| crate::player::name().to_string());
    let mut text = settings.to_text();
    text.push_str(&format!("name={name}\n"));
    if onboarded {
        text.push_str("onboarded=1\n");
    }
    // 原子写：设置写一半坏掉不该留下半截文件（读侧容错，但能不留就不留）
    let _ = crate::paths::write_atomic(path, text.as_bytes());
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 名字单独一行：写的时候不许弄丢别人的设置。
    #[test]
    fn 名字写进去不碰其它行() {
        let dir = std::env::temp_dir().join(format!("mj3d-name-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let p = dir.join("settings.conf");
        std::fs::write(&p, "# 注释\nvol=0.5\nname=旧的\nhint=off\n").unwrap();
        write_name_at(&p, "尹国冰");
        let text = std::fs::read_to_string(&p).unwrap();
        assert!(text.contains("vol=0.5"), "别的设置要留着：{text}");
        assert!(text.contains("hint=off"), "别的设置要留着：{text}");
        assert!(!text.contains("name=旧的"), "旧名字要被替换：{text}");
        assert_eq!(player_name_at(&p).as_deref(), Some("尹国冰"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// 存设置不许把"名字"和"引导做完了"两行抹掉。
    ///
    /// 2026-11-26 用户："我已经填写过名字和两个 Key 了，现在打开游戏还会跟我要。"
    /// 根因就是整份重写时只写了 `Settings` 认识的键。
    #[test]
    fn 存设置不碰名字和引导标记() {
        let dir = std::env::temp_dir().join(format!("mj3d-save-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let p = dir.join("settings.conf");
        std::fs::write(&p, "name=尹国冰\nonboarded=1\n").unwrap();
        let s = Settings {
            sfx_volume: Some(0.5),
            ..Default::default()
        };
        save_to(&p, &s);
        let text = std::fs::read_to_string(&p).unwrap();
        assert!(text.contains("sfx_volume=0.50"), "{text}");
        assert_eq!(player_name_at(&p).as_deref(), Some("尹国冰"), "{text}");
        assert!(text.contains("onboarded=1"), "引导标记被抹了：{text}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn 认得自己写出来的文件() {
        let s = Settings {
            ai_delay_ms: Some(780.0),
            sfx_volume: Some(0.8),
            voice_volume: Some(0.6),
            ambience_volume: Some(0.55),
            hint: Some(crate::hint::Hint::Full),
            fps_cap: Some(120.0),
            difficulty: Some(majiang_ai::Difficulty::Eagle),
            window: Some((2560, 1440)),
            window_pos: Some((120, 60)),
            fullscreen: Some(true),
            quemen: Some(majiang_core::rules::Quemen::Off),
            talk: Some(majiang_talk::Mode::Live),
            talk_density: Some(majiang_talk::Density::Mid),
            subtitles: None,
            talk_volume: Some(0.75),
        };
        assert_eq!(Settings::parse(&s.to_text()), s);
        assert!(!Settings::default().to_text().contains("ai_delay"));
    }

    /// 牌搭子那三行：档位、密度、音量。存不下的话"关掉之后重启又说话了"。
    #[test]
    fn 牌搭子设置存得下读得回() {
        let text = "talk=llm\ntalk_density=high\ntalk_volume=0.65\nsubtitles=off\n";
        let s = Settings::parse(text);
        assert_eq!(s.talk, Some(majiang_talk::Mode::Live));
        assert_eq!(s.talk_density, Some(majiang_talk::Density::High));
        assert_eq!(s.subtitles, Some(false));
        assert_eq!(s.talk_volume, Some(0.65));
        let back = Settings::parse(&s.to_text());
        assert_eq!(back.talk, s.talk);
        assert_eq!(back.talk_density, s.talk_density);
        assert_eq!(back.talk_volume, s.talk_volume);
        // 写坏了当作没写：不许让游戏起不来
        let bad = Settings::parse("talk=随便\ntalk_density=nan\ntalk_volume=-1\n");
        assert_eq!(bad.talk, None);
        assert_eq!(bad.talk_density, None);
        assert_eq!(bad.talk_volume, None);
    }

    /// 难度要能存能读：设置页里左右键切完，下次启动还是那一档。
    #[test]
    fn 难度存得下读得回() {
        use majiang_ai::Difficulty;
        for d in Difficulty::ALL {
            let s = Settings {
                difficulty: Some(d),
                ..Default::default()
            };
            let back = Settings::parse(&s.to_text());
            assert_eq!(back.difficulty, Some(d), "{} 没能往返", d.key());
        }
        // 手写坏了就当没设（回落到环境变量/默认）
        assert_eq!(Settings::parse("difficulty=dragon").difficulty, None);
        assert_eq!(
            Settings::parse("difficulty=eagle").difficulty,
            Some(Difficulty::Eagle)
        );
    }

    /// 音量/提示档位也要能存能读（手改坏了就按默认）。
    #[test]
    fn 音量和提示档位() {
        let text = "sfx_volume=0.5\nvoice_volume=1.25\nambience_volume=0.45\nhint=off\nhint=乱写\n";
        let s = Settings::parse(text);
        assert_eq!(s.sfx_volume, Some(0.5));
        assert_eq!(s.voice_volume, Some(1.25));
        assert_eq!(s.ambience_volume, Some(0.45));
        assert_eq!(s.hint, Some(crate::hint::Hint::Tenpai), "认不出的取默认档");
        // 帧率上限：能存能读，0 是"不封顶"，别被当成没填
        let f = Settings::parse("fps_cap=0\n");
        assert_eq!(f.fps_cap, Some(0.0));
        assert_eq!(Settings::parse(&f.to_text()), f);
    }

    /// 窗口尺寸/位置/全屏：拖过窗口、切过全屏就得记住（下次原样回来）。
    #[test]
    fn 窗口和显示模式存得下读得回() {
        let s = Settings {
            window: Some((1632, 918)),
            window_pos: Some((-20, 40)),
            fullscreen: Some(false),
            ..Default::default()
        };
        let back = Settings::parse(&s.to_text());
        assert_eq!(back.window, Some((1632, 918)));
        assert_eq!(back.window_pos, Some((-20, 40)));
        assert_eq!(back.fullscreen, Some(false), "off 不能被当成「没设过」");
        // 手写坏了当没设（回落到按屏幕算 / 居中）
        let junk = Settings::parse("window=大x小\nwindow_pos=1\nfullscreen=也许\n");
        assert_eq!(junk.window, None);
        assert_eq!(junk.window_pos, None);
        assert_eq!(junk.fullscreen, None);
        // 两种写法都认：玩家照着文件手改时不会踩坑
        assert_eq!(
            Settings::parse("window=1280X720\nwindow_pos=0,0").window,
            Some((1280, 720))
        );
        assert_eq!(Settings::parse("fullscreen=on").fullscreen, Some(true));
        assert_eq!(Settings::parse("fullscreen=0").fullscreen, Some(false));
    }

    /// 缺门这一项：设置文件里能读懂（用户 2026-11-23 说"先做不限、留设置入口"）。
    #[test]
    fn 缺门入口() {
        use majiang_core::rules::Quemen;
        let s = Settings {
            quemen: Some(Quemen::Hard),
            ..Default::default()
        };
        assert_eq!(Settings::parse(&s.to_text()).quemen, Some(Quemen::Hard));
        assert_eq!(Settings::parse("quemen=off").quemen, Some(Quemen::Off));
        assert_eq!(Settings::parse("quemen=bonus").quemen, Some(Quemen::Bonus));
        assert_eq!(Settings::parse("quemen=也许").quemen, None);
    }

    #[test]
    fn 坏文件不该让游戏起不来() {
        let text = "# 注释\n\n乱七八糟\nai_delay_ms=abc\nai_delay_ms=900\n";
        assert_eq!(Settings::parse(text).ai_delay_ms, Some(900.0));
        assert_eq!(Settings::parse("ai_delay_ms=-1").ai_delay_ms, Some(-1.0));
        assert_eq!(Settings::parse("别的=1").ai_delay_ms, None);
    }
}
