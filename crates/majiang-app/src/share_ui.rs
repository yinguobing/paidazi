//! 战绩海报的界面：一局结束自动生成 → 右下角弹小卡片 → 点击放大 → 另存为。
//!
//! 用户定的流程（2026-11-21）：不要实体按钮；打完自动出海报；点开能放大；
//! 能存到他自己指定的位置。
//!
//! 点击不走 bevy_ui 的 picking（这个工程一直用手算命中，见 `ui.rs` 开头）：
//! 卡片和两颗按钮的矩形在生成时就记下来，鼠标按下时比一下坐标。

use bevy::prelude::*;
use bevy::render::view::screenshot::{Screenshot, ScreenshotCaptured};
use bevy::ui::widget::ImageNode;
use bevy::window::PrimaryWindow;

use crate::play::Table;
use crate::share::{self, POSTER_H, POSTER_W, Poster, PosterTiming};

const CARD_W: f32 = 132.0;
const CARD_MARGIN: f32 = 28.0;
const BTN_W: f32 = 150.0;
const BTN_H: f32 = 50.0;
/// 卡片顶部那条"战绩"的高度
const CARD_LABEL_H: f32 = 24.0;
/// 放大层两颗按钮的文案（用户定的：两个字，不带省略号）
const SAVE_LABEL: &str = "保存";
const CLOSE_LABEL: &str = "关闭";

/// 卡片边框宽度（外面那圈金线）
const CARD_PAD: f32 = 2.0;
/// 卡片图片区高度（海报是 3:4，宽度 CARD_W）
fn card_img_h() -> f32 {
    CARD_W * POSTER_H as f32 / POSTER_W as f32
}
/// 卡片整体尺寸（含边框）
fn card_outer_w() -> f32 {
    CARD_W + CARD_PAD * 2.0
}
fn card_outer_h() -> f32 {
    card_img_h() + CARD_LABEL_H + CARD_PAD * 2.0
}
const INK: Color = Color::srgba(0.035, 0.055, 0.050, 0.92);
const BRASS: Color = Color::srgba(0.690, 0.541, 0.275, 0.9);

#[derive(Component)]
struct PosterRoot;
#[derive(Component)]
struct PosterCard;

/// 弹出动画：卡片从右下角外面滑进来（0.28 秒，先快后慢）
#[derive(Resource, Default)]
struct CardAnim {
    t: Option<f32>,
}

/// 放大层的淡入
#[derive(Resource, Default)]
struct ModalFade {
    t: Option<f32>,
}
#[derive(Component)]
struct PosterModal;
#[derive(Component)]
struct PosterImage;
#[derive(Component)]
struct SaveBox;
#[derive(Component)]
struct CloseBox;

/// zenity 另存为在后台线程跑，结果从这里回来（不冻 UI）
#[derive(Resource, Default)]
struct SaveJob {
    rx: Option<std::sync::Mutex<std::sync::mpsc::Receiver<Option<std::path::PathBuf>>>>,
}

pub fn plugin(app: &mut App) {
    app.init_resource::<Poster>()
        .init_resource::<PosterTiming>()
        .init_resource::<SaveJob>()
        .init_resource::<CardAnim>()
        .init_resource::<ModalFade>()
        .add_systems(
            Update,
            (
                arm_poster,
                grab_frame,
                spawn_card,
                animate_card,
                sync_modal,
                animate_modal,
                click,
                poll_save,
                demo_open,
                dismiss_on_next_round,
            ),
        );
}

/// 一局结束 → 等 1.2 秒（牌摊开、动画落定）→ 请求抓帧
fn arm_poster(table: Option<Res<Table>>, time: Res<Time>, mut timing: ResMut<PosterTiming>) {
    // 验收/截图用：`MJ3D_SHARE_FAKE=1` 不等这一局打完，开局就生成一张
    if std::env::var("MJ3D_SHARE_FAKE").is_ok() {
        if !timing.requested && !timing.done_round {
            timing.countdown = Some(0.0);
        }
        return;
    }
    let Some(table) = table else {
        return;
    };
    if table.game.phase != majiang_core::engine::Phase::Ended {
        if timing.done_round {
            *timing = PosterTiming::default();
        }
        return;
    }
    if timing.requested || timing.done_round {
        return;
    }
    let left = timing.countdown.unwrap_or(1.2) - time.delta_secs();
    timing.countdown = Some(left);
}

