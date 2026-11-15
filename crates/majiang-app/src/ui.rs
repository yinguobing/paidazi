//! 界面：现在只有一颗「打出」按钮。
//!
//! 没用 bevy_ui 的 picking/Button 组件 —— 那颗按钮的位置是固定的（屏幕底部正中），
//! 直接算矩形比接一整套 picking 更省事，也不会和 3D 拾取打架。
//! M7 的碰/杠/胡/过四颗按钮会排进同一行，到时候再抽一个共用的按钮组件。

use bevy::prelude::*;
use bevy::text::FontSize;
use bevy::window::PrimaryWindow;

use crate::play::Table;

pub const BUTTON_W: f32 = 200.0;
pub const BUTTON_H: f32 = 72.0;
/// 离屏幕底边的距离
pub const BUTTON_BOTTOM: f32 = 48.0;

pub const BUTTON_COLOR: Color = Color::srgb(0.62, 0.10, 0.10);
pub const BUTTON_HOVER: Color = Color::srgb(0.78, 0.16, 0.14);

#[derive(Component)]
pub struct DiscardButton;

pub fn setup_ui(mut commands: Commands, asset_server: Res<AssetServer>) {
    // 字体是 OFL 授权的 Noto Sans SC，打包在 assets/fonts 里（3D 里不排中文，
    // 只有界面文字用它）。
    let font: Handle<Font> = asset_server.load("fonts/NotoSansSC-Medium.ttf");

    commands.spawn((
        DiscardButton,
        Node {
            position_type: PositionType::Absolute,
            bottom: px(BUTTON_BOTTOM),
            left: percent(50.0),
            margin: UiRect::left(px(-BUTTON_W / 2.0)),
            width: px(BUTTON_W),
            height: px(BUTTON_H),
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            border_radius: BorderRadius::all(px(18)),
            display: Display::None,
            ..default()
        },
        BackgroundColor(BUTTON_COLOR),
        children![(
            Text::new("打出"),
            TextFont {
                font: font.into(),
                font_size: FontSize::Px(34.0),
                ..default()
            },
            TextColor(Color::srgb(1.0, 0.94, 0.80)),
        )],
    ));
}

/// 按钮在屏幕上的矩形（逻辑像素，原点左上）。
pub fn button_rect(window: &Window) -> Rect {
    let w = window.width();
    let h = window.height();
    let center_x = w / 2.0;
    Rect::from_corners(
        Vec2::new(center_x - BUTTON_W / 2.0, h - BUTTON_BOTTOM - BUTTON_H),
        Vec2::new(center_x + BUTTON_W / 2.0, h - BUTTON_BOTTOM),
    )
}

/// 光标是不是压在「打出」按钮上。压在按钮上时 3D 拾取要让位。
pub fn cursor_on_button(windows: &Query<&Window, With<PrimaryWindow>>) -> bool {
    let Ok(window) = windows.single() else {
        return false;
    };
    let Some(cursor) = window.cursor_position() else {
        return false;
    };
    button_rect(window).contains(cursor)
}

/// 选中一张牌时才显示按钮，并给悬停加一点反馈。
pub fn update_button(
    table: Res<Table>,
    windows: Query<&Window, With<PrimaryWindow>>,
    mut buttons: Query<(&mut Node, &mut BackgroundColor), With<DiscardButton>>,
) {
    let can_discard = table.selected.is_some()
        && matches!(
            table.game.pending,
            Some(majiang_core::engine::Pending::Turn { seat: 0, .. })
        );
    let hovering = cursor_on_button(&windows);

    for (mut node, mut bg) in &mut buttons {
        node.display = if can_discard {
            Display::Flex
        } else {
            Display::None
        };
        bg.0 = if hovering && can_discard {
            BUTTON_HOVER
        } else {
            BUTTON_COLOR
        };
    }
}
