//! 加载界面：素材没到齐之前不开局。
//!
//! 为什么要有这一屏：开局那一秒要摆 136 张牌、贴 34 张牌面、亮出顶部信息条，
//! 这些走的是异步加载。不等它们就发牌，看到的是"牌面空着、文字没有、
//! 对着空桌子等一两秒"，而且发牌动画已经演完了 —— 等于白演一遍。
//!
//! 做法：桌子、灯、相机、台呢这些**同步**读到内存的东西照旧在 `Startup` 摆好
//! （那时就是一张空桌），牌局 `Table` 和 HUD 都扣在加载界面后面。素材到齐、
//! 再缓一小口气（第一帧要编译一堆着色器）之后再开局，发牌动画就是从头演到尾的。

use bevy::asset::RenderAssetUsages;
use bevy::camera::RenderTarget;
use bevy::image::Image;
use bevy::prelude::*;
use bevy::render::gpu_readback::{ReadbackComplete, ReadbackOnce};
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat, TextureUsages};
use bevy::text::{FontSize, FontSource};

use crate::audio::{SoundBank, VoiceBank};
use crate::play;
use crate::scene::{FACE_FILES, TileAssets};
use crate::ui;

/// 素材等太久就先开局：宁可少几张贴图，也别让人对着加载界面干等
const WATCHDOG_SECS: f32 = 12.0;
/// 3D 一直画不出来时的兜底：再等下去也没意义，先开局
const WARM_MAX_SECS: f32 = 6.0;
/// 探针看见画面之后再缓这一下：渲染资源是按帧一批批上传的，
/// 刚看见桌子的时候可能还有几张贴图没上完
const READY_GRACE: f32 = 0.4;
/// 探针每几帧问一次
const PROBE_EVERY: u32 = 4;
/// 探针那张图多大（只要"有没有画出东西"，不需要清晰）
const PROBE_SIZE: u32 = 16;
/// 素材齐了再缓这一下，把第一帧的着色器编译让出去
const SETTLE_SECS: f32 = 0.35;

/// 出图之后再额外按住加载界面多久。`MJ3D_LOAD_HOLD=5` 能把它按在屏幕上，
/// 好让截图验收看见这个界面本身（平时是 0）。
fn load_hold_secs() -> f32 {
    crate::tuning::tuning().load_hold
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
    /// 桌心四个方位字（东南西北）
    winds: Vec<Handle<Image>>,
    /// 落桌/摸牌/洗牌/胡牌四个音效
    sounds: SoundBank,
    /// 念牌音（`MJ3D_NO_VOICE` 时没有）
    voice: Option<VoiceBank>,
    /// 素材齐了的时刻，用来倒计时 `SETTLE_SECS`
    ready_at: Option<f32>,
    /// 走到哪一步了
    phase: BootPhase,
    /// 牌局建好了、还扣着加载界面等 3D 出图的时刻
    woke_at: Option<f32>,
    /// 探针第一次看见画面的时刻
    lit_at: Option<f32>,
    /// 进度条已经走到过的最大百分比：只能往前，不能回退
    shown_pct: f32,
}

impl BootAssets {
    pub fn load(server: &AssetServer) -> Self {
        Self {
            font: server.load(ui::FONT_PATH),
            faces: FACE_FILES
                .iter()
                .map(|file| server.load(format!("faces/png/{file}")))
                .collect(),
            winds: crate::scene::WIND_FILES
                .iter()
                .map(|n| server.load(format!("textures/wind/{n}.png")))
                .collect(),
            sounds: SoundBank::load(server),
            // `MJ3D_FAST` 也不读音：既省等待，也省加载
            voice: if crate::tuning::tuning().no_voice || crate::tuning::tuning().fast {
                None
            } else {
                Some(VoiceBank::load(server))
            },
            ready_at: None,
            phase: BootPhase::Assets,
            woke_at: None,
            lit_at: None,
            shown_pct: 0.0,
        }
    }

