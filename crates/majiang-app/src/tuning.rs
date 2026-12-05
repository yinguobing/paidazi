//! 运行时要读的开关：启动时读一次环境变量，之后全进程只读这一份。
//!
//! 以前 `std::env::var("MJ3D_...")` 散在系统里，有的每帧读、有的每张牌读一次
//! （`spawn_tile` 一张牌读一次 `MJ3D_NO_FACE`，一次重建读 136 次）。
//! 现在只有这一个入口：改法、查默认值、写文档都只来一个地方。
//!
//! 注意区分：**这里收的是运行时要用的开关**；纯视觉/场景搭建的参数
//! （灯光、木纹、焦距这些）是启动时读一次就定死的，仍旧在 `scene.rs` 里读，
//! 清单在 README「调试开关」表里。

use bevy::log::warn;
use std::sync::OnceLock;

/// `MJ3D_DECLARE` 的取值：开局让谁报听。
///
/// 旧版只是个 bool（= 下家报听）。四个人都报听时才有那个"动画断断续续"的局面，
/// 而等 AI 自己报齐四个人要看几十局 —— 所以这里开成"指定座位"，另外给 `all`。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DeclareDemo {
    #[default]
    Off,
    /// 座位号，0 = 自己
    Seat(usize),
    All,
}

impl DeclareDemo {
    /// `all` / `me` / `right` / `opp` / `left`，另外认旧的 `1`（= 下家）和真假值。
    pub fn parse(raw: Option<&str>) -> Self {
        match raw.map(str::trim).unwrap_or("") {
            "" | "0" | "false" | "off" => DeclareDemo::Off,
            "all" | "four" => DeclareDemo::All,
            "me" | "self" | "player" => DeclareDemo::Seat(0),
            "right" | "next" | "1" | "true" | "on" => DeclareDemo::Seat(1),
            "opp" | "opposite" | "2" => DeclareDemo::Seat(2),
            "left" | "3" => DeclareDemo::Seat(3),
            other => {
                warn!("MJ3D_DECLARE={other} 不认识（用 all/me/right/opp/left），按关处理");
                DeclareDemo::Off
            }
        }
    }

    /// 这一家开局要不要标成报听。
    pub fn covers(self, seat: usize) -> bool {
        match self {
            DeclareDemo::Off => false,
            DeclareDemo::Seat(s) => s == seat,
            DeclareDemo::All => true,
        }
    }
}

