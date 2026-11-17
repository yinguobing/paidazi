//! 界面：底部动作栏（打出 / 报听 / 碰 / 杠 / 胡 / 过 / 下一局）+ 结算面板。
//!
//! 没用 bevy_ui 的 picking/Button 组件：按钮就那么几颗、位置由数量算得出来，
//! 直接算矩形比接一整套 picking 简单，也不会和 3D 拾取抢点击。
//! 点击判定统一走 `BarLayout`（每帧算好的矩形表），`play::click_select` 先问它。

use bevy::prelude::*;
use bevy::text::FontSize;
use bevy::window::PrimaryWindow;

use majiang_core::engine::{Action, Pending, Phase};

use crate::play::{self, Table};

/// 界面字体（思源黑体，10 MB）。加载界面也要等它，所以路径只在这儿写一次。
pub const FONT_PATH: &str = "fonts/NotoSansSC-Medium.ttf";

// --- 材质与颜色：桌沿的铜、筹码的象牙、印章的朱砂 --------------------------
//
// 这套 UI 的思路是"桌子自己的家具"：不要屏幕面板，要铜牌、象牙筹码、朱砂印。
// 只有一套字重（NotoSansSC-Medium），层级靠字号 / 颜色 / 字距拉开，
// 不为了 UI 再塞一个 11 MB 的字体进来（包体积和编译时间都要保）。

/// 墨底半透明：压在桌面上的铜牌
const INK_PANEL: Color = Color::srgba(0.035, 0.055, 0.050, 0.74);
/// 象牙：筹码底
const IVORY: Color = Color::srgb(0.949, 0.914, 0.847);
const IVORY_HOVER: Color = Color::srgb(1.0, 0.969, 0.902);
const IVORY_PRESS: Color = Color::srgb(0.878, 0.843, 0.769);
/// 墨字：象牙上的字
const INK_TEXT: Color = Color::srgb(0.090, 0.086, 0.067);
/// 黄铜：1 px 描边、次要标签
const BRASS: Color = Color::srgba(0.690, 0.541, 0.275, 0.85);
const BRASS_LIT: Color = Color::srgba(0.886, 0.760, 0.478, 1.0);
/// 朱砂：主操作（胡）和印章
const VERMILION: Color = Color::srgb(0.659, 0.196, 0.149);
const VERMILION_HOVER: Color = Color::srgb(0.745, 0.243, 0.188);
/// 暗底上的字
const TEXT_LIGHT: Color = Color::srgb(0.949, 0.929, 0.890);
const TEXT_BRASS: Color = Color::srgb(0.812, 0.694, 0.451);

/// 角牌离屏幕边的距离
pub const PLAQUE_INSET: f32 = 18.0;
pub const PLAQUE_RADIUS: f32 = 5.0;
/// 状态条的高度（只在有话说的时候出现）
pub const STATUS_H: f32 = 40.0;

pub const BUTTON_W: f32 = 112.0;
pub const BUTTON_H: f32 = 40.0;
pub const BUTTON_GAP: f32 = 10.0;
/// 动作栏离窗口底边的距离（占窗口高度的百分比）。
///
/// 22% 是"自己的副露"和"自己的弃牌行"之间那条空带：按钮 40 px 高，
/// 上沿落在 26% 左右，两头都不压牌 —— 以前 56 px 高、又排在 23%，会蹭到副露那条缝。
pub const BUTTON_BOTTOM_PERCENT: f32 = 22.0;

/// 一颗按钮代表什么动作。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ButtonAction {
    Declare,
    Pong,
    Kong,
    Hu,
    Pass,
    NextRound,
    /// 一将打完了：重开一将（分数清零、回东圈）
    NewMatch,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BarButton {
    pub action: ButtonAction,
    pub label: &'static str,
}

impl BarButton {
    /// 主操作（碰/杠/胡/报听）是筹码；次要操作（过/下一局）退到暗底。
    pub fn primary(self) -> bool {
        matches!(
            self.action,
            ButtonAction::Hu | ButtonAction::Pong | ButtonAction::Kong | ButtonAction::Declare
        )
    }

    /// 胡是朱砂印：整桌最重的一件事，用红。
    fn sealed(self) -> bool {
        self.action == ButtonAction::Hu
    }

    fn fill(self) -> Color {
        if self.sealed() {
            VERMILION
        } else if self.primary() {
            IVORY
        } else {
            INK_PANEL
        }
    }

    fn text_color(self) -> Color {
        if self.sealed() {
            TEXT_LIGHT
        } else if self.primary() {
            INK_TEXT
        } else {
            TEXT_LIGHT
        }
    }

    fn size(self) -> (f32, f32) {
        // 主操作高一档：一眼分得出"能改结局"和"不参与"
        if self.primary() {
            (BUTTON_W, BUTTON_H)
        } else {
            (BUTTON_W, BUTTON_H - 6.0)
        }
    }
}

