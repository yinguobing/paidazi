//! 三步引导：名字 → DeepSeek key → 阿里百炼 key。
//!
//! 用户 2026-11-26："我们需要一个三步教程卡在加载完成后，游戏主菜单开始前，
//! 引导用户填入自己的姓名，DeepSeek API key 和阿里百炼的 Key。"
//!
//! 为什么要有它：之前 key 只能"自己往 `~/.config/majiang-3d/` 放两个文件" ——
//! 对把游戏装给朋友的人来说，等于没有。名字也一样，得先知道叫他什么，
//! 三个人设才知道怎么称呼他。
//!
//! 规矩：
//! - 每一步都能跳过（key 那两步跳过就是"这局不联网"），**不能卡住玩家**；
//! - 字符靠 IME（中文名）和 Ctrl+V（key 太长，没人手打）；
//! - 做完在 `settings.conf` 记一行 `onboarded=1`，以后不再弹。

use bevy::clipboard::Clipboard;
use bevy::input::keyboard::{Key, KeyboardInput};
use bevy::prelude::*;
use bevy::text::FontSource;
use bevy::window::{Ime, PrimaryWindow};

use crate::boot::BootAssets;

/// 三步的内容。改文案只动这里。
const STEPS: [Step; 3] = [
    Step {
        title: "① 你叫什么",
        body: "牌桌上三个人得知道怎么称呼你：老炮直呼其名，苏苏叫你「某哥」，陈老师叫你「小某」。\n留空就用默认名字。",
        hint: "回车 下一步 · Tab 用系统输入法 · 留空用默认",
        field: Field::Name,
    },
    Step {
        title: "② DeepSeek 的 Key",
        body: "写台词用。去 platform.deepseek.com 注册，在「API keys」里建一个，复制过来。\n没有也能玩，只是桌上没人说话。",
        hint: "Ctrl+V 粘贴 · 回车 下一步 · Ctrl+S 跳过",
        field: Field::DeepSeek,
    },
    Step {
        title: "③ 阿里百炼的 Key",
        body: "把台词念出来用。去 bailian.console.aliyun.com 开通「模型服务」，在右上角「API-KEY」里复制。\n没有也能玩，只是没有声音。",
        hint: "Ctrl+V 粘贴 · 回车 完成 · Ctrl+S 跳过",
        field: Field::Bailian,
    },
];

