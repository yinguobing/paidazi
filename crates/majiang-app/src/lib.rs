//! 麻将 3D · Bevy 应用入口。
//!
//! M5 的验收是"静态摆出一个开局局面，1080p 60fps，截图里 34 种牌面都能一眼认出"。
//! 场景由环境变量切换：
//!
//! ```text
//! cargo run -p majiang-app                                  # 开局局面
//! MJ3D_SCENE=faces cargo run -p majiang-app                 # 34 张牌面验收墙
//! MJ3D_SHOT=/tmp/x.png cargo run -p majiang-app             # 渲染若干帧后截屏退出
//! MJ3D_PITCH=45 MJ3D_SHOT=/tmp/x.png cargo run -p majiang-app   # 换个俯角
//! MJ3D_FPS=1 cargo run -p majiang-app                       # 每秒打一行帧率
//! ```

pub mod ambience;
pub mod ambience_manifest;
pub mod audio;
pub mod audio_durations;
pub mod boot;
pub mod chips;
pub mod cine;
pub mod closeup;
pub mod deal;
pub mod debug_layout;
pub mod devhooks;
pub mod dice_scene;
pub mod display;
pub mod driver;
pub mod egui_panels;
pub mod face_offsets;
pub mod flow;
pub mod hint;
pub mod input;
pub mod layout;
pub mod loading;
pub mod mechanism;
pub mod menu;
pub mod motion;
pub mod onboard;
pub mod pacing;
mod paths;
pub mod plate;
pub mod play;
pub mod player;
pub mod replay;
pub mod resume;
pub mod rounds;
pub mod scene;
pub mod session;
pub mod settings;
pub mod settle;
pub mod sfx_manifest;
pub mod share;
pub mod share_ui;
pub mod sideboard;
pub mod talk;
pub mod talk_manifest;
pub mod tile_mesh;
pub mod timeline;
pub mod tuning;
pub mod ui;
pub mod video;
#[cfg(not(target_arch = "wasm32"))]
pub mod voice_in;

/// wasm 上不采音（浏览器里要用户点授权、而且 Toy 版根本没有说话链路）。
/// 保留同名资源，让状态机和 `push_to_talk` 照常编译：`ready = false`，
/// 按 V 走的是"没有麦克风"那条提示。
#[cfg(target_arch = "wasm32")]
pub mod voice_in {
    use bevy::prelude::*;

    #[derive(Resource, Default)]
    pub struct Recorder {
        pub ready: bool,
    }

    impl Recorder {
        pub fn new() -> Self {
            Self { ready: false }
        }
        pub fn start(&self) {}
        pub fn stop(&self) -> Option<Vec<u8>> {
            None
        }
        pub fn recording(&self) -> bool {
            false
        }
    }
}
#[cfg(not(target_arch = "wasm32"))]
mod icon;

/// 资源目录。开发时指向仓库里的 `assets/`，打包后留给 M8 处理。
/// 素材目录：返回**绝对路径**，省得 Bevy 自己拿 `CARGO_MANIFEST_DIR` 去猜。
///
/// 踩过的坑：release 版直接给相对路径 `assets`，Bevy 会把它拼到 `CARGO_MANIFEST_DIR`
/// 后面 —— `cargo run --release` 下那个值是 `crates/majiang-app`，于是满屏
/// "Path not found: crates/majiang-app/assets/... "，牌面和念牌音全静音。
pub(crate) fn asset_root() -> String {
    if let Some(p) = &tuning::tuning().assets {
        return p.clone();
    }
    // web：AssetServer 走 fetch，路径必须是相对 index.html 的 URL（`assets`）。
    // 走下面的 current_exe 分支在浏览器里拿到的是空，最后会拼出一个 file:// 路径。
    #[cfg(target_arch = "wasm32")]
    {
        return "assets".to_string();
    }
    #[cfg(not(target_arch = "wasm32"))]
    // 1) 可执行文件旁边（打包后的样子：dist/paidazi/{majiang-app, assets/}）
    if let Some(beside) = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|d| d.join("assets")))
        .filter(|p| p.is_dir())
    {
        return answer(beside);
    }
    // 2) 仓库里的 assets/（cargo run 和 cargo run --release 都走这条）
    let repo = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets");
    if repo.is_dir() {
        return answer(repo);
    }
    // 3) 兜底：交给 Bevy 按它自己的规则找
    "assets".to_string()
}

/// 尽量给绝对路径（Bevy 拼绝对路径时是直接替换，不会再加前缀）。
fn answer(path: std::path::PathBuf) -> String {
    let path = path.canonicalize().unwrap_or(path);
    let s = path.to_string_lossy().into_owned();
    // Windows 的 `canonicalize` 返回 `\\?\C:\...` 这种 verbatim 路径。verbatim 下 `/`
    // 是非法字符，谁再 `format!("{}/ibl/x.bin")` 拼一下就是 os error 123 —— 0.4.0 装完
    // 点开就崩的根因。本地盘不需要这个前缀，UNC 路径还原成正常的 `\\server\share`。
    if let Some(rest) = s.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{rest}")
    } else if let Some(rest) = s.strip_prefix(r"\\?\") {
        rest.to_string()
    } else {
        s
    }
}

/// `assets/` 下的相对路径 → 真正的磁盘路径。
///
/// 别手写 `format!("{root}/ibl/diffuse.bin")`：分隔符交给 `Path::join`，跨平台都不会错。
pub(crate) fn asset_path(rel: impl AsRef<std::path::Path>) -> std::path::PathBuf {
    std::path::Path::new(&asset_root()).join(rel)
}

use bevy::{
    image::{ImagePlugin, ImageSamplerDescriptor},
    prelude::*,
    render::{
        RenderPlugin,
        view::screenshot::{Capturing, Screenshot, ScreenshotCaptured, save_to_disk},
    },
};

