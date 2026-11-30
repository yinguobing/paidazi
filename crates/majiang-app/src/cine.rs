//! 脚本镜头：按关键帧在牌桌空间里连续移动。
//!
//! 为什么要有这个
//! --------------
//! 宣传片最想证明的是"这是一张立体的桌子"，而坐姿机位只有一个
//! （eye 1.2 m、距近边 0.38 m、俯角 35°，见 `scene/camera.rs`），顶视也是钉死的
//! （1.72 m 垂直向下）。想拍"沿牌墙掠过去、压在弃牌上方三厘米、再拉起来看到整张桌子"，
//! 只能自己给一条路线 —— 这就是本模块。
//!
//! 约定
//! ----
//! - 关键帧是**绝对世界坐标**：桌心 x=z=0，桌面 y=0，桌子 0.9 m；地板 y=-0.72；
//! - `fov` 按**水平**视野写，跟 `MJ3D_HFOV` 一个口径。Bevy 的 `fov` 是垂直的，
//!   换算按 **16:9 设计基准**（理由同 `scene/camera.rs`：竖直取景是按 16:9 调好的，
//!   不能跟着窗口比例走）；
//! - 位置和看点都用 Catmull-Rom 插值 → 速度 C1 连续，镜头不会在关键帧上"折一下"；
//! - 时间按真实时间推进；`MJ3D_CAM_AT` 把时间钉死，出定帧用（不用等录完整条片）。
//!
//! 用法
//! ----
//! ```bash
//! MJ3D_AUTOSTART=1 MJ3D_HAND_LAYER=0 MJ3D_CINE=1 \
//! MJ3D_CAM_PATH=tools/cam/fly.json MJ3D_CAM_AT=11.5 \
//! MJ3D_SHOT=/tmp/f.png MJ3D_SHOT_FRAMES=180 ./target/release/paidazi
//! ```

use std::path::Path;

use bevy::post_process::dof::DepthOfField;
use bevy::prelude::*;
use serde::Deserialize;

use crate::scene::MainCamera;

/// 一个关键帧。`t` 是秒，必须从小到大。
#[derive(Deserialize, Clone, Copy, Debug)]
pub struct Key {
    pub t: f32,
    pub eye: [f32; 3],
    pub look: [f32; 3],
    #[serde(default = "default_hfov")]
    pub fov: f32,
}

fn default_hfov() -> f32 {
    58.0
}

/// 整份关键帧文件。
#[derive(Deserialize, Debug)]
struct PathFile {
    keys: Vec<Key>,
}

/// 采样结果：眼位、看点、水平视野（度）。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sample {
    pub eye: Vec3,
    pub look: Vec3,
    pub hfov: f32,
}

/// 脚本镜头的状态。
#[derive(Resource, Default)]
pub struct CinePath {
    /// 关键帧，按 `t` 升序
    pub keys: Vec<Key>,
    /// 播到第几秒
    pub t: f32,
    /// 在不在演。`OnEnter(Play)` 之后才开 —— 主菜单里不该被镜头带着跑
    pub active: bool,
    /// 钉死时间（`MJ3D_CAM_AT`），出定帧用
    pub at: Option<f32>,
    /// 开了以后先站住多少秒（`MJ3D_CAM_WAIT`）：让发牌演完再起飞
    pub wait: f32,
}

impl CinePath {
    /// 从环境变量 + 文件建一份。没配 `MJ3D_CAM_PATH` 就是空（功能整体关掉）。
    pub fn from_env() -> Self {
        let Some(path) = std::env::var("MJ3D_CAM_PATH")
            .ok()
            .filter(|s| !s.is_empty())
        else {
            return Self::default();
        };
        let f32_env = |key: &str| {
            std::env::var(key)
                .ok()
                .and_then(|s| s.trim().parse::<f32>().ok())
        };
        let mut me = Self {
            at: f32_env("MJ3D_CAM_AT"),
            wait: f32_env("MJ3D_CAM_WAIT").unwrap_or(0.0),
            ..Self::default()
        };
        match load(Path::new(&path)) {
            Ok(keys) => {
                info!(
                    "脚本镜头：{} 个关键帧，总长 {:.1}s（{}）",
                    keys.len(),
                    keys.last().map(|k| k.t).unwrap_or(0.0),
                    path
                );
                me.keys = keys;
            }
            Err(e) => error!("脚本镜头读不进来（{path}）：{e}"),
        }
        me
    }

