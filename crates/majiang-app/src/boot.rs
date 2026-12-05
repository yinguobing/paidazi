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
use bevy::text::FontSource;

use crate::audio::{SoundBank, VoiceBank};
use crate::loading::{LoadingBar, LoadingScreen, LoadingText};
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
/// 加载界面淡到黑用多久
const FADE_OUT_SECS: f32 = 0.42;
/// 黑场淡开、露出主菜单用多久
const FADE_IN_SECS: f32 = 0.45;

/// 出图之后再额外按住加载界面多久。`MJ3D_LOAD_HOLD=5` 能把它按在屏幕上，
/// 好让截图验收看见这个界面本身（平时是 0）。
fn load_hold_secs() -> f32 {
    crate::tuning::tuning().load_hold
}

/// 开局要等的东西。
///
/// 句柄在启动时就全部挂上：`AssetServer` 按路径去重，所以这里 load 出来的
/// 跟场景、牌面材质里那几次 load 是同一份，不会重复下载。
/// 主菜单那一屏要用的贴图（跟 `menu::enter` 里的路径一一对应）
const MENU_TEXTURES: [&str; 6] = [
    "textures/mural_shanxi.jpg",
    "textures/floor_planks.jpg",
    "textures/paper.jpg",
    "textures/paper_normal.jpg",
    "labels/vignette.png",
    "labels/scrim.png",
];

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
    /// 右上角状态区的两枚图标：气泡=DeepSeek（台词）、声波=百炼（语音）。
    ///
    /// 用户 2026-11-26："用话语气泡代表 DeepSeek API，声波条代表百炼 API"，
    /// "不要加斜杠，直接用亮暗和悬停文字来表示功能是否正常"。
    status: [Handle<Image>; 2],
    /// 主菜单那间屋子用的贴图（壁画/木纹/纸/暗角）。
    ///
    /// 为什么放进"开局前要等"的清单：这些贴图是 `menu::enter` 里 `server.load` 的，
    /// 而 `enter` 在加载界面撤掉的那一帧就跑 —— 贴图还没解码完，菜单会先渲染成
    /// "一间空屋子 + 一张桌子"，用户看到的就是"桌面场景一闪而过"再出壁画。
    /// 等它们落地，加载界面就能一直盖到菜单真的摆好为止。
    menu_textures: Vec<Handle<Image>>,
    /// 素材齐了的时刻，用来倒计时 `SETTLE_SECS`
    ready_at: Option<f32>,
    /// 加载界面自己淡入的开始时刻（黑场 1 → 0）
    fade_in_at: Option<f32>,
    /// 淡出开始时刻（`Revealing` 用）
    reveal_at: Option<f32>,
    /// 黑场到顶的那一帧有没有切过状态（切一次就够）
    revealed: bool,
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
    /// 界面字体
    /// 状态区两枚图标：[气泡, 声波]。
    pub fn status(&self) -> [Handle<Image>; 2] {
        self.status.clone()
    }

    pub fn font(&self) -> Handle<Font> {
        self.font.clone()
    }

    /// 四个基础音效（落桌/摸牌/洗牌/胡牌）
    pub fn sounds(&self) -> SoundBank {
        self.sounds.clone()
    }

    /// 念牌音（`MJ3D_NO_VOICE` 时没有）
    pub fn voice(&self) -> Option<VoiceBank> {
        self.voice.clone()
    }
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
            status: ["chat", "wave"].map(|n| server.load(format!("textures/status/{n}.png"))),
            menu_textures: MENU_TEXTURES
                .iter()
                .map(|p| server.load((*p).to_string()))
                .collect(),
            ready_at: None,
            fade_in_at: None,
            reveal_at: None,
            revealed: false,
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
        done += self
            .status
            .iter()
            .filter(|h| server.is_loaded_with_dependencies(*h))
            .count();
        total += self.status.len();
        if let Some(voice) = &self.voice {
            let (d, t) = voice.progress(server);
            done += d;
            total += t;
        }
        total += self.menu_textures.len();
        done += self
            .menu_textures
            .iter()
            .filter(|h| server.is_loaded_with_dependencies(*h))
            .count();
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
    /// 素材齐了、画面也出来了：先淡到黑，黑场里切状态，再把黑淡掉（见 `loading.rs`）
    Revealing,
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
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    boot_cam: Option<Res<crate::scene::BootCamera>>,
) {
    let boot = BootAssets::load(&server);
    let (_, total) = boot.progress(&server);
    info!("开局前要等 {total} 件素材");
    commands.insert_resource(boot);
    // 加载那一屏：挡板 + 翻滚的麻将牌 + 进度字（见 `loading.rs`）
    let pose = boot_cam.map(|b| b.0).unwrap_or_default();
    crate::loading::setup(
        &mut commands,
        &mut meshes,
        &mut materials,
        &server,
        pose.translation,
        pose.translation - pose.local_z() * 3.0,
    );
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

/// 加载界面那**一句话**。
///
/// 为什么不报进度：这一段实测 0.6~1 s（素材在本地盘，真正等的是 3D 第一帧），
/// 百分比来不及看清就没了；报"件数"更没意义。玩家只需要知道"在准备，没卡死"——
/// 那根细进度条负责证明它还活着，字只需要一句人话。
///
/// 为什么是"数牌"：开局前数一遍牌确认不缺，是牌桌上真有的动作；而加载界面**真的**
/// 在一件一件数素材 —— 字面意思和实际动作对得上，不是修辞。
///
/// 等太久（老机器编译着色器）就换成一句玩笑：这是**挣来的**彩蛋 ——
/// 顺的人看到的是一句安静的牌桌话，卡的人得到一点补偿。
const SLOW_LOAD_SECS: f32 = 3.0;

/// 卡住时那句玩笑。想换一句话，只改这一行。
///
/// 为什么是"给麻雀递红包"（用户挑的）：麻将的旧名就是**麻雀牌**，我们自己的
/// **一索**上还画着一只鸟 —— 不用借外来的梗，牌桌上本来就有一只。
///
/// "给…递红包"是灰色交易（成人世界）落在一只麻雀身上（弱小、荒诞），短路感就是
/// 笑点；而且跟默认那句接得上：**那只麻雀在替我们数牌，数不过来，我们在塞好处**。
/// 曾经试过"打点麻雀"，用户指出有歧义（能读成"打点猎物"），换成"递红包"没有别的读法。
const SLOW_LOAD_JOKE: &str = "正在给麻雀递红包…";

fn progress_label(font_ok: bool, slow: bool) -> &'static str {
    match (font_ok, slow) {
        // 字体没到之前只能说英文（内嵌字体只有 ASCII）
        (false, false) => "counting the tiles…",
        (false, true) => "still counting…",
        (true, false) => "正在数牌…",
        (true, true) => SLOW_LOAD_JOKE,
    }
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
    fades: Query<Entity, With<crate::loading::LoadingFade>>,
    backdrop: Query<Entity, With<crate::loading::LoadingBackdrop>>,
    tiles: Query<Entity, With<crate::loading::LoadingTile>>,
    lights: Query<Entity, With<crate::loading::LoadingLight>>,
    mut fade: ResMut<crate::loading::FadeAlpha>,
    probe_cameras: Query<&Camera, With<WarmProbeCamera>>,
) {
    if boot.phase == BootPhase::Running {
        return;
    }
    let now = time.elapsed_secs();
    let (done, total) = boot.progress(&server);
    // web：把加载进度记进 localStorage（每 25% 一条）。手机上要是加载到一半
    // 白屏了，下次打开页面第一行就知道断在几分之几，而不是只有一个 `boot`。
    #[cfg(target_arch = "wasm32")]
    crate::web_progress_load(done, total);

    // 字体到了就把界面换成中文（内嵌字体只有 ASCII）
    let font_ok = boot.font_ready(&server);
    // 进度条那根细线还按 `shown_pct` 走（它是"还活着"的证明），字不再报数字
    let warming = boot.phase == BootPhase::Waking;
    for (kind, mut text, mut font) in &mut texts {
        let want = match kind {
            LoadingText::Progress => progress_label(font_ok, now > SLOW_LOAD_SECS).to_string(),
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
                // **加载界面自己淡入**：黑场从 1 收到 0。
                // `fade_in_at` 记的是"3D 真的画出东西"的那一刻 —— 早了等于给黑屏淡入，
                // 晚了则第一帧就已经是完整的加载屏（那就白淡了）
                if !crate::tuning::tuning().autostart {
                    let at = *boot.fade_in_at.get_or_insert(now);
                    let k = ((now - at) / FADE_IN_SECS).clamp(0.0, 1.0);
                    fade.0 = 1.0 - k;
                }
                let hold = READY_GRACE + load_hold_secs();
                if now - lit < hold {
                    return;
                }
                // **最短露多久**：用户反馈"一闪而过，牌的正面都没转过来"。
                // 之后收尾会把牌主动转正（见 `loading::animate_tile`），
                // 所以这里只要保证"至少看够 MIN_SHOW 的翻滚"。
                // 验收/自播不演这一屏：最短时长也只对正常启动生效，别拖慢脚本
                let min_show = if crate::tuning::tuning().autostart {
                    0.0
                } else {
                    hold.max(crate::loading::MIN_SHOW_SECS)
                };
                if now - lit < min_show {
                    return;
                }
                if min_show > 0.0 {
                    info!(
                        "加载界面露了 {:.2}s（最短 {:.2}s），开始淡出",
                        now - since,
                        min_show
                    );
                }
            } else if now - since < WARM_MAX_SECS {
                return;
            }
            if !showing {
                warn!("等了 {WARM_MAX_SECS} s 还没画出东西，先开局");
            }
            // 探针相机就让它一直躺着不用管了：它只是一张 16x16 的图，实测对帧率没有
            // 可测影响（126 vs 125）。反倒是"删掉它"或者"关掉 is_active"这两种收尾
            // 都会让退出时崩 —— 渲染世界还拿着那张图，或者正在拆这个 view（实测 SIGSEGV）。
            // 不动它最省心。
            let _ = (&probe_cameras, &assets);
            if crate::tuning::tuning().autostart {
                // 验收/自播：不演淡入淡出，撤了就开局（脚本要的是帧号可预期）
                fade.0 = 0.0;
                for entity in &screen {
                    commands.entity(entity).despawn();
                }
                crate::loading::despawn_3d(&mut commands, &backdrop, &tiles, &lights);
                for entity in &fades {
                    commands.entity(entity).despawn();
                }
                boot.phase = BootPhase::Running;
                next_state.set(crate::AppState::Play);
            } else {
                // 正常开局：先淡到黑（这一屏还在 Boot 态，没有景深/辉光，牌是清楚的），
                // 黑场里切状态让主菜单在背后建好，再把黑淡掉 —— 用户只会看到菜单淡入
                info!("就绪：淡出加载界面 → 黑场里建主菜单 → 淡入");
                boot.phase = BootPhase::Revealing;
                boot.reveal_at = Some(now);
                // 让牌在淡出的同时转到正面朝镜头
                crate::loading::exit_start(&mut commands, now);
            }
        }
        BootPhase::Revealing => {
            let since = *boot.reveal_at.get_or_insert(now);
            let t = now - since;
            if !boot.revealed {
                fade.0 = (t / FADE_OUT_SECS).clamp(0.0, 1.0);
                if t >= FADE_OUT_SECS {
                    // 黑场到顶：撤掉加载那一屏（3D + 文字），切状态建主菜单
                    fade.0 = 1.0;
                    boot.revealed = true;
                    for entity in &screen {
                        commands.entity(entity).despawn();
                    }
                    crate::loading::despawn_3d(&mut commands, &backdrop, &tiles, &lights);
                    next_state.set(crate::AppState::Menu);
                }
            } else {
                let k = ((t - FADE_OUT_SECS) / FADE_IN_SECS).clamp(0.0, 1.0);
                fade.0 = 1.0 - k;
                if k >= 1.0 {
                    for entity in &fades {
                        commands.entity(entity).despawn();
                    }
                    boot.phase = BootPhase::Running;
                }
            }
        }
        BootPhase::Running => {}
    }
}

/// 建牌局之后的发牌计划，等 `Table` 真的进了世界再放（同一个系统里拿不到它）。
#[derive(Resource, Default)]
pub struct PendingDeal(Option<crate::deal::DealPlan>);

impl PendingDeal {
    /// 记下发牌计划（`session::enter_play` 用）
    pub fn store(&mut self, plan: crate::deal::DealPlan) {
        self.0 = Some(plan);
    }
}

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

#[cfg(test)]
mod tests {
    use super::{SLOW_LOAD_JOKE, progress_label};

    /// 加载界面只有一句话：**数牌**；等太久才换成玩笑（彩蛋是挣来的）。
    #[test]
    fn 加载界面先数牌卡久了才开玩笑() {
        assert_eq!(progress_label(false, false), "counting the tiles…");
        assert_eq!(progress_label(true, false), "正在数牌…");
        assert_eq!(progress_label(false, true), "still counting…");
        assert_eq!(progress_label(true, true), SLOW_LOAD_JOKE);
        // 玩笑只有等到 3 s 之后才出现，短加载永远看不到
        assert_ne!(progress_label(true, false), SLOW_LOAD_JOKE);
    }
}