pub fn run() {
    // debug 构建是 opt-level 1 + 调试断言：跑起来 CPU 高三成、帧率还低一截。
    // 用户真玩游戏、量性能都用 release —— 启动就说清楚，别让人对着 debug 的数字怀疑人生。
    if cfg!(debug_assertions) {
        info!(
            "这是 debug 构建（CPU 偏高、帧率偏低）。正常玩用：cargo run --release -p majiang-app"
        );
    }
    // 窗口多大、要不要全屏：**在建窗口之前**定下来（`WindowPlugin` 那一段要用）
    // wasm 上 panic 不挂钩子只会看到 "unreachable"，什么都查不出来
    #[cfg(target_arch = "wasm32")]
    {
        let prev = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            // 浏览器和手机上没人能贴日志给开发者。把 panic 第一句写进 localStorage，
            // 用户重新打开页面就能看到"上次挂在哪"（渲染进程直接崩掉时这是唯一线索）。
            let msg = info
                .payload()
                .downcast_ref::<&str>()
                .map(|s| s.to_string())
                .or_else(|| info.payload().downcast_ref::<String>().cloned())
                .unwrap_or_else(|| "?".into());
            web_progress(&format!("PANIC {}", msg.replace(char::is_whitespace, "_")));
            prev(info);
        }));
        console_error_panic_hook::set_once();
        web_progress("boot");
    }
    let start = display::begin();
    let mut app = App::new();
    app.add_plugins({
        let g = DefaultPlugins
            .set(AssetPlugin {
                // 开发时资源在仓库根目录；打包后跟可执行文件放一起（M8 再改布局）。
                file_path: asset_root(),
                ..default()
            })
            // 着色器同步编译。异步编译会留一个后台线程在 NVIDIA 的 SPIR-V 编译器
            // （libnvidia-glvkspirv）里跑，退出时驱动 dlclose 那个库、线程还在里面，
            // 直接 SIGSEGV。同步编译就是"要编就当面编"，退出时不会有残留线程。
            // 启动阶段本来就扣在加载界面后面，这点停顿看不见。
            .set(RenderPlugin {
                synchronous_pipeline_compilation: true,
                ..default()
            })
            // 各向异性过滤：地面是**掠射角**看过去的（俯角 30~50°、铺 4 m 一张贴图），
            // 各向同性三线性会一路降到最粗的 mip，砖缝被平均成一整块纯色 ——
            // 玩家看到的就是"一块灰背景"，完全看不出是青砖地。16× 是本机
            // 设备能接受的上限内比较稳妥的值（wgpu 会按设备上限自动夹）。
            .set(ImagePlugin {
                // 注意：`ImageSamplerDescriptor::default()` 是**三个 filter 全 Nearest**
                // （跟 `ImagePlugin::default()` 用的 `linear()` 不是一回事）。所以这里
                // 必须从 `linear()` 起手 —— 只改 anisotropy 会得到一个 "Nearest + aniso 16"
                // 的非法组合，wgpu 直接报 validation error，整个画面不渲染。
                default_sampler: ImageSamplerDescriptor {
                    // 手机上各向异性过滤很贵（台呢/木纹都是大角度斜看）：8 档降到 4 档，
                    // 画面上只差"远处地面略糊一点"，但填充率的开销实实在在。
                    anisotropy_clamp: 16,
                    ..ImageSamplerDescriptor::linear()
                },
            })
            .set(WindowPlugin {
                primary_window: Some(Window {
                    // 正式名：**牌搭子**（Paidazi）。窗口标题只用 ASCII ——
                    // 中文在部分窗口环境（X11/WSLg 转发的标题栏）会挑不到字形，
                    // 显示成两个方框（用户 2026-11-20 报的）。
                    title: "Paidazi".into(),
                    // **任务栏/程序坞靠这个名认图标**：Wayland 用 `app_id`、X11 用
                    // `WM_CLASS`，桌面环境拿它去配对同名 .desktop 文件里的 `Icon=`。
                    // 不设的话窗口图标只在标题栏里（我们自己在 `icon.rs` 里装的），
                    // 任务栏那一格还是白纸（用户 2026-11-21 报的）。
                    name: Some("paidazi".into()),
                    // `MJ3D_WINDOW=1920x1440` 可以固定成 4:3：竖屏片要裁得下牌桌，
                    // 16:9 裁成 9:16 只剩中间一条
                    //
                    // **尺寸和位置都不在这儿给**：Bevy 建窗口时把分辨率当**逻辑**像素
                    // 交给 winit，而那一刻窗口的比例还是 1.0 —— 存下来的物理尺寸会被
                    // 放大一倍多，合成器只好按工作区裁（详见 `display::fit_first`）。
                    // 第一帧再摆（那时比例是真值），之前窗口藏着不露面。
                    resolution: bevy::window::WindowResolution::default(),
                    // 录屏：整屏采集时全屏能盖住桌面，画面干净且是原生分辨率
                    mode: if display::fullscreen() {
                        bevy::window::WindowMode::BorderlessFullscreen(
                            bevy::window::MonitorSelection::Primary,
                        )
                    } else {
                        bevy::window::WindowMode::Windowed
                    },
                    // 位置也等第一帧：建窗口时 winit 还不认识屏幕，
                    // `Centered(Primary)` 会打一句 "Couldn't get monitor selected"
                    position: bevy::window::WindowPosition::Automatic,
                    // 尺寸要等第一帧才算得出来（要窗口比例），算完再露面
                    visible: false,
                    // **web 必须点名用页面里哪个 canvas**。不给的话 winit 自己
                    // `document.createElement("canvas")` 再 append 到 body（默认 300×150、
                    // 不受我们 CSS 管），而页面里那层 `#bevy` 是 `position: fixed; inset: 0`
                    // 的透明画布 —— 它盖在上面，把鼠标/手指事件全吃掉，游戏里表现就是
                    // "点什么都没反应"（2026-12-05 用户 PC + 手机都撞上）。
                    #[cfg(target_arch = "wasm32")]
                    canvas: Some("#bevy".into()),
                    // 画布铺满父元素（body 撑满视口）。窗口尺寸就跟着 canvas 的 CSS 盒子
                    // 走，指针坐标（offsetX/Y，相对 canvas）才和相机视口是同一套。
                    #[cfg(target_arch = "wasm32")]
                    fit_canvas_to_parent: true,
                    ..default()
                }),
                ..default()
            });
        // web：`bevy_post_process` 的 shader 用 `textureLoad` 读深度图，WebGL2 不支持，
        // 一编译就报 Validation Error、整个应用退出（2026-12-04 实测黑屏就是这个）。
        // 景深和运动模糊只有主菜单的调参和宣传片镜头用得上，web 上两者都不跑，
        // 直接把这个插件组摘掉。
        #[cfg(target_arch = "wasm32")]
        {
            g.disable::<bevy::post_process::PostProcessPlugin>()
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            g
        }
    });
    // web 的手指→光标翻译必须跑在**所有读输入的系统之前**：`click_select`、
    // `mechanism::plate_interaction`、`ui::handle_clicks` 都在 Update 里，
    // 翻译要是排在它们后面，`just_pressed` 那一帧就整个错过 —— 表现是
    // "牌桌中心的机关板点了没反应"（2026-12-05 用户报的）。
    #[cfg(target_arch = "wasm32")]
    app.add_systems(
        PreUpdate,
        input::touch_as_pointer.after(bevy::input::InputSystems),
    );
    // wasm 上一帧的"逻辑耗时"（量 CPU 还是 GPU 在拖，见 `FrameCpu`）
    #[cfg(target_arch = "wasm32")]
    app.add_systems(Update, (web_texture_settings, web_report_round));
    #[cfg(target_arch = "wasm32")]
    app.init_resource::<FrameCpu>()
        .init_resource::<FrameMark>()
        .add_systems(First, frame_mark)
        .add_systems(Last, frame_measure);
    app
        // 锯齿交给 FXAA（相机上挂 Fxaa 组件即可，插件已在 DefaultPlugins 里）；
        // MSAA 在相机上关掉 —— SSAO 要求
        .insert_resource(ClearColor(Color::srgb(0.028, 0.032, 0.038)))
        // 环境光：冷、很低。**140 是白天房间的量**，夜戏里它会把整张桌子均匀提亮到
        // "影棚打光"，灯再好也看不出是夜里。15 差不多是"月光透过窗"那个底子。
        .insert_resource(GlobalAmbientLight {
            color: Color::srgb(0.62, 0.70, 0.92),
            brightness: std::env::var("MJ3D_AMBIENT")
                .ok()
                .and_then(|v| v.parse().ok())
                .unwrap_or(15.0),
            ..default()
        })
        .add_plugins(share_ui::plugin)
        .init_resource::<chips::ChipFocus>()
        .init_resource::<closeup::CloseUp>()
        // 脚本镜头：`MJ3D_CAM_PATH` 没配就是空资源，整套功能自动关掉
        .insert_resource(cine::CinePath::from_env())
        .init_resource::<dice_scene::DiceRoll>()
        .init_resource::<settle::SettleView>()
        .init_resource::<flow::Flow>()
        .init_resource::<flow::BoardGate>()
        .init_resource::<audio::RoundSoundAt>()
        .init_resource::<debug_layout::DebugLayout>()
        .init_resource::<mechanism::PlateFocus>()
        // 窗口尺寸/全屏：`start` 是建窗口时算出来的那一份（`display::begin`）
        .insert_resource(start)
        .insert_resource(display::Restore::from(start))
        .add_systems(
            Update,
            (
                display::key_toggle,
                display::fit_first,
                #[cfg(target_arch = "wasm32")]
                web_ready,
                #[cfg(target_arch = "wasm32")]
                web_hud,
                display::apply_display,
                display::reapply_windowed,
                display::remember_window,
                display::sync_ui_scale,
            )
                .chain(),
        )
        // 主菜单：加载 → 菜单 → 牌局。`Boot` 是默认，`boot_gate` 把素材等齐了才切出来
        .init_state::<AppState>()
        .add_systems(
            Startup,
            (
                chips::load_chip_assets,
                menu::setup_assets,
                session::read_saved_at_startup,
            ),
        )
        .init_resource::<boot::PendingDeal>()
        .init_resource::<session::FreshGame>()
        .init_resource::<session::PendingResume>()
        // 主菜单：电影式标题画面（平视 + 景深 + 灯 + 文字菜单）
        .init_resource::<menu::LampSway>()
        .init_resource::<menu::MenuLampLevel>()
        .init_resource::<menu::MenuFadeLevels>()
        .add_systems(OnEnter(AppState::Menu), menu::enter)
        .add_systems(OnExit(AppState::Menu), menu::exit)
        // 牌局页：进来建牌局、发牌；出去把这一局的东西全收掉
        // 进牌局：有遗留的局就接着打，没有（或点了「新开一局」）才建新的
        .add_systems(
            OnEnter(AppState::Play),
            (session::enter_play, scene::enter_play_camera),
        )
        // 脚本镜头：进牌局才开演（主菜单里不该被镜头带着跑）
        .add_systems(OnEnter(AppState::Play), cine::start)
        .add_systems(OnExit(AppState::Play), cine::stop)
        // 离场**不再拆局**：桌面、牌、账都留着，回菜单再点「继续对局」还是这一局
        .add_systems(
            OnExit(AppState::Play),
            (scene::leave_play_camera, closeup::reset),
        )
        .add_systems(Update, boot::begin_play.run_if(in_state(AppState::Play)))
        .add_systems(
            Update,
            (
                // 磁盘上有存档就先读进桌面：菜单里那张桌子摆的是上次的局面，
                // 而不是"点了继续才开始加载"。放在最前面 —— 同一帧里菜单就开始画了
                session::preload_saved_session,
                menu::idle_sway,
                // 鼠标划过吊灯：灯像被碰了一下（单摆 + 冲向鼠标移动的方向）
                menu::sway_lamp,
                devhooks::scripted_click,
                devhooks::scripted_rename,
                devhooks::scripted_resume,
                // 鼠标/键盘 → 菜单；然后把焦点和页码画出来
                menu::menu_input,
                menu::leave_anim,
                menu::enter_anim,
                // 进出菜单时把吊灯那盏光淡入/淡出（删灯的那一刻桌面亮度不许跳）
                menu::fade_menu_lamp,
                menu::fade_menu_overlay,
                menu::fade_menu_post,
                menu::sync_version,
                menu::sync_menu,
                // 难度那一行的图标：单独一个系统（`sync_menu` 的参数快到 16 个上限了）
                menu::sync_difficulty_icon,
                // 装饰线跟着文字淡。**必须排在 sync_menu 之后**：它读 `nav.fade`，
                // 早一帧就会比文字慢一拍（用户 2026-11-22 报的"细线消失得更慢"）
                menu::fade_menu_deco,
            )
                .chain()
                .run_if(in_state(AppState::Menu)),
        )
        // 调机位的快捷键单独一组：打字时得停（`[` `-` `;` `,` 都是标点）
        .add_systems(
            Update,
            menu::tune_keys
                .run_if(in_state(AppState::Menu))
                .run_if(not(menu::typing_now)),
        )
        // 三步引导 + 改名字：两张"要打字"的界面都交给 egui 画（见 `egui_panels`）。
        // 自己用 Bevy UI 画的那版在这台机器上收不到 IME 事件，中文名打不进去。
        .add_plugins(bevy_egui::EguiPlugin::default())
        .init_resource::<onboard::Onboarding>()
        .init_resource::<egui_panels::PanelArt>()
        .add_systems(Startup, init_player_name)
        .add_systems(OnEnter(AppState::Menu), onboard::maybe_begin)
        // 兜底：真进了牌局就把没收尾的引导收掉（P1-12）
        .add_systems(
            OnEnter(AppState::Play),
            |mut onboarding: ResMut<onboard::Onboarding>| onboarding.abort(),
        )
        // egui 的界面要挂在它自己的 pass 里（挂在 Update 里那个 schedule 不会被初始化，
        // 报 "schedule EguiPrimaryContextPass was not found"）
        .add_systems(
            bevy_egui::EguiPrimaryContextPass,
            (egui_panels::setup_fonts, egui_panels::onboarding_ui)
                .chain()
                .run_if(in_state(AppState::Menu)),
        )
        // 加载界面：空中翻滚的牌 + 黑场淡入淡出
        .add_systems(Update, (loading::animate_tile, loading::apply_fade))
        // 按键脚本：验收时替玩家按键。它要**跨状态**跑（菜单里验"方向键会不会偷动镜头"，
        // 牌局里验"镜头按键还灵不灵"），而且必须排在菜单读键之前 ——
        // 菜单翻条读的是 `just_pressed`，晚一帧就什么都不发生
        .add_systems(
            PreUpdate,
            devhooks::scripted_keys.after(bevy::input::keyboard::keyboard_input_system),
        )
        // 下沉动画要跨状态跑（点「开始」的那一瞬间菜单就开始沉，牌也开始发）
        .add_systems(
            Update,
            (
                menu::sync_sideboard,
                devhooks::auto_back,
                devhooks::scripted_quit,
                devhooks::scripted_close,
            ),
        )
        .insert_resource(SceneMode::from_env())
        // 开机机位要在相机出生前就位（见 `menu::boot_camera` 的注释）
        .insert_resource(scene::BootCamera(menu::boot_camera()))
        // 聚光灯的影子用的是这张贴图（Bevy 走的是点光影子贴图数组），
        // 1024 对 2 cm 的牌来说 texel 太粗，配合小偏置会出锯齿；给到 2048
        .insert_resource(bevy::light::PointLightShadowMap { size: 2048 })
        // 方向光的影子也吃分辨率：牌的接触阴影全靠它
        .insert_resource(bevy::light::DirectionalLightShadowMap { size: 2048 })
        // 动作栏矩形表从启动就在（开局前没有按钮，但系统照样要能跑）
        .init_resource::<loading::FadeAlpha>()
        .init_resource::<loading::ExitAnim>()
        .init_resource::<ui::BarLayout>()
        .init_resource::<scene::CameraRig>()
        .init_resource::<scene::PanoRig>()
        .add_systems(
            Startup,
            (
                // 桌子/灯/相机这些同步读到内存的先摆好，同时挂上加载界面；
                // 牌局和 HUD 要等素材（见 boot）
                (scene::setup_table_scene, boot::setup_loading)
                    .chain()
                    .run_if(is_table),
                scene::setup_faces_scene.run_if(is_faces),
                scene::setup_shadow_scene.run_if(is_shadow),
            ),
        )
        .add_systems(
            Update,
            (boot::probe_scene, boot::boot_gate)
                .chain()
                .run_if(is_table),
        )
        .add_systems(
            Update,
            (
                // 两段链：Bevy 的 `chain()` 只支持到 20 个系统一组，拆开还是按顺序执行
                (
                    // 声音先起：这一帧的"声音还有多久"要影响下面的重建与 AI 节奏
                    audio::play_event_sounds,
                    audio::play_delayed_sfx,
                    audio::play_shuffle,
                    motion::tick_wall_taken,
                    motion::celebrate,
                    motion::update_sparks,
                    // 打牌那一家还在演（牌没落地 / 手牌没补完位）：响应先等着。
                    // 必须在 `ai_driver` 前面 —— 它是"落子"的那只手。
                    motion::claim_gate,
                    driver::ai_driver,
                    mechanism::sync_plates,
                    mechanism::plate_interaction,
                    chips::sync_chips,
                    chips::chip_interaction,
                    chips::animate_chips,
                    ui::sync_bar,
                    ui::update_bar_layout,
                )
                    .chain(),
                // 环境声跟着时间走（淡入、呼吸、让路），得每帧推一次；
                // 单独一组是因为上面那两串已经到 Bevy 的 20 元组上限了
                (
                    ambience::start_bed,
                    ambience::toggle_layers,
                    ambience::update_bed,
                )
                    .chain(),
                (sideboard::sync_plaque,).chain(),
                // 拍片用：`MJ3D_KONG_AT=<帧>` 在第 N 帧强推一次暗杠（近景才不会被跳过）
                (play::kong_at_frame,).chain(),
                (
                    ui::handle_clicks,
                    // 悬停/按压的外观反馈：跟点击判定共用 `BarLayout` 的矩形
                    ui::sync_button_look,
                    input::update_hover,
                    // 验收模式得紧跟在拾取后面：`update_hover` 每帧都会把 hover 重算成
                    // "光标下的牌"，排在后面的话刚摆好的悬停下一帧就被清掉（以前排在最末尾，
                    // 所以 MJ3D_DEMO_SELECT 的截图里其实从来没抬起来过）
                    input::demo_select,
                    input::click_select,
                    play::dump_replay,
                    driver::adjust_pace,
                    driver::adjust_mix,
                    driver::toggle_pause,
                    ui::sync_hud,
                    ui::sync_subtitle,
                    ui::sync_status,
                    play::log_result,
                    scene::animate_fireflies,
                    scene::camera_control,
                    // 近景：跟着 `camera_control` 之后写镜头，它写的是"基础机位"，
                    // 我们在它上面叠推入的权重
                    // 近景：跟 `camera_control` 抢镜头的还有脚本镜头，它排在最后，
                    // 演着的时候近景系统整个停手（不然杠一下就把路线打断）
                    (closeup::drive_closeup, closeup::trigger_closeups).run_if(cine::idle),
                    cine::drive_cine,
                    scene::pano_control,
                    scene::sync_hand_camera,
                )
                    .chain(),
            )
                .chain()
                .run_if(is_table)
                // 素材没到齐、`boot::boot_gate` 还没开局时，牌局相关的系统一个都不跑
                .run_if(resource_exists::<session::Live>)
                // **只有牌局态才跑**。回主菜单时这一局还留着（`Table` 资源在），
                // 但牌局的一切都得停手：
                //   - 方向键/鼠标：菜单拿它选条目，`camera_control` 又拿它转镜头 —— 两头抢；
                //   - 更要紧的是 `ai_driver` 不看状态：坐在菜单里它会自己把这一局打完
                //     （实测：Esc 回菜单后 3 秒内 AI 走了 75 手、还打完了一局）。
                .run_if(in_state(AppState::Play)),
        );

    // 桌面那套"把牌摆出来"的系统：**有局就跑，菜单里也跑**。
    //
    // 判据是 `resource_exists::<session::Live>`，**别自己写 `Option<Res<_>> -> bool`**：
    // 那种写法在 run condition 里等于"参数校验不过"，实测资源不在时依然判真
    // （探针系统照样跑）—— 假阳性比不写判据更危险（2026-11-19 实测）。
    //
    // | | 有局（`Live` 在） | 推进牌局（`in_state(Play)`） |
    // |---|---|---|
    // | 启动、有存档、停在菜单 | ✅ 桌上摆着那一局 | ❌ 不动 |
    // | 打牌 | ✅ | ✅ |
    // | 打牌中 Esc 回菜单 | ✅ 牌面冻住 | ❌ |
    // | 启动、没存档 | ❌ 空桌 | ❌ |
    //
    // 为什么单列一组：主菜单里桌面上已经有那一局（启动时就把存档读进来了，
    // 见 `session::preload_saved_session`），牌得摆出来才看得见；但推进牌局的那些
    // （AI、发牌、点击、镜头按键）一条都不能在菜单里跑 —— 那是上一条链的事。
    //
    // 顺序照抄原来在牌局链里的相对次序：重建 → 标记 → 入场/抬起 → 顶视滑动 → 写 Transform。
    // 额外钉两条："声音先起"（重建要用这一帧的 `AudioClock`）、"输入先落"
    // （`animate_lift` 读的是这一帧的悬停状态）。
    // 骰子：建一次资源（网格/材质/落地声），每局由 `toss_on_deal` 抛。
    // 单独一组：主链的元组已经到 Bevy 的上限（21 个），再塞会编译不过。
    app.add_systems(
        Update,
        (
            dice_scene::load_dice_assets,
            dice_scene::toss_on_deal,
            dice_scene::animate_dice,
        )
            .chain()
            .run_if(is_table)
            .run_if(in_state(AppState::Play)),
    );

    app.add_systems(
        Update,
        (
            // 调试布局按键要在重建之前落下来（它只改静态偏移 + 催 dirty）
            debug_layout::hotkeys,
            // 结算视图：点赢家那侧切换"牌河 / 成就牌"，得赶在重建之前
            settle::click_toggle_view,
            settle::drive_view_switch,
            // 换局收桌：先让旧的一桌沉下去，沉完才重建（新墙再从台呢下升起来）。
            // 两条都必须在 `sync_scene` 前面 —— 它是删牌的那只手
            motion::begin_round_change,
            motion::finish_round_change,
            // 门禁在收桌开始/结束的**同一帧**就要是对的：`sync_scene` 紧接着要用它决定
            // 这一帧能不能重建。所以这里再算一次（每帧两次，纯推导，代价是几个比较）。
            flow::update_gate,
            motion::sync_scene,
            // 标记跟着"牌落地"露出来：紧跟在重建后面，看的是那张牌的入场动画
            motion::sync_marker_visibility,
            motion::animate_entry,
            // 飞行体落地就收：它只是给手牌层演"飞过来"的那一段
            motion::despawn_landed_flyers,
            motion::animate_lift,
            // 顶视过渡里手牌往外滑：得赶在 `apply_pose` 之前把 `Pose.shift` 写进去
            scene::peek_hand_exit,
            motion::apply_pose,
        )
            .chain()
            .after(audio::play_event_sounds)
            .after(input::update_hover)
            .after(flow::advance)
            .run_if(is_table)
            .run_if(resource_exists::<session::Live>),
    );

    // 拍片用的"藏道具"：机关板 + 台呢上的洞 + 最新弃牌的箭头。
    // **必须排在设置可见性的那两条之后** —— `sync_plates` 每帧按局面翻板，
    // `sync_marker_visibility` 每帧跟着牌落地露箭头，先藏后设等于没藏。
    app.add_systems(
        Update,
        mechanism::hide_props
            .after(mechanism::sync_plates)
            .after(motion::sync_marker_visibility),
    );

    // 跟拍相机是**最终裁判**：它要在所有写主相机的系统之后跑。
    //
    // 放在 `Update` 里试过两次，都是"日志说跟拍开始了、画面还停在俯视" ——
    // `Update` 里写主相机的不止一个（游戏机位、近景推镜），谁最后写谁说了算，
    // 而那个顺序是隐式的。`PostUpdate` 是 Bevy 留给"这一帧最终的变换"的位置。
    app.add_systems(PostUpdate, cine::follow_flyer.run_if(cine::follows));

    if let Some(shot) = shot_from_env() {
        app.insert_resource(shot)
            .init_resource::<ShotState>()
            .add_systems(Update, shot_driver);
    }
    // 牌搭子说话：采集（事件里确认）、播放、让路、热键、设置生效。
    // **单独一组**：上面那条链已经是 20 元组上限了。
    //
    // 顺序有讲究：`tick` 要排在 `audio::play_event_sounds` 之后 ——
    // 它要看到这一帧刚响起来的念牌音，才能决定让不让路（`duck` 下一帧也补）。
    app.add_systems(
        Update,
        (
            audio::sync_mix,
            talk::tick,
            talk::duck,
            talk::sync_settings,
            talk::poll_heard,
            talk::scripted_say,
        )
            .after(audio::play_event_sounds)
            .run_if(is_table)
            .run_if(resource_exists::<session::Live>),
    );

    // 说话的两个热键**只在牌局里响应**：引导页/改名字要打字，拼音里的 T/V
    // 会静音牌搭子、甚至开麦上传（2026-11-26 检视 P1-1）
    app.add_systems(
        Update,
        (talk::toggle_mute, talk::push_to_talk)
            .run_if(in_state(AppState::Play))
            .run_if(is_table),
    );

    // 牌墙升起那一声单独一组：上面那条链已经是 20 元组上限，再加一个就编译不过
    // （Bevy 的元组只实现到 20）。排在重建之后 —— 同一帧填的绝对时刻才能同一帧用上。
    app.add_systems(
        Update,
        audio::play_wall_rise
            .after(motion::sync_scene)
            .run_if(is_table)
            .run_if(resource_exists::<session::Live>),
    );

    // 机关相关的系统单独一组（上面那串已经快到 Bevy 的 20 元组上限了）
    app.add_systems(
        Update,
        (
            // 机关板自己的两件事：翻面动画、方槽的显隐。**都不依赖牌局** ——
            // 以前它们跟着牌局跑，于是主菜单里（还没有 Table）四个方槽一直露着，
            // 空桌子上凭空多出三条缝（用户看到的就是这个）；回菜单时翻起来的
            // 记分板也放不回去。
            mechanism::animate_plates,
            mechanism::sync_holes,
            // 方位字/名牌的透明度也是这里给的 —— 没有牌局（主菜单）时给出厂色，
            // 不然它们在菜单里是全透明的
            plate::sync_table_labels,
        )
            .run_if(is_table),
    );
    app.add_systems(
        Update,
        (
            mechanism::debug_plate_faces,
            mechanism::sync_score_digits,
            settle::sync_totals,
        )
            // 这两样要读牌局（一局结束才翻上来），开局之前这张桌子还没有 Table
            .run_if(resource_exists::<session::Live>),
    );
    // 结算牌：一局结束后摆在赢家那一侧（荒庄摆一块宽的）
    app.add_systems(
        Update,
        (settle::sync_settle, settle::animate_settle)
            .chain()
            // 排在重建之后：门禁刚被刷新过，`sync_settle` 才不会在收桌开始时误删成就牌
            .after(motion::sync_scene)
            .run_if(is_table)
            .run_if(resource_exists::<session::Live>),
    );

    // 门禁：**每帧第一个算**。两条游戏链和结算牌的链都读它，所以它要排在它们前面。
    app.add_systems(
        Update,
        (flow::advance, flow::update_gate)
            .chain()
            .run_if(resource_exists::<crate::play::Table>)
            .before(audio::play_event_sounds)
            .before(debug_layout::hotkeys)
            .before(settle::sync_settle),
    );
    #[cfg(not(target_arch = "wasm32"))]
    app.add_systems(Update, (seq_shot, icon::set_window_icon));
    #[cfg(target_arch = "wasm32")]
    app.add_systems(Update, seq_shot);
    if let Some(pipe) = video::FramePipe::from_env() {
        app.insert_resource(pipe);
        app.add_systems(Update, (video::request_frames, video::exit_when_done));
    }
    app.init_resource::<FpsMeter>()
        .add_systems(Update, measure_fps);
    // 关窗口也要写盘：`AppExit` 的消息在这一帧最后才被处理，`OnExit(Play)` 等不到，
    // 所以挂在 `Last` 上抢先一步（用户实测："我退出游戏，然后再进入" —— 他点的是 X）
    // 点窗口的 X（`WindowCloseRequested`）先存一次：那条路上 `AppExit` 会在
    // 我们读它之后才发出来，只靠下面那条会漏
    app.add_systems(Last, session::save_on_window_close);
    app.add_systems(Last, session::save_on_exit);
    // 不管环境变量怎么设，都要挂上去：玩家可能在设置里把它调了（0 = 不封顶）
    app.add_systems(Last, frame_cap);
    if tuning::tuning().trace {
        app.add_systems(Update, log_stalls);
        app.add_systems(Update, motion::debug_anims);
    }
    if tuning::tuning().fps {
        app.add_systems(Update, fps_log);
    }
    // 实时调光：用户手动调灯（`MJ3D_LIGHT_TUNE=1`）。正常游戏不注册，
    // 连按键都不抢 —— 调灯时按 `,`/`.` 是"减/加这盏灯的强度"，别跟别的手感混在一起
    // 灯的状态**永远**由 `LightTuner` 这一份资源决定：每帧写回光源，不管调光模式开没开。
    //
    // 为什么不再"只在调光时生效"：那样就有两套值 —— 生成时一套（写死在 spawn_lights 里）、
    // 调光时一套（资源里），用户在游戏里调好的画面和默认画面不是同一个东西，
    // 而且一旦漏挂组件/拼错变量名，表现就是"参数改了没反应"。现在只有一份。
    app.insert_resource(scene::LightTuner::from_env())
        .add_systems(Update, scene::apply_light_tune);
    if scene::LightTuner::enabled() {
        // 调灯的按键跟牌局一样只在牌局态生效：主菜单里 `1..5`、`/`、`,`/`.`、方向键
        // 都可能被菜单占用（方向键选条目），两套别抢同一个键
        app.add_systems(
            Update,
            (scene::light_hotkeys, ui::sync_lamp_hud)
                .chain()
                .run_if(in_state(AppState::Play)),
        );
    }

    app.run();
}