fn grab_frame(mut timing: ResMut<PosterTiming>, mut commands: Commands) {
    if timing.requested || timing.done_round {
        return;
    }
    if !matches!(timing.countdown, Some(v) if v <= 0.0) {
        return;
    }
    timing.requested = true;
    commands
        .spawn(Screenshot::primary_window())
        .observe(on_capture);
}

/// 抓到了：拼海报、落盘、做成纹理给 UI
fn on_capture(
    ev: On<ScreenshotCaptured>,
    table: Option<Res<Table>>,
    mut images: ResMut<Assets<Image>>,
    mut poster: ResMut<Poster>,
    mut timing: ResMut<PosterTiming>,
) {
    let Some(mut bytes) = ev.image.data.clone() else {
        return;
    };
    let (w, h) = (ev.image.width(), ev.image.height());
    // Windows 的交换链是 BGRA：Bevy 把帧原样给我们，当成 RGBA 解就会整张偏蓝
    // （用户报的"海报色调偏蓝"）。按纹理格式判断，别猜平台。
    let format = ev.image.texture_descriptor.format;
    let force_swap = std::env::var("MJ3D_POSTER_SWAP").is_ok_and(|v| v != "0");
    let bgra = force_swap
        || matches!(
            format,
            bevy::render::render_resource::TextureFormat::Bgra8Unorm
                | bevy::render::render_resource::TextureFormat::Bgra8UnormSrgb
        );
    if bgra {
        share::swap_red_blue(&mut bytes);
    }
    info!(
        "战绩截图：{w}x{h} · {format:?} · 通道顺序 {}",
        if bgra {
            "BGRA→RGBA（已换）"
        } else {
            "RGBA"
        }
    );
    // 战绩行以"你"为主语：这是你的海报，不是赢家的
    let caption = match table.as_deref().and_then(|t| t.game.result.clone()) {
        Some(majiang_core::engine::RoundResult::Win(w)) if w.seat == 0 => {
            let how = if w.self_draw { "自摸" } else { "胡了" };
            format!("你 · {how} · {} 番", w.fan.len())
        }
        Some(majiang_core::engine::RoundResult::Win(w)) => {
            let who = crate::play::SEAT_NAMES[w.seat];
            if w.from == Some(0) {
                format!("你点炮 · {who}胡 · {} 番", w.fan.len())
            } else {
                format!("{who} · 胡了 · {} 番", w.fan.len())
            }
        }
        Some(majiang_core::engine::RoundResult::Draw) => "荒庄 · 牌墙摸空".to_string(),
        None => String::new(),
    };
    let facts = honor_facts(table.as_deref());
    // 番种一行（只有你胡的时候才有意义）
    let fan_line = table
        .as_deref()
        .and_then(|t| match t.game.result.as_ref() {
            Some(majiang_core::engine::RoundResult::Win(w)) if w.seat == 0 => {
                Some(w.fan.iter().map(|f| f.name).collect::<Vec<_>>().join(" · "))
            }
            _ => None,
        })
        .unwrap_or_default();
    let honor = share::honor_for(&facts);
    info!(
        "本局称号：{}（{}）",
        honor.title,
        if honor.rare { "稀有" } else { "普通" }
    );
    let wind = crate::scene::circle_name(table.as_deref().map(|t| t.game.circle).unwrap_or(0));
    let round_no = table.as_deref().map(|t| t.series.round_no).unwrap_or(0);
    let seat = crate::play::SEAT_NAMES[0];
    let (fan_n, base, how) = match table.as_deref().and_then(|t| t.game.result.clone()) {
        Some(majiang_core::engine::RoundResult::Win(w)) => (
            w.fan.len().to_string(),
            w.base.to_string(),
            if w.self_draw { "自摸" } else { "点炮" }.to_string(),
        ),
        Some(majiang_core::engine::RoundResult::Draw) => ("—".into(), "—".into(), "荒庄".into()),
        None => ("—".into(), "—".into(), "—".into()),
    };
    let round_text = format!("{wind} 圈 · 第 {} 局", round_no + 1);
    let sheet = share::SheetText {
        round: &round_text,
        caption: &caption,
        fan_line: &fan_line,
        note: honor_note(&facts, &honor),
        stats: [
            ("番", fan_n),
            ("底分", base),
            ("座位", seat.chars().take(1).collect()),
            ("结果", how),
        ],
    };
    let table_png = share::compose(&bytes, w, h, &sheet, &honor);
    let mut png = Vec::new();
    if table_png
        .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .is_err()
    {
        warn!("海报编码失败");
        timing.done_round = true;
        return;
    }
    info!(
        "战绩海报已生成（{} KB，未落盘；点保存才写文件）",
        png.len() / 1024
    );
    let rgba = table_png.into_raw();
    let img = Image::new(
        bevy::render::render_resource::Extent3d {
            width: POSTER_W,
            height: POSTER_H,
            depth_or_array_layers: 1,
        },
        bevy::render::render_resource::TextureDimension::D2,
        rgba,
        bevy::render::render_resource::TextureFormat::Rgba8UnormSrgb,
        bevy::asset::RenderAssetUsages::default(),
    );
    poster.image = Some(images.add(img));
    poster.png = Some(png);
    poster.enlarged = false;
    timing.done_round = true;
}

