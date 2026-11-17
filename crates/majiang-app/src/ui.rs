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

/// 顶部信息条的高度（含底下那条暗带）
pub const HUD_BAR_H: f32 = 58.0;

pub const BUTTON_W: f32 = 150.0;
pub const BUTTON_H: f32 = 56.0;
pub const BUTTON_GAP: f32 = 14.0;
/// 动作栏离窗口底边的距离（占窗口高度的百分比）。
/// 手牌贴在最下沿，按钮放在手牌**上方**（欢乐麻将也是这么摆的），
/// 否则六七十像素高的按钮会把手牌盖掉一半，点牌时看不见选的是哪张。
pub const BUTTON_BOTTOM_PERCENT: f32 = 23.0;

const COLOR_NEUTRAL: Color = Color::srgb(0.35, 0.35, 0.38);
const COLOR_WARN: Color = Color::srgb(0.16, 0.45, 0.30);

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
    fn color(self) -> Color {
        match self.action {
            ButtonAction::Hu => Color::srgb(0.75, 0.45, 0.06),
            ButtonAction::Pong | ButtonAction::Kong | ButtonAction::Declare => COLOR_WARN,
            _ => COLOR_NEUTRAL,
        }
    }
}

/// 现在该显示哪些按钮。纯函数，能直接测。
pub fn buttons_for(table: &Table) -> Vec<BarButton> {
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

pub fn spawn_ui(commands: &mut Commands, font: Handle<Font>) {
    let font_for_overlay = font.clone();
    commands.insert_resource(UiAssets {
        font: font.clone(),
        last_buttons: Vec::new(),
        last_settlement: play::Settlement::default(),
    });
    commands.init_resource::<BarLayout>();

    // 顶部信息条：左边牌墙还剩多少，右边四家的分数。
    // 底下垫一条半透明的暗带 —— 不然文字直接压在远处的牌墙上，读到一半就被牌打断。
    commands.spawn((
        Node {
            position_type: PositionType::Absolute,
            top: px(0),
            left: px(0),
            width: percent(100),
            height: px(HUD_BAR_H),
            ..default()
        },
        BackgroundColor(Color::srgba(0.02, 0.03, 0.04, 0.62)),
    ));
    let hud_font = font.clone();
    commands.spawn((
        Node {
            position_type: PositionType::Absolute,
            top: px(10),
            left: px(0),
            width: percent(100),
            height: px(HUD_BAR_H - 16.0),
            padding: UiRect::horizontal(px(22)),
            justify_content: JustifyContent::SpaceBetween,
            align_items: AlignItems::Center,
            ..default()
        },
        children![
            (
                HudText(HudKind::Wall),
                Text::new("牌墙 —"),
                TextFont {
                    font: hud_font.clone().into(),
                    font_size: FontSize::Px(26.0),
                    ..default()
                },
                TextColor(Color::srgb(0.92, 0.9, 0.82)),
            ),
            (
                HudText(HudKind::Status),
                Text::new(""),
                TextFont {
                    font: hud_font.clone().into(),
                    font_size: FontSize::Px(28.0),
                    ..default()
                },
                TextColor(Color::srgb(1.0, 0.92, 0.78)),
            ),
            (
                HudText(HudKind::Scores),
                Text::new(""),
                TextFont {
                    font: hud_font.into(),
                    font_size: FontSize::Px(26.0),
                    ..default()
                },
                TextColor(Color::srgb(0.92, 0.9, 0.82)),
            ),
        ],
    ));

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
                border_radius: BorderRadius::all(px(12)),
                ..default()
            },
            BackgroundColor(Color::srgba(0.08, 0.09, 0.10, 0.94)),
            children![(
                Text::new(
                    "暂停\n\nEsc 继续　[ ] AI 快慢　- / = 音量（按住 Shift 调念牌音）\nH 听牌提示档位　F2 存牌谱"
                ),
                TextFont {
                    font: font_for_overlay.clone().into(),
                    font_size: FontSize::Px(24.0),
                    ..default()
                },
                TextColor(Color::srgb(0.94, 0.92, 0.86)),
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
            column_gap: px(BUTTON_GAP),
            ..default()
        },
    ));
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
        commands.entity(root).with_children(|parent| {
            parent.spawn((
                Node {
                    width: px(BUTTON_W),
                    height: px(BUTTON_H),
                    justify_content: JustifyContent::Center,
                    align_items: AlignItems::Center,
                    border_radius: BorderRadius::all(px(16)),
                    ..default()
                },
                BackgroundColor(button.color()),
                children![(
                    Text::new(label),
                    TextFont {
                        font: font.into(),
                        font_size: FontSize::Px(30.0),
                        ..default()
                    },
                    TextColor(Color::srgb(1.0, 0.95, 0.84)),
                )],
            ));
        });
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
    let total = n as f32 * BUTTON_W + (n as f32 - 1.0).max(0.0) * BUTTON_GAP;
    let left = window.width() / 2.0 - total / 2.0;
    let bottom = window.height() * BUTTON_BOTTOM_PERCENT / 100.0;
    let top = window.height() - bottom - BUTTON_H;

    layout.rects.clear();
    for (i, button) in buttons.iter().enumerate() {
        let x = left + i as f32 * (BUTTON_W + BUTTON_GAP);
        layout.rects.push((
            button.action,
            Rect::from_corners(Vec2::new(x, top), Vec2::new(x + BUTTON_W, top + BUTTON_H)),
        ));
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
                border_radius: BorderRadius::all(px(18)),
                ..default()
            },
            BackgroundColor(Color::srgba(0.03, 0.04, 0.05, 0.72)),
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
                    TextColor(Color::srgb(0.98, 0.94, 0.84)),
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

