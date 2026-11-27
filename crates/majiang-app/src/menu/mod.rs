//! 主菜单：一组**电影式**的标题画面。
//!
//! 用户 2026-11-18 定的形制（推翻了"菜单也摆在牌桌上"那一版）：
//!
//! > 就用夜间的室内场景，但是我们故意营造"看不清"，视角是平视，看到的是墙壁，
//! > 左侧有打开的窗户——这些都用景深模糊掉，能看清的，是桌子上的一盏灯以及被它
//! > 照亮的部分桌面——这是视觉主元素。
//!
//! 所以这一屏的规则和牌局**不一样**：
//!
//! - 牌局守"UI 是桌上的实物"；主菜单是**电影式的叠加层**（文字菜单压在景深虚化
//!   过的背景上）。两屏是一间屋子的两个时刻：在外围看它，和坐进去打。
//! - 字色仍只用现有三种墨（象牙 / 铜 / 朱），这样两屏还是一个游戏。
//! - "看不清"是**故意**的：墙、窗、远处的家具全在焦外，没人会盯着它们看，
//!   所以我们不需要把它们做到经得起看 —— 这是这版最大的省力处。
//!
//! 视觉主角是桌上那盏灯：灯本身做成可见的实物（灯罩 + 灯芯），配辉光；
//! 桌面被它照出一块亮区；其余压暗。

use bevy::prelude::*;
use bevy::window::PrimaryWindow;

use bevy::post_process::bloom::Bloom;
use bevy::post_process::dof::DepthOfField;

mod anim;
mod lamp;
mod room;
mod ui;

// 拆出去之后这几个名字还从 `menu::` 拿得到（main.rs / devhooks.rs 都这么用）
pub use anim::{enter_anim, idle_sway, leave_anim};
pub use lamp::{
    LampPivot, LampShade, LampSway, MenuFadeLevels, MenuLampLevel, MenuLampLight, fade_menu_lamp,
    fade_menu_overlay, fade_menu_post, sway_lamp,
};
pub use room::{enter, exit};
pub use ui::{
    fade_menu_deco, menu_input, sync_difficulty_icon, sync_menu, sync_sideboard, sync_version,
    tune_keys, typing_now,
};

use crate::tuning::tuning;

// --- 机位 ---------------------------------------------------------------

/// 平视机位：站在桌边、眼高约 1.08 m，看向桌面另一头。
///
/// 为什么不是"更高的俯角"：俯角一大就变成"牌局的机位"，也就没有"站在屋子里"的感觉了。
/// 现在这个角度里，桌面只占画面下三分之一，上面是墙，左边是窗 —— 跟用户描述的一致。
fn env_vec3(key: &str, default: Vec3) -> Vec3 {
    let Ok(text) = std::env::var(key) else {
        return default;
    };
    let nums: Vec<f32> = text
        .split(',')
        .filter_map(|v| v.trim().parse().ok())
        .collect();
    if nums.len() == 3 {
        Vec3::new(nums[0], nums[1], nums[2])
    } else {
        default
    }
}

/// 灯罩下沿半径（`frustum(0.072, 0.128, ..)` 的下口）
const SHADE_R: f32 = 0.128;

/// 那盏聚光灯（吊灯）的高度。
///
/// `scene::LAMP_HEIGHT` 是私有的，这里按同一套换算再写一次：地板 -0.72 + 1.95。
/// 灯罩就罩在它上面，罩口正好和灯头齐平 —— 光从罩口往下打。
const LAMP_LIGHT_Y: f32 = -0.72 + 1.95;

/// 墙：桌子后面一面、左边一面（带窗）。
///
/// 2026-11-20 换构图：机位从桌子**另一头**往回看（桌沿在下、灯在上、壁画在中间），
/// 所以挂壁画的那面墙挪到了桌子远端 `WALL_FRONT_Z`。
const WALL_FRONT_Z: f32 = -2.60;
const WALL_LEFT_X: f32 = -3.10;
const WALL_H: f32 = 3.8;

// --- 组件 / 资源 ---------------------------------------------------------

/// 主菜单这一屏的实体（离场时一起删）
#[derive(Component)]
pub struct MenuProp;

/// 菜单那一层屏幕文字（离场时删；它不跟 `MenuProp` 一起沉，是 UI）
#[derive(Component)]
pub struct MenuUi;

/// 菜单里可以点的一行。`page` 决定它属于哪一页（换页时只管显隐）。
#[derive(Component, Clone, Copy, Debug)]
pub struct MenuItem {
    pub act: MenuAct,
    pub page: u8,
    /// 这一行在本页条目表里的下标（行内零件按它对上号）。
    ///
    /// **不能按 `act` 反查**：规矩页那几行都是 `Noop`，`position()` 每次都返回 0，
    /// 结果三行的内容全写到第一行去了（2026-11-20 踩的）。
    pub row: u8,
    /// 原始字面（焦点变化时要重写成 `› xxx`）
    pub label: &'static str,
}

/// 菜单动作
#[derive(Component, Clone, Copy, PartialEq, Eq, Debug)]
pub enum MenuAct {
    /// 开始 / 继续（有局就接着打）
    Start,
    /// 丢掉手上的局，重开一局
    NewGame,
    Settings,
    About,
    Quit,
    Back,
    /// 进"规则"那页（三级，只读说明）
    RuleInfo,
    /// 进"作者"那页（三级：名字、主页、微信二维码）
    AuthorInfo,
    /// 帧率上限（60 / 120 / 不限制，循环）
    FpsCycle,
    /// 进"素材"那页（三级，引用声明）
    Credits,
    /// 打开作者主页（交给系统浏览器）
    Author,
    /// 只显示、点了不做事（关于页那几行）
    Noop,
    /// 改玩家名字（回车打开输入框）
    RenameName,
    /// 补配 / 重配 API key（回车打开三步引导的 key 那两页）
    ConfigKeys,
    /// 进设置里的某一组（页号由 `page_items` 定）
    ///
    /// 2026-11-27 用户："设置菜单项目太多了，堆叠在一起，难找难看。"
    /// 17 行平铺改成 5 组，每组一页。
    Page(u8),
    Volume(i8),
    Pace(i8),
    HintCycle,
    /// 电脑难度（兔子 / 狐狸 / 鹰，循环）
    DifficultyCycle,
    /// 缺门这一项（不挑门 / 必须缺一门 / 缺门加分，循环）
    QuemenCycle,
    /// 牌搭子说话（关 / 联网，循环）
    TalkCycle,
    /// 说话密度（少 / 中 / 多，循环）
    TalkDensityCycle,
    /// 台词字幕（开 / 关，切换）
    SubtitleCycle,
    /// 显示模式（窗口 / 全屏，切换）
    DisplayCycle,
    ResetAll,
}

/// 点「开始一将」之后的**镜头过渡**：从菜单机位推到牌局机位。
///
/// 用户要过这个："菜单的灯照的是同一张桌子，点开局 = 景深收拢 + 镜头推进，是'入席'"。
/// 做法是留在 Menu 状态里演完这段再切 Play —— 切早了牌局会把镜头按回坐姿。
#[derive(Resource, Default)]
pub struct MenuLeave {
    /// 演到第几秒（0 = 没在演）
    pub t: f32,
    pub active: bool,
}

/// 反向过渡：从牌局坐姿退到菜单机位，0.9 s，文字淡入。
///
/// "是不是刚从牌局出来"记在 `session::CameFromPlay` 里 —— 用资源里的布尔而不是
/// `commands.insert_resource`：状态切换时 OnExit 里下的命令不保证在 OnEnter 之前落地。
#[derive(Resource, Default)]
pub struct MenuEnter {
    pub t: f32,
    pub active: bool,
}

