//! 主菜单：一张空桌子，桌上摆着实物。
//!
//! 用户 2026-11-18 定的形制："空桌上摆实物" —— 镜头对着一张空桌子，桌心一块
//! 黑漆招牌，下面一排小牌子，再下面几颗象牙钮。点「开始」直接洗牌发牌，不换场。
//!
//! 所以这里**没有屏幕上的菜单**：全是桌子上的实体，跟结算牌、机关钮同一个语言
//! （黑漆 + 朱漆字 / 象牙钮）。拾取也不引 picking 插件：射线打到物体顶面，看落点
//! 是不是在矩形里 —— 跟 `chips.rs` 那套一模一样。
//!
//! 屏幕上的东西只有一样：改音量/节奏时那行临时读数。音量是**听**出来的，没有数字
//! 看不出按没按动；而且游戏里本来就有同一块读数（左上角那块小牌），不算新发明。
//!
//! 状态：`crate::AppState::Menu`。进出交给 `OnEnter/OnExit`，离场是"沉进台呢下面"。

use bevy::prelude::*;
use bevy::window::PrimaryWindow;

use crate::audio::Mix;
use crate::chips;
use crate::driver::Prefs;
use crate::scene::TABLE_TOP_Y;
use crate::settings;
use crate::tuning::tuning;

// --- 尺寸与摆位（全部米）------------------------------------------------

/// 招牌：260 × 88 mm，厚 10 mm
const TITLE_W: f32 = 0.300;
const TITLE_H: f32 = 0.100;
const TITLE_T: f32 = 0.010;
const TITLE_Z: f32 = -0.130;

/// 规矩牌：62 × 44 mm，一排四块
const RULE_W: f32 = 0.072;
const RULE_H: f32 = 0.050;
const RULE_T: f32 = 0.010;
const RULE_PITCH: f32 = 0.082;
/// 选中那块抬起来多少（配合另一张"象牙字 + 铜边"的面）
const RULE_LIFT: f32 = 0.0025;

/// 中排的 z（规矩牌 / 设置钮共用这一排）
const MID_Z: f32 = 0.050;

/// 象牙钮：跟游戏里的筹码同一套网格（50 × 50 × 14 mm）
const CHIP_T: f32 = chips::CHIP_T;
/// 菜单上的象牙钮比游戏里的筹码大一圈：这是"按了才开局"的那颗，手要够得着
const CHIP_W: f32 = 0.068;
const CHIP_PITCH: f32 = 0.084;
const BUTTON_Z: f32 = 0.230;

/// 悬停抬多少、按下沉多少：跟筹码那套一致（是同一双手在按）
const HOVER_LIFT: f32 = 0.0022;
const PRESS_SINK: f32 = 0.0012;

/// 离场下沉多久（秒）
const SINK_SECS: f32 = 0.30;

/// 四套规矩：`(引擎里的键, 牌面上的字)`
pub const RULES: [(&str, &str); 4] = [
    ("shanxi", "山西"),
    ("taiyuan", "太原"),
    ("yuci", "榆次"),
    ("changzhi", "长治"),
];

// --- 动作与组件 ---------------------------------------------------------

/// 菜单里能点的一个动作。跟游戏里的 `ButtonAction` 分开：那个是"打牌时能做什么"。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum MenuAction {
    Start,
    /// 打开/收起设置页（这颗钮的字会在「设置 ↔ 返回」之间换）
    Settings,
    Quit,
    /// 选哪套规矩（`RULES` 的下标）
    Rule(usize),
    VolumeDown,
    VolumeUp,
    PaceDown,
    PaceUp,
}

/// 菜单里的 3D 实物都挂这个：离场时一起沉下去、沉完一起删
#[derive(Component)]
pub struct MenuRoot;

/// 可点的实物。`half` 是俯视投影的半宽/半深（拾取用矩形，不做网格求交）
#[derive(Component)]
pub struct MenuButton {
    pub action: MenuAction,
    pub half: Vec2,
    /// 静止时的 y（悬停/按下都在这上面叠偏移）
    pub rest_y: f32,
}