/// 现在该显示哪些按钮。纯函数，能直接测。
pub fn buttons_for(table: &Table) -> Vec<BarButton> {
    // 打磨截图用：`MJ3D_UI_DEMO=1` 时固定把四颗主/次按钮钉出来
    if crate::tuning::tuning().ui_demo && table.game.phase != Phase::Ended {
        return vec![
            BarButton {
                action: ButtonAction::Pong,
                label: "碰",
            },
            BarButton {
                action: ButtonAction::Kong,
                label: "杠",
            },
            BarButton {
                action: ButtonAction::Hu,
                label: "胡",
            },
            BarButton {
                action: ButtonAction::Pass,
                label: "过",
            },
        ];
    }
    let mut out = Vec::new();
    // 牌还在发，按不了（点了也只会被 click_select 吞掉，索性不显示）
    if table.dealing() {
        return out;
    }
    match &table.game.pending {
        Some(Pending::Turn {
            seat: 0, options, ..
        }) => {
            // 报听之后手牌锁死、只能打刚摸的那张：这一步由驱动自动走完，
            // 不给按钮也不给选择（自摸也一样自动胡）。
            if options.forced.is_some() || table.game.players[0].declared {
                return out;
            }
            if options.win {
                out.push(BarButton {
                    action: ButtonAction::Hu,
                    label: "胡",
                });
            }
            if !options.kong.is_empty() {
                out.push(BarButton {
                    action: ButtonAction::Kong,
                    label: "杠",
                });
            }
            // 出牌靠点牌（单击），不用按钮；报听要先按一下进模式，再点牌
            if options.declare {
                out.push(BarButton {
                    action: ButtonAction::Declare,
                    label: if table.declare_mode {
                        "取消报听"
                    } else {
                        "报听"
                    },
                });
            }
        }
        Some(Pending::Claim {
            seat: 0, options, ..
        }) => {
            if options.win {
                out.push(BarButton {
                    action: ButtonAction::Hu,
                    label: "胡",
                });
            }
            if options.pong {
                out.push(BarButton {
                    action: ButtonAction::Pong,
                    label: "碰",
                });
            }
            if options.kong {
                out.push(BarButton {
                    action: ButtonAction::Kong,
                    label: "杠",
                });
            }
            out.push(BarButton {
                action: ButtonAction::Pass,
                label: "过",
            });
        }
        _ => {}
    }
    if table.game.phase == Phase::Ended {
        out.push(if table.series.match_over {
            BarButton {
                action: ButtonAction::NewMatch,
                label: "再来一将",
            }
        } else {
            BarButton {
                action: ButtonAction::NextRound,
                label: "下一局",
            }
        });
    }
    out
}

/// 把按钮动作交给牌局。界面点击和测试都走这里。
pub fn resolve(table: &mut Table, action: ButtonAction) -> Result<(), String> {
    match action {
        ButtonAction::Declare => {
            // 不是引擎动作，只是开/关"下一张点牌用来报听"的模式
            table.declare_mode = !table.declare_mode;
            return Ok(());
        }
        ButtonAction::Hu => {
            play::apply_action(table, 0, Action::Win)?;
        }
        ButtonAction::Pong => {
            play::apply_action(table, 0, Action::Pong)?;
        }
        ButtonAction::Kong => {
            let pending = table.game.pending.clone();
            let action = match pending {
                Some(Pending::Turn { options, .. }) => {
                    let k = options.kong.first().ok_or("现在没有杠可打")?;
                    Action::Kong {
                        tile: Some(k.tile),
                        kind: Some(k.kind),
                    }
                }
                _ => Action::Kong {
                    tile: None,
                    kind: None,
                },
            };
            play::apply_action(table, 0, action)?;
        }
        ButtonAction::Pass => {
            play::apply_action(table, 0, Action::Pass)?;
        }
        ButtonAction::NextRound => {
            play::next_round(table);
            return Ok(());
        }
        ButtonAction::NewMatch => {
            play::new_match(table);
            return Ok(());
        }
    }
    table.dirty = true;
    Ok(())
}

// --- ECS 部分 ----------------------------------------------------------