    pub fn loaded(&self) -> bool {
        !self.keys.is_empty()
    }

    /// 片长（秒）
    pub fn duration(&self) -> f32 {
        self.keys.last().map(|k| k.t).unwrap_or(0.0)
    }
}

/// 读关键帧文件。顺序不对、时间重复、关键帧太少，都在这里挡掉 ——
/// 镜头的错在成片里是"镜头抽了一下"，事后很难定位到是哪一帧。
pub fn load(path: &Path) -> Result<Vec<Key>, String> {
    let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    let file: PathFile = serde_json::from_str(&text).map_err(|e| e.to_string())?;
    let keys = file.keys;
    if keys.len() < 2 {
        return Err(format!("至少要两个关键帧，现在 {} 个", keys.len()));
    }
    for (i, k) in keys.iter().enumerate() {
        if !k.eye.iter().all(|v| v.is_finite()) || !k.look.iter().all(|v| v.is_finite()) {
            return Err(format!("第 {i} 个关键帧有非有限数"));
        }
        if i > 0 && k.t <= keys[i - 1].t {
            return Err(format!(
                "第 {i} 个关键帧的时间 {} 不大于前一个 {}（必须严格递增）",
                k.t,
                keys[i - 1].t
            ));
        }
    }
    Ok(keys)
}

/// Catmull-Rom（4 点，u∈[0,1] 在 p1→p2 之间）。
fn cr(a: f32, b: f32, c: f32, d: f32, u: f32) -> f32 {
    let u2 = u * u;
    let u3 = u2 * u;
    0.5 * ((2.0 * b)
        + (-a + c) * u
        + (2.0 * a - 5.0 * b + 4.0 * c - d) * u2
        + (-a + 3.0 * b - 3.0 * c + d) * u3)
}

fn cr3(a: Vec3, b: Vec3, c: Vec3, d: Vec3, u: f32) -> Vec3 {
    Vec3::new(
        cr(a.x, b.x, c.x, d.x, u),
        cr(a.y, b.y, c.y, d.y, u),
        cr(a.z, b.z, c.z, d.z, u),
    )
}

/// 按时间采样。两头夹住：开头站在第一帧，结尾停在最后一帧。
pub fn sample(keys: &[Key], t: f32) -> Option<Sample> {
    if keys.len() < 2 {
        return None;
    }
    let last = keys.len() - 1;
    if t <= keys[0].t {
        return Some(sample_of(&keys[0]));
    }
    if t >= keys[last].t {
        return Some(sample_of(&keys[last]));
    }
    // 找到 t 落在哪一段
    let mut i = 0;
    while i + 1 < keys.len() && keys[i + 1].t <= t {
        i += 1;
    }
    let p1 = &keys[i];
    let p2 = &keys[i + 1];
    let p0 = if i == 0 { p1 } else { &keys[i - 1] };
    let p3 = if i + 2 <= last { &keys[i + 2] } else { p2 };
    let span = (p2.t - p1.t).max(1e-6);
    let u = ((t - p1.t) / span).clamp(0.0, 1.0);

    Some(Sample {
        eye: cr3(
            p0.eye.into(),
            p1.eye.into(),
            p2.eye.into(),
            p3.eye.into(),
            u,
        ),
        look: cr3(
            p0.look.into(),
            p1.look.into(),
            p2.look.into(),
            p3.look.into(),
            u,
        ),
        hfov: cr(p0.fov, p1.fov, p2.fov, p3.fov, u),
    })
}

fn sample_of(k: &Key) -> Sample {
    Sample {
        eye: k.eye.into(),
        look: k.look.into(),
        hfov: k.fov,
    }
}

/// 水平视野（度）→ Bevy 的垂直 fov（弧度），按 16:9 设计基准换算。
pub fn vfov_of(hfov_deg: f32) -> f32 {
    let design_aspect = 16.0 / 9.0;
    let h = hfov_deg.to_radians();
    2.0 * (h / 2.0).tan().atan2(design_aspect)
}