/// 朱批小注：为什么是这个称号（竖排写在称号下面）
fn honor_note(f: &share::HonorFacts, h: &share::Honor) -> &'static str {
    match h.title {
        "杠上开花" => "杠后补牌",
        "海底捞月" => "摸到最后",
        "杠牌收割师" => "两杠在手",
        "三杠到底" => "三杠",
        "坐庄自摸" => "坐庄",
        "满堂彩" => "六番以上",
        "接了个炮" => "接炮胡",
        "杠完就放炮" => "杠后放炮",
        "热心肠" => "放铳",
        "开门荒庄" => "首局荒庄",
        "碰碰车" => "碰出来的",
        "缺门道友" => "缺一门牌",
        "说到做到" => "报听即胡",
        "自己摸的路" => "自摸",
        "青龙在手" => "青龙",
        "开门红" => "第一局胡",
        "送温暖慈善家" => {
            if f.you_dealt_in {
                "你点的炮"
            } else {
                "点炮"
            }
        }
        "差一张先生" => "报听未胡",
        "守到最后的人" => "荒庄",
        _ => "",
    }
}

/// 从牌桌上摘出判定称号要用的事实（只读，不改状态）
fn honor_facts(table: Option<&Table>) -> share::HonorFacts {
    let Some(table) = table else {
        return share::HonorFacts::default();
    };
    let game = &table.game;
    let me = &game.players[0];
    let mut f = share::HonorFacts {
        you_declared: me.declared,
        dealer: game.dealer == 0,
        your_pongs: game
            .log
            .iter()
            .filter(|e| {
                matches!(e.kind, majiang_core::engine::EventKind::Pong) && e.seat == Some(0)
            })
            .count() as u32,
        your_kongs: game
            .log
            .iter()
            .filter(|e| {
                matches!(e.kind, majiang_core::engine::EventKind::Kong) && e.seat == Some(0)
            })
            .count() as u32,
        wall_empty: game.wall.is_empty(),
        first_round: table.series.round_no == 0,
        ..Default::default()
    };
    match game.result.as_ref() {
        Some(majiang_core::engine::RoundResult::Win(w)) => {
            if w.seat == 0 {
                f.you_won = true;
                f.self_draw = w.self_draw;
                f.after_kong = w.after_kong;
                f.fan_count = w.fan.len() as u32;
                f.fan_names = w.fan.iter().map(|fan| fan.name).collect();
            } else {
                f.you_dealt_in = w.from == Some(0);
                f.dealt_in_ron = w.from == Some(0) && !w.self_draw;
            }
        }
        Some(majiang_core::engine::RoundResult::Draw) => f.draw = true,
        None => {}
    }
    f
}

