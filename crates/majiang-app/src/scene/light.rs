//! 从 `scene.rs` 拆出来的部分（`use super::*` 拿类型和常量）。

use super::*;

/// 调光按键：1..5 选灯、`,`/`.` 减/加强度、`/` 开关当前这盏、
/// `0` 全关（从零开始）、`M` 全开、`P` 把当前倍率打到日志里（方便抄进代码）。
pub fn light_hotkeys(
    keys: Res<ButtonInput<KeyCode>>,
    mut t: ResMut<LightTuner>,
    rig: Option<Res<CameraRig>>,
    pano: Option<Res<PanoRig>>,
) {
    for (i, k) in [
        KeyCode::Digit1,
        KeyCode::Digit2,
        KeyCode::Digit3,
        KeyCode::Digit4,
        KeyCode::Digit5,
    ]
    .into_iter()
    .enumerate()
    {
        if keys.just_pressed(k) {
            t.sel = i;
        }
    }
    if keys.just_pressed(KeyCode::Slash) {
        let sel = t.sel;
        t.on[sel] = !t.on[sel];
    }
    if keys.just_pressed(KeyCode::Digit0) {
        t.on = [false; LAMP_COUNT];
    }
    if keys.just_pressed(KeyCode::KeyM) {
        t.on = [true; LAMP_COUNT];
    }
    let mut step = 0.0;
    if keys.just_pressed(KeyCode::Comma) || keys.just_pressed(KeyCode::NumpadSubtract) {
        step -= 0.1;
    }
    if keys.just_pressed(KeyCode::Period) || keys.just_pressed(KeyCode::NumpadAdd) {
        step += 0.1;
    }
    if step != 0.0 {
        let sel = t.sel;
        t.scale[sel] = (t.scale[sel] + step).clamp(0.0, 6.0);
    }
    // 色温：Z 降 X 升，步长 200K
    let mut dk = 0.0;
    if keys.just_pressed(KeyCode::KeyZ) {
        dk -= 200.0;
    }
    if keys.just_pressed(KeyCode::KeyX) {
        dk += 200.0;
    }
    if dk != 0.0 {
        let sel = t.sel;
        t.kelvin[sel] = (t.kelvin[sel] + dk).clamp(1500.0, 20000.0);
    }
    // 位置：数字小键盘推"当前选中那盏"。
    //   4/6 左右（x）、8/2 前后（z）、9/3 升/降（y），每步 5 cm。
    //   吊灯锁在桌心正上方，只认 9/3（用户："位置上我只调整高度"）。
    const STEP: f32 = 0.05;
    // 没有小键盘的机器（笔记本）用 Shift+方向键：
    //   Shift+←/→ 左右、Shift+↑/↓ 前后、PageUp/PageDown 升降。
    // 方向键平时是相机，**按住 Shift 才推灯** —— camera_control 里会跳过带 Shift 的方向键，
    // 两套不会打架。
    let shift = keys.pressed(KeyCode::ShiftLeft) || keys.pressed(KeyCode::ShiftRight);
    let mut d = Vec3::ZERO;
    if shift && keys.just_pressed(KeyCode::ArrowLeft) {
        d.x -= STEP;
    }
    if shift && keys.just_pressed(KeyCode::ArrowRight) {
        d.x += STEP;
    }
    if shift && keys.just_pressed(KeyCode::ArrowUp) {
        d.z -= STEP;
    }
    if shift && keys.just_pressed(KeyCode::ArrowDown) {
        d.z += STEP;
    }
    if keys.just_pressed(KeyCode::PageUp) {
        d.y += STEP;
    }
    if keys.just_pressed(KeyCode::PageDown) {
        d.y -= STEP;
    }
    if keys.just_pressed(KeyCode::Numpad4) {
        d.x -= STEP;
    }
    if keys.just_pressed(KeyCode::Numpad6) {
        d.x += STEP;
    }
    if keys.just_pressed(KeyCode::Numpad8) {
        d.z -= STEP;
    }
    if keys.just_pressed(KeyCode::Numpad2) {
        d.z += STEP;
    }
    if keys.just_pressed(KeyCode::Numpad9) {
        d.y += STEP;
    }
    if keys.just_pressed(KeyCode::Numpad3) {
        d.y -= STEP;
    }
    if d != Vec3::ZERO {
        let sel = t.sel;
        let mut p = t.pos[sel] + d;
        if sel == 0 {
            // 吊灯：桌心正上方，x/z 一律锁 0，只留高度
            p.x = 0.0;
            p.z = 0.0;
            p.y = p.y.clamp(0.35, 3.0);
        } else {
            p.x = p.x.clamp(-4.0, 4.0);
            p.y = p.y.clamp(0.15, 5.0);
            p.z = p.z.clamp(-4.0, 4.0);
        }
        t.pos[sel] = p;
    }
    if keys.just_pressed(KeyCode::KeyP) {
        // 一次打全：灯 + 相机 + 全景。三者是耦合的 —— 俯角一变，
        // 画面里地面/牌墙/手牌的比例全变，分开调等于盲调。
        // 五盏灯全打（以前只打前四盏 —— 手牌灯正好是第 5 盏，调完按 P 抄不到它的
        // 强度/色温，只能靠环境变量猜）
        info!(
            "灯 —— 倍率 [{:.2}, {:.2}, {:.2}, {:.2}, {:.2}] · 色温 [{:.0}, {:.0}, {:.0}, {:.0}, {:.0}] · 开关 {:?}",
            t.scale[0],
            t.scale[1],
            t.scale[2],
            t.scale[3],
            t.scale[4],
            t.kelvin[0],
            t.kelvin[1],
            t.kelvin[2],
            t.kelvin[3],
            t.kelvin[4],
            t.on
        );
        for (i, name) in LAMP_NAMES.iter().enumerate() {
            info!(
                "  {name} 位置 ({:.2}, {:.2}, {:.2})",
                t.pos[i].x, t.pos[i].y, t.pos[i].z
            );
        }
        if let Some(r) = rig.as_deref() {
            info!(
                "相机 —— 俯角 {:.0}° · 眼高 {:.2} m · 离近边 {:.2} m · 斜俯视 {}",
                r.pitch_deg,
                r.height,
                r.back,
                if r.overhead { "开" } else { "关" }
            );
        }
        if let Some(p) = pano.as_deref() {
            info!(
                "全景 —— 偏航 {:.0}° · 俯仰 {:.0}° · 侧倾 {:.0}°",
                p.yaw_deg, p.pitch_deg, p.roll_deg
            );
        }
    }
}

