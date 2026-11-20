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
mod room;
mod ui;

// 拆出去之后这几个名字还从 `menu::` 拿得到（main.rs / devhooks.rs 都这么用）
pub use anim::{enter_anim, idle_sway, leave_anim};
pub use room::{enter, exit};
pub use ui::{menu_input, sync_menu, sync_sideboard, tune_keys};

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
    /// 进"规矩"那页（三级）
    Rules,
    /// 选中第几套规矩
    Rule(usize),
    /// 只显示、点了不做事（关于页那几行）
    Noop,
    Volume(i8),
    Pace(i8),
    HintCycle,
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

/// 过渡时长（秒）
const LEAVE_SECS: f32 = crate::timeline::MENU_LEAVE;

/// 反向过渡：从牌局坐姿退到菜单机位，0.9 s，文字淡入。
///
/// "是不是刚从牌局出来"记在 `session::CameFromPlay` 里 —— 用资源里的布尔而不是
/// `commands.insert_resource`：状态切换时 OnExit 里下的命令不保证在 OnEnter 之前落地。
#[derive(Resource, Default)]
pub struct MenuEnter {
    pub t: f32,
    pub active: bool,
}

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

/// 四套规矩：`(引擎里的键, 菜单上的字)`
pub const RULES: [(&str, &str); 4] = [
    ("shanxi", "山西"),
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
    });
    let mut choice = MenuChoice::default();
    if let Some(rule) = tuning().menu_rule {
        choice.rule = rule.min(RULES.len() - 1);
    }
    if let Some(page) = tuning().menu_page {
        choice.page = page.min(1);
    }
    commands.insert_resource(choice);
    commands.init_resource::<MenuTune>();
    commands.init_resource::<MenuNav>();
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

/// 设置页的条目字面：带上当前值，一眼能看出调到多少
pub fn item_label(act: MenuAct, settings: &MenuSettings, rule: usize) -> String {
    let pct = |v: Option<f32>| format!("{:.0}%", v.unwrap_or(1.0) * 100.0);
    match act {
        MenuAct::Volume(-1) => format!("- 牌声 {}", pct(settings.inner.sfx_volume)),
        MenuAct::Volume(1) => format!("+ 牌声 {}", pct(settings.inner.sfx_volume)),
        MenuAct::Volume(-2) => format!("- 念牌 {}", pct(settings.inner.voice_volume)),
        MenuAct::Volume(2) => format!("+ 念牌 {}", pct(settings.inner.voice_volume)),
        MenuAct::Pace(-1) => format!(
            "- 节奏 {:.0} ms",
            settings.inner.ai_delay_ms.unwrap_or(700.0)
        ),
        MenuAct::Pace(1) => format!(
            "+ 节奏 {:.0} ms",
            settings.inner.ai_delay_ms.unwrap_or(700.0)
        ),
        MenuAct::HintCycle => format!(
            "听牌提示 {}",
            hint_name(settings.inner.hint.unwrap_or(crate::hint::Hint::Off))
        ),
        MenuAct::Rules => format!("规矩 {}", RULES[rule.min(RULES.len() - 1)].1),
        MenuAct::Rule(i) => {
            let name = RULES[i.min(RULES.len() - 1)].1;
            if rule == i {
                format!("「{name}」")
            } else {
                name.to_string()
            }
        }
        other => page_items(1)
            .into_iter()
            .find(|(_, a)| *a == other)
            .map(|(l, _)| l.to_string())
            .unwrap_or_default(),
    }
}