/// 全部运行时开关。
#[derive(Clone, Debug)]
pub struct Tuning {
    /// 用哪套规则（`shanxi` / `taiyuan` / `yuci` / `changzhi`）
    pub rule: String,
    /// 圈风刻的番值（本机规矩；0 = 关，跟旧 JS 引擎一致）
    pub circle_wind: i32,
    /// `MJ3D_QUEMEN=off|hard|bonus`：缺门这一项。默认 `None` = 用预设自己的。
    ///
    /// 用户 2026-11-23 定的口径是忻州**不限缺门**（扣点子），但这里留个入口：
    /// 哪家亲戚说"我们这儿必须缺一门"，改这一个值就行。
    pub quemen: Option<majiang_core::rules::Quemen>,
    /// 固定洗牌种子；`None` = 按时间随机
    pub seed: Option<u32>,
    /// 第一局的庄家
    pub dealer: usize,
    /// 从哪一圈开打（验收用）
    pub circle: usize,
    /// `MJ3D_FAST=1`：**调试快进**。一次设置顶掉一串"等" ——
    /// 不等念牌音、不想 0.68 s、动画 5%、摸牌不顿。
    /// 用户："现在每一局都要等全部牌报完数才能看到结果" —— 这句话说的就是
    /// 出牌时那句念牌音（0.4~0.9 s）卡住了每一手。**只给调试用**，
    /// 正常玩不要开（节奏和声音是这个游戏的一半）。
    pub fast: bool,
    /// `MJ3D_PEEK=1`：开局就停在顶视（等价于一直按住 Shift，验收截图用）
    pub peek: bool,
    /// `MJ3D_DIFFICULTY=rabbit|fox|eagle`：电脑难度（设置文件里没存过的默认值）。
    pub difficulty: majiang_ai::Difficulty,
    /// `MJ3D_AUTOSTART=1`：跳过主菜单直接开局（`MJ3D_FAST` 也隐含这一条）。
    ///
    /// 验收脚本要的是牌局本身：`MJ3D_SHOT_END` / 自播 / 牌谱重放都得有牌局。
    /// 主菜单上来以后它们会停在菜单上，所以这一档得有。
    pub autostart: bool,
    /// `MJ3D_MENU_PAGE=1`：主菜单直接停在设置页（截图验收用）
    pub menu_page: Option<u8>,
    /// `MJ3D_MENU_RULE=2`：主菜单默认选中第几套规矩（0 起，截图验收用）
    pub menu_rule: Option<usize>,
    /// `MJ3D_MENU_CLICK=start`：进菜单后第 5 帧替玩家点一下那颗钮。
    ///
    /// 只给验收用：`MJ3D_AUTOSTART` 能跳过菜单，但那就验不到"点下去以后
    /// 状态真的切过去了"这一段。取值：`start / settings / quit / rule<N> /
    /// vol- / vol+ / pace- / pace+`
    pub menu_click: Option<String>,
    /// `MJ3D_MENU_BACK=200`：进牌局第 N 帧自动"回主菜单"（等价于 Esc 再按 M）。
    ///
    /// 验收用：不这么写就没法在没有人操作窗口的情况下验"回菜单以后桌子真的空了"。
    pub menu_back: Option<u32>,
    /// `MJ3D_MENU_RESUME=120`：进主菜单第 N 帧替玩家点「开始 / 继续对局」。
    ///
    /// 跟 `MJ3D_MENU_BACK` 拼起来就是"进去 → 退回菜单 → 再接着打"的闭环验收，
    /// 而且验的正是这条最要紧的路径：**回菜单之后这一局停住了，回来还接着是它**。
    pub menu_resume: Option<u32>,
    /// `MJ3D_QUIT_AT=60`：牌局第 N 帧直接退出程序（相当于点窗口的 X）。
    ///
    /// 验收"关掉再开还能继续"用：只有真走 `AppExit` 这条路，才验得到
    /// `save_on_exit`（`OnExit(Play)` 在关窗口时不跑）。
    pub quit_at: Option<u32>,
    /// `MJ3D_CLOSE_AT=N`：牌局第 N 帧模拟**点窗口的 X**（走 `WindowCloseRequested`）
    pub close_at: Option<u32>,
    /// `MJ3D_SCRIPT_KEY=菜单:60-160:down`：替玩家按键（`菜单` / `牌局` + 帧号 + 键）。
    ///
    /// 为什么不是 `xdotool`：这台机器跑原生 Wayland，注入不进去。这里直接写
    /// `ButtonInput<KeyCode>`（菜单和牌局读的是同一份）—— 要验"方向键到底是菜单
    /// 吃了，还是相机也偷吃了一口"，只有这样能在无人操作的情况下量出来。
    /// 键名：`up / down / left / right / enter / esc`。
    pub script_key: Option<String>,
    /// `MJ3D_PEEK_AT=0.42`：把顶视进度**钉死**在这个值上（0~1）。
    ///
    /// 过渡的每一帧都长得不一样，等不到、也截不准 —— 钉住它才能一张张验收
    /// "手牌在哪、朝哪、多大"。`MJ3D_PEEK` 只是它的两端（0 和 1）。
    pub peek_at: Option<f32>,
    /// `MJ3D_PEEK_AFTER=120`：第 120 帧起当作"按住了 Shift"，**松开**、再按住
    /// 都是真实过渡（`MJ3D_PEEK_AT` 是钉死）。录制/截图看过渡本身用这个 ——
    /// 钉死能看每一帧长什么样，但看不到"真的按下去以后这一路是怎么走的"。
    pub peek_after: Option<u32>,
    /// `MJ3D_DRAW_DEMO=1`：开局直接摆成"荒庄"（验收荒庄牌用 —— 真荒庄要打穿牌墙才碰得到）
    pub draw_demo: bool,
    /// 从第几局开打，0 起（`MJ3D_ROUND=12` 就是「第 13 局」，验收两位数的侧板）
    pub round: u32,
    /// 自播（四个座位都交给 AI）
    pub autoplay: bool,
    /// 跳过发牌动画
    pub no_deal: bool,
    /// 不画牌面（只看牌背形状）
    pub no_face: bool,
    /// 开局先替玩家暗杠一次（验收杠后补张/墙尾）
    pub kong_at_start: bool,
    /// `MJ3D_DECLARE`：开局把哪几家标成报听。验收"扣倒的手牌"和"报听自动出牌" ——
    /// `all` 能直接复现"四个人都听牌"那种局面，不用等 AI 自己报。
    pub declare_at_start: DeclareDemo,
    /// 不用鼠标也能跑（自播用）
    pub demo_select: bool,
    /// 玩家手牌放在独立的正交图层
    pub hand_layer: bool,
    /// 听牌提示档位（`MJ3D_HINT=off|tenpai|full`，默认只说"报听了在等什么"）
    pub hint: crate::hint::Hint,
    /// 帧率上限（`MJ3D_FPS_CAP`，默认 60；0 = 不封顶）。
    ///
    /// 为什么要有：Wayland + NVIDIA 上 vsync 实测不生效，游戏会一路跑到 157 fps、
    /// 吃 150% CPU。60 以上对一张回合制的牌桌没有意义（实测 60 → 79%、30 → 62%）。
    /// 想看顺滑的视角移动可以 `MJ3D_FPS_CAP=120`。
    pub fps_cap: u32,
    /// `MJ3D_UI_DEMO=1`：动作栏固定显示 碰/杠/胡/过（只给 UI 打磨截图用）
    pub ui_demo: bool,
    /// `MJ3D_WINDOW=1920x1440`：窗口尺寸。录制要固定比例时用它，
    /// 免得每条 take 手动拖窗口、比例还不一样（4:3 适合裁竖屏）。
    pub window: (u32, u32),
    /// 尺寸是不是**环境变量显式给的**。
    ///
    /// 玩家自己拖出来的尺寸记在设置文件里（见 `display`）；录屏脚本钉死的尺寸
    /// 不该写回那个文件，所以这里要分得清"环境变量给了"和"这就是默认值"。
    pub window_given: bool,
    /// `MJ3D_WINDOW_POS=0,0`：窗口位置（逻辑像素）。录屏时把窗口钉在左上角，
    /// `wf-recorder -g` 的抓取区域才是固定的。
    pub window_pos: Option<(i32, i32)>,
    /// `MJ3D_FULLSCREEN=1`：无边框全屏。录屏时用 —— 整屏采集不会带进桌面/其它窗口，
    /// 而且是全屏原生分辨率（2560x1440），比窗口化再裁更清楚。
    pub fullscreen: bool,
    /// `MJ3D_HAND=tenpai`：开局把玩家手牌换成一幅**已经听牌**的 13 张，并标成报听。
    /// 只给拍摄/截图用（"报听之后摸什么打什么"那条镜头需要画面里有牌在等）。
    pub hand_tenpai: bool,
    /// `MJ3D_REC=1`：录制模式 —— 不弹操作提示（调音量那种 toast）、不显示帧率、
    /// 不显示台词字幕和"等哪几张"的提示行。画面里只留牌桌本身。
    pub rec: bool,
    /// `MJ3D_NO_PROPS=1`：把桌面上的"道具"藏起来，只留牌和桌。
    ///
    /// 拍宣传片用：一局打完，四块「添/扣/继续」会翻起来压住翻开的牌 ——
    /// 片子要的是牌本身，不是记分按钮；最新弃牌那支白色箭头同理。
    /// 这些东西的可见性每帧都会被设回来，所以开关的实现是一条跑在那些系统
    /// **之后**的系统（见 `mechanism::hide_props`）。
    pub no_props: bool,
    /// `MJ3D_WIND_FRAME_OFF=1`：关掉"庄家用圆角框标出来"，退回旧的"庄家用金色"。
    /// 只给对照截图用 —— 平时都开。
    ///
    /// **注意名字是 `_OFF`、值取反**（`!flag(...)`）。2026-12-02 盘点发现：这条注释
    /// 原来写的是 `MJ3D_WIND_FRAME=0`，照着设什么都不会变。
    pub wind_frame: bool,
    /// `MJ3D_FIREFLY_FORCE=1`：萤火虫常亮（默认是随机闪灭）。
    /// 调"光点多大多亮"时必须开这个 —— 默认状态下九成时间它们是不可见的，
    /// 截十张图也未必抓到一只亮着的。
    pub firefly_force: bool,
    /// `MJ3D_REPLAY=牌谱.json`：不走正常开局，直接把这局牌重放出来（验收/复现用）
    pub replay_path: Option<String>,
    /// `MJ3D_RECORD=牌谱.json`：一局打完自动存到这里（自播验收牌谱用；平时按 F2）
    pub record_path: Option<String>,
    /// 打 `MJ3D_TRACE` 那些行
    pub trace: bool,
    /// 每秒打一次帧率
    pub fps: bool,
    /// 不加载念牌音
    pub no_voice: bool,
    /// **网页精简版**：不要房间（四面墙/壁画/地毯/全景球），只留牌桌。
    ///
    /// 手机上这台机器扛不住整间屋子：试水版 188 个 mesh 在麒麟上 1280×720 带阴影
    /// 能跑 45 fps，完整场景（600+ mesh、四面墙、壁画、全景）在 iPhone SE 上会把
    /// SoC 烤进热降频（2026-12-05：越玩越卡，14 fps）。`?full=1` 可以还原完整场景。
    pub lite: bool,
    /// `MJ3D_NO_AMBIENCE=1`：不铺环境声（A/B 验收、量混音用）
    pub no_ambience: bool,
    /// `MJ3D_AMB_LAYERS=insects,stream`：只铺这几层（不写就是三层全开）
    pub amb_layers: Option<String>,
    /// 桌子底下那块团花地毯（`textures/carpet_diffuse.jpg`）。默认铺；
    /// `MJ3D_FLOOR_CARPET=0` 关掉（A/B 截图用）。台面还是绒布 —— 这是地面毯。
    pub floor_carpet: bool,
    /// 素材根目录（相对可执行文件或绝对路径）
    pub assets: Option<String>,
    /// 动画时长倍率（截图验收时放慢）
    pub anim_scale: f32,
    /// 手牌滑动时长（毫秒）；`None` = 用默认 260
    pub slide_ms: Option<f32>,
    /// 念牌音音量
    pub voice_vol: Option<f32>,
    /// 音效音量
    pub sfx_vol: Option<f32>,
    /// 环境声总音量
    pub amb_vol: Option<f32>,
    /// 牌搭子（说话那一路）的音量，`MJ3D_TALK_VOL`
    pub talk_vol: Option<f32>,
    /// 加载界面多停几秒（截加载界面用）
    pub load_hold: f32,
    /// `MJ3D_LOAD_STILL=1`：加载牌不翻滚，停在正面（对比法线/刻痕的验收用）
    pub load_still: bool,
    /// 摸牌前先停多久（毫秒）：上家的牌落地 → 停一下 → 下家才摸。`None` = 430。
    pub draw_pause_ms: Option<f32>,
    /// AI 的出牌基准思考时长（毫秒）；`None` = 1000。
    /// 实际每一手会按动作类型/性格/抖动变化，见 `pacing::delay`；
    /// 游戏里按 `[` `]` 能现场调，调完记在 `~/.config/paidazi/settings.conf`。
    pub ai_delay_ms: Option<f32>,
}