/// 这一排东西在哪一页：0 = 规矩、1 = 设置、2 = 两页都在（「设置/返回」那颗钮）
#[derive(Component)]
pub struct MenuPage(pub u8);

/// 一块规矩牌（标记：`MenuButton.action` 里已经带了是第几套）
#[derive(Component)]
pub struct RulePlaque;

/// 规矩牌的牌面（换材质 = 换"选中/没选中"）
#[derive(Component)]
pub struct RuleFace(pub usize);

/// 「设置」那颗钮的牌面 —— 进设置页以后换成「返回」
#[derive(Component)]
pub struct SettingsFace;

/// 屏幕上的临时读数（改音量/节奏时亮两秒）：外层容器
#[derive(Component)]
pub struct MenuToast;

/// 那块小牌上的字
#[derive(Component)]
pub struct MenuToastText;

/// 正在沉下去
#[derive(Component)]
pub struct Sinking {
    t: f32,
}

/// 当前光标压在哪颗钮上
#[derive(Resource, Default)]
pub struct MenuFocus {
    pub hovered: Option<(MenuAction, f32)>,
}

/// 菜单的选择：规矩、第几页、临时读数。**跨菜单会话保留**，所以是全局资源
#[derive(Resource, Default)]
pub struct MenuChoice {
    pub rule: usize,
    pub page: u8,
    /// `(文案, 还剩几秒)`
    pub toast: Option<(String, f32)>,
}

impl MenuChoice {
    /// 选中那套规矩在 `Rules::preset` 里的键
    pub fn rule_key(&self) -> &'static str {
        RULES[self.rule.min(RULES.len() - 1)].0
    }

    fn say(&mut self, text: impl Into<String>) {
        self.toast = Some((text.into(), 2.0));
    }
}

/// 菜单用到的材质/网格，启动时建一次
#[derive(Resource)]
pub struct MenuAssets {
    title: Handle<StandardMaterial>,
    /// `[没选, 选中] × 四套规矩`
    rule: [Vec<Handle<StandardMaterial>>; 2],
    /// 每颗象牙钮的牌面
    chips: Vec<(MenuAction, Handle<StandardMaterial>)>,
    /// 「返回」那颗钮的牌面
    back: Handle<StandardMaterial>,
    /// 象牙底（不带字）
    ivory: Handle<StandardMaterial>,
    /// 牌身那块浅木（跟结算牌同一块料）
    wood: Handle<StandardMaterial>,
    font: Handle<Font>,
    /// 象牙钮的牌身（圆角方块，比游戏里的筹码大一圈）
    body: Handle<Mesh>,
    /// 象牙钮的牌面（正方形面片，UV 干净地铺满 0..1）
    face: Handle<Mesh>,
}

fn chip_material(
    mats: &mut Assets<StandardMaterial>,
    server: &AssetServer,
    label: &str,
) -> Handle<StandardMaterial> {
    mats.add(StandardMaterial {
        base_color_texture: Some(server.load(format!("labels/{label}.png"))),
        // 跟 `chips.rs` 同一套：贴图是"白底 + 墨"的乘色图
        base_color: Color::srgb(0.90, 0.90, 0.87),
        perceptual_roughness: 0.28,
        clearcoat: 0.40,
        clearcoat_perceptual_roughness: 0.2,
        ..default()
    })
}

