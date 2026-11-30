//! 界面：底部动作栏（打出 / 报听 / 碰 / 杠 / 胡 / 过 / 下一局）+ 结算面板。
//!
//! 没用 bevy_ui 的 picking/Button 组件：按钮就那么几颗、位置由数量算得出来，
//! 直接算矩形比接一整套 picking 简单，也不会和 3D 拾取抢点击。
//! 点击判定统一走 `BarLayout`（每帧算好的矩形表），`play::click_select` 先问它。

use bevy::prelude::*;
use bevy::text::FontSize;
use bevy::ui::UiScale;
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
/// 状态图标：正常时是象牙白，失效时压到 28%（只靠亮暗，不加斜杠）
const GLYPH_LIT: Color = Color::srgba(0.93, 0.90, 0.83, 1.0);
const GLYPH_DIM: Color = Color::srgba(0.93, 0.90, 0.83, 0.26);
const TEXT_BRASS: Color = Color::srgb(0.812, 0.694, 0.451);

/// 角牌离屏幕边的距离
pub const PLAQUE_INSET: f32 = 18.0;
pub const PLAQUE_RADIUS: f32 = 5.0;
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
    /// 回主菜单（只在"一将打完"那一屏出现；平时用 Esc → M）
    MainMenu,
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
pub fn buttons_for(table: &Table, gate: &crate::flow::BoardGate) -> Vec<BarButton> {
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
    // 门禁说现在不能动手（发牌、收桌、离场、加载扣着）就一颗都不给。
    // 以前这里读的是 `table.dealing()`，于是"能不能出按钮"和"能不能点牌"
    // 是两套推断；现在统一由 `flow::BoardGate` 说话（见 `flow.rs`）。
    if !gate.actions {
        return out;
    }
    // 一局已经结束了：桌上只剩「下一局 / 再来一将」。
    //
    // **不能**再往下读 `pending` —— 万一引擎那边留着上一手的动作（或者以后哪条
    // 路径漏清了下家），就会同时冒出「听」和「继续」两块机关（用户 2026-11-20
    // 截到过：继续和听一起亮着）。这里先把 Ended 这条短路掉，状态再脏也脏不到桌面。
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
        // 一将打完：除了再来一将，也留一条回主菜单的路（用户 2026-11-18 定的入口之一）
        if table.series.match_over {
            out.push(BarButton {
                action: ButtonAction::MainMenu,
                label: "主菜单",
            });
        }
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
                    label: if options.kong.len() > 1 {
                        if table.kong_mode { "取消杠" } else { "杠" }
                    } else {
                        "杠"
                    },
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
            // 打牌那一家还在演（牌没落地 / 手牌没补完位）：响应先不出来。
            //
            // 以前一开响应窗口就把四颗按钮摆上，手快的人 0.2 秒就点下去 ——
            // 正好在人家补位滑到一半的时候把牌全删了重摆。等落定了再给，
            // 也就晚 0.2 秒，看着更像真的牌桌（牌落地，才有人伸手）。
            if !table.claims_ready {
                return out;
            }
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
    out
}