impl Default for Tuning {
    /// 不进游戏的那些代码路径（测试、默认构造）用这一份：
    /// 跟"环境变量全没设"时完全一致。
    fn default() -> Self {
        Tuning {
            rule: "koudian".to_string(),
            circle_wind: 2,
            quemen: None,
            seed: None,
            dealer: 0,
            circle: 0,
            round: 0,
            draw_demo: false,
            peek: false,
            peek_at: None,
            difficulty: majiang_ai::Difficulty::Fox,
            autostart: false,
            menu_page: None,
            menu_rule: None,
            menu_click: None,
            menu_back: None,
            menu_resume: None,
            quit_at: None,
            close_at: None,
            script_key: None,
            peek_after: None,
            fast: false,
            autoplay: false,
            no_deal: false,
            no_face: false,
            kong_at_start: false,
            declare_at_start: DeclareDemo::Off,
            demo_select: false,
            hand_layer: true,
            hint: crate::hint::Hint::default(),
            fps_cap: 60,
            ui_demo: false,
            window: (1920, 1080),
            window_given: false,
            window_pos: None,
            fullscreen: false,
            hand_tenpai: false,
            rec: false,
            no_props: false,
            wind_frame: true,
            firefly_force: false,
            replay_path: None,
            record_path: None,
            trace: false,
            fps: false,
            no_voice: false,
            lite: false,
            no_ambience: false,
            amb_layers: None,
            floor_carpet: true,
            assets: None,
            anim_scale: 1.0,
            slide_ms: None,
            voice_vol: None,
            sfx_vol: None,
            amb_vol: None,
            talk_vol: None,
            load_hold: 0.0,
            load_still: false,
            ai_delay_ms: None,
            draw_pause_ms: None,
        }
    }
}