#[derive(Resource)]
pub struct UiAssets {
    pub font: Handle<Font>,
    /// 上次建出来的按钮（动作 + 文案）。文案也会变（报听 ↔ 取消报听），所以一起比。
    pub last_buttons: Vec<(ButtonAction, &'static str)>,
    /// 上次画出来的结算内容（一样就不重画）
    pub last_settlement: play::Settlement,
}

/// 每帧算好的按钮矩形（逻辑像素，原点左上）。
#[derive(Resource, Default)]
pub struct BarLayout {
    pub rects: Vec<(ButtonAction, Rect)>,
}

impl BarLayout {
    pub fn hit(&self, point: Vec2) -> Option<ButtonAction> {
        self.rects
            .iter()
            .find(|(_, rect)| rect.contains(point))
            .map(|(action, _)| *action)
    }
}

#[derive(Component)]
pub struct BarRoot;

#[derive(Component)]
pub struct SettlementPanel;

/// 结算卡上的两种字号：标题一行大字，说明几行小字。
const TITLE_PX: f32 = 34.0;
const DETAIL_PX: f32 = 26.0;

/// 调光灯 HUD 的文本实体（只在 `MJ3D_LIGHT_TUNE=1` 时存在）。
#[derive(Component)]
pub struct LampHud;

/// 调光工具的读数：选中的是哪盏、每盏的倍率和开关。
///
/// 放在左上角牌下方：那里本来就有牌座，眼睛不用来回找。
pub fn sync_lamp_hud(
    tuner: Option<Res<crate::scene::LightTuner>>,
    rig: Option<Res<crate::scene::CameraRig>>,
    pano: Option<Res<crate::scene::PanoRig>>,
    mut texts: Query<&mut Text, With<LampHud>>,
) {
    let Some(t) = tuner else {
        return;
    };
    let names = crate::scene::LAMP_NAMES;
    let mut s =
        // 用 concat! 而不是带续行的 `\`：续行会把行首缩进吞掉，中文字符宽度又不一致，
        // 对齐很容易跑偏；这里一行一句，写清楚就行。
        String::from(concat!(
            "调光  1..4 选灯   , 减   . 加   / 开关\n",
            "强度 Z 冷 X 暖   0 全关  M 全开  P 打印\n",
            "位置 Shift+←/→ 左右   Shift+↑/↓ 前后\n",
            "     PageUp/PageDown 升降（吊灯只认升降）\n",
        ));
    for (i, name) in names.iter().enumerate() {
        let mark = if i == t.sel { ">" } else { " " };
        let state = if t.on[i] { "" } else { "（关）" };
        // 位置对吊灯和方向光的含义不同：吊灯是"光从哪照"，方向光是"从哪看过来"。
        // 两者都直接给坐标，才好在现场按需求挪。
        let angle = if i == 0 {
            format!(" h={:.2}", t.pos[i].y)
        } else {
            format!(" ({:.2},{:.2},{:.2})", t.pos[i].x, t.pos[i].y, t.pos[i].z)
        };
        s.push_str(&format!(
            "{mark} {i_one} {name:<4} ×{scale:.2} {kelvin:.0}K{angle}{state}\n",
            i_one = i + 1,
            scale = t.scale[i],
            kelvin = t.kelvin[i],
        ));
    }
    // 相机和全景一起显示：俯角一变，画面里地面/牌墙的比例全变，
    // 灯和相机是耦合的 —— 分开调等于盲调
    if let Some(r) = rig.as_deref() {
        s.push_str(&format!(
            "\n相机 俯角 {:.0}° 高 {:.2} 距 {:.2}{}\n",
            r.pitch_deg,
            r.height,
            r.back,
            if r.overhead { " 斜俯视" } else { "" }
        ));
    }
    if let Some(p) = pano.as_deref() {
        s.push_str(&format!(
            "全景 {:.0}°/{:.0}°/{:.0}°\n",
            p.yaw_deg, p.pitch_deg, p.roll_deg
        ));
    }
    for mut text in &mut texts {
        if text.0 != s {
            text.0 = s.clone();
        }
    }
}

pub fn spawn_ui(commands: &mut Commands, font: Handle<Font>) {
    let font_for_overlay = font.clone();
    commands.insert_resource(UiAssets {
        font: font.clone(),
        last_buttons: Vec::new(),
        last_settlement: play::Settlement::default(),
    });
    commands.init_resource::<BarLayout>();

    // 调光读数：只有调灯时才生成（`MJ3D_LIGHT_TUNE=1`）
    if crate::scene::LightTuner::enabled() {
        commands.spawn((
            Node {
                position_type: PositionType::Absolute,
                left: px(PLAQUE_INSET),
                top: px(PLAQUE_INSET + 92.0),
                padding: UiRect::axes(px(10), px(8)),
                flex_direction: FlexDirection::Column,
                ..default()
            },
            BackgroundColor(INK_PANEL),
            Text::new(""),
            TextFont {
                font: font.clone().into(),
                font_size: FontSize::Px(15.0),
                ..default()
            },
            TextColor(TEXT_LIGHT),
            TextLayout::new(Justify::Left, LineBreak::WordBoundary),
            LampHud,
        ));
    }

    // 两块角牌：左上"圈·局 + 牌墙"，右上"本局 / 累计"。
    //
    // 以前是一条 58 px 全宽暗带，把远端牌墙压掉一截 —— 用户："遮挡牌局"。
    // 现在信息只占两个角，中间整片空出来。
    commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                top: px(PLAQUE_INSET),
                left: px(PLAQUE_INSET),
                padding: UiRect::axes(px(16), px(10)),
                flex_direction: FlexDirection::Column,
                row_gap: px(2),
                border: UiRect::all(px(1)),
                border_radius: BorderRadius::all(px(PLAQUE_RADIUS)),
                ..default()
            },
            BackgroundColor(INK_PANEL),
            BorderColor::all(BRASS),
        ))
        .with_children(|parent| {
            // 上一行：圈 / 局（黄铜小字，字距拉开）
            parent.spawn((
                HudText(HudKind::Round),
                Text::new("东圈 · 第 1 局"),
                TextFont {
                    font: font_for_overlay.clone().into(),
                    font_size: FontSize::Px(16.0),
                    ..default()
                },
                TextColor(TEXT_BRASS),
                TextLayout::new(Justify::Left, LineBreak::WordBoundary),
            ));
            // 下一行：牌墙张数（象牙大字，这是唯一会一直变的数）
            parent.spawn((
                HudText(HudKind::Wall),
                Text::new("牌墙 136"),
                TextFont {
                    font: font_for_overlay.clone().into(),
                    font_size: FontSize::Px(30.0),
                    ..default()
                },
                TextColor(TEXT_LIGHT),
                TextLayout::new(Justify::Left, LineBreak::WordBoundary),
            ));
        });

    // 右上：本局 + 累计两行。累计只在算账时有意义，但一直摆着不用来回跳。
    commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                top: px(PLAQUE_INSET),
                right: px(PLAQUE_INSET),
                padding: UiRect::axes(px(16), px(10)),
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::End,
                row_gap: px(2),
                border: UiRect::all(px(1)),
                border_radius: BorderRadius::all(px(PLAQUE_RADIUS)),
                ..default()
            },
            BackgroundColor(INK_PANEL),
            BorderColor::all(BRASS),
        ))
        .with_children(|parent| {
            for (kind, size, color) in [
                (HudKind::Scores, 20.0, TEXT_LIGHT),
                (HudKind::ScoresTotal, 16.0, TEXT_BRASS),
            ] {
                parent.spawn((
                    HudText(kind),
                    Text::new(""),
                    TextFont {
                        font: font_for_overlay.clone().into(),
                        font_size: FontSize::Px(size),
                        ..default()
                    },
                    TextColor(color),
                    TextLayout::new(Justify::Right, LineBreak::WordBoundary),
                ));
            }
        });

    // 顶部中央：状态一句话。**只在轮到你、或者要你决策时出现** ——
    // 别家出牌不需要文字（名牌已经在呼吸了），平时这块就彻底空出来，不压远端牌墙。
    commands
        .spawn((
            StatusPill,
            Node {
                position_type: PositionType::Absolute,
                top: px(PLAQUE_INSET),
                left: px(0),
                width: percent(100),
                justify_content: JustifyContent::Center,
                ..default()
            },
            Visibility::Hidden,
        ))
        .with_children(|parent| {
            parent.spawn((
                Node {
                    padding: UiRect::horizontal(px(18)),
                    height: px(STATUS_H),
                    justify_content: JustifyContent::Center,
                    align_items: AlignItems::Center,
                    border: UiRect::all(px(1)),
                    border_radius: BorderRadius::all(px(STATUS_H / 2.0)),
                    ..default()
                },
                BackgroundColor(INK_PANEL),
                BorderColor::all(BRASS),
                children![(
                    HudText(HudKind::Status),
                    Text::new(""),
                    TextFont {
                        font: font_for_overlay.clone().into(),
                        font_size: FontSize::Px(21.0),
                        ..default()
                    },
                    TextColor(TEXT_LIGHT),
                )],
            ));
        });

    // 暂停遮罩：整屏压暗 + 一张说明卡。平时隐藏，Esc 时由 `sync_pause` 打开。
    commands.spawn((
        PauseOverlay,
        Node {
            position_type: PositionType::Absolute,
            left: px(0),
            top: px(0),
            width: percent(100),
            height: percent(100),
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            ..default()
        },
        BackgroundColor(Color::srgba(0.02, 0.03, 0.04, 0.72)),
        Visibility::Hidden,
        children![(
            Node {
                padding: UiRect::all(px(28)),
                flex_direction: FlexDirection::Column,
                row_gap: px(12),
                border: UiRect::all(px(1)),
                border_radius: BorderRadius::all(px(PLAQUE_RADIUS)),
                ..default()
            },
            BackgroundColor(INK_PANEL),
            BorderColor::all(BRASS),
            children![(
                Text::new(
                    "暂停\n\nEsc 继续　[ ] AI 快慢　- / = 音量（按住 Shift 调念牌音）\nH 听牌提示档位　F2 存牌谱"
                ),
                TextFont {
                    font: font_for_overlay.clone().into(),
                    font_size: FontSize::Px(24.0),
                    ..default()
                },
                TextColor(TEXT_LIGHT),
            )],
        )],
    ));

    commands.spawn((
        BarRoot,
        Node {
            position_type: PositionType::Absolute,
            bottom: percent(BUTTON_BOTTOM_PERCENT),
            left: px(0),
            width: percent(100),
            height: px(BUTTON_H),
            justify_content: JustifyContent::Center,
            align_items: AlignItems::FlexEnd,
            column_gap: px(BUTTON_GAP),
            ..default()
        },
    ));
}