/// 启动时把贴图挂上（`AssetServer` 按路径去重，跟游戏里那批是同一份）
pub fn setup_assets(
    mut commands: Commands,
    server: Res<AssetServer>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut meshes: ResMut<Assets<Mesh>>,
) {
    let lacquer = |mats: &mut Assets<StandardMaterial>, path: String| {
        mats.add(StandardMaterial {
            base_color_texture: Some(server.load(path)),
            base_color: Color::WHITE,
            // 贴图四周是透明的：黑漆面板嵌在木头上，露出来的木边由牌身给
            alpha_mode: AlphaMode::Blend,
            cull_mode: None,
            perceptual_roughness: 0.42,
            clearcoat: 0.25,
            ..default()
        })
    };
    let title = lacquer(&mut materials, "textures/labels/menu_title.png".into());
    let rule = [0, 1].map(|on| {
        let suffix = if on == 1 { "on" } else { "off" };
        RULES
            .iter()
            .map(|(_, name)| {
                lacquer(
                    &mut materials,
                    format!("textures/labels/menu_rule_{name}_{suffix}.png"),
                )
            })
            .collect::<Vec<_>>()
    });
    let ivory = materials.add(StandardMaterial {
        base_color: Color::srgb(0.90, 0.90, 0.87),
        perceptual_roughness: 0.22,
        clearcoat: 0.45,
        clearcoat_perceptual_roughness: 0.18,
        ..default()
    });
    // 浅木 `#B08A56`：跟 `settle.rs` 那块牌身同一个颜色（那边的常量是私有的，
    // 两处都改了才算改 —— 记在这儿，别再各调各的）
    let wood = materials.add(StandardMaterial {
        base_color: Color::srgb(0.69, 0.54, 0.34),
        perceptual_roughness: 0.62,
        ..default()
    });
    let mut chips = Vec::new();
    for (action, label) in [
        (MenuAction::Start, "开始"),
        (MenuAction::Settings, "设置"),
        (MenuAction::Quit, "退出"),
        (MenuAction::VolumeDown, "音量−"),
        (MenuAction::VolumeUp, "音量＋"),
        (MenuAction::PaceDown, "节奏−"),
        (MenuAction::PaceUp, "节奏＋"),
    ] {
        chips.push((action, chip_material(&mut materials, &server, label)));
    }
    // 钮的牌身复用筹码那条路（牌的圆角盒非等比缩放），只是放大到 `CHIP_W`
    let body = meshes.add(crate::scene::scaled_mesh(
        crate::tile_mesh::body_mesh(),
        Vec3::new(CHIP_W / 0.026, CHIP_W / 0.036, CHIP_T / 0.020),
    ));
    let face = meshes.add(Rectangle::new(CHIP_W * 0.995, CHIP_W * 0.995).mesh());
    commands.insert_resource(MenuAssets {
        title,
        rule,
        chips,
        back: chip_material(&mut materials, &server, "返回"),
        ivory,
        wood,
        font: server.load("fonts/NotoSansSC-Medium.ttf"),
        body,
        face,
    });
    // 玩家设置得在菜单里就能调，所以这几份资源**开局之前**就得在
    let mut choice = MenuChoice::default();
    // 截图验收：`MJ3D_MENU_PAGE` / `MJ3D_MENU_RULE` 直接摆成某一页、选中某一套
    let t = crate::tuning::tuning();
    if let Some(page) = t.menu_page {
        choice.page = page.min(1);
    }
    if let Some(rule) = t.menu_rule {
        choice.rule = rule.min(RULES.len() - 1);
    }
    commands.insert_resource(choice);
    commands.init_resource::<MenuFocus>();
    commands.insert_resource(Prefs(settings::load()));
    commands.insert_resource(Mix::default());
}

impl MenuAssets {
    fn chip_face(&self, action: MenuAction) -> Handle<StandardMaterial> {
        self.chips
            .iter()
            .find(|(a, _)| *a == action)
            .map(|(_, m)| m.clone())
            .unwrap_or_else(|| self.ivory.clone())
    }
}

// --- 摆桌子 -------------------------------------------------------------

/// 一块"木牌"：浅木牌身 + 一张烘好的面（四周透明，露出木边）。
///
/// 跟结算牌同一个做法（`settle.rs`）：`Cuboid` 当牌身，面是一张 `Plane3d` 贴在
/// 顶面上 —— 平躺的牌子不需要 UV 校正。
///
/// 返回 `(牌子, 牌面)`：牌面要单独改材质（选中态），所以两个实体都得拿到。
#[allow(clippy::too_many_arguments)]
fn spawn_plaque(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    face: Handle<StandardMaterial>,
    at: Vec3,
    w: f32,
    h: f32,
    t: f32,
    wood: &Handle<StandardMaterial>,
) -> (Entity, Entity) {
    let mut face_entity = Entity::PLACEHOLDER;
    let mut entity = commands.spawn((
        MenuRoot,
        Mesh3d(meshes.add(Cuboid::new(w, t, h))),
        MeshMaterial3d(wood.clone()),
        Transform::from_translation(at + Vec3::Y * (t * 0.5)),
        Visibility::default(),
    ));
    entity.with_children(|parent| {
        face_entity = parent
            .spawn((
                Mesh3d(meshes.add(Plane3d::default().mesh().size(w - 0.0006, h - 0.0006))),
                MeshMaterial3d(face),
                Transform::from_xyz(0.0, t * 0.5 + 0.0002, 0.0),
            ))
            .id();
    });
    (entity.id(), face_entity)
}

