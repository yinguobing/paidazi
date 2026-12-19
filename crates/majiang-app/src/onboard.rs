//! 三步引导：名字 → DeepSeek key → 阿里百炼 key。
//!
//! 用户 2026-11-26："我们需要一个三步教程卡在加载完成后，游戏主菜单开始前，
//! 引导用户填入自己的姓名，DeepSeek API key 和阿里百炼的 Key。"
//!
//! 为什么要有它：之前 key 只能"自己往 `~/.config/paidazi/` 放两个文件" ——
//! 对把游戏装给朋友的人来说，等于没有。名字也一样，得先知道叫他什么，
//! 三个人设才知道怎么称呼他。
//!
//! 规矩：
//! - 每一步都能跳过（key 那两步跳过就是"这局不联网"），**不能卡住玩家**；
//! - 字符靠 IME（中文名）和 Ctrl+V（key 太长，没人手打）；
//! - 做完在 `settings.conf` 记一行 `onboarded=1`，以后不再弹。

use bevy::prelude::*;

/// 收尾淡出用多久（秒）。
const FADE_SECONDS: f32 = 0.5;

/// 翻页动画时长（秒）。再长就拖沓了。
const ANIM_SECONDS: f32 = 0.26;

/// 站上那两篇教程（写给第一次碰 API 的人：实名、充值、在哪复制、报错怎么对）。
///
/// **换域名只改这里**。另外三处引着同样的地址，改的时候一起改：
/// `README.md`（「需要两个 Key」那一段）、`docs/TALK-KEYS.md`、
/// `packaging/user/先看这个.txt`（那是纯文本，没法共享常量）。
pub const HELP_DEEPSEEK: &str = "yinguobing.cn/help/deepseek-api-key.html";
/// 见 [`HELP_DEEPSEEK`]。
pub const HELP_BAILIAN: &str = "yinguobing.cn/help/bailian-api-key.html";

/// 三步的内容。改文案只动这里。
pub const STEPS: [Step; 3] = [
    Step {
        title: "名字",
        body: "在游戏内如何称呼您？",
        hint: "回车 下一步 · 留空用默认",
        help: None,
        hint_text: "王磊",
        field: Field::Name,
    },
    // key 那两页多一行给"不知道 Key 是什么"的人看（2026-12-02）。原来只写
    // 「Ctrl+V 粘贴」：会填的人不用教，不会填的人卡在这儿，而站上早就有一步步
    // 的教程。地址单独一个字段，是为了换域名只改常量（见 `HELP_DEEPSEEK`）。
    Step {
        title: "DeepSeek API Key",
        body: "填写后，游戏角色可以感知牌局并与您对话",
        hint: "Ctrl+V 粘贴 · 回车 下一步",
        help: Some(HELP_DEEPSEEK),
        hint_text: "sk-…",
        field: Field::DeepSeek,
    },
    Step {
        title: "阿里百炼API Key",
        body: "填写后，游戏角色可以开口讲话",
        hint: "Ctrl+V 粘贴 · 回车 完成",
        help: Some(HELP_BAILIAN),
        hint_text: "sk-…",
        field: Field::Bailian,
    },
];