/// 做到哪一步了：**加载 → 主菜单 → 牌局**。
///
/// 以前没有状态：素材一就绪就直接开局，连"要不要开这一局"都没得选。现在主菜单
/// 是桌子上的实物（`menu.rs`），开局由它触发。加载界面（`boot.rs`）自己还有一套
/// 更细的阶段机，它只管"素材到齐没有"，状态切换由这里收口。
#[derive(States, Default, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AppState {
    /// 加载界面还扣着（素材没到齐 / 3D 还没画出东西）
    #[default]
    Boot,
    /// 主菜单：一张空桌子
    Menu,
    /// 打牌
    Play,
}

/// 场景选择：`MJ3D_SCENE=faces` 是牌面验收墙，默认是开局局面。
#[derive(Resource, Clone, Copy, PartialEq, Eq)]
pub enum SceneMode {
    Table,
    Faces,
    /// 最小影子场景（跟 examples/shadow_probe.rs 一样），用来排查"影子为什么没有"
    Shadow,
}

impl SceneMode {
    fn from_env() -> Self {
        match std::env::var("MJ3D_SCENE").as_deref() {
            Ok("faces") => SceneMode::Faces,
            Ok("shadow") => SceneMode::Shadow,
            _ => SceneMode::Table,
        }
    }
}