/// 一颗象牙钮（复用筹码的网格：圆角方块，牌面朝上）
fn spawn_chip(
    commands: &mut Commands,
    assets: &MenuAssets,
    action: MenuAction,
    at: Vec3,
    face: Handle<StandardMaterial>,
    page: u8,
) -> (Entity, Entity) {
    let mut face_entity = Entity::PLACEHOLDER;
    let mut entity = commands.spawn((
        MenuRoot,
        MenuButton {
            action,
            half: Vec2::splat(CHIP_W * 0.5),
            rest_y: at.y,
        },
        MenuPage(page),
        Transform::from_translation(at).with_rotation(chips::chip_rotation()),
        Visibility::default(),
    ));
    entity.with_children(|parent| {
        parent.spawn((
            Mesh3d(assets.body.clone()),
            MeshMaterial3d(assets.ivory.clone()),
        ));
        face_entity = parent
            .spawn((
                Mesh3d(assets.face.clone()),
                MeshMaterial3d(face),
                // 局部 +z 就是世界 +y（牌身已经转成面朝上），抬 0.02 mm 防 z-fighting
                Transform::from_xyz(0.0, 0.0, CHIP_T * 0.5 + 0.00002),
            ))
            .id();
    });
    (entity.id(), face_entity)
}

/// 进菜单：把这一桌实物摆出来。
pub fn spawn_menu(
    mut commands: Commands,
    assets: Option<Res<MenuAssets>>,
    choice: Res<MenuChoice>,
    mut meshes: ResMut<Assets<Mesh>>,
) {
    let Some(assets) = assets else {
        return;
    };
    let assets = assets.into_inner();

    // 招牌
    let (title, _) = spawn_plaque(
        &mut commands,
        &mut meshes,
        assets.title.clone(),
        Vec3::new(0.0, TABLE_TOP_Y, TITLE_Z),
        TITLE_W,
        TITLE_H,
        TITLE_T,
        &assets.wood,
    );
    let _ = title;

    // 规矩牌：四块，选中的那块换一张面（象牙字 + 铜边）并抬起来
    let n = RULES.len() as f32;
    for i in 0..RULES.len() {
        let x = (i as f32 - (n - 1.0) / 2.0) * RULE_PITCH;
        let on = choice.rule == i;
        let rest_y = TABLE_TOP_Y + RULE_T * 0.5 + if on { RULE_LIFT } else { 0.0 };
        let at = Vec3::new(x, TABLE_TOP_Y, MID_Z);
        let (plaque, face) = spawn_plaque(
            &mut commands,
            &mut meshes,
            assets.rule[on as usize][i].clone(),
            at,
            RULE_W,
            RULE_H,
            RULE_T,
            &assets.wood,
        );
        let _ = rest_y;
        commands.entity(plaque).insert((
            MenuPage(0),
            MenuButton {
                action: MenuAction::Rule(i),
                half: Vec2::new(RULE_W * 0.5, RULE_H * 0.5),
                // 静止位就是"没抬"的那一档，选中/悬停都在 `sync_menu` 里叠
                rest_y: TABLE_TOP_Y + RULE_T * 0.5,
            },
            RulePlaque,
        ));
        commands.entity(face).insert(RuleFace(i));
    }

    // 设置页那一排：四颗象牙钮
    for (i, action) in [
        MenuAction::VolumeDown,
        MenuAction::VolumeUp,
        MenuAction::PaceDown,
        MenuAction::PaceUp,
    ]
    .into_iter()
    .enumerate()
    {
        let x = (i as f32 - 1.5) * CHIP_PITCH;
        spawn_chip(
            &mut commands,
            assets,
            action,
            Vec3::new(x, TABLE_TOP_Y + CHIP_T * 0.5, MID_Z),
            assets.chip_face(action),
            1,
        );
    }

    // 主按钮那一排：开始 / 设置 / 退出
    for (i, action) in [MenuAction::Start, MenuAction::Settings, MenuAction::Quit]
        .into_iter()
        .enumerate()
    {
        let x = (i as f32 - 1.0) * CHIP_PITCH;
        // 底下这一排**两页都在**：设置页里也能直接开局、也能退出。
        // 「设置」那颗进设置页以后变成「返回」。
        let page = 2;
        let (chip, face) = spawn_chip(
            &mut commands,
            assets,
            action,
            Vec3::new(x, TABLE_TOP_Y + CHIP_T * 0.5, BUTTON_Z),
            assets.chip_face(action),
            page,
        );
        if action == MenuAction::Settings {
            commands.entity(face).insert(SettingsFace);
        }
        let _ = chip;
    }

    spawn_toast(&mut commands, &assets.font);
}