/// 顶部信息条上的两段文字。
#[derive(Component, Clone, Copy, PartialEq, Eq)]
pub enum HudKind {
    Wall,
    Scores,
    Status,
}

#[derive(Component)]
pub struct HudText(pub HudKind);

/// 牌墙剩余 + 四家分数。数字变了才改文字，免得每帧重建字形。
///
/// 这一条只放玩家要看的：圈/局、牌墙剩多少、轮到谁、分数。
/// 规则名和相机姿态是调参用的数字，跟在 `MJ3D_TRACE=1` 后面（不然一局打完
/// 结算面板上的"累计"跟本局分数挤成两行，三块文字互相压）。
pub fn sync_hud(
    table: Res<Table>,
    rig: Res<crate::scene::CameraRig>,
    pano: Res<crate::scene::PanoRig>,
    mut texts: Query<(&HudText, &mut Text)>,
) {
    let wall = table.game.drawable();
    let ended = table.game.phase == Phase::Ended;
    // 结算面板已经写清本局分数，HUD 这时换成累计 —— 一将里真正分胜负的那个数。
    // 局中只看本局：累计是本局 + 前几局，局中还没到算账的时候。
    let scores = if ended {
        play::score_line("累计", |i| {
            table.series.carry[i] + table.game.players[i].score
        })
    } else {
        play::score_line("本局", |i| table.game.players[i].score)
    };
    let status = status_line(&table);
    let mut left = format!(
        "{} · 牌墙 {wall}",
        play::round_label(table.game.circle, table.series.round_no)
    );
    // 刚调完节奏：把新值亮出来一秒多，不然按了没反馈
    if let Some((text, _)) = &table.toast {
        left.push_str(" · ");
        left.push_str(text);
    }
    if crate::tuning::tuning().trace {
        left.push_str(&format!(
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

    for (kind, mut text) in &mut texts {
        let want = match kind.0 {
            HudKind::Wall => &left,
            HudKind::Scores => &scores,
            HudKind::Status => &status,
        };
        if text.0 != *want {
            text.0 = want.clone();
        }
    }
}