/// 进主菜单时：没做过三步引导就弹出来。做完的那一下不再弹。
pub fn maybe_begin_onboarding(entry: Option<ResMut<onboard::Onboarding>>) {
    let Some(mut e) = entry else { return };
    if e.active || crate::settings::onboarded() {
        return;
    }
    e.begin();
}

/// 启动时把上次的名字读进全局（没有就用默认"王磊"）。
fn init_player_name() {
    if let Some(name) = crate::settings::player_name() {
        crate::player::set_name(&name);
    }
    info!(
        "玩家名字：{}（{}）",
        crate::player::name(),
        crate::player::surname()
    );
    // 输入法在 Wayland（text-input-v3）和 X11（XIM）下行为完全不同。
    // 排 IME 问题时先看这一行（2026-11-26 加的）。
    info!(
        "显示后端线索：WAYLAND_DISPLAY={:?} DISPLAY={:?} WINIT_UNIX_BACKEND={:?}",
        std::env::var("WAYLAND_DISPLAY").ok(),
        std::env::var("DISPLAY").ok(),
        std::env::var("WINIT_UNIX_BACKEND").ok()
    );
}

fn is_table(mode: Res<SceneMode>) -> bool {
    *mode == SceneMode::Table
}

fn is_faces(mode: Res<SceneMode>) -> bool {
    *mode == SceneMode::Faces
}