/// 把按钮动作交给牌局。界面点击和测试都走这里。
pub fn resolve(table: &mut Table, action: ButtonAction) -> Result<(), String> {
    // 打牌那一家还没演完：响应动作先不认（按钮这时候本来就不该在，
    // 这一句兜的是"上一帧的按钮"和以后新加的入口）。
    if !table.claims_ready
        && matches!(table.game.pending, Some(Pending::Claim { .. }))
        && matches!(
            action,
            ButtonAction::Hu | ButtonAction::Pong | ButtonAction::Kong | ButtonAction::Pass
        )
    {
        return Ok(());
    }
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
            let options = match pending {
                Some(Pending::Turn { options, .. }) => options.kong,
                // 碰/杠响应窗口里的"杠"没有歧义：就那一张
                _ => Vec::new(),
            };
            match options.len() {
                0 => {
                    play::apply_action(
                        table,
                        0,
                        Action::Kong {
                            tile: None,
                            kind: None,
                        },
                    )?;
                }
                1 => {
                    let k = options[0];
                    play::apply_action(
                        table,
                        0,
                        Action::Kong {
                            tile: Some(k.tile),
                            kind: Some(k.kind),
                        },
                    )?;
                }
                _ => {
                    // 两组以上能杠：**先问**。牌被抬起来（`animate_lift`），点哪张杠哪组。
                    // 以前一律 `first()`：有暗杠就永远补不了杠，玩家还没得选。
                    table.kong_mode = !table.kong_mode;
                    table.declare_mode = false;
                    if table.kong_mode {
                        table.toast = Some(("点一张要杠的牌".into(), 2.5));
                        info!(
                            "选杠：点一张要杠的牌（{:?}）",
                            table.game.turn_options(0).kong
                        );
                    }
                }
            }
        }
        ButtonAction::Pass => {
            play::apply_action(table, 0, Action::Pass)?;
        }
        ButtonAction::NextRound => {
            play::next_round(table);
            return Ok(());
        }
        ButtonAction::MainMenu => {
            // 状态切换要 `NextState`，`resolve` 只有 `&mut Table` ——
            // 由调用方（`chips.rs` / `mechanism.rs`）在调它之前先拦这一条
            return Err("回主菜单由调用方处理".into());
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
            "调光  1..5 选灯   , 减   . 加   / 开关\n",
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

pub fn spawn_ui(commands: &mut Commands, font: Handle<Font>, status: [Handle<Image>; 2]) {
    let font_for_overlay = font.clone();
    commands.insert_resource(UiAssets {
        font: font.clone(),
        last_buttons: Vec::new(),
    });
    commands.init_resource::<BarLayout>();

    // 调光读数：只有调灯时才生成（`MJ3D_LIGHT_TUNE=1`）
    if crate::scene::LightTuner::enabled() {
        commands.spawn((
            UiRoot,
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

    // 左上角那块小牌现在**只显示临时状态**（调音量/节奏的反馈、`MJ3D_TRACE` 的调试行、
    // 报听提示）。圈和局已经挪到桌上的局牌（`sideboard.rs`）——用户不喜欢屏幕角落常驻
    // 一块牌子，破坏沉浸感。没有状态要显示的时候整块隐藏。
    //
    // 以前是一条 58 px 全宽暗带，把远端牌墙压掉一截 —— 用户："遮挡牌局"。
    // 现在信息只占两个角，中间整片空出来。
    commands
        .spawn((
            UiRoot,
            StatusPanel,
            Visibility::Hidden,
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
            // **牌座上只留"第几局"，外加一行报听提示。**
            // 用户判过：圈风跟桌心的方位字重复、牌墙数字要看的时候自己会数、
            // 右上那堆统计只有结算才有意义、顶上那颗胶囊是教程的替代品。
            // 但"在等哪几张"是打牌时真正要看的信息，原来靠胶囊显示 ——
            // 胶囊删掉以后挪到这里，**平时不占地方**，报听之后才多出这一行。
            parent.spawn((
                HudText(HudKind::Hint),
                Text::new(""),
                TextFont {
                    font: font_for_overlay.clone().into(),
                    // 22 px：这条不是旁注，是打牌时唯一要看的动态信息（在等哪几张）。
                    // 以前 15 px，在 1440p 上基本读不出来 —— 录屏时更是看不见。
                    font_size: FontSize::Px(22.0),
                    ..default()
                },
                TextColor(TEXT_BRASS),
                TextLayout::new(Justify::Left, LineBreak::WordBoundary),
                Visibility::Hidden,
            ));
            parent.spawn((
                HudText(HudKind::Status),
                Text::new(""),
                TextFont {
                    font: font_for_overlay.clone().into(),
                    font_size: FontSize::Px(26.0),
                    ..default()
                },
                TextColor(TEXT_LIGHT),
                TextLayout::new(Justify::Left, LineBreak::WordBoundary),
            ));
        });

    // 右上角状态区：气泡=DeepSeek（台词）、声波=百炼（语音）。
    //
    // 用户 2026-11-26："右上角作为状态显示区，用图标来显示状态"，"不要加斜杠，
    // 直接用亮暗和悬停文字来表示功能是否正常"。
    commands
        .spawn((
            StatusRow,
            Node {
                position_type: PositionType::Absolute,
                top: px(18),
                right: px(20),
                column_gap: px(12),
                align_items: AlignItems::Center,
                ..default()
            },
        ))
        .with_children(|row| {
            for (i, handle) in status.iter().enumerate() {
                row.spawn((
                    StatusGlyph(i),
                    Node {
                        width: px(22),
                        height: px(22),
                        ..default()
                    },
                    ImageNode::new(handle.clone()).with_color(GLYPH_DIM),
                ));
            }
        });

    // 悬停说明单独挂在根上：放进图标行里会被那一行（约 56px 宽）挤成"一行一个字"
    commands.spawn((
        StatusTip,
        Visibility::Hidden,
        Node {
            position_type: PositionType::Absolute,
            top: px(52),
            right: px(20),
            max_width: px(320),
            padding: UiRect::axes(px(10), px(6)),
            border_radius: BorderRadius::all(px(4)),
            ..default()
        },
        BackgroundColor(INK_PANEL),
        Text::new(""),
        TextFont {
            font: font_for_overlay.clone().into(),
            font_size: FontSize::Px(15.0),
            ..default()
        },
        TextColor(TEXT_LIGHT),
        bevy::text::LineHeight::RelativeToFont(1.0),
    ));

    // 字幕：底部居中一条。默认隐藏，有人说话才出现。
    //
    // 位置放在牌河上方、手牌之上（bottom 12%），不挡牌桌中心。
    commands
        .spawn((
            // 不要 `UiRoot`：它是"主界面根节点"的标记，测试按它数份数
            SubtitleBar,
            Visibility::Hidden,
            Node {
                position_type: PositionType::Absolute,
                bottom: percent(15.5),
                left: px(0),
                width: percent(100),
                justify_content: JustifyContent::Center,
                // 不加这句子节点会被"拉伸"到父节点的高度，字幕框就变成一个
                // 上窄下宽的黑条（用户 2026-11-26："文字上下没有居中"）
                align_items: AlignItems::Center,
                ..default()
            },
        ))
        .with_children(|parent| {
            // 三层：行（居中）→ 框（底色 + 内边距）→ 文字。
            //
            // **padding 不能加在有 Text 的节点上**：那个节点的宽度是按文字量出来的，
            // 减掉 padding 之后文字又被折一次行 —— "别手抖啊" 的"啊"就这么掉到
            // 第二行（用户 2026-11-26 的截图）。分开以后，框按"文字 + 内边距"
            // 量宽，文字不再被二次折行。
            parent
                .spawn((
                    SubtitlePanel,
                    Node {
                        padding: UiRect::axes(px(16), px(8)),
                        border_radius: BorderRadius::all(px(6)),
                        max_width: Val::Vw(72.0),
                        ..default()
                    },
                    BackgroundColor(INK_PANEL),
                ))
                .with_children(|panel| {
                    panel.spawn((
                        SubtitleText,
                        Text::new(""),
                        TextFont {
                            font: font_for_overlay.clone().into(),
                            font_size: FontSize::Px(26.0),
                            ..default()
                        },
                        TextColor(TEXT_LIGHT),
                        TextLayout::new(Justify::Center, LineBreak::WordBoundary),
                        // 行高默认 1.2 倍字号，多出来的那截偏下（字幕"上贴下空"）
                        bevy::text::LineHeight::RelativeToFont(1.0),
                    ));
                });
        });

    // 底部动作栏：**默认不生成**。动作已经改成桌上的 3D 筹码（`chips.rs`），
    // 这块只剩 `MJ3D_UI_2D=1` 时的对照/兜底。留着代码是因为按钮的
    // "该显示哪些、点了做什么"（`buttons_for` / `resolve`）跟 3D 是共用的。
    if std::env::var("MJ3D_UI_2D").is_ok() {
        commands.spawn((
            UiRoot,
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
}

/// 把 `Speech::subtitle` 画到屏幕下方那条上。
#[allow(clippy::type_complexity)]
pub fn sync_subtitle(
    speech: Res<crate::talk::Speech>,
    prefs: Option<Res<crate::driver::Prefs>>,
    mut texts: Query<&mut Text, With<SubtitleText>>,
    mut bars: Query<&mut Visibility, (With<SubtitleBar>, Without<SubtitleText>)>,
) {
    // 设置页里可以关掉（`字幕 开/关`）；录制模式（`MJ3D_REC=1`）也一律不显示 ——
    // 片子自己的字幕是后期烧的（`tools/promo-spine.py` 出 ASS），引擎这条留着只会
    // 叠成两层，而且引擎说的是模型现场写的词，跟片子固定的那 212 条 take 对不上。
    let on = prefs.is_none_or(|p| p.0.subtitles != Some(false)) && !crate::tuning::tuning().rec;
    let want = if !on {
        String::new()
    } else {
        speech
            .subtitle
            .as_ref()
            .map(|(t, _)| t.clone())
            .unwrap_or_default()
    };
    for mut text in &mut texts {
        if text.0 != want {
            text.0 = want.clone();
        }
    }
    for mut vis in &mut bars {
        let want_vis = if want.is_empty() {
            Visibility::Hidden
        } else {
            Visibility::Inherited
        };
        if *vis != want_vis {
            *vis = want_vis;
        }
    }
}

/// 右上角状态：只靠亮暗区分，鼠标移上去才有一行字。
#[allow(clippy::type_complexity)]
pub fn sync_status(
    speech: Option<Res<crate::talk::Speech>>,
    windows: Query<&Window>,
    // 两条查询都要写 `Visibility`，必须有互斥过滤（B0001）
    mut glyphs: Query<(&StatusGlyph, &mut ImageNode, &mut Visibility), Without<StatusTip>>,
    // Bevy 0.20 的 UI 节点只有 `UiGlobalTransform`（`GlobalTransform` 是 3D 的，
    // 查它永远是空查询 —— 2026-11-26 检视 P1-2，悬停说明一直没出来）
    spots: Query<(&StatusGlyph, &ComputedNode, &UiGlobalTransform)>,
    mut tips: Query<(&mut Text, &mut Visibility), (With<StatusTip>, Without<StatusGlyph>)>,
) {
    // `MJ3D_REC=1` 的约定是"画面里只留牌桌本身"（见 tuning.rs 的注释）。
    // 右上角这两枚小图标也是"画面上的东西"，录制时收掉 —— 宣传片里它们会一直
    // 挂在画面角上，后期还得一格一格擦。
    if crate::tuning::tuning().rec {
        for (_, _, mut vis) in &mut glyphs {
            *vis = Visibility::Hidden;
        }
        for (_, mut vis) in &mut tips {
            *vis = Visibility::Hidden;
        }
        return;
    }
    let (llm_ok, tts_ok) = speech.map(|s| s.health()).unwrap_or((false, false));
    // `MJ3D_STATUS_TEST=on|off`：强制两枚图标亮/暗，验收截图用（正常跑不要设）
    let forced = std::env::var("MJ3D_STATUS_TEST").unwrap_or_default();
    let (llm_ok, tts_ok) = match forced.as_str() {
        "on" | "tip" => (true, true),
        "off" => (false, false),
        _ => (llm_ok, tts_ok),
    };
    let health = [llm_ok, tts_ok];

    // 鼠标在哪个图标上（UI 位置是物理像素，光标是逻辑像素，先换算）
    let cursor = windows
        .single()
        .ok()
        .and_then(|w| w.cursor_position())
        .map(|p| {
            let scale = windows.single().map(|w| w.scale_factor()).unwrap_or(1.0);
            p * scale
        });
    let mut hovered: Option<usize> = None;
    if forced == "tip" {
        hovered = Some(1);
    }
    for (glyph, mut image, mut vis) in &mut glyphs {
        *vis = Visibility::Visible;
        let lit = health.get(glyph.0).copied().unwrap_or(false);
        let want = if lit { GLYPH_LIT } else { GLYPH_DIM };
        if image.color != want {
            image.color = want;
        }
    }
    if std::env::var("MJ3D_UI_DEBUG").is_ok() && !spots.is_empty() {
        info!("状态图标：命中查询 {} 个", spots.iter().count());
    }
    if let Some(c) = cursor {
        for (glyph, node, transform) in &spots {
            let rect = Rect::from_center_size(transform.translation, node.size());
            if rect.contains(c) {
                hovered = Some(glyph.0);
            }
        }
    }

    // 悬停说明：鼠标不在图标上就收起来
    for (mut text, mut vis) in &mut tips {
        let want = match hovered {
            Some(0) if health[0] => "DeepSeek：台词正常".to_string(),
            Some(0) => "DeepSeek 不可用：桌上没人说话".to_string(),
            Some(1) if health[1] => "百炼：语音正常".to_string(),
            Some(1) => "百炼不可用：只有字幕，没有声音".to_string(),
            _ => String::new(),
        };
        if text.0 != want {
            text.0 = want;
        }
        let want_vis = if hovered.is_some() {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
        if *vis != want_vis {
            *vis = want_vis;
        }
    }
}

/// HUD 上的文字分几块。
#[derive(Component, Clone, Copy, PartialEq, Eq)]
pub enum HudKind {
    /// 那行状态（toast / `MJ3D_TRACE` 的调试行），以前是第一行"第 N 局"
    Status,
    /// 听牌提示（报听/悬停时才出现）
    Hint,
}

#[derive(Component)]
pub struct HudText(pub HudKind);

/// 字幕条：屏幕下方居中，只在有人说话时出现。
///
/// 用户 2026-11-24："能不能给语音加字幕？念牌不需要。但是太原话其实很少有人能听懂。"
/// 念牌音（字正腔圆）不加；台词用这一条（谁 + 说了什么）。
#[derive(Component)]
pub struct SubtitleBar;

#[derive(Component)]
pub struct SubtitlePanel;

/// 右上角状态区那一行（图标 + 悬停说明）。
#[derive(Component)]
pub struct StatusRow;

/// 第 0 枚 = 气泡（DeepSeek，台词）；第 1 枚 = 声波（百炼，语音）。
#[derive(Component)]
pub struct StatusGlyph(pub usize);

/// 悬停时出现的那行小字。
#[derive(Component)]
pub struct StatusTip;

#[derive(Component)]
pub struct SubtitleText;

/// 左上角那块小牌的根节点：没有状态要显示时整块隐藏。
#[derive(Component)]
pub struct StatusPanel;

/// 状态行 + 听牌提示。文字变了才写，免得每帧重建字形。
///
/// 圈和局已经不在这儿了 —— 搬到桌上的局牌（`sideboard.rs`）。
/// 规则名和相机姿态是调参用的数字，跟着 `MJ3D_TRACE` 挂在状态行后面。
pub fn sync_hud(
    table: Res<Table>,
    rig: Res<crate::scene::CameraRig>,
    pano: Res<crate::scene::PanoRig>,
    mut texts: Query<(&HudText, &mut Text, Option<&mut Visibility>)>,
    // 跟上面那条都碰 `Visibility`：必须显式声明"不带 HudText"，
    // 否则 Bevy 认为两个查询会同时可变借用同一个组件（启动就 panic）
    mut panel: Query<&mut Visibility, (With<StatusPanel>, Without<HudText>)>,
) {
    // 录制模式里连"等哪几张"也不显示：那是一行情报，不是画面的一部分。
    let hint = if crate::tuning::tuning().rec {
        String::new()
    } else {
        hint_suffix(&table, table.hint).unwrap_or_default()
    };
    // 圈和局已经挪到桌上的局牌（`sideboard.rs`）。这块屏幕上的小牌只留临时状态：
    // 调音量/节奏的反馈、`MJ3D_TRACE` 的调试行。`round_label` 里带圈风的那版
    // 还给日志和结算用。
    let mut status = String::new();
    // 刚调完节奏：把新值亮出来一秒多，不然按了没反馈。
    // 录制模式（`MJ3D_REC=1`）里一律不显示 —— 画面里只留牌桌。
    if !crate::tuning::tuning().rec
        && let Some((text, _)) = &table.toast
    {
        status.push_str(text);
    }
    if crate::tuning::tuning().trace && !crate::tuning::tuning().rec {
        if !status.is_empty() {
            status.push_str(" · ");
        }
        status.push_str(&format!(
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
    for (kind, mut text, vis) in &mut texts {
        let want = match kind.0 {
            HudKind::Status => status.clone(),
            HudKind::Hint => hint.clone(),
        };
        if text.0 != want {
            text.0 = want.clone();
        }
        // 提示行空的时候整行隐藏，牌座就还是一行高
        if let Some(mut visibility) = vis {
            let want_vis = if want.is_empty() {
                Visibility::Hidden
            } else {
                Visibility::Inherited
            };
            if *visibility != want_vis {
                *visibility = want_vis;
            }
        }
    }
    // 两行都空着就把整块牌收起来：常驻一块空牌子比没有还难看
    if let Ok(mut visibility) = panel.single_mut() {
        let want = if status.is_empty() && hint.is_empty() {
            Visibility::Hidden
        } else {
            Visibility::Inherited
        };
        if *visibility != want {
            *visibility = want;
        }
    }
}

/// 动作集合一变就重建按钮节点。
pub fn sync_bar(
    mut commands: Commands,
    table: Res<Table>,
    gate: Res<crate::flow::BoardGate>,
    ui: Option<ResMut<UiAssets>>,
    roots: Query<Entity, With<BarRoot>>,
    children: Query<&Children>,
) {
    let Some(mut ui) = ui else {
        return;
    };
    let buttons = buttons_for(&table, &gate);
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
    // 默认构建里**没有**这条 2D 按钮栏（动作用桌上的 3D 筹码，见 `chips.rs`）
    bars: Query<Entity, With<BarRoot>>,
    // 界面按窗口宽度等比缩放（`display::sync_ui_scale`）：节点是 px 画的，
    // 实际尺寸要乘这个比例，命中矩形才跟画出来的对得上
    ui_scale: Res<UiScale>,
    table: Res<Table>,
    gate: Res<crate::flow::BoardGate>,
    mut layout: ResMut<BarLayout>,
) {
    // 没有 2D 栏就等于没有这块地方：命中矩形必须清空。
    //
    // 不清的话，屏幕下方 22% 那一条到处是**看不见的按钮**：`handle_clicks` 照样
    // 按矩形派发（莫名其妙地「过」/「胡」/「下一局」），`input::click_select` 又用
    // `cursor_on_bar` 把那一带的牌点击全挡掉 —— 玩家点自己的手牌没反应，
    // 点空台面反而触发动作。
    if bars.is_empty() {
        layout.rects.clear();
        return;
    }
    let Ok(window) = windows.single() else {
        return;
    };
    let buttons = buttons_for(&table, &gate);
    let n = buttons.len();
    let s = ui_scale.0;
    let total: f32 = buttons.iter().map(|b| b.size().0 * s).sum::<f32>()
        + (n as f32 - 1.0).max(0.0) * BUTTON_GAP * s;
    let left = window.width() / 2.0 - total / 2.0;
    let bottom = window.height() * BUTTON_BOTTOM_PERCENT / 100.0;
    // 按钮底边对齐（主操作高一档，往上长），点击矩形跟着各自的尺寸走
    let base = window.height() - bottom;

    layout.rects.clear();
    let mut x = left;
    for button in buttons.iter() {
        let (w, h) = button.size();
        let (w, h) = (w * s, h * s);
        let top = base - h;
        layout.rects.push((
            button.action,
            Rect::from_corners(Vec2::new(x, top), Vec2::new(x + w, top + h)),
        ));
        x += w + BUTTON_GAP * s;
    }
}

// 座位名统一放在 play 里（座位表也只有一个入口）

/// 屏幕 UI 的根节点（顶层的几块都是）。
///
/// 回主菜单时要整块拆掉 —— 牌局没了，HUD 留着就是"一张空桌子上挂着一块计分屏"。
#[derive(Component)]
pub struct UiRoot;

/// 听牌提示（`MJ3D_HINT`）：报听之后在等什么；`full` 档连"打这张能听什么"也给。
fn hint_suffix(table: &Table, level: crate::hint::Hint) -> Option<String> {
    if !level.at_least_tenpai() {
        return None;
    }
    // 报听了、手牌已经锁成 13 张：**不管轮不轮到我**都在等牌 —— 这才是玩家
    // 最需要提示的那一段（以前只在"出牌那一瞬"给，等于看不见）
    let me = &table.game.players[0];
    let total: usize = me.hand.iter().map(|&c| c as usize).sum();
    // 报听之后手牌锁死，张数按副露算：没副露 13、碰一次 10、两次 7、三次 4。
    // 以前写死 13 —— 先碰再报听的人（10 张）在别人回合**永远看不到提示**，
    // 而那正是玩家最需要它的时段。
    let locked = 3 * (4usize.saturating_sub(me.melds.len())) + 1;
    if me.declared && total == locked {
        let waits = crate::hint::waits_of(&table.game, 0);
        if !waits.is_empty() {
            return Some(format!("等 {}", crate::hint::describe(&waits)));
        }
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
    mut next_state: ResMut<NextState<crate::AppState>>,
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
    if action == ButtonAction::MainMenu {
        next_state.set(crate::AppState::Menu);
    } else if let Err(err) = resolve(&mut table, action) {
        warn!("按钮 {action:?} 失败：{err}");
    }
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

    /// 报听以后**别人在打**的那段时间也要有提示（不是只在出牌那一瞬）。
    ///
    /// 用户 2026-11-20："听牌提示在哪里，我好像从没见过" —— 以前只在
    /// `Pending::Turn{seat:0, forced}` 那一帧给，玩家根本抓不住。
    #[test]
    fn 报听等待期间一直有提示() {
        use crate::hint::Hint;
        let mut t = table();
        // 13 张：条子 123 456 789 + 筒子 123 + 单吊 5 筒
        let mut hand = [0u8; 34];
        hand[18..27].fill(1);
        hand[9] = 1;
        hand[10] = 1;
        hand[11] = 1;
        hand[13] = 1;
        t.game.players[0].hand = hand;
        t.game.players[0].declared = true;
        // 轮**别家**在打：这正是玩家在等的时刻
        t.game.pending = Some(Pending::Turn {
            seat: 1,
            drawn: Some(Tile::new(0)),
            after_pong: false,
            after_kong: false,
            options: t.game.turn_options(1),
        });
        let line = hint_suffix(&t, Hint::Tenpai).expect("等着的时候也该提示");
        assert!(line.contains("五筒"), "要写清在等哪张：{line}");
        // 关掉提示就什么都不给
        assert!(hint_suffix(&t, Hint::Off).is_none());
    }

    /// 报听 + 有副露：手牌只有 10 张，也得在别人回合给提示。
    ///
    /// 踩过：`hint_suffix` 的判据写死成"13 张"，先碰再报听的人永远看不到提示。
    #[test]
    fn 报听且有副露时一直有提示() {
        use crate::hint::Hint;
        let mut t = table();
        // 碰了一组（副露 1 组），手里 10 张：条子 123 456 789 + 单吊 5 筒
        t.game.players[0].melds = vec![majiang_core::meld::Meld::new(
            majiang_core::meld::MeldKind::Pong,
            Tile::new(0),
            1,
        )];
        // 10 张 = 3 组 + 单吊一张（副露 1 组）
        let mut hand = [0u8; 34];
        hand[18..27].fill(1);
        hand[13] = 1; // 单吊五筒
        t.game.players[0].hand = hand;
        t.game.players[0].declared = true;
        t.game.pending = Some(Pending::Turn {
            seat: 1,
            drawn: Some(Tile::new(0)),
            after_pong: false,
            after_kong: false,
            options: t.game.turn_options(1),
        });
        let line = hint_suffix(&t, Hint::Tenpai).expect("有副露的报听也得提示");
        assert!(line.contains("等"), "要说清在等什么：{line}");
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
        assert!(labels(&buttons_for(&t, &crate::flow::BoardGate::open())).is_empty());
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
        assert_eq!(
            labels(&buttons_for(&t, &crate::flow::BoardGate::open())),
            vec!["报听"]
        );
        // 按下去变成"取消报听"，再按一次回到原样
        assert!(resolve(&mut t, ButtonAction::Declare).is_ok());
        assert!(t.declare_mode);
        assert_eq!(
            labels(&buttons_for(&t, &crate::flow::BoardGate::open())),
            vec!["取消报听"]
        );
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
        assert_eq!(
            labels(&buttons_for(&t, &crate::flow::BoardGate::open())),
            vec!["胡", "碰", "过"]
        );
    }

    /// 打牌那一家还没演完（牌没落地 / 手牌没补完位）：响应按钮先不出来。
    ///
    /// 用户 2026-11-30："弃牌动画会被打断，例如碰，杠，听。" 手快的人在
    /// 0.2 秒内点下"碰"，正好把人家补位滑到一半的 13 张牌全删了重摆。
    #[test]
    fn 打牌那家没演完就先不出响应按钮() {
        let mut t = table();
        t.game.pending = Some(Pending::Claim {
            seat: 0,
            from: 1,
            tile: Tile::new(9),
            rob_kong: false,
            options: ClaimOptions {
                win: false,
                pong: true,
                kong: false,
            },
        });
        t.claims_ready = false;
        assert!(
            labels(&buttons_for(&t, &crate::flow::BoardGate::open())).is_empty(),
            "还没落定就不该给按钮"
        );
        // 真点到了也不认（上一帧的按钮 / 键盘入口）
        resolve(&mut t, ButtonAction::Pong).expect("闸关着也不该报错");
        assert!(
            matches!(t.game.pending, Some(Pending::Claim { .. })),
            "闸关着的时候按「碰」不能落子"
        );

        // 演完了：按钮回来，按下去才是真的碰
        t.claims_ready = true;
        assert_eq!(
            labels(&buttons_for(&t, &crate::flow::BoardGate::open())),
            vec!["碰", "过"]
        );
    }

    #[test]
    fn 一局结束只留下一局() {
        let mut t = table();
        t.game.phase = Phase::Ended;
        t.game.result = Some(RoundResult::Draw);
        assert_eq!(
            labels(&buttons_for(&t, &crate::flow::BoardGate::open())),
            vec!["下一局"]
        );
        // 屏幕上不再有结算卡片：一局结束的信息全在桌上（番牌 / 荒庄牌 / 四块铜牌）
        assert!(matches!(
            crate::play::settle_plaques(&t),
            crate::play::Plaques::Draw
        ));
    }

    /// 一局已经结束：**不管 `pending` 里还挂着什么**，桌上只能有「下一局」。
    ///
    /// 用户 2026-11-20 截到过「继续」和「听」两块机关同时亮着 —— 那是按钮表在
    /// `Ended` 时还把上一手的动作一起算进去了。状态再脏，桌面也不能脏。
    #[test]
    fn 一局结束就算还挂着出牌动作也只给下一局() {
        let mut t = table();
        t.game.phase = Phase::Ended;
        t.game.result = Some(RoundResult::Draw);
        // 脏状态：牌局结束，pending 却没清（漏清 / 以后哪条路径写错都算）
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
        assert_eq!(
            labels(&buttons_for(&t, &crate::flow::BoardGate::open())),
            vec!["下一局"],
            "结束时不能同时冒出「报听」和「下一局」"
        );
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
        let buttons = buttons_for(&t, &crate::flow::BoardGate::open());
        // 一将打完有两颗：再来一将（桌心）+ 主菜单（自己那一侧）
        assert_eq!(labels(&buttons), vec!["再来一将", "主菜单"]);
        assert_eq!(
            buttons.iter().map(|b| b.action).collect::<Vec<_>>(),
            vec![ButtonAction::NewMatch, ButtonAction::MainMenu]
        );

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
    fn 报听模式下没悬停就不出提示() {
        let mut t = table();
        t.hint = crate::hint::Hint::Tenpai;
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
        // 顶部胶囊删掉之后，听牌提示挪进牌座第二行（`hint_suffix`）。
        // 这一档（没进报听模式、也没悬停）不该多出一行字，牌座仍然只有"第几局"。
        assert!(
            hint_suffix(&t, t.hint).is_none(),
            "没悬停、没进报听模式时不该出提示"
        );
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