/// 有海报了就在右下角挂一张小卡片 + 一层放大弹层
fn spawn_card(
    mut commands: Commands,
    poster: Res<Poster>,
    server: Res<AssetServer>,
    existing: Query<(), With<PosterRoot>>,
    windows: Query<&Window, With<PrimaryWindow>>,
) {
    let Some(image) = &poster.image else {
        return;
    };
    if !existing.is_empty() {
        return;
    }
    commands.insert_resource(CardAnim { t: Some(0.0) });
    // 放大层的图给死尺寸：百分比 + 宽高比在 flex 里会互相推，按钮就被挤出去了
    let (win_w, win_h) = windows
        .single()
        .map(|w| (w.width(), w.height()))
        .unwrap_or((1920.0, 1080.0));

    commands
        .spawn(PosterRoot)
        .insert(PosterCard)
        .insert(Node {
            position_type: PositionType::Absolute,
            right: Val::Px(-CARD_W - 8.0),
            bottom: Val::Px(CARD_MARGIN),
            width: Val::Px(card_outer_w()),
            height: Val::Px(card_outer_h()),
            border: UiRect::all(Val::Px(CARD_PAD)),
            border_radius: BorderRadius::all(Val::Px(6.0)),
            flex_direction: FlexDirection::Column,
            ..default()
        })
        .insert(BorderColor::all(BRASS))
        .with_children(|parent| {
            // 上面一行"战绩"
            parent.spawn((
                Node {
                    height: Val::Px(CARD_LABEL_H),
                    width: Val::Percent(100.0),
                    justify_content: JustifyContent::Center,
                    align_items: AlignItems::Center,
                    ..default()
                },
                BackgroundColor(INK),
                children![(
                    Text::new("战绩"),
                    TextColor(Color::srgba(0.886, 0.760, 0.478, 0.95)),
                    TextFont {
                        font: server.load("fonts/ZhuqueFangsong-Regular.ttf").into(),
                        font_size: bevy::text::FontSize::Px(12.0),
                        ..default()
                    },
                )],
            ));
            // 下面整张海报
            parent.spawn((
                Node {
                    width: Val::Percent(100.0),
                    height: Val::Px(card_img_h()),
                    ..default()
                },
                ImageNode::new(image.clone()).with_mode(bevy::ui::widget::NodeImageMode::Stretch),
            ));
        });

    let poster = poster_rect_for(win_w, win_h);
    let save = save_rect_for(win_w, win_h);
    let close = close_rect_for(win_w, win_h);
    commands
        .spawn(PosterRoot)
        .insert(PosterModal)
        .insert(Node {
            position_type: PositionType::Absolute,
            width: Val::Percent(100.0),
            height: Val::Percent(100.0),
            display: Display::None,
            ..default()
        })
        .insert(BackgroundColor(Color::srgba(0.02, 0.03, 0.03, 0.86)))
        .insert(GlobalZIndex(40))
        .with_children(|parent| {
            parent
                .spawn(
                    ImageNode::new(image.clone())
                        .with_mode(bevy::ui::widget::NodeImageMode::Stretch),
                )
                .insert(PosterImage)
                .insert(Node {
                    position_type: PositionType::Absolute,
                    left: Val::Px(poster.min.x),
                    top: Val::Px(poster.min.y),
                    width: Val::Px(poster.width()),
                    height: Val::Px(poster.height()),
                    ..default()
                });
            // 显式加载字体：默认字体没有中文字形，按钮会变成一排豆腐块
            let font: Handle<Font> = server.load("fonts/ZhuqueFangsong-Regular.ttf");
            spawn_button(parent, save, SAVE_LABEL, SaveBox, font.clone());
            spawn_button(parent, close, CLOSE_LABEL, CloseBox, font);
        });
}