fn is_shadow(mode: Res<SceneMode>) -> bool {
    *mode == SceneMode::Shadow
}

// --- 截图与帧率 --------------------------------------------------------

/// 截图模式：`MJ3D_SHOT=/tmp/xx.png` 时渲染若干帧、截屏存盘、退出。
///
/// 这是验收脚本的眼睛 —— 没有截图，"窗口开起来了"就只能靠嘴说。
/// 帧数可用 `MJ3D_SHOT_FRAMES` 调，默认 600 —— 实测前一两百帧窗口还没真正出图，
/// 加了 SSAO/FXAA 之后首次编译着色器更慢，截早了会得到一张全黑的 PNG。
#[derive(Resource)]
pub struct Shot {
    path: String,
    delay: u32,
    frame: u32,
    /// `MJ3D_SHOT_END=1`：不看帧数，等一局真的打完再截。
    /// 回合制的牌局没法用帧数卡准 —— 自播一局几十秒，改个节奏参数就截在牌局中间。
    end: bool,
    requested: bool,
    /// 从第一帧到存档的耗时，用来算平均帧率
    elapsed: f64,
}

#[derive(Resource, Default)]
pub struct ShotState {
    saved: bool,
}

/// 帧率计：前 1 秒是预热（编译着色器、传贴图），不算数；之后才是稳态帧率。
#[derive(Resource, Default)]
pub struct FpsMeter {
    since_start: f64,
    total_frames: u32,
    steady_frames: u32,
    steady_time: f64,
}