/// 设置页那一行里的一块（为了能做"标签 + 刻度条 + 数值"三栏）。
///
/// 为什么要拆：以前每项是**一行 Text**，于是音量只能写成 `牌声 -` / `牌声 +` 两行，
/// 整页 10 行像调试列表。拆成容器 + 三块以后，一项一行，值显示在行内。
#[derive(Component, Clone, Copy, Debug)]
pub struct MenuRowPart {
    pub page: u8,
    /// 这一行在本页条目表里的下标
    pub row: u8,
    pub kind: RowPart,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowPart {
    /// 行首那个 `›`（焦点标记）
    Caret,
    /// 左栏：项目名
    Label,
    /// 右栏：当前值
    Value,
}

/// 设置页某一行的**图标**（目前只有「电脑难度」用：三档只给图标，不写名字）。
#[derive(Component, Clone, Copy, Debug)]
pub struct MenuRowIcon {
    pub page: u8,
    pub row: u8,
}

/// 刻度条的底槽（只有滑块行才有）
#[derive(Component, Clone, Copy, Debug)]
pub struct MenuTrack {
    pub page: u8,
    pub row: u8,
}

/// 刻度条里那条填充
#[derive(Component, Clone, Copy, Debug)]
pub struct MenuFill {
    pub page: u8,
    pub row: u8,
}

/// 右下角那个版本号（只在首页显示，跟页脚一起淡）。
#[derive(Component)]
pub struct MenuVersion;

/// 菜单那两层全屏叠加（暗角 + 压暗层）。进出菜单时它们得淡，不然"啪"地一起消失，
/// 整屏亮度会台阶式跳一下（用户 2026-11-20："镜头停住对准桌面的瞬间还是会闪"）。
#[derive(Component)]
pub struct MenuOverlay;

/// 屏幕底部的操作提示（跟着页变：设置页多一句"←→ 调值"）
#[derive(Component)]
pub struct MenuFooter;

/// 菜单文字那一列的外框：整屏一列，**按页决定顶部对齐还是底部对齐**。
///
/// 首页是"电影式"的，压在桌面亮区上（底对齐）；二级页（设置/关于/规矩）改成
/// **顶端对齐**：标题固定在上方，条目往下长。以前整个块是底对齐的，条目一多就
/// 整体往上顶 —— 三五行还能看，十几行会把标题顶进灯罩里（用户 2026-11-20 提的）。
#[derive(Component)]
pub struct MenuRootBox;

/// 当前页 / 焦点 / 这一页的条目（按显示顺序）
#[derive(Resource)]
pub struct MenuNav {
    pub page: u8,
    pub focus: usize,
    /// 鼠标悬停的条目
    pub hovered: Option<Entity>,
    /// 从哪一页、哪一项进来的（返回时都弹回去）。
    ///
    /// 存 `(页, 焦点下标)`：从「设置」进二级页再 Esc 回来，光标应该还停在「设置」上 ——
    /// 只存页号的话回来会跳回第一项，用户得多按几下。
    pub history: Vec<(u8, usize)>,
    /// 退场动画的文字透明度（1 = 正常，0 = 全透明）
    pub fade: f32,
    /// 上一帧光标在哪。**只有光标真的动了才让悬停接管焦点** ——
    /// 否则光标停在某一行上时，方向键改了 `focus` 也会被 `hovered` 压掉，
    /// 表现就是"上下键没反应"（用户 2026-11-19 报的）。
    pub last_cursor: Option<Vec2>,
}

impl Default for MenuNav {
    fn default() -> Self {
        MenuNav {
            page: 0,
            focus: 0,
            hovered: None,
            history: Vec::new(),
            fade: 1.0,
            last_cursor: None,
        }
    }
}

/// 手调时的读数（按 `T` 显隐；按 `P` 把当前值打进日志）
#[derive(Component)]
pub struct MenuHud;

/// 读数是否显示。默认关 —— 最终画面不该挂着一排调试字。
#[derive(Resource, Default)]
pub struct TuneHud {
    pub shown: bool,
}

/// 屏幕上的标题/条目字号（逻辑像素）
const TITLE_PX: f32 = 92.0;
const ITEM_PX: f32 = 34.0;

/// 菜单的选择（规矩、页码）。**跨菜单会话保留**，所以是全局资源。
#[derive(Resource, Default)]
pub struct MenuChoice {
    pub rule: usize,
    pub page: u8,
}

/// 几套规矩：`(引擎里的键, 菜单上的字)`
///
/// **第一套就是本作默认**：家里那套叫**扣点子**（忻州），按胡的那张牌的点数算钱。
/// 后面几套是番制的地方打法，菜单这一版不提供选择，留作以后开放。
pub const RULES: [(&str, &str); 5] = [
    ("koudian", "扣点子"),
    ("shanxi", "忻州（番制）"),
    ("taiyuan", "太原"),
    ("yuci", "榆次"),
    ("changzhi", "长治"),
];

impl MenuChoice {
    /// 选中那套规矩在 `Rules::preset` 里的键
    pub fn rule_key(&self) -> &'static str {
        RULES[self.rule.min(RULES.len() - 1)].0
    }
}

/// 菜单用到的资源：字体
#[derive(Resource)]
pub struct MenuAssets {
    font: Handle<Font>,
    /// 难度三档的图标（设置页那一行只放图标，不写动物名）
    pub difficulty: [Handle<Image>; 3],
}

/// 主菜单这一屏**可现场手调**的参数（用户 2026-11-20：「开放参数，我来手动调」）。
///
/// 全部有按键（见 `tune_keys`），屏幕左上角实时显示读数，按 `P` 把当前值打到日志里。
#[derive(Resource, Clone, Debug)]
pub struct MenuTune {
    pub eye: Vec3,
    pub look: Vec3,
    /// 对焦距离（米，沿视线方向的深度）
    pub focal: f32,
    /// 光圈 f 值：越小越浅
    pub fstop: f32,
    /// 弥散圆上限（像素）
    pub coc: f32,
    /// 辉光强度
    pub bloom: f32,
}

impl Default for MenuTune {
    fn default() -> Self {
        // 桌上那盏灯在 (0, 1.28, 0)，桌子 0.9 m 见方、桌面 y=0。
        // 站在桌子这头往后看：桌沿在下三分之一，灯在上三分之一，壁画在中间。
        // 玩家坐在 +z 这一侧，看向**对面座位**（-z 方向）；壁画在对面那面墙上。
        let eye = env_vec3("MJ3D_MENU_EYE", Vec3::new(0.00, 1.26, 2.45));
        let look = env_vec3("MJ3D_MENU_LOOK", Vec3::new(0.00, 0.74, -0.30));
        let param = |key: &str, default: f32| {
            std::env::var(key)
                .ok()
                .and_then(|v| v.parse().ok())
                .unwrap_or(default)
        };
        // 对焦：用户 2026-11-20 手调定的 0.622（按几何算出来是 0.662，
        // 他往近处收了 4 cm —— 以他调出来的为准）
        let forward = (look - eye).normalize();
        let right_edge = Vec3::new(SHADE_R, LAMP_LIGHT_Y + 0.04, 0.0);
        let geometric = (right_edge - eye).dot(forward).max(0.05);
        let default_focal = geometric * 0.94;
        MenuTune {
            eye,
            look,
            focal: param("MJ3D_MENU_FOCAL", default_focal),
            fstop: param("MJ3D_MENU_FSTOP", 3.11),
            coc: param("MJ3D_MENU_COC", 20.0),
            bloom: param("MJ3D_MENU_BLOOM", 0.14),
        }
    }
}

/// 版本号：**从 Cargo 读**，不在界面文案里再写一遍（以前 `关于` 页写 0.2.0、
/// `Cargo.toml` 写 0.1.0，两处各说各的）。
pub fn version_label() -> String {
    format!("v{}", env!("CARGO_PKG_VERSION"))
}

/// 开机时的相机机位（主菜单那一屏）。
///
/// 必须是**纯函数、在 App 构建时就能算**：相机是 `Startup` 里建的，而 Startup 里
/// 用 `Commands` 塞资源要等这条 schedule 结束才落地 —— 那样建相机时还读不到，
/// 于是第一帧站在打牌机位（用户看到的"桌面场景一闪而过"）。所以由 `lib.rs`
/// 在 `App` 上直接 `insert_resource`。
pub fn boot_camera() -> Transform {
    let tune = MenuTune::default();
    Transform::from_translation(tune.eye).looking_at(tune.look, Vec3::Y)
}

pub fn setup_assets(mut commands: Commands, server: Res<AssetServer>) {
    commands.insert_resource(MenuAssets {
        // 朱雀仿宋（OFL 1.1，版权 JadeFoci）：只给主菜单这一层文字用
        font: server.load("fonts/ZhuqueFangsong-Regular.ttf"),
        // 难度图标：兔子 / 狐狸 / 鹰（顺序就是 `Difficulty::ALL`）
        difficulty: majiang_ai::Difficulty::ALL.map(|d| server.load(d.icon())),
    });
    let mut choice = MenuChoice::default();
    if let Some(rule) = tuning().menu_rule {
        choice.rule = rule.min(RULES.len() - 1);
    }
    commands.insert_resource(choice);
    commands.init_resource::<MenuTune>();
    commands.init_resource::<MenuNav>();
    // `MJ3D_MENU_PAGE=1`：直接停在设置页（截图验收用）。
    //
    // 以前这条只写进 `choice.page`，而**没有任何人读 `choice.page`** ——
    // 环境变量看着生效、截图里永远是首页（2026-11-23 接说话时才发现）。
    // 真值在 `MenuNav.page`，这里直接落进去。
    if let Some(page) = tuning().menu_page {
        commands.insert_resource(crate::menu::MenuNav {
            page: page.min(5),
            ..Default::default()
        });
    }
    commands.init_resource::<MenuLeave>();
    commands.init_resource::<MenuEnter>();
    commands.init_resource::<crate::session::CameFromPlay>();
    commands.insert_resource(MenuSettings {
        inner: crate::settings::load(),
        note: String::new(),
    });
    commands.init_resource::<TuneHud>();
    commands.init_resource::<MenuBackdrop>();
}

/// 场景里那些"离场要删掉"的东西记在这里，省得再查一遍 Query
#[derive(Resource, Default)]
pub struct MenuBackdrop {
    pub props: Vec<Entity>,
    pub ui: Vec<Entity>,
}

// --- 摆景 ---------------------------------------------------------------