impl Tuning {
    /// 从环境变量读一份。每项都可以缺省。
    pub fn from_env() -> Self {
        let flag = |key: &str| std::env::var(key).is_ok();
        let num = |key: &str| -> Option<f32> {
            std::env::var(key)
                .ok()
                .and_then(|v| v.trim().parse::<f32>().ok())
        };
        let mut t = Tuning {
            rule: std::env::var("MJ3D_RULE").unwrap_or_else(|_| "koudian".into()),
            circle_wind: num("MJ3D_CIRCLE_WIND").map(|v| v as i32).unwrap_or(2),
            quemen: std::env::var("MJ3D_QUEMEN")
                .ok()
                .and_then(|v| parse_quemen(&v)),
            seed: std::env::var("MJ3D_SEED")
                .ok()
                .and_then(|v| v.trim().parse::<u32>().ok()),
            dealer: std::env::var("MJ3D_DEALER")
                .ok()
                .and_then(|v| v.trim().parse::<usize>().ok())
                .unwrap_or(0)
                % 4,
            circle: std::env::var("MJ3D_CIRCLE")
                .ok()
                .and_then(|v| v.trim().parse::<usize>().ok())
                .unwrap_or(0)
                .min(3),
            round: std::env::var("MJ3D_ROUND")
                .ok()
                .and_then(|v| v.trim().parse::<u32>().ok())
                .unwrap_or(0),
            draw_demo: flag("MJ3D_DRAW_DEMO"),
            peek: flag("MJ3D_PEEK"),
            difficulty: std::env::var("MJ3D_DIFFICULTY")
                .ok()
                .and_then(|v| majiang_ai::Difficulty::from_key(&v))
                .unwrap_or(majiang_ai::Difficulty::Fox),
            autostart: flag("MJ3D_AUTOSTART"),
            menu_page: num("MJ3D_MENU_PAGE").map(|v| v as u8),
            menu_rule: std::env::var("MJ3D_MENU_RULE")
                .ok()
                .and_then(|v| v.trim().parse::<usize>().ok()),
            menu_click: std::env::var("MJ3D_MENU_CLICK").ok(),
            menu_back: std::env::var("MJ3D_MENU_BACK")
                .ok()
                .and_then(|v| v.trim().parse::<u32>().ok()),
            menu_resume: std::env::var("MJ3D_MENU_RESUME")
                .ok()
                .and_then(|v| v.trim().parse::<u32>().ok()),
            close_at: std::env::var("MJ3D_CLOSE_AT")
                .ok()
                .and_then(|v| v.trim().parse().ok()),
            quit_at: std::env::var("MJ3D_QUIT_AT")
                .ok()
                .and_then(|v| v.trim().parse::<u32>().ok()),
            script_key: std::env::var("MJ3D_SCRIPT_KEY").ok(),
            peek_at: num("MJ3D_PEEK_AT").map(|v| v.clamp(0.0, 1.0)),
            peek_after: std::env::var("MJ3D_PEEK_AFTER")
                .ok()
                .and_then(|v| v.trim().parse::<u32>().ok()),
            autoplay: flag("MJ3D_AUTOPLAY"),
            no_deal: flag("MJ3D_NO_DEAL"),
            no_face: flag("MJ3D_NO_FACE"),
            kong_at_start: flag("MJ3D_KONG_AT_START"),
            declare_at_start: DeclareDemo::parse(std::env::var("MJ3D_DECLARE").ok().as_deref()),
            demo_select: flag("MJ3D_DEMO_SELECT"),
            hand_layer: std::env::var("MJ3D_HAND_LAYER")
                .map(|v| v != "0")
                .unwrap_or(true),
            hint: crate::hint::Hint::parse(std::env::var("MJ3D_HINT").ok().as_deref()),
            fps_cap: std::env::var("MJ3D_FPS_CAP")
                .ok()
                .and_then(|v| v.trim().parse().ok())
                .unwrap_or(60),
            ui_demo: flag("MJ3D_UI_DEMO"),
            window: std::env::var("MJ3D_WINDOW")
                .ok()
                .and_then(|v| {
                    let (w, h) = v.trim().split_once(['x', 'X', '*'])?;
                    Some((w.trim().parse().ok()?, h.trim().parse().ok()?))
                })
                .unwrap_or((1920, 1080)),
            // 写死 1920×1080 是"没给"；给了才记成显式（见 `display::begin`）
            window_given: std::env::var("MJ3D_WINDOW").is_ok(),
            window_pos: std::env::var("MJ3D_WINDOW_POS").ok().and_then(|v| {
                let (x, y) = v.trim().split_once(',')?;
                Some((x.trim().parse().ok()?, y.trim().parse().ok()?))
            }),
            fullscreen: flag("MJ3D_FULLSCREEN"),
            hand_tenpai: std::env::var("MJ3D_HAND").is_ok_and(|v| v == "tenpai"),
            rec: flag("MJ3D_REC"),
            no_props: flag("MJ3D_NO_PROPS"),
            wind_frame: !flag("MJ3D_WIND_FRAME_OFF"),
            firefly_force: flag("MJ3D_FIREFLY_FORCE"),
            replay_path: std::env::var("MJ3D_REPLAY").ok(),
            record_path: std::env::var("MJ3D_RECORD").ok(),
            trace: flag("MJ3D_TRACE"),
            fps: flag("MJ3D_FPS"),
            no_voice: flag("MJ3D_NO_VOICE"),
            lite: false,
            no_ambience: flag("MJ3D_NO_AMBIENCE"),
            amb_layers: std::env::var("MJ3D_AMB_LAYERS").ok(),
            floor_carpet: std::env::var("MJ3D_FLOOR_CARPET")
                .map(|v| v != "0")
                .unwrap_or(true),
            assets: std::env::var("MJ3D_ASSETS").ok(),
            anim_scale: num("MJ3D_ANIM_SCALE").unwrap_or(1.0),
            slide_ms: num("MJ3D_SLIDE_MS"),
            voice_vol: num("MJ3D_VOICE_VOL").filter(|v| *v >= 0.0),
            sfx_vol: num("MJ3D_SFX_VOL").filter(|v| *v >= 0.0),
            amb_vol: num("MJ3D_AMB_VOL").filter(|v| *v >= 0.0),
            talk_vol: num("MJ3D_TALK_VOL").filter(|v| *v >= 0.0),
            load_hold: num("MJ3D_LOAD_HOLD").unwrap_or(0.0),
            load_still: std::env::var("MJ3D_LOAD_STILL").is_ok_and(|v| v != "0"),
            ai_delay_ms: num("MJ3D_AI_DELAY_MS"),
            draw_pause_ms: num("MJ3D_DRAW_PAUSE_MS"),
            fast: flag("MJ3D_FAST"),
        };
        // `MJ3D_FAST` 是"一条顶一串"的快捷开关：显式给过的单项仍然赢
        if t.fast {
            t.autostart = true;
        }
        // （比如 `MJ3D_FAST=1 MJ3D_ANIM_SCALE=0.3` 就用 0.3）。
        if t.fast {
            t.anim_scale = std::env::var("MJ3D_ANIM_SCALE")
                .ok()
                .and_then(|v| v.parse().ok())
                .unwrap_or(0.05);
            t.ai_delay_ms = Some(0.0);
            t.draw_pause_ms = Some(0.0);
        }
        // web：没有环境变量，也没有主菜单里的那些入口（引导要填名字、要 Key，
        // Toy 版整块不要）。直接开局。
        //
        // **别顺手把 `fast` 也打开**：它把 AI 思考时间、摸牌停顿、动画时长全清零，
        // 屏幕上就是"三家瞬间出完、没有念牌停顿"（2026-12-05 用户先看到的正是这个）。
        // 移植时为了"先让桌子跑起来"开过一次，已经撤掉。
        #[cfg(target_arch = "wasm32")]
        {
            t.autostart = true;
            // 默认"干净牌桌"：房间、壁画、地毯、全景球都不建。`?full=1` 还原。
            t.lite = web_query("full").is_none();
            if t.lite {
                // 环境声是三层循环采样，手机上纯属白烧 CPU
                t.no_ambience = true;
            }
        }
        t
    }