/// 把调光状态写回光源。每帧都很便宜（4 个实体），不用脏标记。
pub fn apply_light_tune(
    t: Res<LightTuner>,
    mut lights: Query<(
        &Tunable,
        Option<&mut SpotLight>,
        Option<&mut DirectionalLight>,
        &mut Transform,
    )>,
) {
    for (tag, spot, dir, mut transform) in &mut lights {
        let k = t.scale[tag.idx] * if t.on[tag.idx] { 1.0 } else { 0.0 };
        let want = tag.base * k;
        let color = kelvin_color(t.kelvin[tag.idx]);
        if let Some(mut sp) = spot {
            if sp.intensity != want {
                sp.intensity = want;
            }
            if sp.color != color {
                sp.color = color;
            }
            // 聚光：只挪位置，朝向固定朝下（吊灯就是垂直照下来的）
            let want_tf = Transform::from_translation(t.pos[tag.idx])
                .with_rotation(Quat::from_rotation_x(-std::f32::consts::FRAC_PI_2));
            if transform.translation != want_tf.translation
                || transform.rotation != want_tf.rotation
            {
                *transform = want_tf;
            }
        }
        if let Some(mut d) = dir {
            if d.illuminance != want {
                d.illuminance = want;
            }
            if d.color != color {
                d.color = color;
            }
            // 方向光：位置只决定朝向（没有距离衰减），所以把灯摆在 pos、看向桌心。
            // pos 退化到桌心正上方时 looking_at 会退化，给一个兜底位置。
            let from = if t.pos[tag.idx].length() < 0.05 {
                Vec3::new(0.0, 1.0, 0.05)
            } else {
                t.pos[tag.idx]
            };
            let want_tf = Transform::from_translation(from).looking_at(t.target[tag.idx], Vec3::Y);
            if transform.translation != want_tf.translation
                || transform.rotation != want_tf.rotation
            {
                *transform = want_tf;
            }
        }
    }
}