/// 屏幕上方那块临时读数。外层是一条满宽的容器（只管居中），里面才是那块小牌。
fn spawn_toast(commands: &mut Commands, font: &Handle<Font>) {
    commands
        .spawn((
            MenuToast,
            Node {
                position_type: PositionType::Absolute,
                top: px(16.0),
                left: px(0.0),
                width: percent(100.0),
                justify_content: JustifyContent::Center,
                ..default()
            },
        ))
        .with_children(|parent| {
            parent.spawn((
                MenuToastText,
                Node {
                    // 定宽 + 文字居中：不定宽的时候 Bevy 会按"最窄"去排，
                    // 「牌声 105%」会被断成两行（验收截图上就是折行的）
                    width: px(210),
                    padding: UiRect::axes(px(16), px(8)),
                    border: UiRect::all(px(1)),
                    border_radius: BorderRadius::all(px(6.0)),
                    ..default()
                },
                BackgroundColor(Color::srgba(0.035, 0.055, 0.050, 0.74)),
                BorderColor::all(Color::srgba(0.690, 0.541, 0.275, 0.85)),
                Text::new(""),
                TextFont {
                    font: font.clone().into(),
                    font_size: FontSize::Px(22.0),
                    ..default()
                },
                TextColor(Color::srgb(0.93, 0.91, 0.86)),
                TextLayout::new(Justify::Center, LineBreak::WordBoundary),
            ));
        });
}

/// 离场：整桌实物往下沉，沉完再删（不是啪一下消失）。屏幕那块读数直接删。
pub fn sink_menu(
    mut commands: Commands,
    roots: Query<Entity, With<MenuRoot>>,
    toasts: Query<Entity, With<MenuToast>>,
) {
    for e in &roots {
        commands.entity(e).insert(Sinking { t: 0.0 });
    }
    for e in &toasts {
        commands.entity(e).despawn();
    }
}

/// 下沉动画。`Menu` 已经退出去了，这条得一直在跑，沉完自己删。
pub fn animate_sink(
    mut commands: Commands,
    time: Res<Time>,
    mut roots: Query<(Entity, &mut Sinking, &mut Transform)>,
) {
    let dt = time.delta_secs();
    for (entity, mut sink, mut tf) in &mut roots {
        let before = sink.t;
        sink.t += dt;
        // 缓入：先慢后快，像被整块按下去（别用线性，线性的看着像"电梯"）
        let k = (sink.t / SINK_SECS).clamp(0.0, 1.0);
        let step = 0.42 * (k * k) * dt / SINK_SECS.max(1e-3);
        tf.translation.y -= step + 0.002 * dt;
        if before < SINK_SECS && sink.t >= SINK_SECS {
            commands.entity(entity).despawn();
        }
    }
}

// --- 交互 ---------------------------------------------------------------

