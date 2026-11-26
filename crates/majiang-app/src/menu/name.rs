//! 开局前问一句"你叫什么"。
//!
//! 用户 2026-11-26："玩家名字在游戏开始时输入。" 名字进提示词（三个人各按自己的
//! 关系称呼玩家），所以它得在**建牌局之前**就有。
//!
//! 做成菜单上的浮层而不是设置页里的一项：第一次打开游戏的人不会去翻设置。
//! 输入期间菜单的上下选择暂停（`menu_input` 看到 `active` 直接 return）。

use bevy::input::keyboard::{Key, KeyboardInput};
use bevy::prelude::*;
use bevy::text::FontSource;
use bevy::window::{Ime, PrimaryWindow};

use crate::boot::BootAssets;
use crate::menu::MenuAct;

/// 名字输入的状态。
#[derive(Resource, Default)]
pub struct NameEntry {
    /// 正在输入（菜单这会儿不接受上下选择）
    pub active: bool,
    /// 已经打进去的字
    pub text: String,
    /// 打完字要执行哪个菜单动作（`Start` / `NewGame`）
    pub pending: Option<MenuAct>,
    /// 输入完成，把动作交回给菜单（下一帧执行）
    pub replay: Option<MenuAct>,
    /// 刚打开的这一帧要把缓冲清掉：打开浮层那一下按的回车还在消息里，
    /// 不清就会"一打开就确认"。
    pub just_opened: bool,
}

impl NameEntry {
    /// 打开浮层，预填上次用的名字。
    pub fn begin(&mut self, act: MenuAct) {
        self.active = true;
        self.text = crate::player::name().to_string();
        self.pending = Some(act);
        self.replay = None;
        self.just_opened = true;
    }

    /// 确认：写盘 + 生效 + 把动作交回去。
    pub fn confirm(&mut self) {
        let name = crate::player::clean_name(&self.text);
        crate::player::set_name(&name);
        crate::settings::save_player_name(&name);
        self.active = false;
        self.replay = self.pending.take();
        self.text.clear();
    }

    /// 取消（Esc）：名字不变，动作丢掉。
    pub fn cancel(&mut self) {
        self.active = false;
        self.pending = None;
        self.text.clear();
    }
}

/// 浮层里的那行字（换字时只改它）。
#[derive(Component)]
pub struct NameEntryText;

/// 整个浮层的根（关掉时连它一起收）。
#[derive(Component)]
pub struct NameEntryUi;

/// 打字：字符 / 退格 / 回车 / Esc。
pub fn typing(
    mut keys: MessageReader<KeyboardInput>,
    mut ime: MessageReader<Ime>,
    mut entry: ResMut<NameEntry>,
    mut windows: Query<&mut Window, With<PrimaryWindow>>,
) {
    if !entry.active {
        // 不在输入状态就把缓冲吃掉，别让它积到下一次
        keys.clear();
        ime.clear();
        if let Ok(mut w) = windows.single_mut()
            && w.ime_enabled
        {
            w.ime_enabled = false;
        }
        return;
    }
    // 中文名字必须靠输入法：名字是给人打的，不是英文
    if let Ok(mut w) = windows.single_mut() {
        w.ime_enabled = true;
    }
    for ev in ime.read() {
        if let Ime::Commit { value, .. } = ev {
            for c in value.chars() {
                if entry.text.chars().count() < 8 && !c.is_control() {
                    entry.text.push(c);
                }
            }
        }
    }
    if entry.just_opened {
        entry.just_opened = false;
        keys.clear();
        return;
    }
    for ev in keys.read() {
        if !ev.state.is_pressed() {
            continue;
        }
        match &ev.logical_key {
            Key::Character(s) => {
                for c in s.chars() {
                    if entry.text.chars().count() < 8 && !c.is_control() {
                        entry.text.push(c);
                    }
                }
            }
            Key::Space => {
                if entry.text.chars().count() < 8 {
                    entry.text.push(' ');
                }
            }
            Key::Backspace => {
                entry.text.pop();
            }
            Key::Enter => {
                entry.confirm();
                return;
            }
            Key::Escape => {
                entry.cancel();
                return;
            }
            _ => {}
        }
    }
}

