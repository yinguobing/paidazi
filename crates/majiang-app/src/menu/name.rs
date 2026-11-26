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
    /// 组字期间已经漏进正文字段的那些字母（选字后要把它们抹掉）。
    pub typed_while_composing: String,
    /// 输入法正在组字（拼音已经敲了几个字母，还没选字）。
    ///
    /// 2026-11-26 用户："输入法明明是中文，按键英文直出，不出拼音候选面板" ——
    /// winit 即使开着 IME，也会把物理按键照常发过来。组字期间如果照单全收，
    /// 拼音字母就直出成英文了。所以：**有 preedit 就不收字符**，只等 Commit。
    pub preedit: String,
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
        self.preedit.clear();
        self.typed_while_composing.clear();
    }

    /// 确认：写盘 + 生效 + 把动作交回去。
    pub fn confirm(&mut self) {
        let name = crate::player::clean_name(&self.text);
        crate::player::set_name(&name);
        crate::settings::save_player_name(&name);
        self.active = false;
        self.replay = self.pending.take();
        self.text.clear();
        self.preedit.clear();
        self.typed_while_composing.clear();
    }

    /// 从设置页进来改名：不接菜单动作，确认后留在原地。
    pub fn begin_rename(&mut self) {
        self.active = true;
        self.text = crate::player::name().to_string();
        self.pending = None;
        self.replay = None;
        self.just_opened = true;
        self.preedit.clear();
    }

    /// 取消（Esc）：名字不变，动作丢掉。
    pub fn cancel(&mut self) {
        self.active = false;
        self.pending = None;
        self.text.clear();
        self.preedit.clear();
        self.typed_while_composing.clear();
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
    keys: Res<ButtonInput<KeyCode>>,
    mut keys_ev: MessageReader<KeyboardInput>,
    mut ime: MessageReader<Ime>,
    mut entry: ResMut<NameEntry>,
    mut clipboard: ResMut<bevy::clipboard::Clipboard>,
    mut dialog: ResMut<crate::name_dialog::NameDialog>,
) {
    if !entry.active {
        // 不在输入状态就把缓冲吃掉，别让它积到下一次
        keys_ev.clear();
        ime.clear();
        entry.preedit.clear();
        return;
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
        keys_ev.clear();
        return;
    }

    // Tab：把名字交给系统输入框（GTK，能出候选框）——这台机器上 IME 根本不到
    if keys.just_pressed(KeyCode::Tab) {
        dialog.open(&entry.text);
        return;
    }

    // 粘贴：中文输入法不一定好使，允许直接粘名字
    if keys.just_pressed(KeyCode::KeyV)
        && (keys.pressed(KeyCode::ControlLeft) || keys.pressed(KeyCode::ControlRight))
    {
        let mut read = clipboard.fetch_text();
        if let Some(Ok(pasted)) = read.poll_result() {
            for c in pasted.chars().filter(|c| !c.is_control()) {
                if entry.text.chars().count() < 8 {
                    entry.text.push(c);
                }
            }
        }
        return;
    }
    // 输入法事件：组字中（preedit）只显示，不落字；Commit 才是真选中的字
    for ev in ime.read() {
        match ev {
            Ime::Enabled { .. } => info!("输入法：系统说已启用"),
            Ime::Disabled { .. } => {
                info!("输入法：系统说已停用");
                entry.preedit.clear();
            }
            Ime::Preedit { value, .. } => {
                if crate::tuning::tuning().trace {
                    info!("[名字框] 输入法组字：{value}");
                }
                entry.preedit = value.clone()
            }
            Ime::Commit { value, .. } => {
                if crate::tuning::tuning().trace {
                    info!("[名字框] 输入法上屏：{value}");
                }
                // 组字期间漏进正文字段的拼音，在这里抹掉：不留"yin尹"这种残渣
                let leaked = entry.typed_while_composing.clone();
                if !leaked.is_empty() && entry.text.ends_with(&leaked) {
                    let keep = entry.text.len() - leaked.len();
                    entry.text.truncate(keep);
                }
                entry.typed_while_composing.clear();
                for c in value.chars() {
                    if entry.text.chars().count() < 8 && !c.is_control() {
                        entry.text.push(c);
                    }
                }
                entry.preedit.clear();
            }
        }
    }
    let composing = !entry.preedit.is_empty();
    for ev in keys_ev.read() {
        if !ev.state.is_pressed() {
            continue;
        }
        // 组字期间：回车/退格让给输入法（回车是选字，不是确认整段）；
        // 字母照收但记账，选字后由 Commit 抹掉（这样哪怕 IME 不工作，
        // 英文名字也照打——两条路都通）。
        if composing && matches!(ev.logical_key, Key::Enter | Key::Escape | Key::Backspace) {
            continue;
        }
        match &ev.logical_key {
            Key::Character(s) => {
                info!("键入：{s}");
                for c in s.chars() {
                    if entry.text.chars().count() < 8 && !c.is_control() {
                        entry.text.push(c);
                        if composing {
                            entry.typed_while_composing.push(c);
                        }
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

/// 输入框里那根竖线（会闪）。
#[derive(Component)]
pub struct NameEntryCaret;

/// 输入法总开关：**只有一个地方**决定窗口要不要开 IME。
///
/// 以前两个输入框各管各的：三步引导那个在"没开"时把 IME 关掉，而它关的是
/// `Window` 上的同一个开关 —— 于是设置页改名字时，输入法每帧被它关一次，
/// 中文全变成英文（用户 2026-11-26 实测）。
pub fn sync_ime(
    name: Res<NameEntry>,
    onboarding: Res<crate::onboard::Onboarding>,
    mut windows: Query<&mut Window, With<PrimaryWindow>>,
) {
    let want = name.active || onboarding.wants_ime();
    let Ok(mut w) = windows.single_mut() else {
        return;
    };
    if w.ime_enabled != want {
        w.ime_enabled = want;
        // 无条件打一行：输入法开关到底有没有翻过来，这是最关键的证据
        info!("输入法：{}", if want { "开" } else { "关" });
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
                BackgroundColor(Color::srgba(0.03, 0.03, 0.04, 0.78)),
                GlobalZIndex(40),
            ))
            .with_children(|root| {
                root.spawn((
                    Node {
                        flex_direction: FlexDirection::Column,
                        align_items: AlignItems::Center,
                        row_gap: Val::Px(16.0),
                        width: Val::Px(420.0),
                        padding: UiRect::axes(Val::Px(32.0), Val::Px(26.0)),
                        border: UiRect::all(Val::Px(2.0)),
                        ..default()
                    },
                    BackgroundColor(Color::srgba(0.11, 0.10, 0.09, 0.97)),
                    BorderColor::all(Color::srgb(0.72, 0.55, 0.28)),
                ))
                .with_children(|box_| {
                    box_.spawn((
                        Text::new("你叫什么？"),
                        TextFont {
                            font: font.clone(),
                            font_size: bevy::text::FontSize::Px(22.0),
                            ..default()
                        },
                        TextColor(Color::srgba(0.85, 0.78, 0.64, 0.9)),
                    ));
                    // 输入行：名字 + 光标。光标是**一根会闪的竖线**，不是下划线字符 ——
                    // 用户 2026-11-26："光标是个固定下划线，误以为名字带下划线。"
                    box_.spawn((
                        Node {
                            flex_direction: FlexDirection::Row,
                            align_items: AlignItems::Center,
                            column_gap: Val::Px(4.0),
                            min_height: Val::Px(52.0),
                            padding: UiRect::axes(Val::Px(14.0), Val::Px(8.0)),
                            border: UiRect::all(Val::Px(1.0)),
                            ..default()
                        },
                        BackgroundColor(Color::srgba(0.05, 0.05, 0.06, 0.95)),
                        BorderColor::all(Color::srgba(0.72, 0.55, 0.28, 0.55)),
                    ))
                    .with_children(|row| {
                        row.spawn((
                            NameEntryText,
                            Text::new(""),
                            TextFont {
                                font: font.clone(),
                                font_size: bevy::text::FontSize::Px(38.0),
                                ..default()
                            },
                            TextColor(Color::srgb(0.98, 0.95, 0.86)),
                        ));
                        row.spawn((
                            NameEntryCaret,
                            Node {
                                width: Val::Px(2.0),
                                height: Val::Px(38.0),
                                ..default()
                            },
                            BackgroundColor(Color::srgb(0.98, 0.90, 0.70)),
                        ));
                    });
                    box_.spawn((
                        Text::new("回车确认 · Tab 用系统输入法 · Ctrl+V 粘贴 · Esc 返回"),
                        TextFont {
                            font: font.clone(),
                            font_size: bevy::text::FontSize::Px(15.0),
                            ..default()
                        },
                        TextColor(Color::srgba(0.85, 0.80, 0.70, 0.65)),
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
        && t.0 != entry.text
    {
        t.0 = entry.text.clone();
    }
}

/// 光标闪烁：0.5 秒一亮一灭。输入框为空时也一直在那闪 —— 那才是"能打字"的样子。
pub fn blink(
    time: Res<Time>,
    entry: Res<NameEntry>,
    mut caret: Query<&mut Visibility, With<NameEntryCaret>>,
) {
    if !entry.active {
        return;
    }
    let on = ((time.elapsed_secs() * 2.0) as u32).is_multiple_of(2);
    for mut v in &mut caret {
        let want = if on {
            Visibility::Visible
        } else {
            Visibility::Hidden
        };
        if *v != want {
            *v = want;
        }
    }
}

/// 把输入法的候选框挪到输入框下面。
///
/// 不设 `Window::ime_position` 的话，候选框会钉在屏幕左上角（用户 2026-11-26 实测）。
/// 坐标是**客户区逻辑像素**，从窗口左上角算。
pub fn place_ime(
    entry: Res<NameEntry>,
    mut windows: Query<&mut Window, With<PrimaryWindow>>,
    field: Query<(&ComputedNode, &UiGlobalTransform), With<NameEntryText>>,
) {
    let Ok(mut w) = windows.single_mut() else {
        return;
    };
    if !entry.active {
        return;
    }
    let Ok((node, xf)) = field.single() else {
        return;
    };
    let scale = w.scale_factor();
    let center = xf.translation;
    let size = node.size();
    w.ime_position = Vec2::new(
        (center.x - size.x / 2.0) / scale,
        (center.y + size.y / 2.0) / scale + 6.0,
    );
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
