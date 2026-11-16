//! 加载界面：素材没到齐之前不开局。
//!
//! 为什么要有这一屏：开局那一秒要摆 136 张牌、贴 34 张牌面、亮出顶部信息条，
//! 这些走的是异步加载。不等它们就发牌，看到的是"牌面空着、文字没有、
//! 对着空桌子等一两秒"，而且发牌动画已经演完了 —— 等于白演一遍。
//!
//! 做法：桌子、灯、相机、台呢这些**同步**读到内存的东西照旧在 `Startup` 摆好
//! （那时就是一张空桌），牌局 `Table` 和 HUD 都扣在加载界面后面。素材到齐、
//! 再缓一小口气（第一帧要编译一堆着色器）之后再开局，发牌动画就是从头演到尾的。

use bevy::prelude::*;
use bevy::text::{FontSize, FontSource};

use crate::play::{self, SoundBank, VoiceBank};
use crate::scene::{FACE_FILES, TileAssets};
use crate::ui;

/// 素材等太久就先开局：宁可少几张贴图，也别让人对着加载界面干等
const WATCHDOG_SECS: f32 = 12.0;
/// 素材齐了再缓这一下，把第一帧的着色器编译让出去
const SETTLE_SECS: f32 = 0.35;

/// 素材齐了之后还按住加载界面多久。`MJ3D_LOAD_HOLD=4` 能把它按在屏幕上，
/// 好让截图验收看见这个界面本身（平时就是 `SETTLE_SECS`）。
fn settle_secs() -> f32 {
    std::env::var("MJ3D_LOAD_HOLD")
        .ok()
        .and_then(|v| v.trim().parse().ok())
        .unwrap_or(SETTLE_SECS)
}

/// 盖住整个窗口的加载层，素材齐了就整体删掉
#[derive(Component)]
pub struct LoadingScreen;

/// 加载层上的字
#[derive(Component, Clone, Copy, PartialEq, Eq)]
pub enum LoadingText {
    Title,
    Progress,
}

/// 进度条里那根绿条
#[derive(Component)]
pub struct LoadingBar;

/// 开局要等的东西。
///
/// 句柄在启动时就全部挂上：`AssetServer` 按路径去重，所以这里 load 出来的
/// 跟场景、牌面材质里那几次 load 是同一份，不会重复下载。
#[derive(Resource)]
pub struct BootAssets {
    /// 界面字体（10 MB，是最大的单件）
    font: Handle<Font>,
    /// 34 张牌面
    faces: Vec<Handle<Image>>,
    /// 落桌/摸牌/洗牌/胡牌四个音效
    sounds: SoundBank,
    /// 念牌音（`MJ3D_NO_VOICE` 时没有）
    voice: Option<VoiceBank>,
    /// 素材齐了的时刻，用来倒计时 `SETTLE_SECS`
    ready_at: Option<f32>,
    /// 已经开过局了
    started: bool,
}

impl BootAssets {
    pub fn load(server: &AssetServer) -> Self {
        Self {
            font: server.load(ui::FONT_PATH),
            faces: FACE_FILES
                .iter()
                .map(|file| server.load(format!("faces/png/{file}")))
                .collect(),
            sounds: SoundBank {
                tile: server.load("sfx/tile.ogg"),
                draw: server.load("sfx/draw.ogg"),
                shuffle: server.load("sfx/shuffle.ogg"),
                win: server.load("sfx/win.ogg"),
            },
            voice: if std::env::var("MJ3D_NO_VOICE").is_ok() {
                None
            } else {
                Some(VoiceBank::load(server))
            },
            ready_at: None,
            started: false,
        }
    }

    /// 落地了多少 / 一共多少。
    pub fn progress(&self, server: &AssetServer) -> (usize, usize) {
        let mut done = usize::from(server.is_loaded_with_dependencies(&self.font));
        let mut total = 1 + self.faces.len() + self.sounds.handles().len();
        done += self
            .faces
            .iter()
            .filter(|h| server.is_loaded_with_dependencies(*h))
            .count();
        done += self
            .sounds
            .handles()
            .iter()
            .filter(|h| server.is_loaded_with_dependencies(**h))
            .count();
        if let Some(voice) = &self.voice {
            let (d, t) = voice.progress(server);
            done += d;
            total += t;
        }
        (done, total)
    }

    fn font_ready(&self, server: &AssetServer) -> bool {
        server.is_loaded_with_dependencies(&self.font)
    }
}

