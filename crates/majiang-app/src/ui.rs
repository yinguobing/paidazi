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

pub const BUTTON_W: f32 = 150.0;
pub const BUTTON_H: f32 = 64.0;
pub const BUTTON_GAP: f32 = 14.0;
pub const BUTTON_BOTTOM: f32 = 42.0;

const COLOR_NEUTRAL: Color = Color::srgb(0.35, 0.35, 0.38);
const COLOR_PRIMARY: Color = Color::srgb(0.62, 0.10, 0.10);
const COLOR_WARN: Color = Color::srgb(0.16, 0.45, 0.30);

/// 一颗按钮代表什么动作。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ButtonAction {
    Discard,
    Declare,
    Pong,
    Kong,
    Hu,
    Pass,
    NextRound,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BarButton {
    pub action: ButtonAction,
    pub label: &'static str,
}

impl BarButton {
    fn color(self) -> Color {
        match self.action {
            ButtonAction::Discard => COLOR_PRIMARY,
            ButtonAction::Hu => Color::srgb(0.75, 0.45, 0.06),
            ButtonAction::Pong | ButtonAction::Kong | ButtonAction::Declare => COLOR_WARN,
            _ => COLOR_NEUTRAL,
        }
    }
}

/// 现在该显示哪些按钮。纯函数，能直接测。
pub fn buttons_for(table: &Table) -> Vec<BarButton> {
    let mut out = Vec::new();
    match &table.game.pending {
        Some(Pending::Turn {
            seat: 0, options, ..
        }) => {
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
            if let Some(tile) = table.selected_tile {
                out.push(BarButton {
                    action: ButtonAction::Discard,
                    label: "打出",
                });
                if options.declare && options.declare_tiles.contains(&tile) {
                    out.push(BarButton {
                        action: ButtonAction::Declare,
                        label: "报听",
                    });
                }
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
        out.push(BarButton {
            action: ButtonAction::NextRound,
            label: "下一局",
        });
    }
    out
}

/// 把按钮动作交给牌局。界面点击和测试都走这里。
pub fn resolve(table: &mut Table, action: ButtonAction) -> Result<(), String> {
    let game = &mut table.game;
    match action {
        ButtonAction::Discard => {
            let tile = table.selected_tile.ok_or("先选一张牌")?;
            play::player_discard(game, tile)?;
        }
        ButtonAction::Declare => {
            let tile = table.selected_tile.ok_or("先选一张报听要打的牌")?;
            game.act(0, Action::declare(tile)).map_err(|e| e.0)?;
        }
        ButtonAction::Hu => {
            game.act(0, Action::Win).map_err(|e| e.0)?;
        }
        ButtonAction::Pong => {
            game.act(0, Action::Pong).map_err(|e| e.0)?;
        }
        ButtonAction::Kong => {
            let pending = game.pending.clone();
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
            game.act(0, action).map_err(|e| e.0)?;
        }
        ButtonAction::Pass => {
            game.act(0, Action::Pass).map_err(|e| e.0)?;
        }
        ButtonAction::NextRound => {
            play::next_round(table);
            return Ok(());
        }
    }
    table.dirty = true;
    table.selected = None;
    table.selected_tile = None;
    Ok(())
}

// --- ECS 部分 ----------------------------------------------------------

#[derive(Resource)]
pub struct UiAssets {
    pub font: Handle<Font>,
    pub last_actions: Vec<ButtonAction>,
    pub last_lines: Vec<String>,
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

pub fn setup_ui(mut commands: Commands, asset_server: Res<AssetServer>) {
    let font: Handle<Font> = asset_server.load("fonts/NotoSansSC-Medium.ttf");
    commands.insert_resource(UiAssets {
        font: font.clone(),
        last_actions: Vec::new(),
        last_lines: Vec::new(),
    });
    commands.init_resource::<BarLayout>();

    // 顶部信息条：左边牌墙还剩多少，右边四家的分数
    let hud_font = font.clone();
    commands.spawn((
        Node {
            position_type: PositionType::Absolute,
            top: px(14),
            left: px(0),
            width: percent(100),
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

    commands.spawn((
        BarRoot,
        Node {
            position_type: PositionType::Absolute,
            bottom: px(BUTTON_BOTTOM),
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
    let wanted: Vec<ButtonAction> = buttons_for(&table).iter().map(|b| b.action).collect();
    let buttons = buttons_for(&table);
    if wanted == ui.last_actions {
        return;
    }
    ui.last_actions = wanted;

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
    let top = window.height() - BUTTON_BOTTOM - BUTTON_H;

    layout.rects.clear();
    for (i, button) in buttons.iter().enumerate() {
        let x = left + i as f32 * (BUTTON_W + BUTTON_GAP);
        layout.rects.push((
            button.action,
            Rect::from_corners(Vec2::new(x, top), Vec2::new(x + BUTTON_W, top + BUTTON_H)),
        ));
    }
}

pub const NAMES: [&str; 4] = ["你", "老炮", "苏苏", "老陈"];

/// 顶部那行状态提示：轮到谁、能做什么、AI 在想什么。纯函数，能测。
pub fn status_line(table: &Table) -> String {
    if table.game.phase == Phase::Ended {
        return "本局结束".into();
    }
    match &table.game.pending {
        Some(Pending::Turn {
            seat: 0, options, ..
        }) => {
            if options.win {
                "你可以自摸胡牌 —— 按「胡」".into()
            } else if !options.kong.is_empty() {
                "轮到你了 · 可以杠".into()
            } else if options.declare {
                match table.selected_tile {
                    // 选了一张打出去不听牌的：别让玩家以为按钮坏了
                    Some(t) if !options.declare_tiles.contains(&t) => {
                        format!("{} 打出去不听牌 · 换一张再报听", t.name())
                    }
                    _ => "轮到你了 · 选一张牌，可以报听".into(),
                }
            } else {
                "轮到你了 · 选一张牌打出".into()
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
        Some(Pending::Turn { seat, .. }) => format!("{} 出牌中…", NAMES[*seat]),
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
    let lines = play::settlement_lines(&table);
    if lines == ui.last_lines {
        return;
    }
    ui.last_lines = lines.clone();

    for entity in &panels {
        commands.entity(entity).despawn();
    }
    if lines.is_empty() {
        return;
    }

    let font = ui.font.clone();
    commands
        .spawn((
            SettlementPanel,
            Node {
                position_type: PositionType::Absolute,
                top: px(86),
                left: px(0),
                width: percent(100),
                justify_content: JustifyContent::Center,
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::Center,
                row_gap: px(6),
                ..default()
            },
        ))
        .with_children(|parent| {
            for (i, line) in lines.iter().enumerate() {
                parent.spawn((
                    Text::new(line.clone()),
                    TextFont {
                        font: font.clone().into(),
                        font_size: FontSize::Px(if i == 0 { 34.0 } else { 26.0 }),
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
    use majiang_core::engine::{ClaimOptions, Game, Pending, RoundResult, SeatSpec, TurnOptions};
    use majiang_core::rules::Rules;
    use majiang_core::tile::Tile;

    fn table() -> Table {
        let seats = vec![
            SeatSpec::new("你", true),
            SeatSpec::new("老炮", false),
            SeatSpec::new("苏苏", false),
            SeatSpec::new("老陈", false),
        ];
        let game = Game::new(Rules::shanxi(), 7, seats, 0);
        Table {
            game,
            hover: None,
            selected: None,
            selected_tile: None,
            dirty: false,
            ai_timer: Timer::from_seconds(0.45, TimerMode::Once),
            autoplay: false,
            result_logged: false,
            shuffle_pending: false,
            round_no: 0,
            carry: [0; 4],
        }
    }

    fn labels(buttons: &[BarButton]) -> Vec<&'static str> {
        buttons.iter().map(|b| b.label).collect()
    }

    #[test]
    fn 轮到自己选中牌才出现打出() {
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
        assert!(labels(&buttons_for(&t)).is_empty());
        t.selected_tile = Some(Tile::new(3));
        assert_eq!(labels(&buttons_for(&t)), vec!["打出"]);
    }

    #[test]
    fn 选中的牌能报听才出现报听按钮() {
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
        t.selected_tile = Some(Tile::new(5));
        assert_eq!(labels(&buttons_for(&t)), vec!["打出", "报听"]);
        // 选了别的牌，报听按钮就不该出现
        t.selected_tile = Some(Tile::new(6));
        assert_eq!(labels(&buttons_for(&t)), vec!["打出"]);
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
        let lines = play::settlement_lines(&t);
        assert!(lines[0].contains("荒庄"), "结算文案：{lines:?}");
        assert!(lines[1].contains("分数"), "结算文案：{lines:?}");
    }

    #[test]
    fn 报听选了不听牌的牌会给出提示() {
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
        t.selected_tile = Some(Tile::new(5));
        assert!(status_line(&t).contains("可以报听"));
        t.selected_tile = Some(Tile::new(9));
        let line = status_line(&t);
        assert!(line.contains("不听牌"), "提示要说明原因：{line}");
    }

    #[test]
    fn 没选牌就打不出() {
        let mut t = table();
        assert!(resolve(&mut t, ButtonAction::Discard).is_err());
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
pub fn sync_hud(
    table: Res<Table>,
    rig: Res<crate::scene::CameraRig>,
    mut texts: Query<(&HudText, &mut Text)>,
) {
    let wall = table.game.drawable();
    let names = ["你", "老炮", "苏苏", "老陈"];
    let mut scores = String::from("本局 ");
    for (i, name) in names.iter().enumerate() {
        if i > 0 {
            scores.push_str("  ");
        }
        scores.push_str(&format!("{name} {}", table.game.players[i].score));
    }
    let mut total = String::from("累计 ");
    for (i, name) in names.iter().enumerate() {
        if i > 0 {
            total.push_str("  ");
        }
        let n = table.carry[i] + table.game.players[i].score;
        total.push_str(&format!("{name} {n}"));
    }
    let status = status_line(&table);
    let rule_name = table.game.rules.name;
    let wanted = match (wall, scores, total, table.game.phase == Phase::Ended) {
        (w, s, t, true) => (
            format!(
                "{rule_name} · 牌墙 {w} · 俯角 {:.0}° · 高 {:.2} · 距 {:.2}",
                rig.pitch_deg, rig.height, rig.back
            ),
            format!("{s}   |   {t}"),
        ),
        (w, s, _, false) => (
            format!(
                "{rule_name} · 牌墙 {w} · 俯角 {:.0}° · 高 {:.2} · 距 {:.2}",
                rig.pitch_deg, rig.height, rig.back
            ),
            s,
        ),
    };

    for (kind, mut text) in &mut texts {
        let want = match kind.0 {
            HudKind::Wall => &wanted.0,
            HudKind::Scores => &wanted.1,
            HudKind::Status => &status,
        };
        if text.0 != *want {
            text.0 = want.clone();
        }
    }
}