/// 弹层里的一颗按钮（绝对定位；矩形和命中用同一个函数算）
fn spawn_button<M: Component>(
    parent: &mut ChildSpawnerCommands,
    rect: Rect,
    text: &str,
    marker: M,
    font: Handle<Font>,
) {
    parent
        .spawn(marker)
        .insert(Node {
            position_type: PositionType::Absolute,
            left: Val::Px(rect.min.x),
            top: Val::Px(rect.min.y),
            width: Val::Px(rect.width()),
            height: Val::Px(rect.height()),
            border: UiRect::all(Val::Px(1.0)),
            border_radius: BorderRadius::all(Val::Px(4.0)),
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            ..default()
        })
        .insert(BackgroundColor(INK))
        .insert(BorderColor::all(BRASS))
        .with_children(|p| {
            p.spawn((
                Text::new(text.to_string()),
                TextColor(Color::srgba(0.95, 0.92, 0.86, 1.0)),
                TextFont {
                    font: font.into(),
                    font_size: bevy::text::FontSize::Px(22.0),
                    ..default()
                },
            ));
        });
}

/// 卡片在第 `t` 秒时的右边距（从屏幕外 -140 推到 28）
fn card_right_at(t: f32) -> f32 {
    let dur = 0.28;
    let k = (t / dur).clamp(0.0, 1.0);
    let ease = 1.0 - (1.0 - k).powi(3);
    -CARD_W - 8.0 + (CARD_W + 8.0 + CARD_MARGIN) * ease
}

/// 卡片滑入：right 从屏幕外推到 28 px，同时淡入
fn animate_card(
    time: Res<Time>,
    mut anim: ResMut<CardAnim>,
    mut card: Query<&mut Node, With<PosterCard>>,
) {
    let Some(t) = anim.t.as_mut() else {
        return;
    };
    *t = (*t + time.delta_secs()).min(0.28);
    let right = card_right_at(*t);
    let k = (*t / 0.28).clamp(0.0, 1.0);
    for mut node in &mut card {
        node.right = Val::Px(right);
    }
    if k >= 1.0 {
        anim.t = None;
    }
}

/// 放大层：背景从透明淡到 0.86
fn animate_modal(
    time: Res<Time>,
    mut fade: ResMut<ModalFade>,
    poster: Res<Poster>,
    mut modal: Query<&mut BackgroundColor, With<PosterModal>>,
) {
    if poster.enlarged && fade.t.is_none() {
        fade.t = Some(0.0);
    }
    if !poster.enlarged {
        fade.t = None;
    }
    let Some(t) = fade.t.as_mut() else {
        return;
    };
    *t = (*t + time.delta_secs()).min(0.18);
    let k = (*t / 0.18).clamp(0.0, 1.0);
    for mut bg in &mut modal {
        let mut c = Color::srgba(0.02, 0.03, 0.03, 0.86);
        c.set_alpha(0.86 * k);
        bg.0 = c;
    }
}

fn sync_modal(poster: Res<Poster>, mut modal: Query<&mut Node, With<PosterModal>>) {
    let Some(mut node) = modal.iter_mut().next() else {
        return;
    };
    let want = if poster.enlarged {
        Display::Flex
    } else {
        Display::None
    };
    if node.display != want {
        node.display = want;
    }
}

/// 手算命中：左键按下 → 卡片 / 保存 / 关掉。
///
/// 矩形不自己推：问 bevy 要 `ComputedNode`（已经算好布局和缩放）。
fn click(
    mouse: Res<ButtonInput<MouseButton>>,
    windows: Query<&Window, With<PrimaryWindow>>,
    mut commands: Commands,
    roots: Query<Entity, With<PosterRoot>>,
    mut poster: ResMut<Poster>,
    mut job: ResMut<SaveJob>,
) {
    if !mouse.just_pressed(MouseButton::Left) {
        return;
    }
    let Some(cursor) = windows.single().ok().and_then(|w| w.cursor_position()) else {
        return;
    };
    // 命中矩形自己算：UI 的 `GlobalTransform` 在不同 bevy 版本/缩放下基准不一致，
    // 而卡片和按钮的位置都是我们自己排的，直接从窗口尺寸推最可靠。
    let hit = |r: Rect| r.contains(cursor);
    if poster.enlarged {
        if hit(save_rect(&windows)) {
            start_save(&poster, &mut job);
            return;
        }
        if hit(close_rect(&windows)) {
            dismiss(&mut commands, &mut poster, &roots);
            return;
        }
        poster.enlarged = false; // 点空白处只收弹层（卡片留着）
        return;
    }
    if hit(card_rect(&windows)) {
        poster.enlarged = true;
    }
}