    /// 摸牌前先停多久（秒，**没缩放**）。布局层的动画延迟用这个 ——
    /// `apply_anim` 会统一乘 `MJ3D_ANIM_SCALE`，这里再乘一次就重复了（踩过）。
    pub fn draw_pause_base(&self) -> f32 {
        // 430 → 620 → 520（2026-11-24）：620 那版整体太齐，因为它是**每手都加**的
        // 固定量，把"果断/纠结"的差异压平了。降到 520，快的手能快出来，
        // 慢的手仍然由决策难度撑住（不再是所有人都 1 秒起步）。
        self.draw_pause_ms.unwrap_or(520.0) / 1000.0
    }

    /// 摸牌前的停顿（秒，已按动画倍率放大）。声音、AI 等待用它。
    pub fn draw_pause(&self) -> f32 {
        self.draw_pause_base() * self.anim_scale
    }

    /// AI 的出牌基准思考时长（毫秒）。默认 1000；验收脚本拉到 0 = 瞬发。
    ///
    /// 菜单里那一行的读数和 `[` `]` 的起点都用这个函数 —— 以前菜单写死 700、
    /// 牌局用的是 1000，于是"出牌速度"那一行默认显示「中」，实际是「慢」。
    pub fn ai_delay_ms(&self) -> f32 {
        self.ai_delay_ms.unwrap_or(1000.0)
    }