impl FpsMeter {
    /// 启动到现在多久（秒）
    pub fn since_start(&self) -> f64 {
        self.since_start
    }

    pub fn total_frames(&self) -> u32 {
        self.total_frames
    }

    pub fn steady_fps(&self) -> Option<f64> {
        (self.steady_time > 0.1).then(|| self.steady_frames as f64 / self.steady_time)
    }
}

fn shot_from_env() -> Option<Shot> {
    let path = std::env::var("MJ3D_SHOT").ok()?;
    let delay = std::env::var("MJ3D_SHOT_FRAMES")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(600);
    Some(Shot {
        path,
        delay,
        frame: 0,
        end: std::env::var("MJ3D_SHOT_END").is_ok_and(|v| v != "0"),
        requested: false,
        elapsed: 0.0,
    })
}

/// 启动阶段卡在哪几帧。第一次出图之前有一两秒在编译着色器/传贴图，
/// 这几帧的 delta 是几百毫秒 —— 分不清"卡住了"还是"渲染错了"就没法查。
fn log_stalls(time: Res<Time>, mut frame: Local<u32>) {
    *frame += 1;
    if time.delta_secs() > 0.1 {
        info!("第 {} 帧卡了 {:.2} s", *frame, time.delta_secs());
    }
}

/// 帧率上限：这块游戏在 60 fps 以上只是多烧 CPU（回合制的牌桌没有高速运动）。
///
/// 为什么不在 `PresentMode` 上想办法：默认已经是 `Fifo`（vsync），但在 Wayland + NVIDIA
/// 上实测不封顶（这台机器跑到 ~150 fps，150% CPU）。所以用"睡到下一帧该来的时刻"
/// 这种最土的办法：把一帧的时间补到 `1/fps` 秒。
fn frame_cap(
    mut next: Local<Option<web_time::Instant>>,
    mut fps_logged: Local<Option<f32>>,
    prefs: Option<Res<crate::menu::MenuSettings>>,
) {
    // 玩家在设置里调过的赢；没调过用环境变量那档（默认 60）
    let from_settings = prefs.as_ref().and_then(|p| p.inner.fps_cap);
    let fps = from_settings.unwrap_or(tuning::tuning().fps_cap as f32);
    // 改了就说一声：日志里那句"生效设置"打的是环境变量那档，玩家调过以后它就不准了
    let last = fps_logged.get_or_insert(fps);
    if *last != fps {
        *last = fps;
        info!(
            "帧率上限：{}（{}）",
            if fps <= 0.0 {
                "不限制".to_string()
            } else {
                format!("{fps:.0}")
            },
            if from_settings.is_some() {
                "设置里调的"
            } else {
                "环境变量/默认"
            }
        );
    }
    if fps <= 0.0 {
        return;
    }
    let budget = std::time::Duration::from_secs_f32(1.0 / fps);
    let now = web_time::Instant::now();
    // 用绝对时刻排队，而不是"这一帧还剩多少"：用 delta 算会一帧睡满、一帧不睡，
    // 两帧对消，实际跑出来是一半的帧率（30 的设定跑出 47 fps，踩过）
    let next_frame = next.get_or_insert(now);
    if *next_frame > now {
        // web：`thread::sleep` 在 wasm 上直接 panic（"can't sleep"）。浏览器自己有
        // requestAnimationFrame 的节奏，不需要我们再睡；帧率上限在 web 上先不生效。
        #[cfg(not(target_arch = "wasm32"))]
        std::thread::sleep(*next_frame - now);
        *next_frame += budget;
    } else {
        // 已经落后了（加载、卡顿）：从这一帧重新排队，别追帧
        *next_frame = now + budget;
    }
}

fn measure_fps(time: Res<Time>, mut meter: ResMut<FpsMeter>) {
    let dt = time.delta_secs_f64();
    meter.since_start += dt;
    meter.total_frames += 1;
    if meter.since_start > 1.0 {
        meter.steady_frames += 1;
        meter.steady_time += dt;
    }
}