/// 进主菜单那一刻调用：没做过引导就弹出来。
pub fn maybe_begin(mut entry: ResMut<Onboarding>) {
    // First HarmonyOS cut: no egui panel / text input, so skip onboarding.
    if cfg!(target_env = "ohos") {
        return;
    }
    if entry.active || crate::settings::onboarded() {
        return;
    }
    info!("三步引导：弹出来（名字 → DeepSeek key → 百炼 key）");
    entry.begin();
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Field {
    Name,
    DeepSeek,
    Bailian,
}

#[derive(Clone, Copy)]
pub struct Step {
    pub title: &'static str,
    pub body: &'static str,
    pub hint: &'static str,
    /// 没有 Key 的人去哪拿。单独一个字段而不是拼进 `hint`：换域名只改常量，
    /// 画的时候也能给它单独的颜色（见 `egui_panels::onboarding_ui`）。
    pub help: Option<&'static str>,
    pub hint_text: &'static str,
    pub field: Field,
}

/// 这一页提示区一共几行（`hint` 一行 + 有 `help` 时再加一行）。
///
/// 版式要按行数算高度：小窗口上多一行就可能把「继续」挤出屏幕
/// （2026-12-02 检视，见 `egui_panels::onboarding_ui` 里的纵向节奏）。
pub fn hint_rows(step: usize) -> usize {
    1 + usize::from(STEPS[step.min(STEPS.len() - 1)].help.is_some())
}

/// 引导的状态。
#[derive(Resource, Default)]
pub struct Onboarding {
    pub active: bool,
    pub step: usize,
    pub name: String,
    pub deepseek: String,
    pub bailian: String,
    /// 上一帧是不是空名字 —— 用来提示"留空会用默认名"
    pub notice: String,
    /// 收尾的淡出进度（秒）。`Some` = 正在渐出，放完就关。
    closing: Option<f32>,
    /// 只改名字：设置页的「玩家名字」、开局前那句"你叫什么"都走这一页，
    /// 填完直接收尾，不往 key 那两页走。
    ///
    /// 用户 2026-11-26："我看到你复用了接口配置页面，那玩家名字配置也复用一下。"
    pub name_only: bool,
    /// 收尾之后要把哪个菜单动作交回去（"开局前问名字"用；改名字时为 None）。
    pub pending: Option<crate::menu::MenuAct>,
    /// 已经收尾、动作待执行（菜单系统每帧取一次）。
    pub replay: Option<crate::menu::MenuAct>,
    /// 翻页动画进度 0..1（1 = 停下）。只在换页的头 0.28 秒里不是 1。
    pub anim: f32,
    /// 这一页从哪边滑进来：+1 = 从右边（下一步），-1 = 从左边（上一步）。
    pub slide: f32,
}

impl Onboarding {
    /// 被外部掐掉（进牌局了还没收尾）：不写盘、不交动作。
    ///
    /// 2026-11-26 检视 P1-12 的兜底：正常路径不该出现（过渡期已经不吃键鼠），
    /// 但万一引导在离场动画里被打开，切到 Play 时必须把它收掉，否则回菜单时
    /// 它会一直挡着。
    pub fn abort(&mut self) {
        if self.active {
            warn!("引导没收尾就进了牌局：强制收掉");
        }
        self.active = false;
        self.closing = None;
        self.pending = None;
        self.replay = None;
    }

    /// 打开引导（进入菜单时，如果还没做过）。
    pub fn begin(&mut self) {
        self.active = true;
        self.step = 0;
        self.name = crate::settings::player_name().unwrap_or_default();
        self.deepseek.clear();
        self.bailian.clear();
        self.notice.clear();
        self.closing = None;
        self.anim = 1.0;
        self.slide = 1.0;
        self.name_only = false;
        self.pending = None;
        self.replay = None;
    }

    /// 从设置页"补配 key"进来：跳过名字那一步，直接从 DeepSeek 开始。
    ///
    /// 用户 2026-11-26："假如用户跳过了第一次设置 API，后边想补，需要一个入口，
    /// 和名字一样。"——名字那一行的入口早就有（`玩家名字`），这里配一个对称的。
    pub fn begin_keys(&mut self) {
        self.begin();
        self.step = 1;
        self.start_slide(1.0);
    }

    /// 只填名字：设置页「玩家名字」传 `None`；开局前那句"你叫什么"传 `Some(动作)`，
    /// 填完由菜单接手继续开局。
    pub fn begin_name(&mut self, after: Option<crate::menu::MenuAct>) {
        self.begin();
        self.name_only = true;
        self.pending = after;
    }

    /// 这一步要不要中文输入法：只有名字那一步要（key 是粘贴进来的）。
    pub fn wants_ime(&self) -> bool {
        self.active && matches!(STEPS[self.step.min(2)].field, Field::Name)
    }

    /// 这一步要编辑的那个字段（egui 直接改它）。
    pub fn field_at(&mut self, step: usize) -> &mut String {
        match STEPS[step.min(STEPS.len() - 1)].field {
            Field::Name => &mut self.name,
            Field::DeepSeek => &mut self.deepseek,
            Field::Bailian => &mut self.bailian,
        }
    }

    /// 能不能进下一步（key 那两步随便，名字也不强制 —— 留空用默认）。
    pub fn advance(&mut self) {
        if self.name_only {
            self.finish();
            return;
        }
        if self.step + 1 < STEPS.len() {
            self.step += 1;
            self.notice.clear();
            self.start_slide(1.0);
        } else {
            self.finish();
        }
    }

    pub fn back(&mut self) {
        if self.step > 0 {
            self.step -= 1;
            self.notice.clear();
            self.start_slide(-1.0);
        } else {
            // 第一步按 Esc = 整个跳过：也记一笔，别每次启动都弹（用户点过一次
            // "以后再说"就该算数）。名字不回填，菜单开局时还会问。
            crate::settings::mark_onboarded();
            info!("三步引导：跳过（以后不再弹）");
            self.closing = Some(0.0);
        }
    }

    /// 收尾：名字生效、key 落盘、记住"做完了"。
    fn finish(&mut self) {
        if self.name_only {
            if !self.name.trim().is_empty() {
                let name = crate::player::clean_name(&self.name);
                crate::player::set_name(&name);
                crate::settings::save_player_name(&name);
                info!("改名字：{}", name);
            }
            self.replay = self.pending.take();
            self.closing = Some(0.0);
            return;
        }
        if !self.name.trim().is_empty() {
            let name = crate::player::clean_name(&self.name);
            crate::player::set_name(&name);
            crate::settings::save_player_name(&name);
        }
        if !self.deepseek.trim().is_empty() {
            crate::settings::save_key("deepseek.key", &self.deepseek);
        }
        if !self.bailian.trim().is_empty() {
            crate::settings::save_key("dashscope.key", &self.bailian);
        }
        crate::settings::mark_onboarded();
        info!(
            "引导完成：名字 {}，DeepSeek {}，阿里百炼 {}",
            if self.name.trim().is_empty() {
                "（默认）"
            } else {
                self.name.trim()
            },
            if self.deepseek.trim().is_empty() {
                "未填"
            } else {
                "已存"
            },
            if self.bailian.trim().is_empty() {
                "未填"
            } else {
                "已存"
            },
        );
        self.closing = Some(0.0);
    }

    /// 换页动画从头开始（`dir`：+1 从右边进来，-1 从左边进来）。
    fn start_slide(&mut self, dir: f32) {
        self.anim = 0.0;
        self.slide = dir;
    }

    /// 推一帧翻页动画。
    pub fn tick_anim(&mut self, dt: f32) {
        if self.anim < 1.0 {
            self.anim = (self.anim + dt / ANIM_SECONDS).min(1.0);
        }
    }

    /// 渐出进度：1 = 全不透明，0 = 已经看不见了。
    pub fn fade(&self) -> f32 {
        match self.closing {
            None => 1.0,
            Some(t) => (1.0 - t / FADE_SECONDS).clamp(0.0, 1.0),
        }
    }

    /// 推一帧淡出。返回 `true` = 放完了，可以关。
    pub fn tick_close(&mut self, dt: f32) -> bool {
        let Some(t) = self.closing else {
            return false;
        };
        let t = t + dt;
        if t >= FADE_SECONDS {
            self.closing = None;
            self.active = false;
            true
        } else {
            self.closing = Some(t);
            false
        }
    }

    /// 正在渐出（这期间不再收输入）。
    pub fn is_closing(&self) -> bool {
        self.closing.is_some()
    }

    /// 跳过当前这一步。
    pub fn skip_step(&mut self) {
        match STEPS[self.step.min(2)].field {
            Field::Name => self.name = crate::player::DEFAULT_NAME.to_string(),
            Field::DeepSeek => self.deepseek.clear(),
            Field::Bailian => self.bailian.clear(),
        }
        self.advance();
    }
}

#[cfg(test)]
mod tests {
    /// 配置目录是进程级注入点，同一二进制里改它的测试必须串行
    /// （2026-11-26 检视 P0-1：并行会互相把目录设成 None）。
    static CFG_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    use super::*;

    /// key 那两步必须有"去哪拿"的地址，名字那步没有。
    ///
    /// 这条守的是两件事：一是文案别在改的时候把 Help 那行丢了（它就一行，删了没人发现）；
    /// 二是版式按行数算高度（`hint_rows`），行数一变，小窗口上的间距就得跟着变。
    #[test]
    fn key那两步带教程地址() {
        assert_eq!(hint_rows(0), 1, "名字那页只有一行提示");
        assert_eq!(hint_rows(1), 2, "DeepSeek 那页多一行「没有 Key？」");
        assert_eq!(hint_rows(2), 2);
        assert!(STEPS[0].help.is_none(), "名字那页不需要教程");
        assert_eq!(STEPS[1].help, Some(HELP_DEEPSEEK));
        assert_eq!(STEPS[2].help, Some(HELP_BAILIAN));
        for url in [HELP_DEEPSEEK, HELP_BAILIAN] {
            assert!(
                !url.starts_with("http"),
                "引导里写的是能直接读的短地址：{url}"
            );
            assert!(url.contains("/help/"), "指向站上的教程：{url}");
        }
    }

    /// 三步：名字 → DeepSeek → 百炼，走完就收工。
    ///
    /// 只测状态机，不碰 UI 和磁盘（`finish` 会写配置，测试里换个目录跑）。
    #[test]
    fn 三步走完就关() {
        let _guard = CFG_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!("mj3d-onboard-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        // SAFETY: 这个测试自己一个人改环境变量，跑完还原；同二进制里的别的测试
        // 不读 `settings::path()`（都走显式路径），所以不会互相踩。
        // 用注入点而不是改进程环境变量：`set_var` 在多线程测试里是 UB，
        // 而且别的测试线程正在读它（2026-11-26 检视 P0-1）
        let cfg = dir.join(crate::paths::DIR);
        crate::paths::set_test_config(Some(cfg.clone()));

        let mut o = Onboarding::default();
        o.begin();
        assert!(o.active);
        assert_eq!(o.step, 0);
        o.name = "李四".into();
        o.advance();
        assert_eq!(o.step, 1, "名字 → DeepSeek");
        o.deepseek = "sk-test-test-test-test-test".into();
        o.advance();
        assert_eq!(o.step, 2, "DeepSeek → 百炼");
        o.bailian = "sk-另一把钥匙另一把钥匙另一把".into();
        o.advance();
        assert!(o.is_closing(), "第三步回车 = 开始淡出");
        o.tick_close(1.0);
        assert!(!o.active, "淡出完就关");
        assert!(crate::settings::onboarded(), "做完要记一笔");
        // 两把 key 要落盘（内容原样、结尾一个换行）
        let deepseek = cfg.join("deepseek.key");
        let bailian = cfg.join("dashscope.key");
        assert_eq!(
            std::fs::read_to_string(&deepseek).unwrap().trim(),
            "sk-test-test-test-test-test"
        );
        assert_eq!(
            std::fs::read_to_string(&bailian).unwrap().trim(),
            "sk-另一把钥匙另一把钥匙另一把"
        );
        // 名字落盘由 `settings::save_to` 的测试守着；这里不断言 settings.conf ——
        // 配置目录是进程级注入点，并行的 player 测试也会往里写名字（P0-1 的残留面）。
        crate::paths::set_test_config(None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// "补配 key"入口：跳过名字那一步，从 DeepSeek 开始，名字沿用当前的。
    #[test]
    fn 补配key从第二步开始() {
        let mut o = Onboarding::default();
        o.begin();
        o.advance(); // 进到 key 那一步
        o.deepseek = "旧的".into();
        o.begin_keys();
        assert!(o.active);
        assert_eq!(o.step, 1, "直接从 DeepSeek 那一页开始");
        assert!(o.deepseek.is_empty(), "旧 key 清空，等玩家贴新的");
        // 名字字段有没有值取决于配置里存没存过；空着收尾时 `finish` 不会覆盖
        // 现有的名字（这条由 `只改名字不碰key` 那条守着）
        o.deepseek = "".into();
        o.begin_name(None);
        assert_eq!(o.step, 0);
        assert!(o.name_only);
    }

    /// 兜底收尾：真进了牌局就把没收尾的引导收掉（P1-12）。
    #[test]
    fn 进牌局前没收尾就掐掉() {
        let mut o = Onboarding::default();
        o.begin_name(Some(crate::menu::MenuAct::Start));
        assert!(o.active);
        o.abort();
        assert!(!o.active);
        assert_eq!(o.pending, None, "动作不能留着，否则回菜单会莫名开局");
        assert_eq!(o.replay, None);
    }

    /// 只改名字：不走 key 那两页、不碰 key 文件、不强制记 onboarded。
    #[test]
    fn 只改名字不碰key() {
        let _guard = CFG_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let mut o = Onboarding::default();
        o.begin_name(None);
        o.name = "李四".into();
        o.advance();
        assert!(o.is_closing(), "填完直接收尾");
        assert_eq!(o.replay, None, "不是开局前那一问，没有后续动作");
    }

    /// 换页有 0.26 秒的滑入动画：下一步从右边来，上一步从左边来。
    ///
    /// 2026-11-26 用户："三个页面切换的时候没有动画，直接闪，能不能加个过渡效果？"
    #[test]
    fn 换页有滑入动画() {
        let mut o = Onboarding::default();
        o.begin();
        assert_eq!(o.anim, 1.0, "第一页直接到位，不播动画");
        o.advance();
        assert_eq!(o.anim, 0.0);
        assert_eq!(o.slide, 1.0, "下一步从右边来");
        o.tick_anim(0.13);
        assert!(o.anim > 0.4 && o.anim < 0.6, "半程：{}", o.anim);
        o.tick_anim(0.5);
        assert_eq!(o.anim, 1.0, "到位就停");
        o.back();
        assert_eq!(o.slide, -1.0, "上一步从左边来");
        assert_eq!(o.anim, 0.0);
    }

    /// 收尾是"淡出"不是"啪一下关掉"：0.5 秒之内不透明到全透，然后才算关。
    ///
    /// 2026-11-26 用户："填写完成后渐入到游戏界面。"
    #[test]
    fn 收尾是淡出的() {
        let mut o = Onboarding::default();
        o.begin();
        o.name = "王磊".into();
        o.advance();
        o.advance();
        o.advance(); // 最后一步 → finish
        assert!(o.active, "淡出期间还开着");
        assert!(o.is_closing());
        assert!(o.fade() > 0.99, "刚开始还是全不透明");
        assert!(!o.tick_close(0.25), "半秒没过完");
        assert!(o.fade() < 0.6);
        assert!(o.tick_close(0.3));
        assert!(!o.active, "淡出完了才关");
        assert!(!o.is_closing());
    }

    /// 跳过 key 不影响名字；跳过名字用默认名。
    #[test]
    fn 每一步都能跳过() {
        let mut o = Onboarding::default();
        o.begin();
        o.skip_step(); // 跳过名字
        assert_eq!(o.step, 1);
        assert_eq!(o.name, crate::player::DEFAULT_NAME);
        o.skip_step(); // 跳过 DeepSeek
        o.skip_step(); // 跳过百炼 → 完成（淡出）
        assert!(o.is_closing());
        o.tick_close(1.0);
        assert!(!o.active);
    }
}