/// 顶部那句状态（整行容器，里面是一颗"药丸"）。
#[derive(Component)]
pub struct StatusPill;

/// 状态那句话要不要露脸。
///
/// 只在"轮到你"或"要你决策"的时候露：别家想事情有世界里的名牌在呼吸，
/// 不需要再写一行"老炮 出牌中…"占着远端牌墙的位置。
pub fn status_visible(table: &Table) -> bool {
    if table.dealing() {
        return false;
    }
    match &table.game.pending {
        Some(Pending::Turn { seat: 0, .. }) | Some(Pending::Claim { seat: 0, .. }) => true,
        Some(_) => false,
        None => table.game.phase == Phase::Ended,
    }
}

/// HUD 上的文字分几块。
#[derive(Component, Clone, Copy, PartialEq, Eq)]
pub enum HudKind {
    /// 圈 · 第几局（左上角牌第一行）
    Round,
    /// 牌墙还剩多少张（左上角牌第二行）
    Wall,
    /// 本局分数（右上角牌第一行）
    Scores,
    /// 累计分数（右上角牌第二行）
    ScoresTotal,
    /// 顶部中央那一句状态
    Status,
}

#[derive(Component)]
pub struct HudText(pub HudKind);

/// 圈/局 + 牌墙 + 本局/累计分数 + 状态。文字变了才写，免得每帧重建字形。
///
/// 规则名和相机姿态是调参用的数字，跟着 `MJ3D_TRACE` 挂在圈/局那一行后面。
pub fn sync_hud(
    table: Res<Table>,
    rig: Res<crate::scene::CameraRig>,
    pano: Res<crate::scene::PanoRig>,
    mut texts: Query<(&HudText, &mut Text)>,
    mut pill: Query<&mut Visibility, With<StatusPill>>,
) {
    let wall = table.game.drawable();
    if let Ok(mut visibility) = pill.single_mut() {
        let want = if status_visible(&table) {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
        if *visibility != want {
            *visibility = want;
        }
    }
    // 局中、结算都同时给"本局"和"累计"：结算时累计才是真正分胜负的数，
    // 两行一直摆着，不用在两套格式之间来回跳
    let now = play::score_line("本局", |i| table.game.players[i].score);
    let total = play::score_line("累计", |i| {
        table.series.carry[i] + table.game.players[i].score
    });
    let mut round = play::round_label(table.game.circle, table.series.round_no);
    // 刚调完节奏：把新值亮出来一秒多，不然按了没反馈
    if let Some((text, _)) = &table.toast {
        round.push_str(" · ");
        round.push_str(text);
    }
    if crate::tuning::tuning().trace {
        round.push_str(&format!(
            " · {} · 俯角 {:.0}° · 高 {:.2} · 距 {:.2} · 全景 {:.0}°/{:.0}°/{:.0}°",
            table.game.rules.name,
            rig.pitch_deg,
            rig.height,
            rig.back,
            pano.yaw_deg,
            pano.pitch_deg,
            pano.roll_deg
        ));
    }
    let status = status_line(&table);

    for (kind, mut text) in &mut texts {
        let want = match kind.0 {
            HudKind::Round => round.clone(),
            HudKind::Wall => format!("牌墙 {wall}"),
            HudKind::Scores => now.clone(),
            HudKind::ScoresTotal => total.clone(),
            HudKind::Status => status.clone(),
        };
        if text.0 != want {
            text.0 = want;
        }
    }
}

/// 动作集合一变就重建按钮节点。
pub fn sync_bar(
    mut commands: Commands,
    table: Res<Table>,
    ui: Option<ResMut<UiAssets>>,
    roots: Query<Entity, With<BarRoot>>,
    children: Query<&Children>,
) {
    let Some(mut ui) = ui else {
        return;
    };
    let buttons = buttons_for(&table);
    let wanted: Vec<(ButtonAction, &'static str)> =
        buttons.iter().map(|b| (b.action, b.label)).collect();
    if wanted == ui.last_buttons {
        return;
    }
    ui.last_buttons = wanted;

    let Ok(root) = roots.single() else {
        return;
    };
    if let Ok(kids) = children.get(root) {
        for kid in kids.iter() {
            commands.entity(kid).despawn();
        }
    }

    for button in buttons {
        let label = button.label.to_string();
        let font = ui.font.clone();
        let (w, h) = button.size();
        let (fill, ink) = (button.fill(), button.text_color());
        commands.entity(root).with_children(|parent| {
            parent.spawn((
                ActionButton(button.action),
                Node {
                    width: px(w),
                    height: px(h),
                    justify_content: JustifyContent::Center,
                    align_items: AlignItems::Center,
                    border: UiRect::all(px(1)),
                    border_radius: BorderRadius::all(px(5)),
                    ..default()
                },
                BackgroundColor(fill),
                BorderColor::all(BRASS),
                // 1 px 的落影：筹码压在台呢上的感觉，也让它从深绿背景里浮出来
                BoxShadow::new(
                    Color::srgba(0.0, 0.0, 0.0, 0.45),
                    px(0),
                    px(2),
                    px(0),
                    px(6),
                ),
                children![(
                    Text::new(label),
                    TextFont {
                        font: font.into(),
                        font_size: FontSize::Px(if button.primary() { 24.0 } else { 22.0 }),
                        ..default()
                    },
                    TextColor(ink),
                )],
            ));
        });
    }
}

/// 一颗动作按钮（用来做悬停/按压的外观反馈）。
#[derive(Component, Clone, Copy)]
pub struct ActionButton(pub ButtonAction);

/// 悬停/按压反馈：筹码该"看起来按得下去"。
///
/// 判定用 `BarLayout` 的矩形（跟点击同一份），不靠 Bevy 的 UI 拾取 ——
/// 我们没开 `bevy_picking`，也不想为四个按钮把它加回来。
pub fn sync_button_look(
    windows: Query<&Window, With<PrimaryWindow>>,
    layout: Res<BarLayout>,
    mouse: Res<ButtonInput<MouseButton>>,
    mut buttons: Query<(
        &ActionButton,
        &mut BackgroundColor,
        &mut BorderColor,
        &mut BoxShadow,
    )>,
) {
    let cursor = windows.single().ok().and_then(|w| w.cursor_position());
    let hovered = cursor.and_then(|p| layout.hit(p));
    let pressed = mouse.pressed(MouseButton::Left);
    for (button, mut bg, mut border, mut shadow) in &mut buttons {
        let is_hover = hovered == Some(button.0);
        let (fill, edge, blur, lift) = if is_hover && pressed {
            // 按下去：暗一档、影子收掉（压进台呢）
            (press_fill(button.0), BRASS, Val::Px(2.0), Val::Px(0.0))
        } else if is_hover {
            (hover_fill(button.0), BRASS_LIT, Val::Px(10.0), Val::Px(3.0))
        } else {
            (idle_fill(button.0), BRASS, Val::Px(6.0), Val::Px(2.0))
        };
        if bg.0 != fill {
            bg.0 = fill;
        }
        if border.top != edge {
            *border = BorderColor::all(edge);
        }
        let want = BoxShadow::new(Color::srgba(0.0, 0.0, 0.0, 0.45), px(0), lift, px(0), blur);
        if shadow.0 != want.0 {
            *shadow = want;
        }
    }
}

/// 按钮三种状态的底色。主操作是象牙筹码（按下去按痕更深），
/// 胡是朱砂印，"过"这类退到墨底。
fn idle_fill(action: ButtonAction) -> Color {
    BarButton { action, label: "" }.fill()
}

/// 主操作（碰/杠/胡/报听）？
fn is_primary(action: ButtonAction) -> bool {
    BarButton { action, label: "" }.primary()
}

fn hover_fill(action: ButtonAction) -> Color {
    if action == ButtonAction::Hu {
        VERMILION_HOVER
    } else if is_primary(action) {
        IVORY_HOVER
    } else {
        Color::srgba(0.10, 0.13, 0.115, 0.88)
    }
}

fn press_fill(action: ButtonAction) -> Color {
    if action == ButtonAction::Hu {
        Color::srgb(0.560, 0.160, 0.121)
    } else if is_primary(action) {
        IVORY_PRESS
    } else {
        Color::srgba(0.06, 0.09, 0.08, 0.92)
    }
}

/// 每帧把按钮的屏幕矩形记下来，点击判定用它。
///
/// 高亮留给 M8 打磨：现在只有"按下去发生什么"，没有"看起来按得下去"。
pub fn update_bar_layout(
    windows: Query<&Window, With<PrimaryWindow>>,
    table: Res<Table>,
    mut layout: ResMut<BarLayout>,
) {
    let Ok(window) = windows.single() else {
        return;
    };
    let buttons = buttons_for(&table);
    let n = buttons.len();
    let total: f32 =
        buttons.iter().map(|b| b.size().0).sum::<f32>() + (n as f32 - 1.0).max(0.0) * BUTTON_GAP;
    let left = window.width() / 2.0 - total / 2.0;
    let bottom = window.height() * BUTTON_BOTTOM_PERCENT / 100.0;
    // 按钮底边对齐（主操作高一档，往上长），点击矩形跟着各自的尺寸走
    let base = window.height() - bottom;

    layout.rects.clear();
    let mut x = left;
    for button in buttons.iter() {
        let (w, h) = button.size();
        let top = base - h;
        layout.rects.push((
            button.action,
            Rect::from_corners(Vec2::new(x, top), Vec2::new(x + w, top + h)),
        ));
        x += w + BUTTON_GAP;
    }
}

// 座位名统一放在 play 里（座位表也只有一个入口）
pub use crate::play::SEAT_NAMES as NAMES;

/// 暂停遮罩（平时 `Visibility::Hidden`）。
#[derive(Component)]
pub struct PauseOverlay;

/// 暂停时把遮罩打开，继续时收起来。
pub fn sync_pause(table: Res<Table>, mut overlay: Query<&mut Visibility, With<PauseOverlay>>) {
    for mut vis in &mut overlay {
        let want = if table.paused {
            Visibility::Visible
        } else {
            Visibility::Hidden
        };
        if *vis != want {
            *vis = want;
        }
    }
}

/// 顶部那行状态提示：轮到谁、能做什么、AI 在想什么。纯函数，能测。
pub fn status_line(table: &Table) -> String {
    let base = base_status(table);
    match hint_suffix(table, table.hint) {
        Some(hint) => format!("{base}｜{hint}"),
        None => base,
    }
}

/// 听牌提示（`MJ3D_HINT`）：报听之后在等什么；`full` 档连"打这张能听什么"也给。
fn hint_suffix(table: &Table, level: crate::hint::Hint) -> Option<String> {
    if !level.at_least_tenpai() {
        return None;
    }
    let Some(Pending::Turn {
        seat: 0, options, ..
    }) = &table.game.pending
    else {
        return None;
    };
    // 报听之后手牌锁死：说清在等哪几张、还剩几张
    if let Some(forced) = options.forced {
        let waits = crate::hint::waits_after(&table.game, 0, forced);
        if waits.is_empty() {
            return None;
        }
        return Some(format!("等 {}", crate::hint::describe(&waits)));
    }
    // 悬停某张：打出去能听什么。默认档只在报听模式里算（平时不打扰）
    if level == crate::hint::Hint::Tenpai && !table.declare_mode {
        return None;
    }
    let tile = table.hover_tile?;
    let waits = crate::hint::waits_after(&table.game, 0, tile);
    if waits.is_empty() {
        return None;
    }
    Some(format!(
        "打 {} → 听 {}",
        tile.name(),
        crate::hint::describe(&waits)
    ))
}

fn base_status(table: &Table) -> String {
    if table.game.phase == Phase::Ended {
        return "本局结束".into();
    }
    if table.dealing() {
        return "发牌中…".into();
    }
    match &table.game.pending {
        Some(Pending::Turn {
            seat: 0, options, ..
        }) => {
            if options.forced.is_some() {
                // 报听之后没有选择：自摸自动胡，其余就是刚摸的那张
                if options.win {
                    "已报听 · 自摸".into()
                } else {
                    "已报听 · 自动打出刚摸的那张".into()
                }
            } else if options.win {
                "你可以自摸胡牌 —— 按「胡」".into()
            } else if !options.kong.is_empty() {
                "轮到你了 · 可以杠".into()
            } else if table.declare_mode {
                "报听：点一张牌打出去（抬起来的牌才能听牌）".into()
            } else if options.declare {
                "轮到你了 · 点一张牌打出；想报听就先按「报听」".into()
            } else {
                "轮到你了 · 点一张牌打出".into()
            }
        }
        Some(Pending::Claim {
            seat: 0, options, ..
        }) => {
            let mut s = String::from("你可以");
            if options.win {
                s.push('胡');
            }
            if options.pong {
                s.push('碰');
            }
            if options.kong {
                s.push('杠');
            }
            s.push_str(" —— 不想要就按「过」");
            s
        }
        Some(Pending::Turn { seat, .. }) => {
            if table.game.players[*seat].declared {
                format!("{}（已报听）出牌中…", NAMES[*seat])
            } else {
                format!("{} 出牌中…", NAMES[*seat])
            }
        }
        Some(Pending::Claim { seat, .. }) => format!("{} 在决定要不要碰…", NAMES[*seat]),
        None => String::new(),
    }
}

/// 光标是不是压在动作栏上。压在按钮上时 3D 拾取要让位。
pub fn cursor_on_bar(windows: &Query<&Window, With<PrimaryWindow>>, layout: &BarLayout) -> bool {
    let Ok(window) = windows.single() else {
        return false;
    };
    let Some(cursor) = window.cursor_position() else {
        return false;
    };
    layout.hit(cursor).is_some()
}

/// 点按钮。按钮动作统一走 `resolve`。
pub fn handle_clicks(
    mouse: Res<ButtonInput<MouseButton>>,
    windows: Query<&Window, With<PrimaryWindow>>,
    layout: Res<BarLayout>,
    mut table: ResMut<Table>,
) {
    if !mouse.just_pressed(MouseButton::Left) {
        return;
    }
    let Ok(window) = windows.single() else {
        return;
    };
    let Some(cursor) = window.cursor_position() else {
        return;
    };
    let Some(action) = layout.hit(cursor) else {
        return;
    };
    if let Err(err) = resolve(&mut table, action) {
        warn!("按钮 {action:?} 失败：{err}");
    }
}

/// 结算面板：一局结束才出现，换局就换内容。
pub fn sync_settlement(
    mut commands: Commands,
    table: Res<Table>,
    ui: Option<ResMut<UiAssets>>,
    panels: Query<Entity, With<SettlementPanel>>,
) {
    let Some(mut ui) = ui else {
        return;
    };
    let panel = play::settlement(&table);
    if panel == ui.last_settlement {
        return;
    }
    ui.last_settlement = panel.clone();

    for entity in &panels {
        commands.entity(entity).despawn();
    }
    if panel.is_empty() {
        return;
    }

    let font = ui.font.clone();
    commands
        .spawn((
            SettlementPanel,
            Node {
                position_type: PositionType::Absolute,
                top: px(86),
                left: percent(50),
                // 一块居中的半透明"结算卡"，压在台呢上也读得清
                margin: UiRect::left(percent(-27)),
                width: percent(54),
                padding: UiRect::axes(px(28), px(18)),
                justify_content: JustifyContent::Center,
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::Center,
                row_gap: px(8),
                border: UiRect::all(px(1)),
                border_radius: BorderRadius::all(px(PLAQUE_RADIUS)),
                ..default()
            },
            BackgroundColor(INK_PANEL),
            BorderColor::all(BRASS),
        ))
        .with_children(|parent| {
            // 标题一行大字，说明几行小字：字号跟内容走，不跟序号走
            for (text, size) in std::iter::once((&panel.headline, TITLE_PX))
                .chain(panel.details.iter().map(|line| (line, DETAIL_PX)))
            {
                parent.spawn((
                    Text::new(text.clone()),
                    TextFont {
                        font: font.clone().into(),
                        font_size: FontSize::Px(size),
                        ..default()
                    },
                    TextColor(TEXT_LIGHT),
                ));
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::play::Table;
    use majiang_core::engine::{ClaimOptions, Game, Pending, RoundResult, TurnOptions};
    use majiang_core::rules::Rules;
    use majiang_core::tile::Tile;

    fn table() -> Table {
        let seats = crate::play::seats();
        let game = Game::new(Rules::shanxi(), 7, seats, 0);
        Table::new(game, false, false)
    }

    /// 报听之后：状态栏要报出"在等哪几张、还剩几张"。
    #[test]
    fn 报听后状态栏说清在等什么() {
        use crate::hint::{Hint, waits_after};
        let mut t = table();
        // 条子 123 456 789 + 筒子 123 + 单张 5 筒 + 东风；报听打东风，单吊 5 筒
        let mut hand = [0u8; 34];
        hand[18..27].fill(1);
        hand[9] = 1;
        hand[10] = 1;
        hand[11] = 1;
        hand[13] = 1;
        hand[27] = 1;
        t.game.players[0].hand = hand;
        t.game.players[0].declared = true;
        t.game.players[0].last_drawn = Some(Tile::new(27));
        let forced = Tile::new(27);
        t.game.pending = Some(Pending::Turn {
            seat: 0,
            drawn: Some(forced),
            after_pong: false,
            after_kong: false,
            options: t.game.turn_options(0),
        });
        assert_eq!(waits_after(&t.game, 0, forced)[0].0, Tile::new(13));

        let line = hint_suffix(&t, Hint::Tenpai).expect("报听之后该有提示");
        assert!(line.contains("五筒"), "提示里要写等哪张：{line}");
        assert!(line.contains("余 3 张"), "提示里要写还剩几张：{line}");
        // 关掉提示就什么都没有
        assert!(hint_suffix(&t, Hint::Off).is_none());
        // 状态栏本体仍然说"自动打出刚摸的那张"
        assert!(status_line(&t).contains("已报听"));
    }

    fn labels(buttons: &[BarButton]) -> Vec<&'static str> {
        buttons.iter().map(|b| b.label).collect()
    }

    #[test]
    fn 轮到自己不出现打出按钮() {
        let mut t = table();
        t.game.pending = Some(Pending::Turn {
            seat: 0,
            drawn: None,
            after_pong: false,
            after_kong: false,
            options: TurnOptions {
                discard: true,
                ..Default::default()
            },
        });
        // 出牌靠单击牌面，按钮栏此时是空的
        assert!(labels(&buttons_for(&t)).is_empty());
    }

    #[test]
    fn 能报听就出现报听按钮() {
        let mut t = table();
        t.game.pending = Some(Pending::Turn {
            seat: 0,
            drawn: None,
            after_pong: false,
            after_kong: false,
            options: TurnOptions {
                discard: true,
                declare: true,
                declare_tiles: vec![Tile::new(5)],
                ..Default::default()
            },
        });
        assert_eq!(labels(&buttons_for(&t)), vec!["报听"]);
        // 按下去变成"取消报听"，再按一次回到原样
        assert!(resolve(&mut t, ButtonAction::Declare).is_ok());
        assert!(t.declare_mode);
        assert_eq!(labels(&buttons_for(&t)), vec!["取消报听"]);
        assert!(resolve(&mut t, ButtonAction::Declare).is_ok());
        assert!(!t.declare_mode);
    }

    #[test]
    fn 别人打牌时按局面给碰杠胡过() {
        let mut t = table();
        t.game.pending = Some(Pending::Claim {
            seat: 0,
            from: 1,
            tile: Tile::new(9),
            rob_kong: false,
            options: ClaimOptions {
                win: true,
                pong: true,
                kong: false,
            },
        });
        assert_eq!(labels(&buttons_for(&t)), vec!["胡", "碰", "过"]);
    }

    #[test]
    fn 一局结束只留下一局() {
        let mut t = table();
        t.game.phase = Phase::Ended;
        t.game.result = Some(RoundResult::Draw);
        assert_eq!(labels(&buttons_for(&t)), vec!["下一局"]);
        let panel = play::settlement(&t);
        assert!(panel.headline.contains("荒庄"), "结算文案：{panel:?}");
        assert!(panel.details[0].contains("分数"), "结算文案：{panel:?}");
    }

    /// 一将打完：按钮换成"再来一将"，按下去分数清零、回东圈。
    #[test]
    fn 一将打完可以再来一将() {
        let mut t = table();
        t.game.phase = Phase::Ended;
        t.game.result = Some(RoundResult::Draw);
        t.series.match_over = true;
        t.game.circle = 3;
        t.series.carry = [12, -4, 6, 0];
        let buttons = buttons_for(&t);
        assert_eq!(labels(&buttons), vec!["再来一将"]);

        resolve(&mut t, ButtonAction::NewMatch).expect("重开一将");
        assert!(!t.series.match_over);
        assert_eq!(t.game.circle, 0);
        assert_eq!(t.series.zhuang_done, 0);
        assert_eq!(t.series.carry, [0; 4], "分数清零");
        assert_eq!(t.series.round_no, 0);
        assert_eq!(t.game.dealer, 0, "回东家");
        assert_eq!(t.game.circle, 0, "新牌局是东圈");
    }

    #[test]
    fn 报听模式在状态栏说清楚() {
        let mut t = table();
        t.game.pending = Some(Pending::Turn {
            seat: 0,
            drawn: None,
            after_pong: false,
            after_kong: false,
            options: TurnOptions {
                discard: true,
                declare: true,
                declare_tiles: vec![Tile::new(5)],
                ..Default::default()
            },
        });
        // 没进模式：告诉玩家可以按报听
        assert!(status_line(&t).contains("报听"));
        // 进了模式：提示点哪张、抬起来的才能报
        t.declare_mode = true;
        let line = status_line(&t);
        assert!(
            line.contains("报听") && line.contains("点一张"),
            "提示：{line}"
        );
    }

    /// 顶上那句话只在"轮到你 / 要你决策"时出现 —— 别家出牌别占着牌墙的位置。
    #[test]
    fn 状态条只在要你决策时出现() {
        let mut t = table();
        // 轮到玩家：显示
        t.game.pending = Some(Pending::Turn {
            seat: 0,
            drawn: None,
            after_pong: false,
            after_kong: false,
            options: TurnOptions::default(),
        });
        assert!(status_visible(&t), "轮到自己时要出提示");
        // 玩家能碰：显示
        t.game.pending = Some(Pending::Claim {
            seat: 0,
            from: 1,
            tile: Tile::new(0),
            rob_kong: false,
            options: ClaimOptions {
                win: false,
                pong: true,
                kong: false,
            },
        });
        assert!(status_visible(&t), "轮到自己决定碰不碰时要出提示");
        // 别家回合：不出
        t.game.pending = Some(Pending::Turn {
            seat: 1,
            drawn: None,
            after_pong: false,
            after_kong: false,
            options: TurnOptions::default(),
        });
        assert!(!status_visible(&t), "别家想事情不该占地方");
    }

    /// 筹码分主次：碰/杠/胡/报听是象牙（胡是朱砂），过/下一局退到暗底。
    #[test]
    fn 筹码分主次() {
        let b = |action| BarButton { action, label: "" };
        assert!(b(ButtonAction::Pong).primary());
        assert!(b(ButtonAction::Hu).sealed());
        assert!(!b(ButtonAction::Pass).primary());
        assert!(!b(ButtonAction::NextRound).primary());
        // 主操作比次要高 6 px，宽度一样
        let (pw, ph) = b(ButtonAction::Pong).size();
        let (sw, sh) = b(ButtonAction::Pass).size();
        assert_eq!(pw, sw);
        assert!(ph > sh);
        // 颜色：胡是朱砂，主操作是象牙，次要退暗
        assert_eq!(b(ButtonAction::Hu).fill(), VERMILION);
        assert_eq!(b(ButtonAction::Pong).fill(), IVORY);
        assert_eq!(b(ButtonAction::Pass).fill(), INK_PANEL);
    }

    #[test]
    fn 按钮矩形按数量居中排开() {
        let mut layout = BarLayout::default();
        layout.rects.push((
            ButtonAction::Pong,
            Rect::from_corners(Vec2::new(100.0, 900.0), Vec2::new(250.0, 964.0)),
        ));
        assert_eq!(
            layout.hit(Vec2::new(120.0, 930.0)),
            Some(ButtonAction::Pong)
        );
        assert_eq!(layout.hit(Vec2::new(20.0, 930.0)), None);
    }
}