/// 各页的条目表：`(字面, 动作)`。顺序就是上下键的顺序。
pub fn page_items(page: u8) -> Vec<(&'static str, MenuAct)> {
    match page {
        // 一级：只有四件事（用户："首页仅保留开始、设置、关于、退出"）
        0 => vec![
            ("开始一局", MenuAct::Start),
            // 有遗留的局时才显示（`sync_menu` 按会话状态切 `Display`）
            ("新开一局", MenuAct::NewGame),
            ("设置", MenuAct::Settings),
            ("关于", MenuAct::About),
            ("退出", MenuAct::Quit),
        ],
        // 二级：设置（"规矩"是三级入口）
        1 => vec![
            ("牌声 -", MenuAct::Volume(-1)),
            ("牌声 +", MenuAct::Volume(1)),
            ("念牌 -", MenuAct::Volume(-2)),
            ("念牌 +", MenuAct::Volume(2)),
            ("节奏 -", MenuAct::Pace(-1)),
            ("节奏 +", MenuAct::Pace(1)),
            ("听牌提示", MenuAct::HintCycle),
            ("规矩", MenuAct::Rules),
            ("还原出厂", MenuAct::ResetAll),
            ("返回", MenuAct::Back),
        ],
        // 二级：关于
        2 => vec![
            ("牌搭子 · Paidazi", MenuAct::Noop),
            ("山西规则", MenuAct::Noop),
            ("版本 0.2.0", MenuAct::Noop),
            ("作者 尹国冰", MenuAct::Noop),
            ("字体 朱雀仿宋（OFL 1.1）", MenuAct::Noop),
            ("壁画 永乐宫《朝元图》（公有领域）", MenuAct::Noop),
            ("返回", MenuAct::Back),
        ],
        // 三级：规矩
        _ => vec![
            ("山西", MenuAct::Rule(0)),
            ("太原立四", MenuAct::Rule(1)),
            ("榆次", MenuAct::Rule(2)),
            ("长治推倒胡", MenuAct::Rule(3)),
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
        MenuAct::Rules => {
            nav.history.push((nav.page, nav.focus));
            nav.page = 3;
            nav.focus = choice.rule;
        }
        MenuAct::Back => {
            let (page, focus) = nav.history.pop().unwrap_or((0, 0));
            nav.page = page;
            nav.focus = focus;
        }
        MenuAct::Rule(i) => {
            choice.rule = i.min(RULES.len() - 1);
        }
        MenuAct::Noop => {}
        MenuAct::Volume(k) => settings.bump_volume(k),
        MenuAct::Pace(k) => settings.bump_pace(k),
        MenuAct::HintCycle => settings.cycle_hint(),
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
        crate::settings::save(&self.inner);
    }
    fn bump_volume(&mut self, which: i8) {
        let now = match which.abs() {
            1 => self.inner.sfx_volume.unwrap_or(1.0),
            _ => self.inner.voice_volume.unwrap_or(1.0),
        };
        let want = (now + 0.05 * which.signum() as f32).clamp(0.0, 1.5);
        let name = if which.abs() == 1 { "牌声" } else { "念牌" };
        match which.abs() {
            1 => self.inner.sfx_volume = Some(want),
            _ => self.inner.voice_volume = Some(want),
        }
        self.note = format!("{name} {:.0}%", want * 100.0);
        self.saved();
    }
    fn bump_pace(&mut self, dir: i8) {
        let now = self.inner.ai_delay_ms.unwrap_or(700.0);
        let want = (now + 150.0 * dir.signum() as f32).clamp(0.0, 3000.0);
        self.inner.ai_delay_ms = Some(want);
        self.note = format!("节奏 {:.0} ms", want);
        self.saved();
    }
    fn cycle_hint(&mut self) {
        let next = match self.inner.hint {
            None | Some(crate::hint::Hint::Off) => crate::hint::Hint::Tenpai,
            Some(crate::hint::Hint::Tenpai) => crate::hint::Hint::Full,
            Some(crate::hint::Hint::Full) => crate::hint::Hint::Off,
        };
        self.inner.hint = Some(next);
        self.note = format!("提示 {}", hint_name(next));
        self.saved();
    }
    fn reset(&mut self) {
        self.inner = crate::settings::Settings::default();
        self.note = "已还原出厂".to_string();
        self.saved();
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
type MenuItemQuery<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static MenuItem,
        &'static ComputedNode,
        &'static UiGlobalTransform,
        &'static mut Text,
        &'static mut TextColor,
        &'static mut Node,
    ),
    Without<MenuTitle>,
>;



#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 四套规矩都有键和字() {
        assert_eq!(RULES.len(), 4);
        for (key, name) in RULES {
            assert!(!key.is_empty() && !name.is_empty());
            assert!(
                majiang_core::rules::Rules::preset(key).is_some(),
                "{key} 不是合法的预设键"
            );
        }
    }

    #[test]
    fn 默认选第一套() {
        let c = MenuChoice::default();
        assert_eq!(c.rule, 0);
        assert_eq!(c.rule_key(), "shanxi");
        assert_eq!(c.page, 0);
    }

    /// 换规矩：四套循环，规矩行跟着变（「」括住当前那套）
    #[test]
    fn 换规矩会绕回第一套() {
        let mut choice = MenuChoice::default();
        for want in [1, 2, 3, 0] {
            choice.rule = (choice.rule + 1) % RULES.len();
            assert_eq!(choice.rule, want);
        }
        // 规矩页上，当前那套用「」括起来
        let settings = MenuSettings::default();
        assert_eq!(item_label(MenuAct::Rule(0), &settings, 0), "「山西」");
        assert_eq!(item_label(MenuAct::Rule(2), &settings, 0), "榆次");
        assert_eq!(item_label(MenuAct::Rule(2), &settings, 2), "「榆次」");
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
        for page in 0..4u8 {
            let items = page_items(page);
            assert!(!items.is_empty(), "第 {page} 页没有条目");
            let labels: std::collections::HashSet<_> = items.iter().map(|(l, _)| *l).collect();
            assert_eq!(labels.len(), items.len(), "第 {page} 页有重名字面");
        }
        for page in 1..4u8 {
            assert!(
                page_items(page).iter().any(|(_, a)| *a == MenuAct::Back),
                "第 {page} 页没有返回"
            );
        }
        assert!(page_items(1).iter().any(|(_, a)| *a == MenuAct::Rules));
        let rules: Vec<usize> = page_items(3)
            .into_iter()
            .filter_map(|(_, a)| match a {
                MenuAct::Rule(i) => Some(i),
                _ => None,
            })
            .collect();
        assert_eq!(rules, vec![0, 1, 2, 3], "规矩页应该正好四套");
    }
}