/// 一页的容器（换页时切 `Display`）
#[derive(Component)]
pub struct MenuPageRoot(pub u8);

/// 那一行大标题（首页「麻将」，二级页是自己的名字）
#[derive(Component)]
pub struct MenuTitle;

/// 菜单里的装饰线（标题下的铜线、刻度上的 100% 线）。
///
/// 值是不淡出时的 alpha；`fade_menu_deco` 按 `nav.fade` 乘上去 —— 文字淡到 0 时
/// 这些线也必须一起消失（用户 2026-11-22："菜单里的分割线不会随着菜单文字消失"）。
#[derive(Component)]
pub struct MenuDeco(pub f32);

/// 设置页的条目字面：带上当前值，一眼能看出调到多少
pub fn item_label(act: MenuAct, settings: &MenuSettings, rule: usize) -> String {
    let _ = (settings, rule);
    page_items(1)
        .into_iter()
        .find(|(_, a)| *a == act)
        .map(|(l, _)| l.to_string())
        .unwrap_or_default()
}

/// 规矩页那三行文字：名字 / 细目 / 说明。
///
/// 名字写成「忻州（本作默认）」而不是「山西」：引擎预设键叫 `shanxi`，但这套规则实际
/// 是**忻州市区**的打法，山西内部差得远（太原立四、榆次、长治推倒胡各是一套）；
/// 而忻州自己下面各县（原平、定襄、五台、河曲……）细节也不一样。所以不写"山西"、
/// 也不硬说"忻州麻将"就是唯一打法，而是"忻州（本作默认）"+ 一句限定，既清楚又不骗人。
pub fn rule_page_lines() -> [String; 5] {
    use majiang_core::rules::{Quemen, Rules};
    let r = Rules::preset(RULES[0].0).unwrap_or_else(Rules::shanxi);
    [
        match (r.allow_chow, r.allow_pong, r.allow_kong) {
            (false, true, true) => "不能吃，只能碰、杠".to_string(),
            (true, true, true) => "可吃、可碰、可杠".to_string(),
            (false, true, false) => "不能吃，只能碰".to_string(),
            _ => "只能自摸".to_string(),
        },
        if r.must_declare_tenpai {
            "须报听才能胡".to_string()
        } else {
            "成牌即胡，不必报听".to_string()
        },
        match r.quemen {
            Quemen::Hard => "必须缺一门才可胡".to_string(),
            Quemen::Bonus => "缺一门有赏".to_string(),
            Quemen::Off => "不挑门".to_string(),
        },
        if r.seven_pairs && r.thirteen_orphans {
            "七对、十三幺可胡".to_string()
        } else if r.seven_pairs {
            "七对可胡".to_string()
        } else if r.thirteen_orphans {
            "十三幺可胡".to_string()
        } else {
            "没有特殊花样".to_string()
        },
        // 算分：两套模型差得很远，得单独说一行
        if r.scoring == majiang_core::rules::Scoring::Points {
            format!(
                "点数：点炮满 {} 点 · 自摸翻倍 · 一包三",
                r.points.min_deal_in
            )
        } else {
            "按番算：底分 + 番种，自摸翻倍".to_string()
        },
    ]
}

/// 素材页那几行：**每条都写清来源和授权**（引用别人的东西，得说清楚怎么用的）。
///
/// 详细到 URL、具体文件、处理步骤的版本在 `assets/NOTICE.md`；这一页只写玩家/同行
/// 需要知道的那一层：谁的东西、什么授权。
pub fn credits_page_lines() -> [String; 7] {
    [
        "牌面 一点麻雀字体（M+ 字型授权）".to_string(),
        "壁画 永乐宫《朝元图》（公有领域）".to_string(),
        "字体 朱雀仿宋（SIL OFL 1.1）".to_string(),
        "牌声 Freesound 录音（CC0）".to_string(),
        "念牌 Qwen3-TTS 生成".to_string(),
        "环境声 ElevenLabs 音效库（免版税）".to_string(),
        // 难度图标：game-icons.net 的 CC BY 3.0 —— 署名就是它要的那一笔
        "难度图标 game-icons.net（CC BY 3.0）".to_string(),
    ]
}

/// 设置页某一行的**当前值**（右栏那一串）。
pub fn setting_value(act: MenuAct, settings: &MenuSettings, rule: usize) -> String {
    let pct = |v: Option<f32>| format!("{:.0}%", v.unwrap_or(1.0) * 100.0);
    match act {
        // 分组行：右栏写"这一组有几项"，一眼看出里面有多少东西
        MenuAct::Page(page) => {
            // 这一组里有多少项（去掉"返回"）
            let n = page_items(page)
                .into_iter()
                .filter(|(_, a)| *a != MenuAct::Back)
                .count();
            format!("{n} 项")
        }
        // 右栏只有 130 px：名字最多 8 个字，直接显示会折行压到下一行（检视 P2-12）
        MenuAct::RenameName => crate::player::display_name(5),
        // 两把 key 的配置情况：一眼看出缺哪把（用户 2026-11-26 要的入口）
        MenuAct::ConfigKeys => {
            let ds = crate::talk::key().is_some();
            let bl = crate::talk::dashscope_key().is_some();
            match (ds, bl) {
                (true, true) => "已配置".to_string(),
                (false, false) => "未配置".to_string(),
                (true, false) => "缺百炼".to_string(),
                (false, true) => "缺 DeepSeek".to_string(),
            }
        }
        MenuAct::Volume(1) => pct(settings.inner.sfx_volume),
        MenuAct::Volume(2) => pct(settings.inner.voice_volume),
        // 环境声的默认不是 100%（`MJ3D_AMB_VOL` 没设时是 62%）：读数要跟滑条
        // 用同一个起点，不然会出现"条在半格、字写 100%"的自相矛盾
        MenuAct::Volume(3) => {
            pct(Some(settings.inner.ambience_volume.unwrap_or_else(|| {
                crate::tuning::tuning().ambience_volume()
            })))
        }
        // 工程单位换成玩家语言，毫秒留在括号里
        MenuAct::Pace(_) => {
            // 只给"快/中/慢"：毫秒是工程单位，玩家看不出 700 和 850 的区别
            pace_name(
                settings
                    .inner
                    .ai_delay_ms
                    .unwrap_or_else(|| crate::tuning::tuning().ai_delay_ms()),
            )
            .to_string()
        }
        // 默认值必须跟**实际行为**一致：`hint.rs` 里 `Hint::default()` 是 Tenpai
        // （不给设置文件时，桌面上的确会提示"在等哪几张"）。以前菜单按 Off 显示，
        // 玩家会以为提示是关的 —— 用户 2026-11-21 就说过"听牌提示我好像从没见过"。
        MenuAct::HintCycle => hint_name(settings.inner.hint.unwrap_or_default()).to_string(),
        // 缺门：扣点子默认"不挑门"（用户 2026-11-23 跟家里确认），这里能改
        MenuAct::QuemenCycle => quemen_name(settings.quemen()).to_string(),
        // 牌搭子：默认「预录」（有声音、不联网、不花钱），联网要自己开
        MenuAct::TalkCycle => talk_name(settings.talk()).to_string(),
        MenuAct::TalkDensityCycle => settings.talk_density().name().to_string(),
        MenuAct::SubtitleCycle => {
            if settings.inner.subtitles == Some(false) {
                "关".to_string()
            } else {
                "开".to_string()
            }
        }
        MenuAct::Volume(4) => pct(Some(
            settings
                .inner
                .talk_volume
                .unwrap_or_else(|| crate::tuning::tuning().talk_volume()),
        )),
        // 难度这一行：**动物图标 + 一句行为**（用户 2026-11-23："兔子图标 守株待兔"）。
        // 图标由 `sync_difficulty_icon` 换，文字在这里出 —— 两者读同一个
        // `settings.difficulty()`，不会各说各的。
        MenuAct::DifficultyCycle => settings.difficulty().idiom().to_string(),
        MenuAct::FpsCycle => fps_name(settings.inner.fps_cap.unwrap_or_else(default_fps)),
        // 窗口/全屏的真值在 `display` 里（F11 也能改它，菜单只是个入口）
        MenuAct::DisplayCycle => crate::display::label().to_string(),
        _ => {
            let _ = rule;
            String::new()
        }
    }
}

/// 这一行的刻度条该填多少（0..1）。`None` = 这一行没有条。
pub fn setting_fraction(act: MenuAct, settings: &MenuSettings) -> Option<f32> {
    match act {
        // 音量上限是 1.5（`Settings` 里允许到 150%），条子按 0..1.5 铺
        MenuAct::Volume(1) => Some(settings.inner.sfx_volume.unwrap_or(1.0) / 1.5),
        MenuAct::Volume(2) => Some(settings.inner.voice_volume.unwrap_or(1.0) / 1.5),
        MenuAct::Volume(3) => Some(
            settings
                .inner
                .ambience_volume
                .unwrap_or_else(|| crate::tuning::tuning().ambience_volume())
                / 1.5,
        ),
        MenuAct::Volume(4) => Some(
            settings
                .inner
                .talk_volume
                .unwrap_or_else(|| crate::tuning::tuning().talk_volume())
                / 1.5,
        ),
        MenuAct::Pace(_) => Some(
            settings
                .inner
                .ai_delay_ms
                .unwrap_or_else(|| crate::tuning::tuning().ai_delay_ms())
                / 3000.0,
        ),
        _ => None,
    }
}