    /// 落地了多少 / 一共多少。
    pub fn progress(&self, server: &AssetServer) -> (usize, usize) {
        let mut done = usize::from(server.is_loaded_with_dependencies(&self.font));
        let mut total = 1 + self.faces.len() + self.winds.len() + self.sounds.handles().len();
        done += self
            .faces
            .iter()
            .filter(|h| server.is_loaded_with_dependencies(*h))
            .count();
        done += self
            .winds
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

/// 加载走到哪一步了。
#[derive(Clone, Copy, PartialEq, Eq)]
enum BootPhase {
    /// 还在等素材
    Assets,
    /// 素材齐了、牌局也建好了，但 3D 还没画出来 —— 加载界面还扣着
    Waking,
    /// 已经开局，加载界面撤了
    Running,
}

/// 探针：把主相机的视角渲到一张小图上，再把像素读回来。
///
/// 为什么非要读像素：启动后有一两秒 3D 是**黑的**（着色器还在编、批处理还没起来），
/// 期间 UI 正常、声音正常、主循环也不慢 —— 从外面看只有"黑屏"这一个信号。
/// 不等到它真的画出东西就发牌，就是"牌已经发好了才看见桌子"。
#[derive(Resource)]
pub struct WarmProbe {
    image: Handle<Image>,
    /// 读回来过一张有内容的图
    pub showing: bool,
    frame: u32,
}

impl WarmProbe {
    fn new(image: Handle<Image>) -> Self {
        Self {
            image,
            showing: false,
            frame: 0,
        }
    }
}

/// 探针相机（渲染到小图，不进窗口）
#[derive(Component)]
pub struct WarmProbeCamera;

/// 启动时挂上"要等哪些素材"+ 摆出加载界面。
pub fn setup_loading(
    mut commands: Commands,
    server: Res<AssetServer>,
    mut images: ResMut<Assets<Image>>,
) {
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

    // 探针：一张 16x16 的小图 + 一台跟主相机同视角的相机，用来问"3D 到底画出来没有"
    let mut image = Image::new_fill(
        Extent3d {
            width: PROBE_SIZE,
            height: PROBE_SIZE,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        &[0, 0, 0, 255],
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::default(),
    );
    // 要被当成渲染目标画、还要能被读回
    image.texture_descriptor.usage |= TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC;
    let image = images.add(image);
    commands.spawn((
        WarmProbeCamera,
        Camera3d::default(),
        Camera {
            order: -10,
            clear_color: ClearColorConfig::Custom(Color::BLACK),
            ..default()
        },
        RenderTarget::Image(image.clone().into()),
        Transform::default(),
    ));
    commands.insert_resource(WarmProbe::new(image));
}

/// 探针：每几帧把那张小图读回来，看里面有没有"不是黑"的像素。
///
/// 读回来是异步的，所以是"每隔几帧问一次"，不是每帧。
pub fn probe_scene(
    mut commands: Commands,
    probe: Option<ResMut<WarmProbe>>,
    main: Query<&GlobalTransform, (With<crate::scene::MainCamera>, Without<WarmProbeCamera>)>,
    mut cameras: Query<&mut Transform, With<WarmProbeCamera>>,
) {
    let Some(mut probe) = probe else {
        return;
    };
    if probe.showing {
        return;
    }
    probe.frame += 1;
    // 探针跟主相机同一个视角（每帧抄一次，省得两边各算一套）
    if let (Ok(main_tf), Ok(mut probe_tf)) = (main.single(), cameras.single_mut()) {
        *probe_tf = main_tf.compute_transform();
    }
    if !probe.frame.is_multiple_of(PROBE_EVERY) {
        return;
    }
    let image = probe.image.clone();
    commands
        .spawn(ReadbackOnce::texture(image))
        // 探针资源收掉之后，飞在路上的读回还会回来几次 —— 那时候就当没问过
        .observe(
            |ev: On<ReadbackComplete>, probe: Option<ResMut<WarmProbe>>| {
                let Some(mut probe) = probe else {
                    return;
                };
                // 黑屏那几帧整张图都是清屏色；只要有一个像素亮起来，就说明真的在画了
                let lit = ev
                    .data
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .any(|px| px[0] > 12 || px[1] > 12 || px[2] > 12);
                if lit && !probe.showing {
                    probe.showing = true;
                }
            },
        );
}

/// 每帧推进加载流程：等素材 → 建牌局（扣着加载界面，让 3D 先画出来）→ 开局发牌。
/// 参数多是因为它是 Bevy 系统：素材、加载界面、牌局、相机各一份状态。
#[allow(clippy::too_many_arguments)]
pub fn boot_gate(
    mut commands: Commands,
    time: Res<Time>,
    server: Res<AssetServer>,
    assets: Option<Res<TileAssets>>,
    mut boot: ResMut<BootAssets>,
    mut next_state: ResMut<NextState<crate::AppState>>,
    mut probe: Option<ResMut<WarmProbe>>,
    mut texts: Query<(&LoadingText, &mut Text, &mut TextFont)>,
    mut bars: Query<&mut Node, With<LoadingBar>>,
    screen: Query<Entity, With<LoadingScreen>>,
    probe_cameras: Query<&Camera, With<WarmProbeCamera>>,
) {
    if boot.phase == BootPhase::Running {
        return;
    }
    let now = time.elapsed_secs();
    let (done, total) = boot.progress(&server);

    // 字体到了就把界面换成中文（内嵌字体只有 ASCII）
    let font_ok = boot.font_ready(&server);
    let warming = boot.phase == BootPhase::Waking;
    for (kind, mut text, mut font) in &mut texts {
        let want = match (kind, font_ok, warming) {
            (LoadingText::Title, true, _) => "麻将 3D".to_string(),
            (LoadingText::Title, false, _) => "MAHJONG 3D".to_string(),
            // 素材齐了还在等 3D 出图：这时候不能说 100%，人看到的是黑屏
            (LoadingText::Progress, true, true) => "正在铺桌面…".to_string(),
            (LoadingText::Progress, false, true) => "warming up".to_string(),
            (LoadingText::Progress, true, false) => format!("正在准备素材 {done}/{total}"),
            (LoadingText::Progress, false, false) => format!("loading {done}/{total}"),
        };
        if text.0 != want {
            text.0 = want;
        }
        let want_font: FontSource = if font_ok {
            boot.font.clone().into()
        } else {
            FontSource::default()
        };
        if font.font != want_font {
            font.font = want_font;
        }
    }
    // 进度条只能往前走。素材那段按件数走 0→65%，等出图那段（时长不可知）
    // 用一个渐近曲线从 65% 慢慢爬到 96% —— 单调、也不会假装要到头
    let target = if warming {
        let waited = now - *boot.woke_at.get_or_insert(now);
        65.0 + 31.0 * (1.0 - (-waited / 1.2).exp())
    } else {
        let frac = if total == 0 {
            1.0
        } else {
            done as f32 / total as f32
        };
        65.0 * frac
    };
    let before = boot.shown_pct;
    boot.shown_pct = boot.shown_pct.max(target);
    if crate::tuning::tuning().trace && boot.shown_pct - before > 1.0 {
        info!("进度条 {:.0}%", boot.shown_pct);
    }
    if let Ok(mut bar) = bars.single_mut() {
        bar.width = percent(boot.shown_pct);
    }

    match boot.phase {
        BootPhase::Assets => {
            if done < total && now < WATCHDOG_SECS {
                boot.ready_at = None;
                return;
            }
            if done < total {
                warn!("素材等太久了（{done}/{total}），先往下走，缺的会边打边补");
            }
            // 齐了：再给第一帧一点时间编译着色器，不然第一屏就是一顿
            if ready_at_reached(&mut boot, now) {
                let _ = &assets;
                info!("素材就绪（{done}/{total}），{now:.2} s 撤加载界面");
                boot.phase = BootPhase::Waking;
                boot.woke_at = Some(now);
                boot.lit_at = None;
                // 之前探针看到的是**空桌子**；主菜单的实物要摆上去，从这一刻重新数
                if let Some(probe) = probe.as_deref_mut() {
                    probe.showing = false;
                }
            }
        }
        BootPhase::Waking => {
            let since = *boot.woke_at.get_or_insert(now);
            // 探针看见画面了、或者兜底时间到
            let showing = probe.as_deref().map(|p| p.showing).unwrap_or(true);
            if showing {
                // 再缓一下，别在贴图还没传完的那几帧开局
                let lit = *boot.lit_at.get_or_insert(now);
                if now - lit < READY_GRACE + load_hold_secs() {
                    return;
                }
            } else if now - since < WARM_MAX_SECS {
                return;
            }
            if !showing {
                warn!("等了 {WARM_MAX_SECS} s 还没画出东西，先开局");
            } else {
                info!("画面出来了（{:.2} s），撤加载界面并开始发牌", now - since);
            }
            // 撤加载界面。
            //
            // 探针相机就让它一直躺着不用管了：它只是一张 16x16 的图，实测对帧率没有
            // 可测影响（126 vs 125）。反倒是"删掉它"或者"关掉 is_active"这两种收尾
            // 都会让退出时崩 —— 渲染世界还拿着那张图，或者正在拆这个 view（实测 SIGSEGV）。
            // 不动它最省心。
            for entity in &screen {
                commands.entity(entity).despawn();
            }
            let _ = &probe_cameras;
            boot.phase = BootPhase::Running;
            // 加载界面撤了 → 进主菜单。开局由菜单上的「开始」触发（见 `start_play`），
            // 洗牌声也跟着那一步走 —— 不在黑屏里响。
            next_state.set(if crate::tuning::tuning().autostart {
                // 验收/自播：跳过菜单，直接开局
                crate::AppState::Play
            } else {
                crate::AppState::Menu
            });
        }
        BootPhase::Running => {}
    }
}

/// 进牌局时要不要**先拆掉旧局、重新开局**。
///
/// 主菜单里点「新开一局」或"没有遗留的局"时置 true；点「继续对局」保持 false，
/// 那就不拆、直接接着打（牌局的 `Table` 和各实体都还在）。
#[derive(Resource, Default)]
pub struct FreshGame(pub bool);

/// 启动时读到的存档（有就说明上次是中途退出的，主菜单该显示"继续对局"）
#[derive(Resource, Default)]
pub struct PendingResume(pub Option<crate::resume::Saved>);

/// 进牌局：有旧局就继续，没有（或点了新开）就建新的。
///
/// `teardown` 只在"要重开"的时候跑 —— 回主菜单再点继续，桌面、牌、账都还在。
#[allow(clippy::too_many_arguments)]
pub fn enter_play(
    mut fresh: ResMut<FreshGame>,
    table: Option<Res<play::Table>>,
    mut commands: Commands,
    server: Res<AssetServer>,
    assets: Option<Res<TileAssets>>,
    boot: Option<Res<BootAssets>>,
    choice: Res<crate::menu::MenuChoice>,
    mut pending: ResMut<PendingDeal>,
    debris: Query<Entity, Or<play::RoundDebris>>,
    ui: Query<Entity, With<crate::ui::UiRoot>>,
    digits: Query<Entity, With<crate::settle::TotalDigit>>,
    mut totals: Option<ResMut<crate::settle::TotalsShown>>,
    mut plates: Query<&mut crate::mechanism::Plate>,
    mut resume: ResMut<PendingResume>,
) {
    // 继续：旧局还在，什么都不用建（镜头由 `enter_play_camera` 摆）。
    // 唯一的例外是 UI：启动时预载的局（`preload_saved_session`）不建 UI ——
    // 主菜单里不该有「碰/杠/胡/过」那排按钮。进牌局时补上。
    if table.is_some() && !fresh.0 {
        fresh.0 = false;
        if ui.is_empty()
            && let Some(boot) = boot.as_deref()
        {
            ui::spawn_ui(&mut commands, boot.font.clone());
        }
        return;
    }
    // 从磁盘继续：上次是中途退出的，重放那一局并把系列赛的账接回来
    if !fresh.0
        && let Some(saved) = resume.0.take()
        && install_session(&mut commands, &server, boot.as_deref(), &saved)
    {
        if let Some(boot) = boot.as_deref() {
            ui::spawn_ui(&mut commands, boot.font.clone());
        }
        return;
    }
    fresh.0 = false;
    // 新开：先把上一局的东西收干净
    let leftovers: Vec<Entity> = debris.iter().chain(ui.iter()).chain(digits.iter()).collect();
    play::teardown_entities(&mut commands, &leftovers, totals.as_deref_mut(), &mut plates);
    let (Some(assets), Some(boot)) = (assets, boot) else {
        return;
    };
    let plan = play::start_game(
        &mut commands,
        &assets,
        &server,
        boot.sounds.clone(),
        boot.voice.clone(),
        choice.rule_key(),
    );
    pending.0 = Some(plan);
    ui::spawn_ui(&mut commands, boot.font.clone());
}

/// 把磁盘上那一局放进世界：重放牌谱、建 `Table`、补齐 `start_game` 顺手建的那几样资源。
///
/// 两处调用，逻辑只能有一份：
/// - `enter_play`：点「继续对局」进牌局（`MJ3D_AUTOSTART` 直开也走这条）；
/// - `preload_saved_session`：启动进主菜单时就把牌局读进桌面。
///
/// **UI 不在这里建**（主菜单里不该有动作栏），由调用方决定什么时候 `ui::spawn_ui`。
fn install_session(
    commands: &mut Commands,
    server: &AssetServer,
    boot: Option<&BootAssets>,
    saved: &crate::resume::Saved,
) -> bool {
    let game = match saved.record.replay() {
        Ok(game) => game,
        Err(err) => {
            warn!("存档重放失败，改成新开一局：{err}");
            return false;
        }
    };
    info!(
        "从存档继续：{} 手，第 {} 局，种子 {}",
        saved.record.steps.len(),
        saved.round_no + 1,
        saved.record.seed
    );
    // 指纹对不上说明引擎行为变过（存档是旧版本写的）：不拦，但要喊出来 ——
    // 不然用户看到的是"继续了，但手牌跟离开时不一样"
    if !saved.record.hash.is_empty() && game.state_hash() != saved.record.hash {
        warn!(
            "存档指纹不一致：记录 {} / 现在 {}（继续出来的牌可能跟离开时不同）",
            saved.record.hash,
            game.state_hash()
        );
    }
    let Some(boot) = boot else {
        warn!("从存档继续：素材还没就位，退回新开一局");
        return false;
    };
    let mut t = play::Table::new(game, crate::tuning::tuning().autoplay, false);
    t.record = saved.record.clone();
    t.series.round_no = saved.round_no;
    t.series.zhuang_done = saved.zhuang_done;
    t.series.match_over = saved.match_over;
    t.series.carry = saved.carry;
    let prefs = crate::settings::load();
    t.hint = prefs.hint.unwrap_or(crate::tuning::tuning().hint);
    commands.insert_resource(t);
    commands.insert_resource(crate::driver::Prefs(prefs));
    commands.init_resource::<crate::audio::Mix>();
    commands.init_resource::<crate::audio::DelayedSfx>();
    commands.init_resource::<crate::audio::AudioClock>();
    commands.insert_resource(crate::driver::SettingsFile(crate::settings::path()));
    // **这一局没有走 `start_game`，所以它顺手做的那些事得在这里补上**：
    // 音效库（`SoundBank`）、环境声、念牌音。
    // 少了它们，牌局系统里的 `Res<..>` 参数校验不过 —— 一进牌局就 panic
    // （实测："Parameter failed validation: Resource does not exist"）。
    commands.insert_resource(boot.sounds.clone());
    commands.insert_resource(crate::ambience::Ambience::load(server));
    if let Some(voice) = boot.voice.clone() {
        commands.insert_resource(voice);
    }
    true
}

/// 启动进主菜单时，磁盘上那一局**先读进桌面**。
///
/// 以前是"点「继续对局」才加载"：桌上是空的，镜头推过去才开始发/摆牌，
/// 用户看到的是"点了继续才开始读盘"。现在读盘发生在菜单建好的第一帧，
/// 菜单里那张桌子已经摆着上次的局面（`main.rs` 里那条"桌面画面"链负责摆）。
///
/// 失败（重放不认 / 素材没到）就把存档塞回去，`enter_play` 那条路还会再试一次。
pub fn preload_saved_session(
    mut commands: Commands,
    resume: Option<ResMut<PendingResume>>,
    table: Option<Res<play::Table>>,
    server: Res<AssetServer>,
    boot: Option<Res<BootAssets>>,
) {
    let Some(mut resume) = resume else {
        return;
    };
    if table.is_some() {
        return;
    }
    let Some(saved) = resume.0.clone() else {
        return;
    };
    resume.0 = None;
    if !install_session(&mut commands, &server, boot.as_deref(), &saved) {
        resume.0 = Some(saved);
    }
}

/// 建牌局之后的发牌计划，等 `Table` 真的进了世界再放（同一个系统里拿不到它）。
#[derive(Resource, Default)]
pub struct PendingDeal(Option<crate::deal::DealPlan>);

/// 牌局进了世界：放开、开始发牌。
pub fn begin_play(table: Option<ResMut<play::Table>>, mut pending: ResMut<PendingDeal>) {
    let (Some(mut table), Some(plan)) = (table, pending.0.take()) else {
        return;
    };
    table.release();
    play::begin_deal(&mut table, plan);
}

/// 素材齐了之后再缓 `SETTLE_SECS`，把第一帧的着色器编译让出去。
fn ready_at_reached(boot: &mut BootAssets, now: f32) -> bool {
    let at = *boot.ready_at.get_or_insert(now);
    now - at >= SETTLE_SECS
}