/// 灯：手牌层的专用灯 + 台面四盏（吊灯 / 主光 / 月光 / 补光）。
///
/// **从六盏砍到四盏。** 原来还有"冷色侧光""补光 2""左右两侧低角度光"三盏，
/// 都是早期为了"牌背别发黑"加的补丁；补丁互相叠着，最后没有一盏说得清自己
/// 在画面里负责什么。现在只剩：
///
/// | 灯 | 作用 | 能不能投影子 |
/// |---|---|---|
/// | 吊灯 | 唯一的主照明，1/r² 衰减才有"光池" | 不能（点光影子 6 面太贵） |
/// | 主光 | 造型 + 牌在台呢上的接触影子 | 能，级联只覆盖桌子 |
/// | 月光 | 冷边光，把桌沿/牌背从背景里勾出来 | 不能 |
/// | 补光 | 提一点竖面（AI 牌背），免得死黑 | 不能 |
/// 这一桌的灯光参数：**唯一来源**。
///
/// 以前十六个数值散在 `spawn_lights` 里，每个都现场 `env_f32("MJ3D_...")` ——
/// 调灯的时候要在两百行代码里找哪个名字对应哪盏灯，改错了也不会报错，
/// 表现只是"改了没反应"（这类事故在 PLAN 里有过一次：前缀拼错，一整批参数失效）。
///
/// 现在：名字、默认值、解释都在这里一张表里；`from_lookup` 让测试不用碰环境变量
/// 也能验"某个 MJ3D_* 到底有没有生效"。
#[derive(Clone, Copy, Debug)]
pub struct LightsTune {
    /// 手牌层专用灯的强度
    pub hand_light: f32,
    /// 手牌灯的位置（只在手牌层的上方，照向手牌层中心）
    pub hand_pos: Vec3,
    /// 吊灯（聚光）强度、色温、射程
    pub lantern: f32,
    pub lantern_kelvin: f32,
    pub lantern_range: f32,
    /// 吊灯光锥：内角（光池中心多平）、外角（边缘多软），弧度
    pub lamp_inner: f32,
    pub lamp_outer: f32,
    /// 吊灯阴影偏置
    pub lamp_bias: f32,
    pub lamp_normal: f32,
    /// 主光（方向光）照度与阴影偏置 —— 牌在台呢上的影子全靠它
    pub key: f32,
    pub shadow_bias: f32,
    pub shadow_normal: f32,
    /// 月光（冷边）与补光（提住 AI 牌背）
    pub moon: f32,
    pub fill: f32,
}

impl Default for LightsTune {
    fn default() -> Self {
        LightsTune {
            hand_light: 900.0,
            // 2026-11-19 用户定版（跟 `LightTuner` 里的缺省值保持一致）
            hand_pos: Vec3::new(-0.15, 3.2, 1.1),
            lantern: 95_000.0,
            lantern_kelvin: 4000.0,
            lantern_range: 3.2,
            lamp_inner: 0.55,
            lamp_outer: 0.95,
            lamp_bias: 0.005,
            lamp_normal: 0.05,
            key: 260.0,
            shadow_bias: 0.0003,
            shadow_normal: 0.02,
            moon: 340.0,
            fill: 55.0,
        }
    }
}

impl LightsTune {
    /// 从"键 → 值"的查找函数读；生产用 `lights()`，测试传个闭包就行。
    pub fn from_lookup(get: impl Fn(&str) -> Option<String>) -> Self {
        let mut t = LightsTune::default();
        let num = |key: &str, default: f32| -> f32 {
            get(key)
                .and_then(|v| v.trim().parse::<f32>().ok())
                .unwrap_or(default)
        };
        t.hand_light = num("MJ3D_HAND_LIGHT", t.hand_light);
        t.hand_pos = Vec3::new(
            num("MJ3D_HAND_X", t.hand_pos.x),
            num("MJ3D_HAND_Y", t.hand_pos.y),
            num("MJ3D_HAND_Z", t.hand_pos.z),
        );
        t.lantern = num("MJ3D_LANTERN", t.lantern);
        t.lantern_kelvin = num("MJ3D_LANTERN_KELVIN", t.lantern_kelvin);
        t.lantern_range = num("MJ3D_LANTERN_RANGE", t.lantern_range);
        t.lamp_inner = num("MJ3D_LAMP_INNER", t.lamp_inner);
        t.lamp_outer = num("MJ3D_LAMP_OUTER", t.lamp_outer);
        t.lamp_bias = num("MJ3D_LAMP_BIAS", t.lamp_bias);
        t.lamp_normal = num("MJ3D_LAMP_NORMAL", t.lamp_normal);
        t.key = num("MJ3D_KEY", t.key);
        t.shadow_bias = num("MJ3D_SHADOW_BIAS", t.shadow_bias);
        t.shadow_normal = num("MJ3D_SHADOW_NORMAL", t.shadow_normal);
        t.moon = num("MJ3D_MOON", t.moon);
        t.fill = num("MJ3D_FILL", t.fill);
        t
    }
}