/// 眼位 + 看点 → 一个相机变换。
///
/// `looking_at` 在视线接近垂直时会退化（up 和视线平行），顶视那几帧必须换 up。
pub fn transform_of(s: Sample) -> Transform {
    let forward = (s.look - s.eye).normalize_or_zero();
    let up = if forward.y.abs() > 0.999 {
        Vec3::NEG_Z
    } else {
        Vec3::Y
    };
    Transform::from_translation(s.eye).looking_at(s.look, up)
}

/// 离开牌局：收手。回菜单不再演，也别把近景系统一直关着。
pub fn stop(mut path: ResMut<CinePath>) {
    if path.active {
        path.active = false;
        info!("脚本镜头收手（停在 {:.2}s）", path.t);
    }
}

/// 脚本镜头没在演的时候，才让近景系统动镜头。
pub fn idle(path: Option<Res<CinePath>>) -> bool {
    path.is_none_or(|p| !p.active)
}

/// 牌局开始才启动；`MJ3D_CAM_AT` 一出定帧就是"已经在演"。
pub fn start(mut path: ResMut<CinePath>) {
    if !path.loaded() {
        return;
    }
    path.active = true;
    path.t = -path.wait;
    info!(
        "脚本镜头开演：{:.1}s{}",
        path.duration(),
        match path.at {
            Some(at) => format!("（钉在 {at:.2}s，出定帧）"),
            None => String::new(),
        }
    );
}

/// 每帧写镜头。排在 `camera_control` / `drive_closeup` 之后，把坐姿机位整个接管。
pub fn drive_cine(
    time: Res<Time>,
    mut path: ResMut<CinePath>,
    mut cam: Query<(&mut Transform, &mut Projection, Option<&mut DepthOfField>), With<MainCamera>>,
) {
    if !path.active || !path.loaded() {
        return;
    }
    match path.at {
        Some(at) => path.t = at,
        None => path.t += time.delta_secs(),
    }
    let Some(s) = sample(&path.keys, path.t) else {
        return;
    };
    let Ok((mut tf, mut proj, dof)) = cam.single_mut() else {
        return;
    };
    *tf = transform_of(s);
    if let Projection::Perspective(p) = &mut *proj {
        p.fov = vfov_of(s.hfov);
        // **近裁剪面必须压下来**：Bevy 默认 near = 0.1 m，而这条路线要贴到桌面
        // 上方 3 厘米、要贴着牌面掠过 —— 0.1 m 的 near 会把眼前的一切直接切掉
        // （2026-11-27 实测：5 cm 高度那一帧只剩一块被切开的黑面）。
        // 远面跟着收到 200 m：房间连雾在内 16 m 就到头了，这么配深度精度够用。
        p.near = 0.01;
        p.far = 200.0;
    }
    // 对焦跟着看点走：飞到哪儿，哪儿是清楚的。定死对焦距离的话，
    // 镜头一靠近，主体反而进了虚焦 —— 那是最容易露馅的一种错。
    if let Some(mut d) = dof {
        d.focal_distance = (s.look - s.eye).length().max(0.02);
    }
}

/// 弃牌飞行的基准时长（秒，动画时钟），跟 `layout::DISCARD_FLY` 是同一个数。
fn layout_flight() -> f32 {
    0.26
}

/// `MJ3D_CAM_FOLLOW=1` 开着没有。
pub fn follows() -> bool {
    std::env::var("MJ3D_CAM_FOLLOW").is_ok_and(|v| v != "0" && !v.is_empty())
}