    /// AI 的出牌基准思考时长（秒）。
    pub fn ai_delay_secs(&self) -> f32 {
        self.ai_delay_ms() / 1000.0
    }

    /// 手牌滑动时长（秒，已乘动画倍率）。
    pub fn slide_dur(&self) -> f32 {
        (self.slide_ms.unwrap_or(crate::motion::HAND_SLIDE_MS) / 1000.0) * self.anim_scale
    }

    /// 念牌音音量。默认 1.0 —— 音频本身已经归一化到 -18 dB，
    /// 再乘一个小于 1 的系数就听不清了。
    pub fn voice_volume(&self) -> f32 {
        self.voice_vol.unwrap_or(1.0)
    }

    /// 牌碰撞音效的总音量。默认 1.0 = 设计电平：素材在生成阶段已经按
    /// "起音后 60 ms 的 RMS"对齐过（落桌比念牌低 8 dB），不需要再压一档。
    pub fn sfx_volume(&self) -> f32 {
        self.sfx_vol.unwrap_or(1.0)
    }

    /// 环境声的总音量。0.62 是量出来的：三层叠起来 -31.6 LUFS，
    /// 比念牌音低 11 dB —— 听得出夜里有虫，但不会把"碰"糊住。
    pub fn ambience_volume(&self) -> f32 {
        self.amb_vol.unwrap_or(0.62)
    }

