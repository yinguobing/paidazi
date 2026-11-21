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
const INK: Color = Color::srgba(0.035, 0.055, 0.050, 0.92);
const BRASS: Color = Color::srgba(0.690, 0.541, 0.275, 0.9);

#[derive(Component)]
struct PosterRoot;
#[derive(Component)]
struct PosterCard;
#[derive(Component)]
struct PosterModal;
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
        .add_systems(
            Update,
            (
                arm_poster, grab_frame, spawn_card, sync_modal, click, poll_save,
            ),
        );
}

/// 一局结束 → 等 1.2 秒（牌摊开、动画落定）→ 请求抓帧
fn arm_poster(table: Option<Res<Table>>, time: Res<Time>, mut timing: ResMut<PosterTiming>) {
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
    let Some(bytes) = ev.image.data.clone() else {
        return;
    };
    let (w, h) = (ev.image.width(), ev.image.height());
    let caption = match table.as_deref().and_then(|t| t.game.result.clone()) {
        Some(majiang_core::engine::RoundResult::Win(w)) => {
            let who = crate::play::SEAT_NAMES[w.seat];
            if w.self_draw {
                format!("{who} · 自摸 · {} 番", w.fan.len())
            } else {
                let from = w.from.map(|s| crate::play::SEAT_NAMES[s]).unwrap_or("点炮");
                format!("{who} · 点炮（{from}）· {} 番", w.fan.len())
            }
        }
        Some(majiang_core::engine::RoundResult::Draw) => "荒庄".to_string(),
        None => String::new(),
    };
    let table_png = share::compose(&bytes, w, h, &caption);
    let mut png = Vec::new();
    if table_png
        .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .is_err()
    {
        warn!("海报编码失败");
        timing.done_round = true;
        return;
    }
    let path = match share::save_png(&png) {
        Ok(p) => {
            info!("战绩海报：{}", p.display());
            Some(p)
        }
        Err(err) => {
            warn!("海报存不下：{err}");
            None
        }
    };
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
    poster.path = path;
    poster.enlarged = false;
    timing.done_round = true;
}

/// 有海报了就在右下角挂一张小卡片 + 一层放大弹层
fn spawn_card(
    mut commands: Commands,
    poster: Res<Poster>,
    existing: Query<(), With<PosterRoot>>,
    windows: Query<&Window, With<PrimaryWindow>>,
) {
    let Some(image) = &poster.image else {
        return;
    };
    if !existing.is_empty() {
        return;
    }
    let card_h = CARD_W * POSTER_H as f32 / POSTER_W as f32;
    let _ = &windows;

    commands
        .spawn(PosterRoot)
        .insert(PosterCard)
        .insert(Node {
            position_type: PositionType::Absolute,
            right: Val::Px(CARD_MARGIN),
            bottom: Val::Px(CARD_MARGIN),
            width: Val::Px(CARD_W),
            height: Val::Px(card_h),
            border: UiRect::all(Val::Px(2.0)),
            border_radius: BorderRadius::all(Val::Px(6.0)),
            justify_content: JustifyContent::Center,
            align_items: AlignItems::End,
            ..default()
        })
        .insert(BackgroundColor(INK))
        .insert(BorderColor::all(BRASS))
        .insert(ImageNode::new(image.clone()))
        .with_children(|parent| {
            parent.spawn((
                Text::new("战绩"),
                TextColor(Color::srgba(0.886, 0.760, 0.478, 0.95)),
                TextFont {
                    font_size: bevy::text::FontSize::Px(12.0),
                    ..default()
                },
                Node {
                    margin: UiRect::bottom(Val::Px(4.0)),
                    ..default()
                },
            ));
        });

    commands
        .spawn(PosterRoot)
        .insert(PosterModal)
        .insert(Node {
            position_type: PositionType::Absolute,
            width: Val::Percent(100.0),
            height: Val::Percent(100.0),
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            flex_direction: FlexDirection::Column,
            row_gap: Val::Px(16.0),
            ..default()
        })
        .insert(BackgroundColor(Color::srgba(0.02, 0.03, 0.03, 0.86)))
        .insert(Visibility::Hidden)
        .insert(GlobalZIndex(40))
        .with_children(|parent| {
            parent.spawn(ImageNode::new(image.clone())).insert(Node {
                height: Val::Percent(74.0),
                ..default()
            });
            parent
                .spawn(Node {
                    flex_direction: FlexDirection::Row,
                    column_gap: Val::Px(18.0),
                    ..default()
                })
                .with_children(|row| {
                    spawn_box(row, "保存到…", SaveBox);
                    spawn_box(row, "关掉", CloseBox);
                });
        });
}

/// 弹层里的一颗按钮（手算命中，不需要 Button 组件）
fn spawn_box<M: Component>(row: &mut ChildSpawnerCommands, text: &str, marker: M) {
    row.spawn(marker)
        .insert(Node {
            padding: UiRect::axes(Val::Px(26.0), Val::Px(12.0)),
            border: UiRect::all(Val::Px(1.0)),
            border_radius: BorderRadius::all(Val::Px(4.0)),
            ..default()
        })
        .insert(BackgroundColor(INK))
        .insert(BorderColor::all(BRASS))
        .with_children(|p| {
            p.spawn((
                Text::new(text.to_string()),
                TextColor(Color::srgba(0.95, 0.92, 0.86, 1.0)),
                TextFont {
                    font_size: bevy::text::FontSize::Px(22.0),
                    ..default()
                },
            ));
        });
}

fn sync_modal(poster: Res<Poster>, mut modal: Query<&mut Visibility, With<PosterModal>>) {
    let Some(mut vis) = modal.iter_mut().next() else {
        return;
    };
    let want = if poster.enlarged {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    };
    if *vis != want {
        *vis = want;
    }
}

/// 手算命中：左键按下 → 卡片 / 保存 / 关掉。
///
/// 矩形不自己推：问 bevy 要 `ComputedNode`（已经算好布局和缩放）。
fn click(
    mouse: Res<ButtonInput<MouseButton>>,
    windows: Query<&Window, With<PrimaryWindow>>,
    mut poster: ResMut<Poster>,
    mut job: ResMut<SaveJob>,
    card: Query<(&ComputedNode, &GlobalTransform), With<PosterCard>>,
    save: Query<(&ComputedNode, &GlobalTransform), With<SaveBox>>,
    close: Query<(&ComputedNode, &GlobalTransform), With<CloseBox>>,
) {
    if !mouse.just_pressed(MouseButton::Left) {
        return;
    }
    let Some(cursor) = windows.single().ok().and_then(|w| w.cursor_position()) else {
        return;
    };
    fn hit<T: Component>(
        q: &Query<(&ComputedNode, &GlobalTransform), With<T>>,
        cursor: Vec2,
    ) -> bool {
        q.iter().any(|(node, tf)| {
            let size = node.size() * node.inverse_scale_factor();
            let c = tf.translation().truncate();
            Rect::from_center_size(c, size).contains(cursor)
        })
    }
    if poster.enlarged {
        if hit(&save, cursor) {
            start_save(&poster, &mut job);
            return;
        }
        if hit(&close, cursor) {
            poster.enlarged = false;
            return;
        }
        poster.enlarged = false; // 点空白处也关，别让人以为卡住
        return;
    }
    if hit(&card, cursor) {
        poster.enlarged = true;
    }
}

fn start_save(poster: &Poster, job: &mut SaveJob) {
    if job.rx.is_some() {
        return;
    }
    let Some(src) = poster.path.clone() else {
        return;
    };
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(share::ask_save_as(&src));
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