/// 右下角卡片（跟 `spawn_card` 的位置一致）。纯函数，方便单测。
fn card_rect_for(w: f32, h: f32) -> Rect {
    Rect::new(
        w - CARD_MARGIN - card_outer_w(),
        h - CARD_MARGIN - card_outer_h(),
        w - CARD_MARGIN,
        h - CARD_MARGIN,
    )
}

fn card_rect(windows: &Query<&Window, With<PrimaryWindow>>) -> Rect {
    let (w, h) = windows
        .single()
        .map(|w| (w.width(), w.height()))
        .unwrap_or((1920.0, 1080.0));
    card_rect_for(w, h)
}

/// 放大层里那张海报的位置（绝对定位，布局和命中都用它）
fn poster_rect_for(w: f32, h: f32) -> Rect {
    let ph = h * 0.74;
    let pw = ph * POSTER_W as f32 / POSTER_H as f32;
    let left = (w - pw) / 2.0;
    let top = (h - ph) / 2.0 - 12.0;
    Rect::new(left, top, left + pw, top + ph)
}

/// 按钮行的顶边：海报下面隔 16 px
fn button_row_top(w: f32, h: f32) -> f32 {
    poster_rect_for(w, h).max.y + 16.0
}

fn save_rect(windows: &Query<&Window, With<PrimaryWindow>>) -> Rect {
    let (w, h) = windows
        .single()
        .map(|w| (w.width(), w.height()))
        .unwrap_or((1920.0, 1080.0));
    save_rect_for(w, h)
}

fn close_rect(windows: &Query<&Window, With<PrimaryWindow>>) -> Rect {
    let (w, h) = windows
        .single()
        .map(|w| (w.width(), w.height()))
        .unwrap_or((1920.0, 1080.0));
    close_rect_for(w, h)
}

fn save_rect_for(w: f32, h: f32) -> Rect {
    let y = button_row_top(w, h);
    let row = BTN_W * 2.0 + 18.0;
    let left = w / 2.0 - row / 2.0;
    Rect::new(left, y, left + BTN_W, y + BTN_H)
}

fn close_rect_for(w: f32, h: f32) -> Rect {
    let y = button_row_top(w, h);
    let row = BTN_W * 2.0 + 18.0;
    let left = w / 2.0 - row / 2.0 + BTN_W + 18.0;
    Rect::new(left, y, left + BTN_W, y + BTN_H)
}

/// 截图/验收用：`MJ3D_SHARE_OPEN=1` 时海报一出来就自动放大（等价于点了一下）
fn demo_open(mut poster: ResMut<Poster>, mut frames: Local<u32>) {
    if std::env::var("MJ3D_SHARE_OPEN").is_err() || poster.image.is_none() {
        return;
    }
    *frames += 1;
    if *frames == 40 {
        info!("（验收）自动打开放大层");
        poster.enlarged = true;
    }
}

/// 收掉卡片和弹层（关闭按钮、或进入下一局时调用）
fn dismiss(commands: &mut Commands, poster: &mut Poster, roots: &Query<Entity, With<PosterRoot>>) {
    for e in roots {
        commands.entity(e).despawn();
    }
    poster.image = None;
    poster.png = None;
    poster.enlarged = false;
}

/// 点「继续」进下一局 → 卡片自己消失（不然一直挂在转角，像没关干净的窗口）
fn dismiss_on_next_round(
    mut commands: Commands,
    table: Option<Res<Table>>,
    roots: Query<Entity, With<PosterRoot>>,
    mut poster: ResMut<Poster>,
    mut anim: ResMut<CardAnim>,
    mut fade: ResMut<ModalFade>,
) {
    let Some(table) = table else {
        return;
    };
    if poster.image.is_none() || table.game.phase == majiang_core::engine::Phase::Ended {
        return;
    }
    dismiss(&mut commands, &mut poster, &roots);
    *anim = CardAnim::default();
    *fade = ModalFade::default();
}