    /// 牌搭子说话的音量。默认 0.9：它是"桌外的人在说话"，
    /// 不该跟念牌音一样贴脸 —— 实测 TTS 出场电平比念牌素材高 2 dB 左右。
    pub fn talk_volume(&self) -> f32 {
        self.talk_vol.unwrap_or(0.9)
    }
}

/// 从 URL 查询串里读一个开关（只有 wasm 有意义）。
///
/// 浏览器里没有环境变量，但调试开关还是要有 —— `?full=1`、`?dbg=1`、`?mode=timer`
/// 这些走这条路。
#[cfg(target_arch = "wasm32")]
pub fn web_query(name: &str) -> Option<String> {
    let search = web_sys::window()?.location().search().ok()?;
    for kv in search.trim_start_matches('?').split('&') {
        let mut it = kv.splitn(2, '=');
        if it.next() == Some(name) {
            return Some(it.next().unwrap_or("").to_string());
        }
    }
    None
}

/// 读一个环境变量（去空白）。牌搭子那几个开关用它 ——
/// 读一次就够，但散在各处手写 `std::env::var` 会把"空字符串算不算给"搞乱。
pub fn env_string(key: &str) -> String {
    std::env::var(key)
        .map(|v| v.trim().to_string())
        .unwrap_or_default()
}