/// 射线和一块**平躺、轴对齐**的矩形求交：命中就返回距离。
///
/// 抽成纯函数是为了能单测（`pick_menu` 里要拿 Query，测不了）。
pub fn hit_button(origin: Vec3, dir: Vec3, center: Vec3, top: f32, half: Vec2) -> Option<f32> {
    // 打到 y = top 那个水平面
    if dir.y.abs() < 1e-6 {
        return None;
    }
    let t = (top - origin.y) / dir.y;
    if t < 0.0 {
        return None;
    }
    let hit = origin + dir * t;
    if (hit.x - center.x).abs() <= half.x && (hit.z - center.z).abs() <= half.y {
        Some(t)
    } else {
        None
    }
}

/// 射线打到物体顶面，看落点是不是在它那块矩形里。跟 `chips::pick_chip` 同一套思路。
fn pick_menu(
    cursor: Vec2,
    cameras: &Query<(&Camera, &GlobalTransform), Without<crate::boot::WarmProbeCamera>>,
    buttons: &Query<(&MenuButton, &GlobalTransform, &MenuPage, Has<RulePlaque>)>,
    page: u8,
) -> Option<(MenuAction, f32)> {
    let mut best: Option<(f32, MenuAction)> = None;
    for (camera, cam_tf) in cameras {
        let Ok(ray) = camera.viewport_to_world(cam_tf, cursor) else {
            continue;
        };
        for (button, tf, p, _) in buttons {
            // 这一页看不见的东西不许点（否则点空白处会触发另一页的按钮）
            if p.0 != 2 && p.0 != page {
                continue;
            }
            let top = tf.translation().y + 0.0002;
            let Some(dist) =
                hit_button(ray.origin, *ray.direction, tf.translation(), top, button.half)
            else {
                continue;
            };
            if best.is_none_or(|(d, _)| dist < d) {
                best = Some((dist, button.action));
            }
        }
    }
    best.map(|(d, a)| (a, d))
}