/// 当前灯光参数（进程里只读一次环境变量）
pub fn lights() -> LightsTune {
    LightsTune::from_lookup(|k| std::env::var(k).ok())
}

pub(crate) fn spawn_lights(commands: &mut Commands) {
    // —— 手牌层专用光：只作用于 layer 1，跟场景灯互不影响 ——
    //
    // 手牌层是独立的"拟真 UI 面板"：只吃这盏灯 + 全局环境光，场景灯一律看不到
    // layer 1，所以画面主光怎么调都不会影响手牌亮度；但方位要跟主光一致，
    // 否则手牌和桌面的明暗方向不一致，一眼就假。
    let t = lights();
    let hand_light = t.hand_light;
    commands.spawn((
        DirectionalLight {
            color: key_color(),
            illuminance: hand_light,
            // 手牌不投影：牌与牌同高、灯又几乎与牌面平行，开过一版接触阴影，
            // 实测整幅画最多只差 13 级、平均 0.0 —— 收益是零，白付一张阴影图
            shadow_maps_enabled: false,
            ..default()
        },
        // 第 5 盏：手牌层专用。调光灯能单独开关/调它，不跟场景灯混在一起
        Tunable {
            idx: 4,
            base: hand_light,
        },
        RenderLayers::layer(1),
        Transform::from_xyz(t.hand_pos.x, t.hand_pos.y, t.hand_pos.z)
            .looking_at(Vec3::new(0.0, HAND_OVERLAY_Y, 0.0), Vec3::Y),
    ));

    // —— 1. 吊灯：暖、罩着桌子，光会漏到地上一圈 ——
    //
    // 用**聚光**而不是点光：点光的阴影是立方（6 面），而且实测在 0.20.1 里
    // 只有当"灯本身被某个相机看见"时才会算可见集 —— 我们的灯挂在相机上方，
    // 永远不在视锥里，于是它的影子从来不存在（固定种子 A/B 像素差 0.0）。
    // 聚光只有 1 面阴影贴图，还便宜 6 倍。
    let lamp = t.lantern;
    commands.spawn((
        SpotLight {
            intensity: lamp,
            color: kelvin_color(t.lantern_kelvin),
            range: t.lantern_range,
            // 光锥：内 31°、外 54°。外角要够大才罩得住整张桌子（灯高 1.23 m 时
            // 外角 54° 对应半径 1.69 m，桌子半宽 0.45 m 加上桌沿绰绰有余），
            // 内角决定"光池中心有多平"，外角决定边缘多软。
            inner_angle: t.lamp_inner,
            outer_angle: t.lamp_outer,
            shadow_maps_enabled: super::SHADOWS
                && std::env::var("MJ3D_LAMP_SHADOW")
                    .map(|v| v != "0")
                    .unwrap_or(true),
            // 接触阴影：`SpotLight` 的这个开关默认就是 false，相机上挂 `ContactShadows`
            // 也没用（灯不参与就一个像素都不出）。开过一版，它在牌墙两层之间压出一
            // 条明显的暗带 —— 用户："去除软阴影，有点夸张"。所以**默认保持关闭**，
            // 留个开关方便以后在别的灯光配置下再试。
            contact_shadows_enabled: std::env::var("MJ3D_LAMP_CONTACT").is_ok_and(|v| v != "0"),
            shadow_depth_bias: t.lamp_bias,
            shadow_normal_bias: t.lamp_normal,
            ..default()
        },
        // 换成聚光的时候漏了这个组件 —— 调光工具就找不到这盏灯，
        // 表现是"吊灯的开关/强度/高度全都没反应"。灯和调光工具的桥就是它。
        Tunable { idx: 0, base: lamp },
        RenderLayers::layer(0),
        // **别用 looking_at(桌心)**：灯就在桌心正上方，forward = -Y 与 up = +Y 共线，
        // look_at 会退化（结果可能是 NaN 或任意朝向）。直接给"朝下"的旋转：
        // 相机/灯沿着 -Z 看，绕 X 转 -90° 就是 -Y。
        Transform::from_xyz(0.0, LAMP_HEIGHT, 0.0)
            .with_rotation(Quat::from_rotation_x(-std::f32::consts::FRAC_PI_2)),
    ));

    // —— 2. 主光：斜着照下来，牌在台呢上的影子全靠它 ——
    //
    // 为什么是方向光：Bevy 0.20 里聚光灯完全不投影（同样的参数放在
    // `examples/shadow_probe.rs` 里连一个 15 cm 方块都没有影子，方向光却正常）。
    let key = t.key;
    commands.spawn((
        DirectionalLight {
            illuminance: key,
            color: key_color(),
            // `MJ3D_NO_KEY_SHADOW=1` 关掉投影（诊断用：判断"影子有问题"是不是投影贴图）
            shadow_maps_enabled: super::SHADOWS && std::env::var("MJ3D_NO_KEY_SHADOW").is_err(),
            shadow_depth_bias: t.shadow_bias,
            shadow_normal_bias: t.shadow_normal,
            ..default()
        },
        Tunable { idx: 1, base: key },
        // 灯放在**左前上方**：影子朝右后方落，整桌都能看见。
        Transform::from_xyz(-1.15, 2.15, 0.75).looking_at(Vec3::new(0.0, 0.0, -0.05), Vec3::Y),
        // 阴影只覆盖桌子这一小块：级联半径按 1 m 量级给，texel 才够细
        bevy::light::CascadeShadowConfigBuilder {
            num_cascades: 2,
            minimum_distance: 0.4,
            maximum_distance: 3.0,
            first_cascade_far_bound: 1.2,
            ..default()
        }
        .build(),
        RenderLayers::layer(0),
    ));

    // —— 3. 月光：冷、弱、从右后方来，只负责勾一道冷边 ——
    //
    // **web 上不要**：WebGL2 每个视图只吃 1 盏方向光，控制台那句
    // "amount of directional lights of 3 is exceeding the supported limit of 1"
    // 就是它。下面这盏和补光在浏览器里根本不参与着色，白占上传。
    #[cfg(not(target_arch = "wasm32"))]
    let moon = t.moon;
    #[cfg(not(target_arch = "wasm32"))]
    commands.spawn((
        DirectionalLight {
            illuminance: moon,
            color: Color::srgb(0.62, 0.74, 1.0),
            shadow_maps_enabled: false,
            ..default()
        },
        Tunable { idx: 2, base: moon },
        Transform::from_xyz(3.0, 2.6, -2.4).looking_at(Vec3::ZERO, Vec3::Y),
    ));

    // —— 4. 补光：从玩家这一侧往回照，提住 AI 的牌背（竖面） ——
    //
    // web 上同 §3：够不着，跳过。
    #[cfg(not(target_arch = "wasm32"))]
    let fill = t.fill;
    #[cfg(not(target_arch = "wasm32"))]
    commands.spawn((
        DirectionalLight {
            illuminance: fill,
            color: Color::srgb(0.78, 0.86, 1.0),
            shadow_maps_enabled: false,
            ..default()
        },
        Tunable { idx: 3, base: fill },
        Transform::from_xyz(0.4, 2.2, 3.5).looking_at(Vec3::new(0.0, 0.0, -0.3), Vec3::Y),
        RenderLayers::layer(0),
    ));
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 灯的参数表：默认值、环境变量、拼错的键都验一遍。
    ///
    /// 这条测试盯的是"改了没反应"那类事故：参数读的地方散、名字拼错也不报错，
    /// 表现只是画面没变。现在键名集中在 `LightsTune::from_lookup` 里，
    /// 这条测试保证"键 -> 字段"这条路是通的。
    #[test]
    fn 灯的参数表认得自己的键() {
        let t = LightsTune::from_lookup(|k| match k {
            "MJ3D_LANTERN" => Some("120000".into()),
            "MJ3D_KEY" => Some("300".into()),
            "MJ3D_HAND_X" => Some("1.5".into()),
            _ => None,
        });
        assert_eq!(t.lantern, 120_000.0);
        assert_eq!(t.key, 300.0);
        assert_eq!(t.hand_pos.x, 1.5);
        // 没给的项就是默认值（等于原来写死在 spawn_lights 里的那些数）
        assert_eq!(t.lantern_kelvin, 4000.0);
        assert_eq!(t.moon, 340.0);
        assert_eq!(t.fill, 55.0);
        // 拼错的键（不在表里）不该改变任何东西
        let same = LightsTune::from_lookup(|k| {
            if k == "MJ3D_LANTORN" {
                Some("9999".into())
            } else {
                None
            }
        });
        assert_eq!(same.shadow_bias, LightsTune::default().shadow_bias);
        assert_eq!(same.lantern, LightsTune::default().lantern);
    }
}