/// 进主菜单那一刻调用：没做过引导就弹出来。
pub fn maybe_begin(mut entry: ResMut<Onboarding>) {
    if entry.active || crate::settings::onboarded() {
        return;
    }
    info!("三步引导：弹出来（名字 → DeepSeek key → 百炼 key）");
    entry.begin();
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Field {
    Name,
    DeepSeek,
    Bailian,
}

struct Step {
    title: &'static str,
    body: &'static str,
    hint: &'static str,
    field: Field,
}

/// 引导的状态。
#[derive(Resource, Default)]
pub struct Onboarding {
    pub active: bool,
    pub step: usize,
    pub name: String,
    pub deepseek: String,
    pub bailian: String,
    /// 刚打开那一帧要清输入缓冲（否则打开用的那个回车会直接"下一步"）
    just_opened: bool,
    /// 画面上正在显示哪一步（变了就重画）
    drawn: Option<(usize, bool)>,
    /// 上一帧是不是空名字 —— 用来提示"留空会用默认名"
    pub notice: String,
    /// 输入法组字中的拼音（显示用）
    pub preedit: String,
    /// 组字期间已经漏进正文的字母（选字后抹掉）
    pub typed_while_composing: String,
}

impl Onboarding {
    /// 打开引导（进入菜单时，如果还没做过）。
    pub fn begin(&mut self) {
        self.active = true;
        self.step = 0;
        self.name = crate::settings::player_name().unwrap_or_default();
        self.deepseek.clear();
        self.bailian.clear();
        self.just_opened = true;
        self.notice.clear();
        self.preedit.clear();
    }

    /// 这一步要不要中文输入法：只有名字那一步要（key 是粘贴进来的）。
    pub fn wants_ime(&self) -> bool {
        self.active && matches!(STEPS[self.step.min(2)].field, Field::Name)
    }

    fn field_mut(&mut self) -> &mut String {
        match STEPS[self.step.min(2)].field {
            Field::Name => &mut self.name,
            Field::DeepSeek => &mut self.deepseek,
            Field::Bailian => &mut self.bailian,
        }
    }

    /// 能不能进下一步（key 那两步随便，名字也不强制 —— 留空用默认）。
    fn advance(&mut self) {
        if self.step + 1 < STEPS.len() {
            self.step += 1;
            self.just_opened = true; // 换步时清一次缓冲
            self.notice.clear();
            self.preedit.clear();
        } else {
            self.finish();
        }
    }

    fn back(&mut self) {
        if self.step > 0 {
            self.step -= 1;
            self.just_opened = true;
            self.notice.clear();
        } else {
            // 第一步按 Esc = 整个跳过：也记一笔，别每次启动都弹（用户点过一次
            // "以后再说"就该算数）。名字不回填，菜单开局时还会问。
            crate::settings::mark_onboarded();
            info!("三步引导：跳过（以后不再弹）");
            self.active = false;
        }
    }

    /// 收尾：名字生效、key 落盘、记住"做完了"。
    fn finish(&mut self) {
        if !self.name.trim().is_empty() {
            let name = crate::player::clean_name(&self.name);
            crate::player::set_name(&name);
            crate::settings::save_player_name(&name);
        }
        if !self.deepseek.trim().is_empty() {
            crate::settings::save_key("deepseek.key", &self.deepseek);
        }
        if !self.bailian.trim().is_empty() {
            crate::settings::save_key("dashscope.key", &self.bailian);
        }
        crate::settings::mark_onboarded();
        info!(
            "引导完成：名字 {}，DeepSeek {}，阿里百炼 {}",
            if self.name.trim().is_empty() {
                "（默认）"
            } else {
                self.name.trim()
            },
            if self.deepseek.trim().is_empty() {
                "未填"
            } else {
                "已存"
            },
            if self.bailian.trim().is_empty() {
                "未填"
            } else {
                "已存"
            },
        );
        self.active = false;
    }

    /// 跳过当前这一步。
    fn skip_step(&mut self) {
        match STEPS[self.step.min(2)].field {
            Field::Name => self.name = crate::player::DEFAULT_NAME.to_string(),
            Field::DeepSeek => self.deepseek.clear(),
            Field::Bailian => self.bailian.clear(),
        }
        self.advance();
    }
}

/// 卡片根节点（重画时整棵收掉）。
#[derive(Component)]
pub struct Card;

/// 卡片里那行可变文字：`(kind, 步骤)`，kind 见下面的常量。
#[derive(Component)]
pub struct Slots(u8);

const SLOT_TITLE: u8 = 0;
const SLOT_BODY: u8 = 1;
const SLOT_FIELD: u8 = 2;
const SLOT_HINT: u8 = 3;
const SLOT_NOTICE: u8 = 4;

/// 输入：字符 / IME / 粘贴 / 回车 / Esc。
pub fn typing(
    keys: Res<ButtonInput<KeyCode>>,
    mut text_ev: MessageReader<KeyboardInput>,
    mut ime: MessageReader<Ime>,
    mut entry: ResMut<Onboarding>,
    mut clipboard: ResMut<Clipboard>,
    mut dialog: ResMut<crate::name_dialog::NameDialog>,
) {
    if !entry.active {
        text_ev.clear();
        ime.clear();
        return;
    }
    if entry.just_opened {
        entry.just_opened = false;
        text_ev.clear();
        ime.clear();
        return;
    }

    // Tab：借系统输入框填名字（这台机器上 winit 拿不到 IME 事件）
    if entry.wants_ime() && keys.just_pressed(KeyCode::Tab) {
        dialog.open(&entry.name);
        return;
    }

    // 粘贴：key 有 40 多个字符，没人会手打
    if keys.just_pressed(KeyCode::KeyV)
        && (keys.pressed(KeyCode::ControlLeft) || keys.pressed(KeyCode::ControlRight))
    {
        let mut read = clipboard.fetch_text();
        if let Some(Ok(pasted)) = read.poll_result() {
            let clean: String = pasted
                .trim()
                .chars()
                .filter(|c| !c.is_whitespace())
                .collect();
            if !clean.is_empty() {
                let field = entry.field_mut();
                field.clear();
                field.push_str(&clean);
                entry.notice = "已从剪贴板粘贴".to_string();
            }
        }
        return;
    }

    for ev in ime.read() {
        match ev {
            Ime::Enabled { .. } => info!("[引导] 输入法：系统说已启用"),
            Ime::Disabled { .. } => {
                info!("[引导] 输入法：系统说已停用");
                entry.preedit.clear();
            }
            Ime::Preedit { value, .. } => {
                if crate::tuning::tuning().trace {
                    info!("[引导] 输入法组字：{value}");
                }
                entry.preedit = value.clone()
            }
            Ime::Commit { value, .. } => {
                if crate::tuning::tuning().trace {
                    info!("[引导] 输入法上屏：{value}");
                }
                // 先把组字期间漏进正文的拼音抹掉
                let leaked = entry.typed_while_composing.clone();
                if !leaked.is_empty() {
                    let field = entry.field_mut();
                    if field.ends_with(&leaked) {
                        let keep = field.len() - leaked.len();
                        field.truncate(keep);
                    }
                }
                entry.typed_while_composing.clear();
                let field = entry.field_mut();
                for c in value.chars() {
                    if field.chars().count() < 64 && !c.is_control() {
                        field.push(c);
                    }
                }
                entry.preedit.clear();
            }
        }
    }

    let composing = !entry.preedit.is_empty();
    for ev in text_ev.read() {
        if !ev.state.is_pressed() {
            continue;
        }
        // 组字期间：回车/退格让给输入法；字母照收但记账（Commit 时抹掉）
        if composing && matches!(ev.logical_key, Key::Enter | Key::Escape | Key::Backspace) {
            continue;
        }
        match &ev.logical_key {
            Key::Character(s) => {
                for c in s.chars() {
                    let field = entry.field_mut();
                    if field.chars().count() < 64 && !c.is_control() {
                        field.push(c);
                        if composing {
                            entry.typed_while_composing.push(c);
                        }
                    }
                }
            }
            Key::Space if matches!(STEPS[entry.step.min(2)].field, Field::Name) => {
                let field = entry.field_mut();
                if field.chars().count() < 8 {
                    field.push(' ');
                }
            }
            Key::Backspace => {
                entry.field_mut().pop();
            }
            Key::Enter => {
                entry.advance();
                return;
            }
            Key::Escape => {
                entry.back();
                return;
            }
            _ => {}
        }
    }

    if keys.just_pressed(KeyCode::KeyS)
        && (keys.pressed(KeyCode::ControlLeft) || keys.pressed(KeyCode::ControlRight))
    {
        entry.skip_step();
    }
}

/// 画卡片：步骤变了就重画整张，否则只改那行字。
pub fn draw(
    mut commands: Commands,
    mut entry: ResMut<Onboarding>,
    boot: Option<Res<BootAssets>>,
    cards: Query<Entity, With<Card>>,
    mut slots: Query<(&Slots, &mut Text)>,
) {
    let Some(boot) = boot else { return };
    if !entry.active {
        if !cards.is_empty() {
            for e in &cards {
                commands.entity(e).despawn();
            }
            entry.drawn = None;
        }
        return;
    }
    let key = (entry.step, true);
    if entry.drawn != Some(key) {
        for e in &cards {
            commands.entity(e).despawn();
        }
        spawn_card(&mut commands, &boot, entry.step);
        entry.drawn = Some(key);
    }
    // 更新可变行
    let field = match STEPS[entry.step.min(2)].field {
        Field::Name => match entry.preedit.as_str() {
            "" => entry.name.clone(),
            p => format!("{}{}", entry.name, p),
        },
        Field::DeepSeek => entry.deepseek.clone(),
        Field::Bailian => entry.bailian.clone(),
    };
    let shown = if field.is_empty() {
        String::new()
    } else {
        field
    };
    for (slot, mut text) in &mut slots {
        let want = match slot.0 {
            SLOT_FIELD => shown.clone(),
            SLOT_NOTICE => entry.notice.clone(),
            _ => continue,
        };
        if text.0 != want {
            text.0 = want;
        }
    }
}

/// 光标闪烁（跟名字输入框一样的那根竖线）。
#[derive(Component)]
pub struct Caret;

pub fn blink(
    time: Res<Time>,
    entry: Res<Onboarding>,
    mut caret: Query<&mut Visibility, With<Caret>>,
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

/// 把输入法的候选框摆到输入行下面（跟名字输入框同一个毛病：不设就钉在左上角）。
pub fn place_ime(
    entry: Res<Onboarding>,
    mut windows: Query<&mut Window, With<PrimaryWindow>>,
    field: Query<(&ComputedNode, &UiGlobalTransform), With<Slots>>,
) {
    let Ok(mut w) = windows.single_mut() else {
        return;
    };
    if !entry.active {
        return;
    }
    let Some((node, xf)) = field.iter().find(|(_, _)| true) else {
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

fn spawn_card(commands: &mut Commands, boot: &BootAssets, step: usize) {
    let font: FontSource = boot.font().into();
    let step = step.min(STEPS.len() - 1);
    let s = &STEPS[step];
    commands
        .spawn((
            Card,
            Node {
                position_type: PositionType::Absolute,
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                align_items: AlignItems::Center,
                justify_content: JustifyContent::Center,
                ..default()
            },
            BackgroundColor(Color::srgba(0.02, 0.02, 0.03, 0.86)),
            GlobalZIndex(60),
        ))
        .with_children(|root| {
            root.spawn((
                Node {
                    flex_direction: FlexDirection::Column,
                    row_gap: Val::Px(18.0),
                    width: Val::Px(620.0),
                    padding: UiRect::axes(Val::Px(36.0), Val::Px(30.0)),
                    border: UiRect::all(Val::Px(2.0)),
                    ..default()
                },
                BackgroundColor(Color::srgba(0.10, 0.09, 0.08, 0.98)),
                BorderColor::all(Color::srgb(0.72, 0.55, 0.28)),
            ))
            .with_children(|card| {
                card.spawn((
                    Slots(SLOT_TITLE),
                    Text::new(s.title),
                    TextFont {
                        font: font.clone(),
                        font_size: bevy::text::FontSize::Px(30.0),
                        ..default()
                    },
                    TextColor(Color::srgb(0.96, 0.90, 0.76)),
                ));
                card.spawn((
                    Slots(SLOT_BODY),
                    Text::new(s.body),
                    TextFont {
                        font: font.clone(),
                        font_size: bevy::text::FontSize::Px(17.0),
                        ..default()
                    },
                    TextColor(Color::srgba(0.86, 0.82, 0.74, 0.85)),
                ));
                // 输入行
                card.spawn((
                    Node {
                        flex_direction: FlexDirection::Row,
                        align_items: AlignItems::Center,
                        column_gap: Val::Px(4.0),
                        min_height: Val::Px(54.0),
                        padding: UiRect::axes(Val::Px(14.0), Val::Px(10.0)),
                        border: UiRect::all(Val::Px(1.0)),
                        ..default()
                    },
                    BackgroundColor(Color::srgba(0.05, 0.05, 0.06, 0.95)),
                    BorderColor::all(Color::srgba(0.72, 0.55, 0.28, 0.55)),
                ))
                .with_children(|row| {
                    row.spawn((
                        Slots(SLOT_FIELD),
                        Text::new(""),
                        TextFont {
                            font: font.clone(),
                            font_size: bevy::text::FontSize::Px(26.0),
                            ..default()
                        },
                        TextColor(Color::srgb(0.98, 0.95, 0.86)),
                    ));
                    row.spawn((
                        Caret,
                        Node {
                            width: Val::Px(2.0),
                            height: Val::Px(28.0),
                            ..default()
                        },
                        BackgroundColor(Color::srgb(0.98, 0.90, 0.70)),
                    ));
                });
                card.spawn((
                    Slots(SLOT_NOTICE),
                    Text::new(""),
                    TextFont {
                        font: font.clone(),
                        font_size: bevy::text::FontSize::Px(15.0),
                        ..default()
                    },
                    TextColor(Color::srgb(0.72, 0.82, 0.62)),
                ));
                card.spawn((
                    Slots(SLOT_HINT),
                    Text::new(format!("{}   ·   {} / {}", s.hint, step + 1, STEPS.len())),
                    TextFont {
                        font,
                        font_size: bevy::text::FontSize::Px(15.0),
                        ..default()
                    },
                    TextColor(Color::srgba(0.80, 0.76, 0.68, 0.6)),
                ));
            });
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 三步：名字 → DeepSeek → 百炼，走完就收工。
    ///
    /// 只测状态机，不碰 UI 和磁盘（`finish` 会写配置，测试里换个目录跑）。
    #[test]
    fn 三步走完就关() {
        let dir = std::env::temp_dir().join(format!("mj3d-onboard-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        // SAFETY: 这个测试自己一个人改环境变量，跑完还原；同二进制里的别的测试
        // 不读 `settings::path()`（都走显式路径），所以不会互相踩。
        let old = std::env::var("XDG_CONFIG_HOME").ok();
        unsafe { std::env::set_var("XDG_CONFIG_HOME", &dir) };

        let mut o = Onboarding::default();
        o.begin();
        assert!(o.active);
        assert_eq!(o.step, 0);
        o.name = "李四".into();
        o.advance();
        assert_eq!(o.step, 1, "名字 → DeepSeek");
        o.deepseek = "sk-test-test-test-test-test".into();
        o.advance();
        assert_eq!(o.step, 2, "DeepSeek → 百炼");
        o.bailian = "sk-另一把钥匙另一把钥匙另一把".into();
        o.advance();
        assert!(!o.active, "第三步回车 = 完成");
        assert!(crate::settings::onboarded(), "做完要记一笔");
        // 两把 key 要落盘（内容原样、结尾一个换行）
        let deepseek = dir.join("majiang-3d/deepseek.key");
        let bailian = dir.join("majiang-3d/dashscope.key");
        assert_eq!(
            std::fs::read_to_string(&deepseek).unwrap().trim(),
            "sk-test-test-test-test-test"
        );
        assert_eq!(
            std::fs::read_to_string(&bailian).unwrap().trim(),
            "sk-另一把钥匙另一把钥匙另一把"
        );
        // 名字也生效了
        assert_eq!(crate::player::name(), "李四");
        // SAFETY: 还原环境变量，别污染后面的测试
        unsafe {
            match old {
                Some(v) => std::env::set_var("XDG_CONFIG_HOME", v),
                None => std::env::remove_var("XDG_CONFIG_HOME"),
            }
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// 跳过 key 不影响名字；跳过名字用默认名。
    #[test]
    fn 每一步都能跳过() {
        let mut o = Onboarding::default();
        o.begin();
        o.skip_step(); // 跳过名字
        assert_eq!(o.step, 1);
        assert_eq!(o.name, crate::player::DEFAULT_NAME);
        o.skip_step(); // 跳过 DeepSeek
        o.skip_step(); // 跳过百炼 → 完成
        assert!(!o.active);
    }
}