/// 缺门的三种取值：`off`（不限）/ `hard`（必须缺一门）/ `bonus`（缺门加分）。
pub fn parse_quemen(raw: &str) -> Option<majiang_core::rules::Quemen> {
    use majiang_core::rules::Quemen;
    match raw.trim().to_ascii_lowercase().as_str() {
        "off" | "0" | "none" | "no" => Some(Quemen::Off),
        "hard" | "must" | "1" => Some(Quemen::Hard),
        "bonus" | "yes" => Some(Quemen::Bonus),
        _ => None,
    }
}

/// 全局那一份。第一次用到时从环境变量读，之后只读。
pub fn tuning() -> &'static Tuning {
    static TUNING: OnceLock<Tuning> = OnceLock::new();
    TUNING.get_or_init(Tuning::from_env)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 默认值就是"不设任何环境变量"：家里那套扣点子。
    #[test]
    fn 默认值就是这桌的玩法() {
        let d = Tuning::default();
        assert_eq!(d.rule, "koudian", "默认是家里那套扣点子");
        // 番制那几套才用圈风刻；扣点子是点数制，圈风刻不进分
        assert_eq!(d.circle_wind, 2);
        assert!(!d.no_face && !d.autoplay && !d.no_deal);
        assert_eq!(d.anim_scale, 1.0);
        assert_eq!(d.ai_delay_secs(), 1.0);
        assert_eq!(d.fps_cap, 60, "默认封顶 60：不封顶会烧到 150% CPU");
    }

    /// `MJ3D_DECLARE`：旧的 `1` 还是"下家报听"，`all` 是四家都报听。
    #[test]
    fn 报听验收开关的取值() {
        assert_eq!(DeclareDemo::parse(None), DeclareDemo::Off);
        assert_eq!(DeclareDemo::parse(Some("1")), DeclareDemo::Seat(1));
        assert_eq!(DeclareDemo::parse(Some("me")), DeclareDemo::Seat(0));
        assert_eq!(DeclareDemo::parse(Some("all")), DeclareDemo::All);
        assert_eq!(DeclareDemo::parse(Some("off")), DeclareDemo::Off);
        assert!(DeclareDemo::All.covers(0) && DeclareDemo::All.covers(3));
        assert!(!DeclareDemo::Seat(1).covers(0));
        // 自己报听但没胡牌：这手是自动打的（手牌锁死），也是"四个人都报听"最容易露馅的路径
        assert!(DeclareDemo::Seat(0).covers(0));
    }

    /// 本机规矩要能一句话关掉（对照组用 MJ3D_CIRCLE_WIND=0）。
    #[test]
    fn 圈风可以关() {
        let rules = majiang_core::rules::Rules::shanxi().with_circle_wind(0);
        assert_eq!(rules.house.circle_wind, 0);
    }
}