fn fps_log(
    meter: Res<FpsMeter>,
    windows: Query<&Window, With<bevy::window::PrimaryWindow>>,
    mut starving: Local<bool>,
) {
    let Some(fps) = meter.steady_fps() else {
        return;
    };
    let w = windows.single().ok();
    if meter.total_frames.is_multiple_of(60) {
        info!(
            "fps ≈ {fps:.0}（焦点={:?} 可见={:?} 尺寸={:?}）",
            w.map(|w| w.focused),
            w.map(|w| w.visible),
            w.map(|w| (w.width(), w.height()))
        );
    }
    // 帧率远低于上限 = 合成器根本没在给我们帧回调（2026-11-17 踩过一次：
    // Wayland 下 `wl_callback.done` 只来 ~5 次/秒，整个游戏被压到 7 fps）。
    // 这时候关阴影、关牌面、换 present mode 都没用 —— 只能从合成器那边解决。
    let cap = tuning::tuning().fps_cap as f64;
    if cap > 0.0 && fps < cap * 0.5 && meter.since_start() > 5.0 && !*starving {
        *starving = true;
        warn!(
            "帧率只有 {fps:.0} fps（上限 {cap:.0}）：不是渲染能力不够 —— 关阴影、关牌面、\
             挂在加载界面都测过，一律这个数。先跑 \
             `nvidia-smi --query-gpu=pstate,clocks.sm,clocks.mem --format=csv` 看显卡是不是\
             被压在待机频率（显存 810 MHz 时这张桌子会从 6.6 ms 变成 143 ms）；\
             再排窗口被遮挡 / 合成器卡住。详见 docs/PLAN.md 24.12–24.14"
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn shot_driver(
    mut commands: Commands,
    shot: Option<ResMut<Shot>>,
    state: Option<Res<ShotState>>,
    table: Option<Res<crate::play::Table>>,
    time: Res<Time>,
    meter: Res<FpsMeter>,
    capturing: Query<Entity, With<Capturing>>,
    mut after_end: Local<u32>,
) {
    let (Some(mut shot), Some(state)) = (shot, state) else {
        return;
    };
    shot.elapsed += time.delta_secs_f64();

    if state.saved {
        // 存完盘再等几帧才退：抓着"刚渲染完的那一帧"立刻退，退出时偶尔会踩到
        // 渲染世界还没收尾的状态（实测 SIGSEGV）。等几帧就没再出现过。
        shot.frame += 1;
        if shot.frame < shot.delay + 20 {
            return;
        }
        let steady = meter
            .steady_fps()
            .map(|f| format!("{f:.0} fps"))
            .unwrap_or_else(|| "—".into());
        info!(
            "截图完成：{} 帧 / {:.2} s，稳态帧率 {steady}",
            shot.frame, shot.elapsed
        );
        commands.write_message(AppExit::Success);
        return;
    }
    if !shot.requested {
        shot.frame += 1;
        // 等一局结束：判的是引擎的 `Phase::Ended`，不是画面上的停留时间。
        // 结束之后再数 45 帧（60 fps 下约 0.75 s）才截 —— 结算的东西要在这一帧之前生出来。
        let ready = if shot.end {
            let ended = table
                .as_deref()
                .is_some_and(|t| t.game.phase == majiang_core::engine::Phase::Ended);
            if ended {
                *after_end += 1;
            }
            *after_end >= 45
        } else {
            shot.frame >= shot.delay
        };
        if ready {
            shot.requested = true;
            commands
                .spawn(Screenshot::primary_window())
                .observe(save_to_disk(shot.path.clone()))
                .observe(|_: On<ScreenshotCaptured>, mut state: ResMut<ShotState>| {
                    state.saved = true;
                });
        }
        return;
    }
    // 截屏请求丢出去了但一直没存下来：别无限等，直接退出让脚本发现没图。
    if capturing.is_empty() && shot.elapsed > 30.0 {
        warn!("截图没有存下来，放弃等待");
        commands.write_message(AppExit::Success);
    }
}

/// 连拍：`MJ3D_SEQ_DIR=/tmp/x MJ3D_SEQ_FROM=200 MJ3D_SEQ_N=40` 逐帧截图。
///
/// 为什么留着：位置/亮度这类"连续量"的 bug（瞬间消失、闪一下、跳一帧）单帧截图验不出来，
/// 必须一帧一帧比。跟 `MJ3D_SHOT` 不冲突（那个是一次性的验收图）。
fn seq_shot(mut commands: Commands, mut state: Local<(bool, u32)>, mut frame: Local<u32>) {
    *frame += 1;
    let Ok(dir) = std::env::var("MJ3D_SEQ_DIR") else {
        return;
    };
    let from: u32 = std::env::var("MJ3D_SEQ_FROM")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(0);
    let n: u32 = std::env::var("MJ3D_SEQ_N")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(30);
    if !state.0 && *frame >= from {
        state.0 = true;
        info!("连拍开始：第 {} 帧", *frame);
    }
    if !state.0 || state.1 >= n {
        return;
    }
    let path = format!("{dir}/f{:04}.png", *frame);
    state.1 += 1;
    commands
        .spawn(Screenshot::primary_window())
        .observe(save_to_disk(path));
}

/// 第一帧画出来之后，把 `document.title` 改成 `paidazi-ready`。
///
/// 页面那头靠它决定何时撤掉"加载中"的盖板：**50 MB 的 wasm 在手机 WebView 里
/// 编译要十几秒**，按固定 800ms 撤盖板只会得到一块黑屏（2026-12-05 用户报的）。

/// 一帧里 wasm 逻辑花了多少毫秒（`First` 打点、`Last` 收尾）。
///
/// 20 fps 的时候，cpu=45ms 说明是逻辑在拖，cpu=8ms 说明是 GPU/合成在拖 ——
/// 这两个结论对应的改法完全相反，猜不起。
#[cfg(target_arch = "wasm32")]
#[derive(Resource, Default)]
pub struct FrameCpu {
    pub last_ms: f32,
    pub smooth_ms: f32,
}

#[cfg(target_arch = "wasm32")]
#[derive(Resource, Default)]
struct FrameMark(Option<web_time::Instant>);

#[cfg(target_arch = "wasm32")]
fn frame_mark(mut mark: ResMut<FrameMark>) {
    mark.0 = Some(web_time::Instant::now());
}

#[cfg(target_arch = "wasm32")]
fn frame_measure(mark: Res<FrameMark>, mut cpu: ResMut<FrameCpu>) {
    let Some(t0) = mark.0 else {
        return;
    };
    let ms = t0.elapsed().as_secs_f32() * 1000.0;
    cpu.last_ms = ms;
    // 滑动平均，屏幕上的数别抖
    cpu.smooth_ms = if cpu.smooth_ms == 0.0 {
        ms
    } else {
        cpu.smooth_ms * 0.9 + ms * 0.1
    };
}

/// web 上"这张贴图想要什么采样方式 / 要不要 sRGB"的登记表。
///
/// 桌面走 `Image::from_buffer` 可以在加载那一刻把 sampler 定死；web 只能
/// `asset_server.load()`，加载器不给逐图 sampler。于是加载时登记、加载完再由
/// `web_texture_settings` 补写 —— 不补的话台呢（UV 4×4）会被 ClampToEdge 拉成
/// 一条条竖纹，法线贴图也会被当成 sRGB。
#[cfg(target_arch = "wasm32")]
static WEB_TEXTURE_SETTINGS: std::sync::OnceLock<std::sync::Mutex<Vec<(String, bool, bool)>>> =
    std::sync::OnceLock::new();

#[cfg(target_arch = "wasm32")]
pub(crate) fn web_note_texture_settings(rel: &str, srgb: bool, repeat: bool) {
    let list = WEB_TEXTURE_SETTINGS.get_or_init(|| std::sync::Mutex::new(Vec::new()));
    let mut list = list.lock().unwrap();
    let entry = (rel.to_string(), srgb, repeat);
    if !list.contains(&entry) {
        list.push(entry);
    }
}

/// 把登记过的贴图设置补上（等图真的加载出来再改，否则改了也会被覆盖）。
#[cfg(target_arch = "wasm32")]
fn web_texture_settings(
    server: Res<AssetServer>,
    mut images: ResMut<Assets<Image>>,
    mut done: Local<bool>,
) {
    if *done {
        return;
    }
    let Some(list) = WEB_TEXTURE_SETTINGS.get() else {
        return;
    };
    let entries = list.lock().unwrap().clone();
    if entries.is_empty() {
        return;
    }
    let mut all_ready = true;
    for (rel, srgb, repeat) in entries {
        let handle: Handle<Image> = server.load(rel.clone());
        let Some(mut image) = images.get_mut(&handle) else {
            all_ready = false; // 还没加载出来，下一帧再来
            continue;
        };
        if repeat {
            image.sampler =
                bevy::image::ImageSampler::Descriptor(bevy::image::ImageSamplerDescriptor {
                    address_mode_u: bevy::image::ImageAddressMode::Repeat,
                    address_mode_v: bevy::image::ImageAddressMode::Repeat,
                    address_mode_w: bevy::image::ImageAddressMode::Repeat,
                    mag_filter: bevy::image::ImageFilterMode::Linear,
                    min_filter: bevy::image::ImageFilterMode::Linear,
                    mipmap_filter: bevy::image::ImageFilterMode::Linear,
                    // **必须显式给**：`ImageSamplerDescriptor::linear()` 里
                    // `anisotropy_clamp` 是 1。只写 `..linear()` 等于把各向异性关掉 ——
                    // 45° 俯角、4×4 铺分的台呢会糊成一条条横纹（用户 2026-12-05
                    // 报的"左侧和上侧条纹"就是这个）。
                    anisotropy_clamp: 16,
                    ..bevy::image::ImageSamplerDescriptor::linear()
                });
        }
        if !srgb
            && image.texture_descriptor.format
                == bevy::render::render_resource::TextureFormat::Rgba8UnormSrgb
        {
            image.texture_descriptor.format =
                bevy::render::render_resource::TextureFormat::Rgba8Unorm;
        }
    }
    *done = all_ready;
}

/// 调页面上挂着的 JS 函数（`window.<name>(arg)`）。
///
/// 排行榜这类东西全在页面的 `window.toy` 上（B站 的 JS SDK），Rust 这边只需要在
/// 局终时敲一下门：赢没赢由引擎说了算，上报和 UI 由页面做。
#[cfg(target_arch = "wasm32")]
pub(crate) fn web_call(name: &str, arg: bool) {
    use wasm_bindgen::JsCast;
    let Some(win) = web_sys::window() else {
        return;
    };
    let Ok(f) = js_sys::Reflect::get(&win, &wasm_bindgen::JsValue::from_str(name)) else {
        return;
    };
    let Ok(f) = f.dyn_into::<js_sys::Function>() else {
        return;
    };
    let _ = f.call1(
        &wasm_bindgen::JsValue::NULL,
        &wasm_bindgen::JsValue::from_bool(arg),
    );
}

/// 一局打完就把结果告诉页面（`paidaziRoundEnd(won)`），由页面累计胜局并上报榜单。
///
/// `round_ended` 在整局里一直是 true，用 `reported` 本地标志保证一局只报一次；
/// 换局时引擎会把它清回 false，标志跟着复位。
#[cfg(target_arch = "wasm32")]
fn web_report_round(table: Option<Res<crate::play::Table>>, mut reported: Local<bool>) {
    let Some(table) = table else {
        return;
    };
    if !table.game.round_ended {
        *reported = false;
        return;
    }
    if *reported {
        return;
    }
    *reported = true;
    let won = matches!(
        &table.game.result,
        Some(majiang_core::engine::RoundResult::Win(w)) if w.seat == 0
    );
    web_call("paidaziRoundEnd", won);
}

/// web 调试条：把"窗口 / 光标 / 拾取 / 帧率"写进页面的 `#dbg`。
///
/// 浏览器和手机 WebView 里没有终端可看，用户也不是开发者 —— 出事时唯一能拿到的
/// 证据就是屏幕上这一行字。页面只在 `?dbg=1` 或预览路径里建那个元素，
/// 正式包上这块 DOM 不存在，这里每帧就是一次 `getElementById` 查空。
#[cfg(target_arch = "wasm32")]
fn web_hud(
    time: Res<Time>,
    state: Res<State<AppState>>,
    windows: Query<&Window, With<bevy::window::PrimaryWindow>>,
    cameras: Query<(&Camera, &GlobalTransform), Without<crate::boot::WarmProbeCamera>>,
    tiles: Query<(Entity, &crate::scene::TileView, Has<crate::motion::InHand>)>,
    gate: Res<crate::flow::BoardGate>,
    table: Option<Res<crate::play::Table>>,
    plate: Option<Res<crate::mechanism::PlateFocus>>,
    voice: Option<Res<crate::audio::VoiceBank>>,
    cpu: Res<FrameCpu>,
    sinks: Query<&bevy::audio::AudioSink>,
    meshes: Query<(
        &bevy::render::mesh::Mesh3d,
        &bevy::camera::visibility::ViewVisibility,
    )>,
    volume: Option<Res<bevy::audio::GlobalVolume>>,
    mut acc: Local<f32>,
    mut frames: Local<u32>,
    mut last_state: Local<Option<AppState>>,
) {
    *frames += 1;
    *acc += time.delta_secs();
    if *acc < 0.25 {
        return;
    }
    let fps = *frames as f32 / *acc;
    *acc = 0.0;
    *frames = 0;

    let Ok(window) = windows.single() else {
        return;
    };
    // 状态切换记进 localStorage（崩溃后能复盘：压根没进牌局，还是进了以后才崩）
    if *last_state != Some(*state.get()) {
        *last_state = Some(*state.get());
        web_progress(&format!("st={:?}", state.get()));
    }
    let mut text = format!(
        "st={:?} fps={:.0} win={:.0}x{:.0} sf={:.2}",
        state.get(),
        fps,
        window.width(),
        window.height(),
        window.scale_factor()
    );
    let cursor = window.cursor_position();
    text.push_str(&match cursor {
        Some(c) => format!(" cur={:.0},{:.0}", c.x, c.y),
        None => " cur=-".to_string(),
    });
    // 手牌张数：点一下少一张，才算"真的打出去了"（只看 hover 会被骗）
    let (css_w, css_h) = web_canvas_css_size();
    text.push_str(&format!(" css={css_w:.0}x{css_h:.0}"));
    // 机关板悬停：手机上"点机关没反应"要分清是没拾取到，还是拾取到了没落子
    text.push_str(&format!(
        " plate={:?}",
        plate.as_ref().and_then(|p| p.hovered)
    ));
    let visible = meshes.iter().filter(|(_, vis)| vis.get()).count();
    text.push_str(&format!(" meshes={}/{}", visible, meshes.iter().count()));
    text.push_str(&format!(" cpu={:.1}ms", cpu.smooth_ms));
    // 念牌库建起来没有 / 现在有几条念牌在放
    // `sk` = 真正挂上 sink 的音频条数（0 就是 rodio 没开出声卡/流）
    text.push_str(&format!(
        " vb={} sk={} gv={:.2}",
        voice.as_ref().map_or(0, |v| v.seat_count()),
        sinks.iter().count(),
        volume.as_ref().map_or(0.0, |v| v.volume.to_linear()),
    ));
    let hand: u32 = table.map_or(0, |t| {
        t.game.players[0].hand.iter().map(|n| *n as u32).sum()
    });
    text.push_str(&format!(
        " gate={} stage={:?} h0={} hov={:?}",
        gate.input as u8,
        gate.stage,
        hand,
        crate::input::pick_own_hand(&windows, &cameras, &tiles)
    ));
    // 每台相机单独报：光标能不能转成射线、射线打到了几张牌。
    // "拾取没反应"要分清是坐标错、相机错，还是牌本来就点不得。
    if let Some(c) = cursor {
        for (i, (camera, tf)) in cameras.iter().enumerate() {
            match camera.viewport_to_world(tf, c) {
                Ok(ray) => {
                    let hits = tiles
                        .iter()
                        .filter(|(_, view, _)| {
                            crate::input::ray_hits_tile(
                                &ray,
                                &crate::input::settled_transform(view),
                            )
                            .is_some()
                        })
                        .count();
                    text.push_str(&format!(" cam{i}=hit{hits}"));
                }
                Err(_) => text.push_str(&format!(" cam{i}=err")),
            }
        }
    }
    let Some(doc) = web_sys::window().and_then(|w| w.document()) else {
        return;
    };
    let Some(el) = doc.get_element_by_id("dbg") else {
        return;
    };
    if let Some(el) = wasm_bindgen::JsCast::dyn_into::<web_sys::HtmlElement>(el).ok() {
        let _ = el.set_inner_text(&text);
    }
}

/// 往 `localStorage` 记一条进度（`boot` / `st=Play` / `PANIC …`）。
///
/// 手机 WebView 里一崩就是一片白，console 拿不到、devtools 也没有 —— 但数据还留在
/// localStorage 里，下次打开页面第一行就能看到上次跑到哪。只留最近 12 条。
/// 画布在页面上的 CSS 尺寸（逻辑像素）。
///
/// 手机上必需：Bevy 的窗口逻辑尺寸和 canvas 的 CSS 盒子**不是 1:1**（`dpr ≠ 1` 时
/// winit 报上来的物理尺寸就是 CSS 尺寸，Bevy 再除以 dpr，于是 780 宽的屏在 Bevy
/// 眼里只有 284）。指针事件给的却是 CSS 像素，直接喂给相机就是错的 —— 拿这个比例
/// 折一下才对齐。
#[cfg(target_arch = "wasm32")]
pub(crate) fn web_canvas_css_size() -> (f32, f32) {
    let Some(doc) = web_sys::window().and_then(|w| w.document()) else {
        return (0.0, 0.0);
    };
    let Some(el) = doc.get_element_by_id("bevy") else {
        return (0.0, 0.0);
    };
    let Ok(canvas) = wasm_bindgen::JsCast::dyn_into::<web_sys::HtmlCanvasElement>(el) else {
        return (0.0, 0.0);
    };
    (canvas.client_width() as f32, canvas.client_height() as f32)
}

#[cfg(target_arch = "wasm32")]
pub(crate) fn web_progress(mark: &str) {
    const KEY: &str = "paidazi.progress";
    let Some(storage) = web_sys::window().and_then(|w| w.local_storage().ok().flatten()) else {
        return;
    };
    let prev = storage.get_item(KEY).ok().flatten().unwrap_or_default();
    let mut marks: Vec<&str> = prev.split(' ').filter(|s| !s.is_empty()).collect();
    marks.push(mark);
    if marks.len() > 12 {
        marks.drain(0..marks.len() - 12);
    }
    let _ = storage.set_item(KEY, &marks.join(" "));
}

/// 加载进度写进 localStorage，每跨过 25% 记一条。
///
/// 用静态计数器而不是系统参数：`boot_gate` 已经 16 个参数了，再加 Bevy 就不认了。
#[cfg(target_arch = "wasm32")]
pub(crate) fn web_progress_load(done: usize, total: usize) {
    use std::sync::atomic::{AtomicU32, Ordering};
    static LAST: AtomicU32 = AtomicU32::new(0);
    if total == 0 {
        return;
    }
    let pct = (done * 100 / total) as u32;
    let last = LAST.load(Ordering::Relaxed);
    if pct >= last + 25 {
        LAST.store(pct / 25 * 25, Ordering::Relaxed);
        web_progress(&format!("load {done}/{total}"));
    }
}

#[cfg(target_arch = "wasm32")]
fn web_ready(mut done: Local<bool>) {
    if *done {
        return;
    }
    *done = true;
    if let Some(doc) = web_sys::window().and_then(|w| w.document()) {
        let _ = doc.set_title("paidazi-ready");
    }
}