/// 这一行能不能用 **←/→** 调。
///
/// 判据就一句话：`adjust` 认的动作都算。以前这里写的是"有刻度的行 + 听牌提示"，
/// 于是「电脑难度」「帧率上限」两行 ←→ **按了没反应**（回车才行），
/// 而难度行的页脚还写着"←→ 换一档" —— 说明书和现实对不上（2026-11-23 修）。
pub fn is_adjustable(act: MenuAct) -> bool {
    // 名字按回车是"打开输入框"，不是循环切换
    if matches!(
        act,
        MenuAct::RenameName | MenuAct::ConfigKeys | MenuAct::Page(_)
    ) {
        return false;
    }
    matches!(
        act,
        MenuAct::Volume(_)
            | MenuAct::Pace(_)
            | MenuAct::HintCycle
            | MenuAct::FpsCycle
            | MenuAct::DifficultyCycle
            | MenuAct::QuemenCycle
            | MenuAct::TalkCycle
            | MenuAct::TalkDensityCycle
            | MenuAct::SubtitleCycle
            | MenuAct::DisplayCycle
    )
}

/// 规矩的一句话说明：**从预设里读出来**，不手写 —— 否则改了规则就会跟菜单对不上。
pub fn rule_blurb(key: &str) -> String {
    use majiang_core::rules::{Quemen, Rules};
    let Some(r) = Rules::preset(key) else {
        return String::new();
    };
    let mut out: Vec<&str> = Vec::new();
    out.push(if r.allow_chow { "可吃" } else { "不吃" });
    match (r.allow_pong, r.allow_kong) {
        (true, true) => out.push("可碰杠"),
        (true, false) => out.push("可碰"),
        (false, true) => out.push("可杠"),
        (false, false) => out.push("只能自摸"),
    }
    out.push(if r.must_declare_tenpai {
        "须报听"
    } else {
        "成牌即胡"
    });
    out.push(match r.quemen {
        Quemen::Hard => "须缺一门",
        Quemen::Bonus => "缺门加分",
        Quemen::Off => "不挑门",
    });
    if r.locked_tiles > 0 {
        // 立四：开局手牌里锁死几张，打不出去
        return format!("{} · 开局锁 {} 张", out.join(" · "), r.locked_tiles);
    }
    if r.thirteen_orphans {
        out.push("十三幺");
    }
    if r.seven_pairs {
        out.push("七对");
    }
    out.join(" · ")
}

/// 左右键/回车都走这里：把某一行的值挪一档。滑块行按 `dir` 加/减，
/// 「听牌提示」「规矩」这类循环项按 `dir` 顺时针/逆时针换。
pub fn adjust(act: MenuAct, dir: i8, settings: &mut MenuSettings, choice: &mut MenuChoice) {
    match act {
        MenuAct::Volume(k) => settings.bump_volume(match k {
            1 => dir,
            2 => 2 * dir,
            4 => 4 * dir,
            _ => 3 * dir,
        }),
        MenuAct::Pace(_) => settings.bump_pace(dir),
        MenuAct::HintCycle => settings.cycle_hint_dir(dir),
        MenuAct::QuemenCycle => settings.cycle_quemen(dir),
        MenuAct::TalkCycle => settings.cycle_talk(dir),
        MenuAct::TalkDensityCycle => settings.cycle_talk_density(dir),
        MenuAct::SubtitleCycle => {
            // 只有开/关两档，按哪个方向都是切换。
            //
            // **必须 `saved()`**：回到牌局时 `enter_play` 会从磁盘重新读一份 `Prefs`
            // （`sync_settings` / `sync_subtitle` 盯着它变没变）。只改内存不写盘，
            // 菜单里显示"关"了，牌局照旧 —— 2026-11-25 用户实测。
            // 真正的取反：`Some(x != Some(false))` 会永远得到 `Some(true)`，关不掉。
            let on = settings.inner.subtitles != Some(false);
            settings.inner.subtitles = Some(!on);
            settings.saved();
        }
        MenuAct::DifficultyCycle => settings.cycle_difficulty(dir),
        MenuAct::FpsCycle => settings.cycle_fps(dir),
        MenuAct::DisplayCycle => settings.cycle_display(),
        _ => {
            let _ = choice;
        }
    }
}

/// 各页的条目表：`(字面, 动作)`。顺序就是上下键的顺序。
/// 一共几页（0 首页、1 设置、2 关于、3 规则、4 素材、5 作者、6..=10 设置分组）。
pub const PAGE_COUNT: u8 = 11;

/// 是不是"设置那一类"页面（一级设置页和它的分组页）：这些页用三栏行（名 | 条 | 值）。
pub fn is_settings_page(page: u8) -> bool {
    page == 1 || page >= 6
}

pub fn page_items(page: u8) -> Vec<(&'static str, MenuAct)> {
    match page {
        // 一级：只有四件事（用户："首页仅保留开始、设置、关于、退出"）
        0 => vec![
            // 这两个字面只是兜底，真正显示的在 `sync_menu` 里按"有没有局"改写：
            // 有局 →「入座继续 · 第 N 局」；没局 →「开局」
            ("开局", MenuAct::Start),
            // 有遗留的局时才显示（`sync_menu` 按会话状态切 `Display`）
            ("换一桌", MenuAct::NewGame),
            ("设置", MenuAct::Settings),
            ("关于", MenuAct::About),
            ("退出", MenuAct::Quit),
        ],
        // 二级：设置。**一项一行**，值在行内改（←/→ 或 Enter 循环），
        // 不再是一项拆成 "- 牌声" / "+ 牌声" 两行（用户 2026-11-20："设置页像调试列表"）
        1 => vec![
            // 17 行平铺太挤（用户 2026-11-27："项目太多了，堆叠在一起，难找难看"），
            // 改成 5 组，每组一页。右栏写"几项"，一眼知道里面有多少东西。
            ("我的", MenuAct::Page(6)),
            ("声音", MenuAct::Page(7)),
            ("牌局", MenuAct::Page(8)),
            ("显示", MenuAct::Page(9)),
            ("搭子", MenuAct::Page(10)),
            ("恢复默认设置", MenuAct::ResetAll),
            ("返回", MenuAct::Back),
        ],
        // 6：我的（我是谁）
        6 => vec![
            ("玩家名字", MenuAct::RenameName),
            ("接口 Key", MenuAct::ConfigKeys),
            ("返回", MenuAct::Back),
        ],
        // 7：声音
        7 => vec![
            ("音效", MenuAct::Volume(1)),
            ("玩家人声", MenuAct::Volume(2)),
            ("环境声", MenuAct::Volume(3)),
            ("搭子音量", MenuAct::Volume(4)),
            ("返回", MenuAct::Back),
        ],
        // 8：牌局
        8 => vec![
            ("出牌速度", MenuAct::Pace(0)),
            ("电脑难度", MenuAct::DifficultyCycle),
            ("缺门", MenuAct::QuemenCycle),
            ("听牌提示", MenuAct::HintCycle),
            ("返回", MenuAct::Back),
        ],
        // 9：显示
        9 => vec![
            ("帧率上限", MenuAct::FpsCycle),
            ("显示模式", MenuAct::DisplayCycle),
            ("返回", MenuAct::Back),
        ],
        // 10：牌搭子
        10 => vec![
            ("牌搭子说话", MenuAct::TalkCycle),
            ("说话密度", MenuAct::TalkDensityCycle),
            ("台词字幕", MenuAct::SubtitleCycle),
            ("返回", MenuAct::Back),
        ],
        // 二级：关于。**只放四件事**：版本、规则、作者、素材 —— 具体内容都收在三级，
        // 这一页不再堆字（用户 2026-11-20："把相关内容进一步收纳到第三级"）
        2 => vec![
            ("版本 0.2.0", MenuAct::Noop),
            ("规则", MenuAct::RuleInfo),
            ("作者", MenuAct::AuthorInfo),
            ("素材", MenuAct::Credits),
            ("返回", MenuAct::Back),
        ],
        // 三级：规则（**只读**）。这一版不提供选择：只按默认那套打。
        //
        // **不写出处**（用户 2026-11-20："游戏规则不要显示忻州，仅仅把具体规则内容
        // 写出来"）—— 名字对玩家没用，他要看的是"吃不吃、怎么胡"。
        3 => vec![
            ("吃碰杠", MenuAct::Noop),
            ("听牌", MenuAct::Noop),
            ("缺门", MenuAct::Noop),
            ("花样", MenuAct::Noop),
            ("算分", MenuAct::Noop),
            ("返回", MenuAct::Back),
        ],
        // 三级：作者（名字 / 主页 / 微信二维码）
        5 => vec![
            ("尹国冰", MenuAct::Noop),
            ("yinguobing.cn", MenuAct::Author),
            ("返回", MenuAct::Back),
        ],
        // 三级：素材（引用声明）
        _ => vec![
            ("牌面", MenuAct::Noop),
            ("壁画", MenuAct::Noop),
            ("字体", MenuAct::Noop),
            ("牌声", MenuAct::Noop),
            ("念牌", MenuAct::Noop),
            ("环境声", MenuAct::Noop),
            ("图标", MenuAct::Noop),
            ("返回", MenuAct::Back),
        ],
    }
}