fn start_save(poster: &Poster, job: &mut SaveJob) {
    if job.rx.is_some() {
        return;
    }
    let Some(bytes) = poster.png.clone() else {
        return;
    };
    let (tx, rx) = std::sync::mpsc::channel();
    // 在后台线程里弹 zenity（阻塞式），选好路径直接把字节写过去；
    // 不预写临时文件——用户取消了就不该在磁盘上留东西
    std::thread::spawn(move || {
        let default = share::default_save_path();
        let Some(target) = share::ask_save_path(&default) else {
            let _ = tx.send(None);
            return;
        };
        match std::fs::write(&target, &bytes) {
            Ok(()) => {
                let _ = tx.send(Some(target));
            }
            Err(err) => {
                bevy::log::warn!("海报写盘失败：{err}");
                let _ = tx.send(None);
            }
        }
    });
    job.rx = Some(std::sync::Mutex::new(rx));
}

fn poll_save(
    mut job: ResMut<SaveJob>,
    mut poster: ResMut<Poster>,
    mut table: Option<ResMut<Table>>,
) {
    let Some(rx) = &job.rx else {
        return;
    };
    let Ok(guard) = rx.lock() else {
        return;
    };
    let Ok(res) = guard.try_recv() else {
        return;
    };
    drop(guard);
    job.rx = None;
    if let Some(path) = res {
        info!("海报另存为：{}", path.display());
        if let Some(table) = table.as_mut() {
            table.toast = Some((format!("已保存到 {}", path.display()), 4.0));
        }
        poster.enlarged = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 卡片贴右下角() {
        let r = card_rect_for(1920.0, 1080.0);
        assert!((r.max.x - (1920.0 - CARD_MARGIN)).abs() < 0.01);
        assert!((r.max.y - (1080.0 - CARD_MARGIN)).abs() < 0.01);
        assert!((r.width() - card_outer_w()).abs() < 0.01);
        assert!((r.height() - card_outer_h()).abs() < 0.01);
    }

    #[test]
    fn 两颗按钮在图片下方且不重叠() {
        let (w, h) = (1920.0, 1080.0);
        let save = save_rect_for(w, h);
        let close = close_rect_for(w, h);
        let poster_bottom = h / 2.0 + h * 0.74 / 2.0;
        assert!(save.min.y > poster_bottom, "按钮要落在图下面");
        assert!(save.max.x <= close.min.x, "两颗按钮不能叠");
        assert!((save.width() - BTN_W).abs() < 0.01);
        // 整行居中
        let mid = (save.min.x + close.max.x) / 2.0;
        assert!((mid - w / 2.0).abs() < 0.01, "整行要水平居中");
    }

    #[test]
    fn 按钮文案就是两个字() {
        assert_eq!(SAVE_LABEL, "保存");
        assert_eq!(CLOSE_LABEL, "关闭");
    }

    #[test]
    fn 卡片从屏幕外滑进来() {
        assert!(card_right_at(0.0) < -CARD_W, "起点要在屏幕外");
        // 不能一次跳到底：中间要落在中间值上
        let mid = card_right_at(0.14);
        assert!(
            mid > -CARD_W && mid < CARD_MARGIN,
            "中间帧应该在途中：{mid}"
        );
        assert!((card_right_at(0.28) - CARD_MARGIN).abs() < 0.01, "终点贴边");
        assert!((card_right_at(1.0) - CARD_MARGIN).abs() < 0.01, "之后不动");
    }

    #[test]
    fn 卡片和按钮的命中区域不同() {
        let card = card_rect_for(1920.0, 1080.0);
        let save = save_rect_for(1920.0, 1080.0);
        assert!(!card.intersect(save).width().gt(&0.0) || card.intersect(save).is_empty());
    }
}
