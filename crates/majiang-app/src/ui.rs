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
        out.push(if table.match_over {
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
    let game = &mut table.game;
    match action {
        ButtonAction::Declare => {
            // 不是引擎动作，只是开/关"下一张点牌用来报听"的模式
            table.declare_mode = !table.declare_mode;
            return Ok(());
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

pub fn spawn_ui(commands: &mut Commands, font: Handle<Font>) {
    commands.insert_resource(UiAssets {
        font: font.clone(),
        last_buttons: Vec::new(),
        last_lines: Vec::new(),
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

pub const NAMES: [&str; 4] = ["你", "老炮", "苏苏", "老陈"];

/// 顶部那行状态提示：轮到谁、能做什么、AI 在想什么。纯函数，能测。
pub fn status_line(table: &Table) -> String {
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
            if options.win {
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
            declare_mode: false,
            dirty: false,
            ai_timer: Timer::from_seconds(0.45, TimerMode::Once),
            autoplay: false,
            result_logged: false,
            shuffle_pending: false,
            round_no: 0,
            circle: 0,
            zhuang_done: 0,
            match_over: false,
            carry: [0; 4],
            deal: None,
            deal_busy: None,
            hold: false,
        }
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
        let lines = play::settlement_lines(&t);
        assert!(lines[0].contains("荒庄"), "结算文案：{lines:?}");
        assert!(lines[1].contains("分数"), "结算文案：{lines:?}");
    }

    /// 一将打完：按钮换成"再来一将"，按下去分数清零、回东圈。
    #[test]
    fn 一将打完可以再来一将() {
        let mut t = table();
        t.game.phase = Phase::Ended;
        t.game.result = Some(RoundResult::Draw);
        t.match_over = true;
        t.circle = 3;
        t.carry = [12, -4, 6, 0];
        let buttons = buttons_for(&t);
        assert_eq!(labels(&buttons), vec!["再来一将"]);

        resolve(&mut t, ButtonAction::NewMatch).expect("重开一将");
        assert!(!t.match_over);
        assert_eq!(t.circle, 0);
        assert_eq!(t.zhuang_done, 0);
        assert_eq!(t.carry, [0; 4], "分数清零");
        assert_eq!(t.round_no, 0);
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
pub fn sync_hud(
    table: Res<Table>,
    rig: Res<crate::scene::CameraRig>,
    pano: Res<crate::scene::PanoRig>,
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
    // 圈和局：一将里最重要的两件事，挂在左上角第一行
    let where_now = format!(
        "{} · 第 {} 局",
        crate::scene::circle_name(table.circle),
        table.round_no + 1
    );
    let wanted = match (wall, scores, total, table.game.phase == Phase::Ended) {
        (w, s, t, true) => (
            format!(
                "{rule_name} · {where_now} · 牌墙 {w} · 俯角 {:.0}° · 高 {:.2} · 距 {:.2} · 全景 {:.0}°/{:.0}°/{:.0}°",
                rig.pitch_deg, rig.height, rig.back, pano.yaw_deg, pano.pitch_deg, pano.roll_deg
            ),
            format!("{s}   |   {t}"),
        ),
        (w, s, _, false) => (
            format!(
                "{rule_name} · {where_now} · 牌墙 {w} · 俯角 {:.0}° · 高 {:.2} · 距 {:.2} · 全景 {:.0}°/{:.0}°/{:.0}°",
                rig.pitch_deg, rig.height, rig.back, pano.yaw_deg, pano.pitch_deg, pano.roll_deg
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