/// 悬停、按下、点击 —— 菜单页每帧跑一次。
#[allow(clippy::too_many_arguments)]
pub fn sync_menu(
    mut commands: Commands,
    mouse: Res<ButtonInput<MouseButton>>,
    windows: Query<&Window, With<PrimaryWindow>>,
    cameras: Query<(&Camera, &GlobalTransform), Without<crate::boot::WarmProbeCamera>>,
    buttons: Query<(&MenuButton, &GlobalTransform, &MenuPage, Has<RulePlaque>)>,
    mut moving: Query<(&MenuButton, &mut Transform)>,
    mut pages: Query<(&MenuPage, &mut Visibility)>,
    mut faces: Query<(
        &mut MeshMaterial3d<StandardMaterial>,
        Option<&RuleFace>,
        Option<&SettingsFace>,
    )>,
    assets: Option<Res<MenuAssets>>,
    mut choice: ResMut<MenuChoice>,
    mut focus: ResMut<MenuFocus>,
    mut mix: ResMut<Mix>,
    mut prefs: ResMut<Prefs>,
    mut next: ResMut<NextState<crate::AppState>>,
    mut frame_no: Local<u32>,
) {
    // `MJ3D_MENU_CLICK`：验收用的脚本点击 —— 第 5 帧当作"光标压在某个钮上并按下去"。
    // 走的是同一条动作分支，验的是"点下去以后状态真的切了"
    let scripted = tuning().menu_click.clone();
    *frame_no += 1;
    let scripted_now = if *frame_no == 5 {
        scripted.as_deref().and_then(scripted_action)
    } else {
        None
    };

    let cursor = windows.single().ok().and_then(|w| w.cursor_position());
    let hovered = cursor.and_then(|c| pick_menu(c, &cameras, &buttons, choice.page));
    focus.hovered = hovered;

    // 点击：按下去就算（跟游戏里那些机关钮一样的手感）。脚本那一下也算一次点击
    let clicked = scripted_now.map(|a| (a, 0.0)).or(if mouse.just_pressed(MouseButton::Left) {
        hovered
    } else {
        None
    });
    if let Some((action, _)) = clicked {
        match action {
            MenuAction::Start => next.set(crate::AppState::Play),
            MenuAction::Settings => {
                choice.page = if choice.page == 0 { 1 } else { 0 };
            }
            MenuAction::Quit => {
                commands.write_message(AppExit::Success);
            }
            MenuAction::Rule(i) => choice.rule = i,
            MenuAction::VolumeDown | MenuAction::VolumeUp => {
                let step = if action == MenuAction::VolumeUp {
                    0.05
                } else {
                    -0.05
                };
                mix.sfx = (mix.sfx + step).clamp(0.0, 1.5);
                prefs.0.sfx_volume = Some(mix.sfx);
                settings::save(&prefs.0);
                let pct = (mix.sfx * 100.0).round();
                choice.say(format!("牌声 {pct:.0}%"));
            }
            MenuAction::PaceDown | MenuAction::PaceUp => {
                let step = if action == MenuAction::PaceUp { 100.0 } else { -100.0 };
                let cur = prefs.0.ai_delay_ms.unwrap_or(1000.0);
                let next_ms = (cur + step).clamp(0.0, 3000.0);
                prefs.0.ai_delay_ms = Some(next_ms);
                settings::save(&prefs.0);
                choice.say(format!("节奏 {next_ms:.0} ms"));
            }
        }
    }

    // 分页：不在这一页的都藏起来（`pick_menu` 里也判了一次，藏着的点不到）
    for (page, mut vis) in &mut pages {
        let want = if page.0 == 2 || page.0 == choice.page {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
        if *vis != want {
            *vis = want;
        }
    }

    // 抬升：规矩牌选中 + 悬停 + 按下，三个都叠在 `rest_y` 上
    let pressed = mouse.pressed(MouseButton::Left);
    let hovered_action = hovered.map(|(a, _)| a);
    for (button, mut tf) in &mut moving {
        let selected = matches!(button.action, MenuAction::Rule(i) if i == choice.rule);
        let mut want = button.rest_y + if selected { RULE_LIFT } else { 0.0 };
        if hovered_action == Some(button.action) {
            want += if pressed {
                HOVER_LIFT - PRESS_SINK
            } else {
                HOVER_LIFT
            };
        }
        if (tf.translation.y - want).abs() > 1e-6 {
            tf.translation.y = want;
        }
    }

    // 换面：规矩牌（选中/没选中）、「设置 ↔ 返回」
    if let Some(assets) = assets {
        for (mut mat, rule, settings) in &mut faces {
            if let Some(RuleFace(i)) = rule {
                let on = choice.rule == *i;
                let want = assets.rule[on as usize][*i].clone();
                if mat.0 != want {
                    mat.0 = want;
                }
            }
            if settings.is_some() && choice.page == 1 {
                let want = assets.back.clone();
                if mat.0 != want {
                    mat.0 = want;
                }
            } else if settings.is_some() {
                let want = assets.chip_face(MenuAction::Settings);
                if mat.0 != want {
                    mat.0 = want;
                }
            }
        }
    }
}

/// 右侧托板（圈/局）在菜单里要收起来：还没开局的桌子上挂"第一圈 第一局"是假的。
pub fn sync_sideboard(
    state: Res<State<crate::AppState>>,
    mut boards: Query<&mut Visibility, With<crate::sideboard::SideBoard>>,
) {
    let want = if *state.get() == crate::AppState::Menu {
        Visibility::Hidden
    } else {
        Visibility::Inherited
    };
    for mut vis in &mut boards {
        if *vis != want {
            *vis = want;
        }
    }
}

/// 临时读数：倒计时 + 显示/隐藏。菜单里唯一的屏幕元素，只为了"按了有没有反应"。
pub fn sync_toast(
    time: Res<Time>,
    mut choice: ResMut<MenuChoice>,
    mut toasts: Query<&mut Visibility, With<MenuToast>>,
    mut texts: Query<&mut Text, With<MenuToastText>>,
) {
    if let Some((_, left)) = &mut choice.toast {
        *left -= time.delta_secs();
        if *left <= 0.0 {
            choice.toast = None;
        }
    }
    let want = choice
        .toast
        .as_ref()
        .map(|(s, _)| s.clone())
        .unwrap_or_default();
    for mut text in &mut texts {
        if text.0 != want {
            text.0 = want.clone();
        }
    }
    let want_vis = if choice.toast.is_some() {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    };
    for mut vis in &mut toasts {
        if *vis != want_vis {
            *vis = want_vis;
        }
    }
}

/// `MJ3D_MENU_CLICK` 的取值 → 动作
fn scripted_action(name: &str) -> Option<MenuAction> {
    match name {
        "start" => Some(MenuAction::Start),
        "settings" => Some(MenuAction::Settings),
        "quit" => Some(MenuAction::Quit),
        "vol-" => Some(MenuAction::VolumeDown),
        "vol+" => Some(MenuAction::VolumeUp),
        "pace-" => Some(MenuAction::PaceDown),
        "pace+" => Some(MenuAction::PaceUp),
        other => other
            .strip_prefix("rule")
            .and_then(|n| n.parse::<usize>().ok())
            .map(|i| MenuAction::Rule(i.min(RULES.len() - 1))),
    }
}

/// `MJ3D_MENU_BACK=帧号`：进牌局若干帧之后自动回主菜单（验收用）。
pub fn auto_back(
    state: Res<State<crate::AppState>>,
    mut frames: Local<u32>,
    mut next: ResMut<NextState<crate::AppState>>,
) {
    if *state.get() != crate::AppState::Play {
        return;
    }
    *frames += 1;
    if tuning().menu_back == Some(*frames) {
        info!("自动回主菜单（第 {} 帧）", *frames);
        next.set(crate::AppState::Menu);
    }
}

/// 测试：规矩预设的键是真能用的（`Rules::preset` 认它）
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 四套规矩都有键和字() {
        assert_eq!(RULES.len(), 4);
        for (key, name) in RULES {
            assert!(!key.is_empty() && !name.is_empty());
            assert!(
                majiang_core::rules::Rules::preset(key).is_some(),
                "{key} 不是合法的预设键"
            );
        }
    }

    /// 拾取：射线打到桌面上那块矩形里才算点中。
    ///
    /// 抽成纯函数就是为了这条 —— `pick_menu` 要拿 Query，测不了。
    #[test]
    fn 射线点中哪一颗钮() {
        let center = Vec3::new(0.0, 0.034, 0.23);
        let top = center.y + 0.0002;
        let half = Vec2::splat(0.034);

        // 正上方垂直打下来：命中
        let origin = center + Vec3::Y;
        assert!(hit_button(origin, Vec3::NEG_Y, center, top, half).is_some());
        // 偏 33 mm（钮半宽 34）：还算在里面
        let origin = center + Vec3::Y + Vec3::X * 0.033;
        assert!(hit_button(origin, Vec3::NEG_Y, center, top, half).is_some());
        // 偏 35 mm：打空
        let origin = center + Vec3::Y + Vec3::X * 0.035;
        assert!(hit_button(origin, Vec3::NEG_Y, center, top, half).is_none());
        // 往 z 方向偏出去也一样
        let origin = center + Vec3::Y + Vec3::Z * 0.035;
        assert!(hit_button(origin, Vec3::NEG_Y, center, top, half).is_none());

        // 斜着打（55° 俯角，跟真相机一样）：从 +z 上方来，落点还是钮心
        let dir = Vec3::new(0.0, -0.82, -0.57).normalize();
        let origin = center - dir;
        assert!(hit_button(origin, dir, center, top, half).is_some());
        // 反着打（射线背对桌面）：不算
        assert!(hit_button(origin, -dir, center, top, half).is_none());
        // 平行于桌面：永远打不到
        assert!(hit_button(origin, Vec3::X, center, top, half).is_none());
    }

    #[test]
    fn 默认选第一套() {
        let c = MenuChoice::default();
        assert_eq!(c.rule, 0);
        assert_eq!(c.rule_key(), "shanxi");
        assert_eq!(c.page, 0);
        assert!(c.toast.is_none());
    }
}