/// 启动时挂上"要等哪些素材"+ 摆出加载界面。
pub fn setup_loading(mut commands: Commands, server: Res<AssetServer>) {
    let boot = BootAssets::load(&server);
    let (_, total) = boot.progress(&server);
    info!("开局前要等 {total} 件素材");
    commands.insert_resource(boot);
    // 加载界面本身只用**内嵌字体 + ASCII**：中文要等 Noto 到手才显示得出来，
    // 而 Noto 正是我们要等的东西之一（见 boot_gate 里的换字体）
    commands.spawn((
        LoadingScreen,
        GlobalZIndex(100),
        Node {
            position_type: PositionType::Absolute,
            left: px(0),
            top: px(0),
            width: percent(100),
            height: percent(100),
            flex_direction: FlexDirection::Column,
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            row_gap: px(24),
            ..default()
        },
        BackgroundColor(Color::srgb(0.035, 0.04, 0.045)),
        children![
            (
                LoadingText::Title,
                Text::new("MAHJONG 3D"),
                TextFont {
                    font_size: FontSize::Px(52.0),
                    ..default()
                },
                TextColor(Color::srgb(0.90, 0.86, 0.74)),
            ),
            (
                LoadingText::Progress,
                Text::new("loading"),
                TextFont {
                    font_size: FontSize::Px(22.0),
                    ..default()
                },
                TextColor(Color::srgb(0.56, 0.60, 0.62)),
            ),
            (
                Node {
                    width: px(360),
                    height: px(6),
                    ..default()
                },
                BackgroundColor(Color::srgb(0.11, 0.12, 0.13)),
                children![(
                    LoadingBar,
                    Node {
                        width: percent(0),
                        height: percent(100),
                        ..default()
                    },
                    BackgroundColor(Color::srgb(0.09, 0.40, 0.26)),
                )],
            ),
        ],
    ));
}

/// 每帧看一眼素材到齐没有；到齐就撤加载界面、开局。
#[allow(clippy::too_many_arguments)]
pub fn boot_gate(
    mut commands: Commands,
    time: Res<Time>,
    server: Res<AssetServer>,
    assets: Option<Res<TileAssets>>,
    mut boot: ResMut<BootAssets>,
    mut texts: Query<(&LoadingText, &mut Text, &mut TextFont)>,
    mut bars: Query<&mut Node, With<LoadingBar>>,
    screen: Query<Entity, With<LoadingScreen>>,
) {
    if boot.started {
        return;
    }
    let now = time.elapsed_secs();
    let (done, total) = boot.progress(&server);
    let pct = (done * 100).checked_div(total).unwrap_or(100);

    // 字体到了就把界面换成中文（内嵌字体只有 ASCII）
    let font_ok = boot.font_ready(&server);
    for (kind, mut text, mut font) in &mut texts {
        let want = match (kind, font_ok) {
            (LoadingText::Title, true) => "麻将 3D".to_string(),
            (LoadingText::Title, false) => "MAHJONG 3D".to_string(),
            (LoadingText::Progress, true) => format!("正在准备素材 {pct}%"),
            (LoadingText::Progress, false) => format!("loading {pct}%"),
        };
        if text.0 != want {
            text.0 = want;
        }
        // 字体没到就用 Bevy 内嵌的那套（只有 ASCII）：加载界面本身不能等字体
        let want_font: FontSource = if font_ok {
            boot.font.clone().into()
        } else {
            FontSource::default()
        };
        if font.font != want_font {
            font.font = want_font;
        }
    }
    if let Ok(mut bar) = bars.single_mut() {
        bar.width = percent(pct as f32);
    }

    if done < total {
        boot.ready_at = None;
        if now < WATCHDOG_SECS {
            return;
        }
        warn!("素材等太久了（{done}/{total}），先开局，缺的会边打边补");
    } else {
        // 齐了：再给第一帧一点时间编译着色器，不然发牌第一秒会一顿
        let at = *boot.ready_at.get_or_insert(now);
        if now - at < settle_secs() {
            return;
        }
    }

    let Some(assets) = assets else {
        return;
    };
    boot.started = true;
    info!("素材就绪（{done}/{total}），{now:.2} s 后开局");
    for entity in &screen {
        commands.entity(entity).despawn();
    }
    ui::spawn_ui(&mut commands, boot.font.clone());
    let bank = boot.sounds.clone();
    play::start_game(&mut commands, &assets, &server, bank, boot.voice.take());
}