/// 象牙：字的主色（跟牌局同一套墨）
const TEXT: Color = Color::srgba(0.93, 0.90, 0.83, 0.96);
/// 没选中的条目
const DIM: Color = Color::srgba(0.93, 0.90, 0.83, 0.52);
/// 铜：分隔线
const BRASS: Color = Color::srgba(0.690, 0.541, 0.275, 0.8);

/// 执行一个菜单动作（鼠标、键盘、验收脚本共用同一条路径）
#[allow(clippy::too_many_arguments)]
pub fn apply(
    act: MenuAct,
    _next: &mut NextState<crate::AppState>,
    exit: &mut MessageWriter<AppExit>,
    nav: &mut MenuNav,
    choice: &mut MenuChoice,
    settings: &mut MenuSettings,
    leave: &mut MenuLeave,
    session: Option<&crate::play::Table>,
    saved: &mut crate::session::PendingResume,
    fresh: &mut crate::session::FreshGame,
) {
    match act {
        // 改名字 / 补配 key 由输入浮层接管（`menu_input` 在调 `apply` 之前就拦下了）
        MenuAct::RenameName => {}
        // 补配 key 由输入浮层接管（同「玩家名字」）
        MenuAct::ConfigKeys => {}
        // 不是立刻切状态：先把镜头推过去（见 `leave_anim`）
        MenuAct::Start => {
            // **内存里没有、磁盘上也没有**，这一下才是"开新的一局"。
            // 只看 `session` 是不够的：关掉程序再进来，这一局在 `resume.json` 里，
            // `Table` 资源还不存在 —— 以前这里就把「继续对局」当成了「新开」，
            // 于是菜单写着继续、点进去是一副新牌（用户实测）。
            if session.is_none() && saved.0.is_none() {
                fresh.0 = true;
            }
            if !leave.active {
                leave.active = true;
                leave.t = 0.0;
            }
        }
        MenuAct::NewGame => {
            crate::resume::clear();
            // 磁盘删了还不够：`session::PendingResume` 里还攥着那一份，不清掉的话
            // `enter_play` 又会把"新开"变成"继续"
            saved.0 = None;
            fresh.0 = true;
            if !leave.active {
                leave.active = true;
                leave.t = 0.0;
            }
        }
        MenuAct::Quit => {
            exit.write(AppExit::Success);
        }
        MenuAct::Page(page) => {
            nav.history.push((nav.page, nav.focus));
            nav.page = page;
            nav.focus = 0;
        }
        MenuAct::Settings => {
            nav.history.push((nav.page, nav.focus));
            nav.page = 1;
            nav.focus = 0;
        }
        MenuAct::About => {
            nav.history.push((nav.page, nav.focus));
            nav.page = 2;
            nav.focus = 0;
        }
        MenuAct::RuleInfo => {
            nav.history.push((nav.page, nav.focus));
            nav.page = 3;
            nav.focus = 0;
        }
        MenuAct::Credits => {
            nav.history.push((nav.page, nav.focus));
            nav.page = 4;
            nav.focus = 0;
        }
        MenuAct::AuthorInfo => {
            nav.history.push((nav.page, nav.focus));
            nav.page = 5;
            nav.focus = 0;
        }
        MenuAct::Author => {
            // 作者主页：交给系统浏览器（Linux 用 xdg-open）。开不起来就算了，
            // 不值得为一颗菜单项弹错误框 —— 日志里留一行就够。
            const HOME: &str = "https://yinguobing.cn";
            info!("打开作者主页：{HOME}");
            // **三路 stdio 全接 /dev/null**：`xdg-open` 会把浏览器接进我们这桌
            // 终端继承的 fd 上 —— Chrome 一说话就往我们的日志里写
            // `Opening in existing browser session.`、zygote 的 `Broken pipe`
            // （用户 2026-11-20 报的）。跟浏览器共用终端不是我们想要的。
            if let Err(e) = crate::menu::open_in_browser(HOME) {
                warn!("打不开浏览器（{e}）");
            }
        }
        MenuAct::Back => {
            let (page, focus) = nav.history.pop().unwrap_or((0, 0));
            nav.page = page;
            nav.focus = focus;
        }
        MenuAct::Noop => {}
        // 设置页的滑块/循环项：回车 = 往右调一格（帧率、听牌提示、难度都走这里）
        MenuAct::Volume(_)
        | MenuAct::Pace(_)
        | MenuAct::HintCycle
        | MenuAct::FpsCycle
        | MenuAct::DifficultyCycle
        | MenuAct::QuemenCycle
        | MenuAct::TalkCycle
        | MenuAct::TalkDensityCycle
        | MenuAct::SubtitleCycle
        | MenuAct::DisplayCycle => adjust(act, 1, settings, choice),
        MenuAct::ResetAll => settings.reset(),
    }
    nav.hovered = None;
}

/// 菜单里改的这几项设置（写盘、给牌局用）
#[derive(Resource, Default)]
pub struct MenuSettings {
    pub inner: crate::settings::Settings,
    /// 给读数用：最近改了什么
    pub note: String,
}

impl MenuSettings {
    fn saved(&mut self) {
        // 测试里**不落盘**（2026-11-26 检视 P0-1）：菜单测试每次都调 adjust，
        // 以前等于"跑一次 cargo test 就把玩家真实设置清一次"。
        // 真要验写入的走 `settings::save_to` 的显式路径（见 settings 的测试）。
        #[cfg(test)]
        return;
        #[cfg(not(test))]
        crate::settings::save(&self.inner);
    }
    fn bump_volume(&mut self, which: i8) {
        // 环境声的"默认"不是 100%（`MJ3D_AMB_VOL` 没设时是 62%），所以它的起点
        // 要按默认值算，否则第一次按 → 会从 100% 跳下来。牌搭子同理（默认 90%）。
        let now = match which.abs() {
            1 => self.inner.sfx_volume.unwrap_or(1.0),
            2 => self.inner.voice_volume.unwrap_or(1.0),
            4 => self
                .inner
                .talk_volume
                .unwrap_or_else(|| crate::tuning::tuning().talk_volume()),
            _ => self
                .inner
                .ambience_volume
                .unwrap_or_else(|| crate::tuning::tuning().ambience_volume()),
        };
        let want = (now + 0.05 * which.signum() as f32).clamp(0.0, 1.5);
        let name = match which.abs() {
            1 => "音效",
            2 => "玩家人声",
            4 => "搭子音量",
            _ => "环境声",
        };
        match which.abs() {
            1 => self.inner.sfx_volume = Some(want),
            2 => self.inner.voice_volume = Some(want),
            4 => self.inner.talk_volume = Some(want),
            _ => self.inner.ambience_volume = Some(want),
        }
        self.note = format!("{name} {:.0}%", want * 100.0);
        self.saved();
    }
    fn bump_pace(&mut self, dir: i8) {
        let now = self
            .inner
            .ai_delay_ms
            .unwrap_or_else(|| crate::tuning::tuning().ai_delay_ms());
        let want = (now + 150.0 * dir.signum() as f32).clamp(0.0, 3000.0);
        self.inner.ai_delay_ms = Some(want);
        self.note = format!("出牌速度 {}", pace_name(want));
        self.saved();
    }
    fn cycle_hint_dir(&mut self, dir: i8) {
        let order = [
            crate::hint::Hint::Off,
            crate::hint::Hint::Tenpai,
            crate::hint::Hint::Full,
        ];
        let now = self.inner.hint.unwrap_or_default();
        let at = order.iter().position(|h| *h == now).unwrap_or(0) as i8;
        let next = order[(at + dir.signum()).rem_euclid(order.len() as i8) as usize];
        self.inner.hint = Some(next);
        self.note = format!("提示 {}", hint_name(next));
        self.saved();
    }
    /// 当前缺门档：设置文件里的优先，没设过回落到 `MJ3D_QUEMEN`，再没有就是预设自己的
    /// （扣点子 = 不挑门）。
    pub fn quemen(&self) -> majiang_core::rules::Quemen {
        self.inner.quemen.unwrap_or_else(|| {
            crate::tuning::tuning()
                .quemen
                .unwrap_or(majiang_core::rules::Quemen::Off)
        })
    }

    /// 缺门循环：不挑门 → 必须缺一门 → 缺门加分。
    fn cycle_quemen(&mut self, dir: i8) {
        use majiang_core::rules::Quemen;
        let order = [Quemen::Off, Quemen::Hard, Quemen::Bonus];
        let now = self.quemen();
        let at = order.iter().position(|q| *q == now).unwrap_or(0) as i8;
        let next = order[(at + dir.signum()).rem_euclid(order.len() as i8) as usize];
        self.inner.quemen = Some(next);
        self.note = format!("缺门 {}", quemen_name(next));
        self.saved();
    }