/// 画浮层：没开就不存在，开了就建一次，之后只改文字。
pub fn draw(
    mut commands: Commands,
    entry: Res<NameEntry>,
    boot: Option<Res<BootAssets>>,
    ui: Query<Entity, With<NameEntryUi>>,
    mut text: Query<&mut Text, With<NameEntryText>>,
) {
    let Some(boot) = boot else { return };
    let font: FontSource = boot.font().into();
    if entry.active && ui.is_empty() {
        commands
            .spawn((
                NameEntryUi,
                Node {
                    position_type: PositionType::Absolute,
                    width: Val::Percent(100.0),
                    height: Val::Percent(100.0),
                    align_items: AlignItems::Center,
                    justify_content: JustifyContent::Center,
                    ..default()
                },
                BackgroundColor(Color::srgba(0.03, 0.03, 0.04, 0.72)),
                GlobalZIndex(40),
            ))
            .with_children(|root| {
                root.spawn((
                    Node {
                        flex_direction: FlexDirection::Column,
                        align_items: AlignItems::Center,
                        row_gap: Val::Px(14.0),
                        padding: UiRect::all(Val::Px(28.0)),
                        ..default()
                    },
                    BackgroundColor(Color::srgba(0.10, 0.09, 0.08, 0.94)),
                ))
                .with_children(|box_| {
                    box_.spawn((
                        Text::new("你叫什么？"),
                        TextFont {
                            font: font.clone(),
                            font_size: bevy::text::FontSize::Px(30.0),
                            ..default()
                        },
                        TextColor(Color::srgb(0.92, 0.88, 0.78)),
                    ));
                    box_.spawn((
                        NameEntryText,
                        Text::new(""),
                        TextFont {
                            font: font.clone(),
                            font_size: bevy::text::FontSize::Px(40.0),
                            ..default()
                        },
                        TextColor(Color::srgb(0.98, 0.94, 0.84)),
                    ));
                    box_.spawn((
                        Text::new("回车确认 · Esc 返回棋盘"),
                        TextFont {
                            font: font.clone(),
                            font_size: bevy::text::FontSize::Px(16.0),
                            ..default()
                        },
                        TextColor(Color::srgba(0.85, 0.80, 0.70, 0.7)),
                    ));
                });
            });
    }
    if !entry.active && !ui.is_empty() {
        for e in &ui {
            commands.entity(e).despawn();
        }
        return;
    }
    if entry.active
        && let Ok(mut t) = text.single_mut()
    {
        let shown = if entry.text.is_empty() {
            "_".to_string()
        } else {
            format!("{}_", entry.text)
        };
        if t.0 != shown {
            t.0 = shown;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 确认：写进全局 + 记住 + 把菜单动作交回去。
    #[test]
    fn 确认后名字生效并交回动作() {
        use std::sync::Mutex;
        static LOCK: Mutex<()> = Mutex::new(());
        let _g = LOCK.lock().unwrap();
        let mut e = NameEntry::default();
        e.begin(MenuAct::NewGame);
        e.text = "  尹 国冰 ".to_string();
        e.confirm();
        assert_eq!(crate::player::name(), "尹国冰");
        assert_eq!(e.replay, Some(MenuAct::NewGame));
        assert!(!e.active);
    }

    /// 取消：名字一个字都不改。
    #[test]
    fn 取消不动名字() {
        let mut e = NameEntry::default();
        e.begin(MenuAct::Start);
        e.text = "张三".to_string();
        e.cancel();
        assert!(!e.active);
        assert_eq!(e.replay, None);
    }
}