/// `MJ3D_CAM_FOLLOW=1`：镜头**跟着正在飞的那张牌**走。
///
/// 为什么不是关键帧：宣传片的第三镜要"锚定一张牌，跟着它从手牌飞到桌面，
/// 牌在画面里的位置不动"。牌什么时候飞、飞多快、飞到哪，是牌局决定的 ——
/// 写死的时间轴对不上，只能让镜头去追目标。
///
/// 做法：找到此刻正在做入场动画的牌（带 `Appear` 且进度在 [delay, delay+dur)），
/// 把相机放到"牌的固定偏移"上，看向牌本身。偏移由 `MJ3D_FOLLOW_OFF` 给
/// （默认 `0,0.20,0.16`：牌的上方偏后，才看得见牌面和落点）。
///
/// 牌在世界里的位置直接读 `Transform` —— 桌面上的牌都是根实体，没挂父节点。
#[allow(clippy::type_complexity, clippy::too_many_arguments)]
pub fn follow_flyer(
    table: Option<Res<crate::play::Table>>,
    mut cam: Query<(&mut Transform, &mut Projection, Option<&mut DepthOfField>), With<MainCamera>>,
    tiles: Query<
        (
            Entity,
            &Transform,
            &crate::motion::Appear,
            &crate::scene::TileView,
        ),
        // 手牌层那排贴片也一直在做入场动画，但它在 y≈1.5 的半空里 ——
        // 一开始没排掉它，相机就锁死在半空，一帧牌都没跟住。
        (Without<MainCamera>, Without<crate::scene::HandOverlayTile>),
    >,
    // 牌面那块端面的本地旋转（相对牌身）。牌脸朝哪由它决定，不是根节点的 +z。
    // 又要 `Without<MainCamera>`：同一条系统里已经有 `&mut Transform` 的相机查询，
    // 再加一条读 `Transform` 的查询就是 B0001（Bevy 报完错直接 panic，不是退出）。
    faces: Query<(&ChildOf, &Transform), (With<crate::scene::TileFace>, Without<MainCamera>)>,
    mut offset: Local<Option<Vec3>>,
    // (跟的是哪个座位打的哪张牌, 平滑后的牌面法线, 平滑后的画面上方)
    //
    // 用 (座位, 牌) 当身份、**不用实体 id**：弃牌每重建一次，飞牌就是一个新实体，
    // 拿 id 比对会以为"换了一张牌"从而立刻对齐 —— 交接那一刻就跳一下。
    mut smooth: Local<Option<((usize, majiang_core::tile::Tile), Vec3, Vec3)>>,
    time: Res<Time>,
    // 跟拍起止的时间线：剪片的时候按日志切，不靠肉眼找窗口
    mut clock: Local<f32>,
    mut was_on: Local<bool>,
    // 落地之后继续看一会儿：(最后一帧的相机姿态, 还剩几秒)
    mut tail: Local<Option<(Transform, f32)>>,
    // 诊断节流（`MJ3D_FOLLOW_TRACE=1`）：每 0.4 秒打一次"为什么没跟住"
    mut trace_at: Local<f32>,
    // 这一次跟拍锁的是哪一张牌、从哪一刻开始（以 `last_discard` 换人为准）
    mut engaged: Local<Option<((usize, majiang_core::tile::Tile), f32)>>,
) {
    let off = *offset.get_or_insert_with(|| {
        let raw = std::env::var("MJ3D_FOLLOW_OFF").unwrap_or_else(|_| "0,0.20,0.16".into());
        let v: Vec<f32> = raw
            .split(',')
            .filter_map(|n| n.trim().parse::<f32>().ok())
            .collect();
        if v.len() == 3 {
            Vec3::new(v[0], v[1], v[2])
        } else {
            Vec3::new(0.0, 0.20, 0.16)
        }
    });
    // **只跟"刚打出去的那张牌"。**
    //
    // 第一版是"任何一张正在做入场动画的牌都跟"——发牌、别人摸牌、副露全算，
    // 拍出来是一串乱跳的视角。判据用引擎自己的 `last_discard`：谁打的、哪张牌，
    // 再拿 `TileView` 的 seat/tile 对上那个正在飞的实体。这比"抛得高的就是弃牌"
    // 可靠 —— 副露和杠补牌也抛得高。
    let want = table.as_ref().and_then(|t| t.game.last_discard);
    let Some((want_seat, want_tile)) = want else {
        return;
    };
    // **判据不是 `Appear` 的时间窗口**（踩过）：
    // 牌落地之后 `Appear` 不会消失，`elapsed` 一直往上爬；同一张牌下次再被打出时
    // 视图是原地复用的，`elapsed` 不归零。于是"正在飞"的那个窗口根本对不上 ——
    // 日志里能看到 want 明明在、同牌照也在，但 elapsed=1.09 早就越过了 delay+dur。
    //
    // 改成看**事件**：`last_discard` 一换，就锁定新那张，跟它
    // `HOLD + 飞行 + 尾巴` 那么久。这期间每一帧都在同牌照里挑"离静止位最远"的那张
    // （真在飞的那张离 base 最远），它落回 base 之后仍然跟着，画面才是连续的。
    let want_key = (want_seat, want_tile);
    if engaged.as_ref().map(|(k, _)| *k) != Some(want_key) {
        *engaged = Some((want_key, *clock));
        info!(
            "跟拍 开始 {:.2}s want=({},{})",
            *clock,
            want_seat,
            want_tile.id()
        );
        *was_on = true;
        *smooth = None;
        *tail = None;
    }
    let span: f32 = {
        let flight_scale: f32 = std::env::var("MJ3D_FLIGHT_SCALE")
            .ok()
            .and_then(|v| v.trim().parse::<f32>().ok())
            .filter(|v| *v > 0.0)
            .unwrap_or(1.0);
        let hold: f32 = std::env::var("MJ3D_DISCARD_HOLD")
            .ok()
            .and_then(|v| v.trim().parse::<f32>().ok())
            .unwrap_or(0.0);
        let tail_secs: f32 = std::env::var("MJ3D_FOLLOW_TAIL")
            .ok()
            .and_then(|v| v.trim().parse::<f32>().ok())
            .unwrap_or(1.2);
        hold + layout_flight() / flight_scale + tail_secs + 0.5
    };
    let engaged_for = engaged.as_ref().map(|(_, t0)| *clock - *t0).unwrap_or(0.0);
    let flying = tiles
        .iter()
        .filter(|(_, tf, _, view)| {
            view.seat == Some(want_seat)
                && view.tile == want_tile
                // **落点必须在牌河里**。碰/杠也会把"刚打出的那张牌"从牌河飞到家门口，
                // 座位和牌面同样对得上 —— 只按 (座位, 牌) 认，会跟着一张被碰走的牌
                // 飞到副露带去。牌河在牌墙以内（径 < 0.25），副露带在墙外。
                && view.base.x.abs() < 0.25
                && view.base.z.abs() < 0.25
                && !tf.translation.is_nan()
        })
        // 同一张牌面可能有两张视图：挑"离静止位最远"的那张 —— 正在飞的那张。
        .max_by(|a, b| {
            let da = (a.1.translation - a.3.base).length();
            let db = (b.1.translation - b.3.base).length();
            da.total_cmp(&db)
        });
    let flying = if engaged_for <= span { flying } else { None };
    *clock += time.delta_secs();
    // 诊断：说清是哪一关没过。只在 `MJ3D_FOLLOW_TRACE=1` 时打，0.4 秒一次。
    if std::env::var("MJ3D_FOLLOW_TRACE").is_ok_and(|v| v != "0" && !v.is_empty())
        && *clock - *trace_at > 0.4
    {
        *trace_at = *clock;
        let mut with_appear = 0;
        let mut same_tile = Vec::new();
        for (_, tfx, apx, vx) in tiles.iter() {
            with_appear += 1;
            if vx.seat == Some(want_seat) && vx.tile == want_tile {
                same_tile.push(format!(
                    "base=({:.2},{:.2},{:.2}) elapsed={:.2} delay={:.2} dur={:.2} pos=({:.2},{:.2},{:.2})",
                    vx.base.x,
                    vx.base.z,
                    vx.base.y,
                    apx.elapsed,
                    apx.delay,
                    apx.dur,
                    tfx.translation.x,
                    tfx.translation.z,
                    tfx.translation.y
                ));
            }
        }
        if flying.is_none() {
            info!(
                "跟拍 没跟住 @{:.2}s want=({},{}) 带Appear的牌={} 同牌={:?}",
                *clock,
                want_seat,
                want_tile.id(),
                with_appear,
                same_tile
            );
        }
    }
    let Some((entity, tf, _, _)) = flying else {
        if *was_on {
            info!("跟拍 结束 {:.2}s", *clock);
            *was_on = false;
        }
        // **落地后停一会儿**：牌一落，`Appear` 就结束，跟拍系统这一帧就交还镜头 ——
        // 画面立刻跳回俯视机位，最后落定那一下根本看不到。
        // 这里把最后的姿态再顶住 `MJ3D_FOLLOW_TAIL` 秒（默认 1.2）。
        if let Some((pose, left)) = tail.as_mut()
            && *left > 0.0
        {
            *left -= time.delta_secs();
            if let Ok((mut cam_tf, _, _)) = cam.single_mut() {
                *cam_tf = *pose;
            }
        }
        return;
    };
    if !*was_on {
        info!("跟拍 开始 {:.2}s", *clock);
        *was_on = true;
    }
    let target = tf.translation;
    let Ok((mut cam_tf, mut proj, dof)) = cam.single_mut() else {
        return;
    };

    // `MJ3D_FOLLOW_FACE=1`：**相机始终垂直于牌面**。
    //
    // 普通的跟拍只跟位置（偏移固定在世界坐标里），牌一边飞一边翻，观众看到的
    // 是它的侧边、背面。这里改成跟着牌自己的坐标系走：相机放在"牌面法线"方向上，
    // 视线正对牌面，画面上方对齐牌的上沿 —— 牌怎么翻，镜头就怎么翻，
    // 牌面永远正对着观众。距离 `MJ3D_FOLLOW_DIST`（默认 0.30 米）。
    let face_mode = std::env::var("MJ3D_FOLLOW_FACE").is_ok_and(|v| v != "0" && !v.is_empty());
    let (pos, up, dist) = if face_mode {
        // 牌面朝哪，问那块端面自己 —— 它的本地旋转相对牌身是固定的，
        // 乘上牌身的世界旋转就得到这一帧的牌面朝向。立着的手牌和躺着的弃牌
        // 姿态不同，但这条换算对两者都成立。
        //
        // 之前直接拿根节点的 `rotation * Z` 当法线：桌上躺着的牌是对的，
        // 立着的手牌就错到侧面去了（停住那两秒只看见一排牌的侧边）。
        let face_rot = faces
            .iter()
            .find(|(child_of, _)| child_of.parent() == entity)
            .map(|(_, local)| local.rotation)
            .unwrap_or(Quat::IDENTITY);
        let world = tf.rotation * face_rot;
        let normal = world * Vec3::Z;
        let up = world * Vec3::Y;
        let dist = std::env::var("MJ3D_FOLLOW_DIST")
            .ok()
            .and_then(|v| v.trim().parse::<f32>().ok())
            .filter(|v| *v > 0.05)
            .unwrap_or(0.30);
        // 牌面朝上（落地那一刻）时，法线和"牌的上沿"几乎垂直 —— 正常。
        // 真正会炸的是 forward 和 up 平行，那时候换一个临时上方向。
        // `MJ3D_FOLLOW_FACE=stable`：同样正对牌面，但**不让画面跟着牌滚**。
        // 做法是把世界的"上"投影到牌面所在的平面上当画面上方；牌翻到面朝天时
        // 这个投影退化，就退回牌自己的上沿。
        let stable =
            std::env::var("MJ3D_FOLLOW_FACE").is_ok_and(|v| v.eq_ignore_ascii_case("stable"));
        let up = if stable {
            let projected = Vec3::Y - normal * Vec3::Y.dot(normal);
            if projected.length() > 0.02 {
                projected.normalize()
            } else {
                up
            }
        } else {
            up
        };
        // **交接保护**：起飞那一两秒里牌的朝向变化最快，相机如果立刻跟着转，
        // 看上去就是"跳切"（停住时在牌的正前方，一飞就绕着牌甩大半圈）。
        // 这里把法线和画面上方都做时间平滑：视线仍然每帧对准牌心（牌不会偏），
        // 只是"从哪个侧面看"慢慢过渡过去。时间常数 `MJ3D_FOLLOW_TAU`（默认 0.18 s）。
        let tau: f32 = std::env::var("MJ3D_FOLLOW_TAU")
            .ok()
            .and_then(|v| v.trim().parse::<f32>().ok())
            .filter(|v| *v > 0.001)
            .unwrap_or(0.18);
        let alpha = 1.0 - (-time.delta_secs() / tau).exp();
        // 换了另一张牌就立刻对齐 —— 否则相机会从上一张的位置横穿整张桌子滑过来
        let key = (want_seat, want_tile);
        let (n_s, up_s) = match smooth.as_ref() {
            Some((k, n0, u0)) if *k == key => (
                n0.slerp(normal, alpha).normalize(),
                u0.slerp(up, alpha).normalize(),
            ),
            _ => (normal, up),
        };
        *smooth = Some((key, n_s, up_s));
        let fwd = -n_s;
        let up = if fwd.dot(up_s).abs() > 0.99 {
            Vec3::Z
        } else {
            up_s
        };
        (target + n_s * dist, up, dist)
    } else {
        (target + off, Vec3::Y, off.length())
    };
    *cam_tf = Transform::from_translation(pos).looking_at(target, up);
    let tail_secs: f32 = std::env::var("MJ3D_FOLLOW_TAIL")
        .ok()
        .and_then(|v| v.trim().parse::<f32>().ok())
        .unwrap_or(1.2);
    *tail = Some((*cam_tf, tail_secs));
    if let Projection::Perspective(p) = &mut *proj {
        p.near = 0.01;
        p.far = 200.0;
    }
    if let Some(mut d) = dof {
        d.focal_distance = dist.max(0.02);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keys() -> Vec<Key> {
        vec![
            Key {
                t: 0.0,
                eye: [0.0, 0.02, 0.62],
                look: [0.0, 0.02, 0.0],
                fov: 40.0,
            },
            Key {
                t: 5.0,
                eye: [0.0, 0.30, 0.30],
                look: [0.0, 0.0, 0.0],
                fov: 50.0,
            },
            Key {
                t: 10.0,
                eye: [0.0, 1.72, 0.0],
                look: [0.0, 0.0, 0.001],
                fov: 58.0,
            },
        ]
    }

    /// 关键帧上采样必须**正好**落在关键帧上：差一点点，镜头在那里就会"咔"一下。
    #[test]
    fn 关键帧处采样等于关键帧() {
        let ks = keys();
        for k in &ks {
            let s = sample(&ks, k.t).unwrap();
            assert!(
                (s.eye - Vec3::from(k.eye)).length() < 1e-4,
                "t={} 眼位偏了",
                k.t
            );
            assert!(
                (s.look - Vec3::from(k.look)).length() < 1e-4,
                "t={} 看点偏了",
                k.t
            );
            assert!((s.hfov - k.fov).abs() < 1e-3, "t={} 视野偏了", k.t);
        }
    }

    /// 两头要夹住：片头停在第一帧，片尾停在最后一帧，不能外推飞出去。
    #[test]
    fn 两头夹住() {
        let ks = keys();
        let head = sample(&ks, -3.0).unwrap();
        assert!((head.eye - Vec3::from(ks[0].eye)).length() < 1e-4);
        let tail = sample(&ks, 99.0).unwrap();
        assert!((tail.eye - Vec3::from(ks[2].eye)).length() < 1e-4);
    }

    /// 逐帧走一遍，位置不能有跳变（一秒内位移超过 1.5 m 就是"抽了一下"）。
    #[test]
    fn 逐帧不跳变() {
        let ks = keys();
        let mut prev = sample(&ks, 0.0).unwrap().eye;
        let mut t = 0.0;
        while t <= 10.0 {
            t += 1.0 / 60.0;
            let eye = sample(&ks, t).unwrap().eye;
            let step = (eye - prev).length();
            assert!(step < 0.025, "t={t:.3} 处一步走了 {step:.4} m");
            prev = eye;
        }
    }

    /// 水平视野按 16:9 换算：58° 水平 → 34.6° 垂直（跟坐姿机位那套一致）。
    #[test]
    fn 水平视野换算垂直() {
        let v = vfov_of(58.0).to_degrees();
        assert!((v - 34.6).abs() < 0.2, "算出来 {v:.2}°");
    }

    /// 写坏的关键帧文件要当场报错，别等到成片里镜头抽了才发现。
    #[test]
    fn 时间不递增要报错() {
        let dir = std::env::temp_dir().join(format!("mj3d-cam-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("bad.json");
        std::fs::write(
            &p,
            r#"{"keys":[{"t":5,"eye":[0,0,0],"look":[0,0,1]},{"t":5,"eye":[0,1,0],"look":[0,0,1]}]}"#,
        )
        .unwrap();
        let err = load(&p).unwrap_err();
        assert!(err.contains("严格递增"), "报错文案是「{err}」");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// 只有一个关键帧等于没路线，要报错（不然镜头定死在那里、什么也看不出来）。
    #[test]
    fn 只有一个关键帧要报错() {
        let dir = std::env::temp_dir().join(format!("mj3d-cam1-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("one.json");
        std::fs::write(&p, r#"{"keys":[{"t":0,"eye":[0,0,0],"look":[0,0,1]}]}"#).unwrap();
        let err = load(&p).unwrap_err();
        assert!(err.contains("至少要两个关键帧"), "报错文案是「{err}」");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