    /// 牌搭子说话当前档：设置文件优先，其次 `MJ3D_TALK`，再不行「联网」。
    pub fn talk(&self) -> majiang_talk::Mode {
        self.inner
            .talk
            .or_else(|| majiang_talk::Mode::parse(&crate::tuning::env_string("MJ3D_TALK")))
            .unwrap_or_default()
    }

    /// 说话密度当前档。
    pub fn talk_density(&self) -> majiang_talk::Density {
        self.inner
            .talk_density
            .or_else(|| {
                majiang_talk::Density::parse(&crate::tuning::env_string("MJ3D_TALK_DENSITY"))
            })
            .unwrap_or_default()
    }

    /// 说话档循环：关 → 联网（预录那一档已经删了）。
    ///
    /// 没 key 的时候「联网」也让人选 —— 只是进去没声音，页脚会说明去哪儿放 key。
    fn cycle_talk(&mut self, dir: i8) {
        use majiang_talk::Mode;
        let order = [Mode::Off, Mode::Live];
        let now = self.talk();
        let at = order.iter().position(|m| *m == now).unwrap_or(1) as i8;
        let next = order[(at + dir.signum()).rem_euclid(order.len() as i8) as usize];
        self.inner.talk = Some(next);
        self.note = format!("牌搭子 {}", next.name());
        self.saved();
    }

    /// 说话密度循环：少 → 中 → 多。
    fn cycle_talk_density(&mut self, dir: i8) {
        use majiang_talk::Density;
        let order = [Density::Low, Density::Mid, Density::High];
        let now = self.talk_density();
        let at = order.iter().position(|d| *d == now).unwrap_or(0) as i8;
        let next = order[(at + dir.signum()).rem_euclid(order.len() as i8) as usize];
        self.inner.talk_density = Some(next);
        self.note = format!("说话密度 {}", next.name());
        self.saved();
    }

    /// 当前难度：设置文件里的优先，没设过才回落到 `MJ3D_DIFFICULTY` / 默认（狐狸）。
    pub fn difficulty(&self) -> majiang_ai::Difficulty {
        self.inner
            .difficulty
            .unwrap_or_else(|| crate::tuning::tuning().difficulty)
    }

    /// 难度循环：兔子 → 狐狸 → 鹰。
    fn cycle_difficulty(&mut self, dir: i8) {
        let now = self.difficulty();
        let at = majiang_ai::Difficulty::ALL
            .iter()
            .position(|d| *d == now)
            .unwrap_or(1) as i8;
        let next = majiang_ai::Difficulty::ALL
            [(at + dir.signum()).rem_euclid(majiang_ai::Difficulty::ALL.len() as i8) as usize];
        self.inner.difficulty = Some(next);
        self.note = format!("难度 {} · {}", next.label(), next.idiom());
        self.saved();
    }

    /// 窗口 ⇄ 全屏。真正的切换由 `display::apply_display` 落到窗口上，
    /// 这里只翻开关、记读数、写盘。
    fn cycle_display(&mut self) {
        let want = crate::display::toggle_fullscreen();
        self.inner.fullscreen = Some(want);
        self.note = format!("显示 {}", crate::display::label());
        self.saved();
    }

    /// 帧率上限循环：60 → 120 → 不限制。笔记本封在 60 能明显降温。
    fn cycle_fps(&mut self, dir: i8) {
        const STEPS: [f32; 3] = [60.0, 120.0, 0.0];
        let now = self.inner.fps_cap.unwrap_or_else(default_fps);
        let at = STEPS
            .iter()
            .position(|s| (*s - now).abs() < 1.0)
            .unwrap_or(0) as i8;
        let next = STEPS[(at + dir.signum()).rem_euclid(STEPS.len() as i8) as usize];
        self.inner.fps_cap = Some(next);
        self.note = format!("帧率 {}", fps_name(next));
        self.saved();
    }

    fn reset(&mut self) {
        self.inner = crate::settings::Settings::default();
        // 显示模式也要收回去：不然"恢复默认"以后窗口还是全屏，
        // 而设置文件里已经没这条了（下次启动就变窗口，看着像设置没生效）
        crate::display::set_fullscreen(crate::tuning::tuning().fullscreen);
        self.note = "已恢复默认设置".to_string();
        self.saved();
    }
}

/// 没设置过时用环境变量那档（默认 60）。
fn default_fps() -> f32 {
    crate::tuning::tuning().fps_cap as f32
}

fn fps_name(fps: f32) -> String {
    if fps <= 0.0 {
        "不限制".to_string()
    } else {
        format!("{fps:.0}")
    }
}

/// 出牌速度的三档名字（跟读数、提示、设置页共用一个判据）。
fn pace_name(ms: f32) -> &'static str {
    if ms < 450.0 {
        "快"
    } else if ms < 900.0 {
        "中"
    } else {
        "慢"
    }
}

/// 设置页每一行的**一句话说明**：光标停在哪一项，页脚就解释哪一项。
///
/// 用户 2026-11-20："节奏是什么？听牌提示在哪里，我好像从没见过。" —— 光有名字不够，
/// 玩家得知道这一项动的是什么、默认是什么。
pub fn setting_explain(act: MenuAct) -> &'static str {
    match act {
        MenuAct::Volume(1) => "牌落桌、摸牌、碰、杠、洗牌、胡，全在这条",
        MenuAct::Volume(2) => "四家念牌的声音，谁出牌谁出声",
        MenuAct::Volume(3) => "屋外的虫鸣与风，垫在最底层",
        MenuAct::Pace(_) => "电脑想多久再出牌；快 = 不磨蹭，慢 = 像人在想",
        MenuAct::HintCycle => "报听之后在等哪张牌；默认关，开了才看得见",
        // 三档的"行为特征"一次说全：这一行是整页宽，放得下。
        // 用用户 2026-11-23 定的口径（不重复动物名，写它怎么打）。
        MenuAct::DifficultyCycle => "←→ 换一档：越往右越会算、越会防守",
        MenuAct::FpsCycle => "封住帧率降温；120 更顺滑，也更费电",
        MenuAct::DisplayCycle => "全屏铺满整屏；F11 或 Alt+Enter 随时切",
        MenuAct::QuemenCycle => "三门里只用两门：不挑门 / 必须缺 / 缺门加分。下一局生效",
        MenuAct::TalkCycle => {
            "关 / 联网。说话不耽误牌局，最多三秒；联网要把 key 放在 ~/.config/majiang-3d/deepseek.key"
        }
        MenuAct::TalkDensityCycle => "少 = 隔 16 秒才一句，中 = 10 秒，多 = 6 秒",
        MenuAct::SubtitleCycle => "台词配字幕（念牌音不加）",
        MenuAct::Volume(4) => "牌搭子说话那一路，跟牌声、念牌分开调",
        MenuAct::ResetAll => "把上面这些恢复成出厂值",
        _ => "↑↓ 选择 · ←→ 调值 · Enter 确认 · Esc 返回",
    }
}

/// 缺门三档的名字（读数、页脚、提示共用）。
fn quemen_name(q: majiang_core::rules::Quemen) -> &'static str {
    match q {
        majiang_core::rules::Quemen::Off => "不挑门",
        majiang_core::rules::Quemen::Hard => "必须缺",
        majiang_core::rules::Quemen::Bonus => "缺门加分",
    }
}

/// 说话两档的名字（读数、页脚、提示共用）。
fn talk_name(m: majiang_talk::Mode) -> &'static str {
    match m {
        majiang_talk::Mode::Off => "关",
        majiang_talk::Mode::Live => "联网",
    }
}

fn hint_name(h: crate::hint::Hint) -> &'static str {
    match h {
        crate::hint::Hint::Off => "关",
        crate::hint::Hint::Tenpai => "听牌",
        crate::hint::Hint::Full => "全部",
    }
}

/// 把焦点/悬停画出来：目标行加「› 」并提亮，其余压暗；同时按页切显隐、刷新规矩行。
/// 菜单条目那条查询（Clippy：类型太长，拆个别名）
/// 用系统浏览器打开一个网址。
///
/// 以前只有 `xdg-open`（Linux）。Windows 上没有这个命令，`spawn` 直接 Err ——
/// 界面上就是"作者主页"这颗菜单项**按了没反应**，日志里一行 warn 玩家看不到。
/// macOS 是 `open`，Windows 是 `cmd /C start`（`cmd` 自带，`start` 的第一个参数
/// 是被打开的窗口标题，所以紧跟一个空串）。
pub fn open_in_browser(url: &str) -> std::io::Result<std::process::Child> {
    // **stdio 全接 /dev/null**：浏览器会继承我们这桌终端继承的 fd，一说话就往日志里
    // 写 `Opening in existing browser session.` / zygote 的 `Broken pipe`（用户 2026-11-20 报的）。
    let mut cmd = if cfg!(target_os = "windows") {
        let mut c = std::process::Command::new("cmd");
        c.args(["/C", "start", ""]).arg(url);
        c
    } else if cfg!(target_os = "macos") {
        let mut c = std::process::Command::new("open");
        c.arg(url);
        c
    } else {
        let mut c = std::process::Command::new("xdg-open");
        c.arg(url);
        c
    };
    cmd.stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 牌搭子那三行：档位能循环、密度能循环、音量单独一路。
    #[test]
    fn 牌搭子那一行() {
        use majiang_talk::{Density, Mode};
        let mut settings = MenuSettings::default();
        let mut choice = MenuChoice::default();
        // 默认「联网」：牌搭子的话只有现场写的这一路
        assert_eq!(settings.talk(), Mode::Live);
        assert_eq!(setting_value(MenuAct::TalkCycle, &settings, 0), "联网");
        adjust(MenuAct::TalkCycle, 1, &mut settings, &mut choice);
        assert_eq!(settings.talk(), Mode::Off);
        assert_eq!(setting_value(MenuAct::TalkCycle, &settings, 0), "关");
        adjust(MenuAct::TalkCycle, 1, &mut settings, &mut choice);
        assert_eq!(settings.talk(), Mode::Live, "转一圈回到联网");

        assert_eq!(settings.talk_density(), Density::Low, "默认少");
        adjust(MenuAct::TalkDensityCycle, 1, &mut settings, &mut choice);
        assert_eq!(settings.talk_density(), Density::Mid);
        adjust(MenuAct::TalkDensityCycle, 1, &mut settings, &mut choice);
        assert_eq!(settings.talk_density(), Density::High);
        adjust(MenuAct::TalkDensityCycle, 1, &mut settings, &mut choice);
        assert_eq!(settings.talk_density(), Density::Low);

        // 音量：独立一路，默认 90%
        assert_eq!(
            setting_value(MenuAct::Volume(4), &settings, 0),
            "90%",
            "搭子音量默认不是 100%"
        );
        adjust(MenuAct::Volume(4), 1, &mut settings, &mut choice);
        assert!((settings.inner.talk_volume.unwrap() - 0.95).abs() < 1e-6);
        // 不许顺手改到别的音量
        assert_eq!(settings.inner.sfx_volume, None);
        assert_eq!(settings.inner.ambience_volume, None);

        assert!(is_adjustable(MenuAct::TalkCycle));
        assert!(is_adjustable(MenuAct::TalkDensityCycle));
        assert!(setting_explain(MenuAct::TalkCycle).contains("deepseek.key"));
        // 分组以后：说话那两项在「牌搭子」页，音量在「声音」页
        for (page, label) in [(10, "牌搭子说话"), (10, "说话密度"), (7, "搭子音量")] {
            assert!(
                page_items(page).iter().any(|(l, _)| *l == label),
                "第 {page} 页少了「{label}」"
            );
        }
    }

    #[test]
    fn 五套规矩都有键和字() {
        assert_eq!(RULES.len(), 5);
        assert_eq!(RULES[0].0, "koudian", "第一套是本作默认（家里那套）");
        for (key, name) in RULES {
            assert!(!key.is_empty() && !name.is_empty());
            assert!(
                majiang_core::rules::Rules::preset(key).is_some(),
                "{key} 不是合法的预设键"
            );
        }
    }

    /// 字幕开关：拨一下要真的变，读数也要跟着变（而且要写盘）。
    ///
    /// 2026-11-25 用户："菜单设置项不起作用" —— 只改内存不写盘，
    /// 回到牌局 `Prefs` 从磁盘重读，等于没改。
    #[test]
    fn 字幕开关能拨() {
        let mut settings = MenuSettings::default();
        let mut choice = MenuChoice::default();
        let before = settings.inner.subtitles;
        adjust(MenuAct::SubtitleCycle, -1, &mut settings, &mut choice);
        assert_ne!(settings.inner.subtitles, before);
        assert!(matches!(
            setting_value(MenuAct::SubtitleCycle, &settings, 0).as_str(),
            "开" | "关"
        ));
        adjust(MenuAct::SubtitleCycle, 1, &mut settings, &mut choice);
        // 拨回来：`None` 和 `Some(true)` 都是"开"，比语义不比那个 Option
        assert_eq!(
            settings.inner.subtitles != Some(false),
            before != Some(false),
            "再拨一下回到原样"
        );
    }

    /// 设置页的「缺门」那一行：三档循环、读数对得上、存盘能读懂。
    #[test]
    fn 缺门那一行() {
        use majiang_core::rules::Quemen;
        let mut settings = MenuSettings::default();
        let mut choice = MenuChoice::default();
        assert_eq!(quemen_name(settings.quemen()), "不挑门", "默认不挑门");
        assert_eq!(setting_value(MenuAct::QuemenCycle, &settings, 0), "不挑门");
        adjust(MenuAct::QuemenCycle, 1, &mut settings, &mut choice);
        assert_eq!(settings.quemen(), Quemen::Hard);
        assert_eq!(setting_value(MenuAct::QuemenCycle, &settings, 0), "必须缺");
        adjust(MenuAct::QuemenCycle, 1, &mut settings, &mut choice);
        assert_eq!(settings.quemen(), Quemen::Bonus);
        assert_eq!(
            setting_value(MenuAct::QuemenCycle, &settings, 0),
            "缺门加分"
        );
        adjust(MenuAct::QuemenCycle, 1, &mut settings, &mut choice);
        assert_eq!(settings.quemen(), Quemen::Off, "转一圈回到不挑门");
        // 回车走的是 `apply` → `adjust(act, 1, ..)`，跟 ←→ 同一条路（见 `apply` 的循环项分支）
        // 这一行有页脚说明，且能被 ←/→ 调
        assert!(is_adjustable(MenuAct::QuemenCycle));
        assert!(setting_explain(MenuAct::QuemenCycle).contains("缺门"));
        assert!(setting_fraction(MenuAct::QuemenCycle, &settings).is_none());
        // 「牌局」那一组里有这一行
        assert!(
            page_items(8)
                .iter()
                .any(|(label, act)| *label == "缺门" && *act == MenuAct::QuemenCycle)
        );
    }

    #[test]
    fn 默认选第一套() {
        let c = MenuChoice::default();
        assert_eq!(c.rule, 0);
        assert_eq!(c.rule_key(), "koudian");
        assert_eq!(c.page, 0);
    }

    /// 这一版**只有一套规矩**：菜单不给选择，规矩页是只读说明。
    ///
    /// 用户 2026-11-20：规则这一版不提供选项，照默认那套（忻州市区）打。
    #[test]
    fn 规矩只有一套且只读() {
        let acts: Vec<MenuAct> = page_items(3).into_iter().map(|(_, a)| a).collect();
        assert!(
            acts.iter()
                .all(|a| *a == MenuAct::Noop || *a == MenuAct::Back),
            "规矩页不能有能改值/换规矩的条目"
        );
        // 设置页也不能再有"规矩"入口
        assert!(
            !page_items(1).iter().any(|(_, a)| *a == MenuAct::RuleInfo),
            "设置页不该给规矩入口（只读说明在关于页）"
        );
        // 规则页只写"具体怎么打"，**不写地名**（用户 2026-11-20 定的）
        let lines = rule_page_lines();
        assert!(lines.iter().all(|l| !l.is_empty()));
        assert!(
            lines.iter().all(|l| !l.contains("忻州")),
            "规则页不该出现地名：{lines:?}"
        );
        assert!(
            lines.iter().any(|l| l.contains("报听")),
            "要写清楚怎么胡：{lines:?}"
        );
        assert!(
            lines
                .iter()
                .any(|l| l.contains("缺") || l.contains("不挑门")),
            "要写清楚缺门：{lines:?}"
        );
        // 扣点子（默认）必须把"点炮满 6 点、自摸翻倍"写出来 —— 这是它最大的特点
        assert!(
            lines
                .iter()
                .any(|l| l.contains("点炮满") && l.contains("自摸")),
            "要点明点数门槛和自摸翻倍：{lines:?}"
        );
        // 也不许写"番"冒充点数
        assert!(
            lines.iter().all(|l| !l.contains("按番算")),
            "默认这套不是算番：{lines:?}"
        );
        // 素材页：每条都要带授权/来源
        let credits = credits_page_lines();
        assert!(credits.iter().all(|l| !l.is_empty()));
        assert!(
            credits.iter().any(|l| l.contains("OFL")),
            "字体授权得写明：{credits:?}"
        );
        // 作者页：名字、主页（点了打开）、返回
        let author: Vec<MenuAct> = page_items(5).into_iter().map(|(_, a)| a).collect();
        assert!(
            author.contains(&MenuAct::Author),
            "作者页要能打开个人主页：{author:?}"
        );
        assert_eq!(
            author.last().copied(),
            Some(MenuAct::Back),
            "作者页最后一行该是返回"
        );
    }

    /// 左右键改值：音量 ±5%，音量上限 150%；提示 关→听牌→全部 循环
    #[test]
    fn 左右键能改设置() {
        let mut settings = MenuSettings::default();
        let mut choice = MenuChoice::default();
        let start = settings.inner.sfx_volume.unwrap_or(1.0);
        adjust(MenuAct::Volume(1), 1, &mut settings, &mut choice);
        assert!((settings.inner.sfx_volume.unwrap_or(1.0) - (start + 0.05)).abs() < 1e-6);
        adjust(MenuAct::Volume(1), -1, &mut settings, &mut choice);
        assert!((settings.inner.sfx_volume.unwrap_or(1.0) - start).abs() < 1e-6);
        // 念牌是另一路
        let voice = settings.inner.voice_volume.unwrap_or(1.0);
        adjust(MenuAct::Volume(2), 1, &mut settings, &mut choice);
        assert!((settings.inner.voice_volume.unwrap_or(1.0) - (voice + 0.05)).abs() < 1e-6);
        // 提示：关 → 听牌 → 全部 → 关
        settings.inner.hint = Some(crate::hint::Hint::Off);
        adjust(MenuAct::HintCycle, 1, &mut settings, &mut choice);
        assert_eq!(settings.inner.hint, Some(crate::hint::Hint::Tenpai));
        adjust(MenuAct::HintCycle, 1, &mut settings, &mut choice);
        assert_eq!(settings.inner.hint, Some(crate::hint::Hint::Full));
        // 反向回到"关"
        adjust(MenuAct::HintCycle, -1, &mut settings, &mut choice);
        adjust(MenuAct::HintCycle, -1, &mut settings, &mut choice);
        assert_eq!(settings.inner.hint, Some(crate::hint::Hint::Off));
    }

    /// 「我的」页第一行是「玩家名字」，回车打开输入框而不是循环切换。
    ///
    /// 2026-11-26 用户："加"（改名字的入口）。2026-11-27 收进「我的」分组。
    #[test]
    fn 设置页有改名字那一行() {
        let first = page_items(6)
            .first()
            .copied()
            .expect("「我的」页不能是空的");
        assert_eq!(first.0, "玩家名字");
        assert_eq!(first.1, MenuAct::RenameName);
        let second = page_items(6)[1];
        assert_eq!(second.1, MenuAct::ConfigKeys, "名字下面就是接口 Key");
        assert!(!is_adjustable(MenuAct::ConfigKeys), "回车是打开引导");
        assert!(!is_adjustable(MenuAct::RenameName), "回车是打开输入框");
        // 值那一栏读的就是当前名字
        let s = MenuSettings::default();
        assert_eq!(
            setting_value(MenuAct::RenameName, &s, 0),
            crate::player::name()
        );
    }

    /// 分组不漏项：原来 17 行平铺，现在拆成 5 组；每一项都得在某组里出现一次。
    #[test]
    fn 设置分组不漏项() {
        let groups: Vec<u8> = page_items(1)
            .iter()
            .filter_map(|(_, a)| match a {
                MenuAct::Page(p) => Some(*p),
                _ => None,
            })
            .collect();
        assert_eq!(groups, vec![6, 7, 8, 9, 10], "设置页是五组");

        let mut acts: Vec<MenuAct> = Vec::new();
        for g in &groups {
            let items = page_items(*g);
            assert_eq!(
                items.last().map(|(_, a)| *a),
                Some(MenuAct::Back),
                "第 {g} 组末尾要是「返回」"
            );
            assert!(items.len() >= 2, "第 {g} 组至少一项 + 返回");
            acts.extend(
                items
                    .into_iter()
                    .map(|(_, a)| a)
                    .filter(|a| *a != MenuAct::Back),
            );
        }
        // 原来平铺的 15 项（名字/Key/4 音量/速度/难度/缺门/提示/说话/密度/字幕/帧率/显示）
        assert_eq!(acts.len(), 15, "分组后一共 15 项：{acts:?}");
        let mut uniq = acts.clone();
        uniq.sort_by_key(|a| format!("{a:?}"));
        uniq.dedup();
        assert_eq!(uniq.len(), acts.len(), "同一项不能挂在两组里");
    }

    /// 每页的条目都能排成一条竖列，且动作不重复（防止手滑写成两个 Start）
    #[test]
    fn 首页只有开局设置关于退出() {
        // 首页允许五项，但第五项是"新开一局"——它**只在有遗留局时显示**，
        // 显示与否由 `sync_menu` 按会话状态切 `Display`
        let acts: Vec<MenuAct> = page_items(0).into_iter().map(|(_, a)| a).collect();
        assert_eq!(
            acts,
            vec![
                MenuAct::Start,
                MenuAct::NewGame,
                MenuAct::Settings,
                MenuAct::About,
                MenuAct::Quit
            ],
            "首页只能有开局/新开/设置/关于/退出"
        );
    }

    /// 每一页都不重名、二级以上都能返回；规矩是三级，从设置进
    #[test]
    fn 三页都有返回而且入口齐全() {
        for page in 0..6u8 {
            let items = page_items(page);
            assert!(!items.is_empty(), "第 {page} 页没有条目");
            let labels: std::collections::HashSet<_> = items.iter().map(|(l, _)| *l).collect();
            assert_eq!(labels.len(), items.len(), "第 {page} 页有重名字面");
        }
        for page in 1..6u8 {
            assert!(
                page_items(page).iter().any(|(_, a)| *a == MenuAct::Back),
                "第 {page} 页没有返回"
            );
        }
        // 关于页只放四件事：版本 / 规则 / 作者 / 素材（具体内容都在三级）
        let about: Vec<MenuAct> = page_items(2).into_iter().map(|(_, a)| a).collect();
        assert!(
            about.contains(&MenuAct::RuleInfo),
            "规则入口在关于页：{about:?}"
        );
        assert!(
            about.contains(&MenuAct::AuthorInfo),
            "作者页（三级）的入口在关于页：{about:?}"
        );
        assert!(
            about.contains(&MenuAct::Credits),
            "素材声明应该在关于页的第三级：{about:?}"
        );
    }

    /// 帧率上限循环：60 → 120 → 不限制 → 60（绕回来），并且存得下。
    #[test]
    fn 帧率上限能循环() {
        let mut s = MenuSettings::default();
        let mut c = MenuChoice::default();
        s.inner.fps_cap = Some(60.0);
        adjust(MenuAct::FpsCycle, 1, &mut s, &mut c);
        assert_eq!(s.inner.fps_cap, Some(120.0), "60 往上一档是 120");
        adjust(MenuAct::FpsCycle, 1, &mut s, &mut c);
        assert_eq!(s.inner.fps_cap, Some(0.0), "120 往上一档是「不限制」");
        adjust(MenuAct::FpsCycle, 1, &mut s, &mut c);
        assert_eq!(s.inner.fps_cap, Some(60.0), "再往上绕回 60");
        adjust(MenuAct::FpsCycle, -1, &mut s, &mut c);
        assert_eq!(s.inner.fps_cap, Some(0.0), "往回一档是「不限制」");
        // 读数：0 要写成「不限制」，别写成 0
        assert_eq!(super::fps_name(0.0), "不限制");
        assert_eq!(super::fps_name(120.0), "120");
    }

    /// 难度循环：兔子 → 狐狸 → 鹰 → 兔子，左右都能绕。
    #[test]
    fn 难度能循环() {
        use majiang_ai::Difficulty;
        let mut s = MenuSettings::default();
        let mut c = MenuChoice::default();
        s.inner.difficulty = Some(Difficulty::Rabbit);
        let mut seen = vec![s.difficulty()];
        for _ in 0..3 {
            adjust(MenuAct::DifficultyCycle, 1, &mut s, &mut c);
            seen.push(s.difficulty());
        }
        assert_eq!(
            seen,
            vec![
                Difficulty::Rabbit,
                Difficulty::Fox,
                Difficulty::Eagle,
                Difficulty::Rabbit
            ],
            "往右一档一档走，绕过一圈回兔子"
        );
        // 往左回到鹰
        adjust(MenuAct::DifficultyCycle, -1, &mut s, &mut c);
        assert_eq!(s.difficulty(), Difficulty::Eagle);
        // 读数：「狐狸 · 谨慎多疑」——名字加一句行为，玩家才知道这一档在干嘛
        // 难度这一行是**图标 + 行为**（用户 2026-11-23："兔子图标 守株待兔"）：
        // 文字只写行为，不重复动物名
        for (d, want) in [
            (Difficulty::Rabbit, "守株待兔"),
            (Difficulty::Fox, "谨慎多疑"),
            (Difficulty::Eagle, "眼观六路"),
        ] {
            s.inner.difficulty = Some(d);
            assert_eq!(setting_value(MenuAct::DifficultyCycle, &s, 0), want);
        }
        let explain = setting_explain(MenuAct::DifficultyCycle);
        assert!(explain.contains("换一档"), "{explain}");
        // 三个图标各自有文件（界面里那行直接 load 它们）
        for d in Difficulty::ALL {
            assert!(
                d.icon().ends_with(".png"),
                "{} 的图标路径不对：{}",
                d.label(),
                d.icon()
            );
        }
    }
}
