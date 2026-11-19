//! 一局结束后的结算牌：**赢家那侧的番牌** + **荒庄那一块**。
//!
//! 用户定的形制（他打麻将的四步：检查赢家的牌 → 复盘 → 记分）：
//! > 首先清空赢家前方桌面的弃牌，腾出区域……将"缺门""自摸"这类附加效果也做成
//! > 木质标牌显示在赢家桌面上……荒庄也可以做成牌，不过要和其它木牌样式有较大差异
//! > ——它不是胡牌的附加属性，是一种"结果"，同样放在清空后的弃牌区。
//!
//! 所以这个模块只管两件事：**在清出来的那块空地上摆牌**，以及**摆的方式**。
//! 弃牌怎么收拢在 `layout.rs` / `scene::discard_pose_gathered` 里，铜牌（四家分数）
//! 走的是桌心机关，各归各的。
//!
//! 为什么这些牌能提前烘：番名是**封闭词汇表**（`majiang-core/src/score.rs` 里 13 个），
//! 荒庄只有一种。3D 视图里排不了字（`Text2d` 不出图），但这批字是死的一张一张烘，
//! 运行时只换材质 —— 跟圈/局侧板、座位名牌一个路子。

use bevy::prelude::*;
use majiang_core::engine::{Phase, RoundResult};

use crate::play::{settle_plaques, Plaques, Table};
use crate::scene::{SeatPlate, TABLE_TOP_Y};

/// 一块番牌的尺寸（米）：40 × 62 mm，厚 10 mm。
pub const PLAQUE_W: f32 = 0.040;
pub const PLAQUE_H: f32 = 0.062;
pub const PLAQUE_T: f32 = 0.010;
/// 牌与牌的缝
pub const PLAQUE_GAP: f32 = 0.008;
/// 结算牌离桌心的距离。
///
/// 0.200 那版和**动作筹码**（继续/扣/添，在 0.180、约 90 mm 见方）径向叠在一起 ——
/// 用户截图里"结算卡片被压住"就是它。0.255 是能同时躲开筹码（外沿 0.225）和牌墙
/// （内沿 0.303）的位置：0.255 ± 31 mm = 0.224 ~ 0.286。
pub const PLAQUE_R: f32 = 0.255;
/// 荒庄牌：比番牌宽一点的一块（78 mm；120 mm 那版用户说"太宽了不好看"）。
pub const DRAW_W: f32 = 0.078;

/// 这一排牌走哪条轴、步距多大、每块沿那条轴多长。
///
/// 正对着的两家沿 x 排（40 mm 宽就够）；左右两家沿 z 排 —— 牌本身的进深就是
/// 62 mm，还按 48 mm 排会互相压住。摆牌和"要给中间让多宽"都从这里推，只算一处。
fn row_axis(seat: usize, w: f32, h: f32) -> (f32, f32) {
    if matches!(seat, 1 | 3) {
        (PLAQUE_H + PLAQUE_GAP, h)
    } else {
        (PLAQUE_W + PLAQUE_GAP, w)
    }
}

/// 结算牌怎么摆：几列几排，以及沿两个方向各占多少。
///
/// 用户："尽可能让结算徽章不要占太宽 —— 4 个徽章，1×4 就比 2×2 占的空间多。"
/// 对。徽章是一排铺开的，而弃牌要让开的正是**这一排的宽度**。所以按"沿横轴最窄"
/// 来选列数：1×4 占 184 mm，2×2 只占 88 mm，少让 96 mm 给弃牌。
#[derive(Clone, Copy)]
pub struct PlaqueGrid {
    pub cols: usize,
    pub rows: usize,
    pub pitch_along: f32,
    pub pitch_radial: f32,
    pub along: f32,
    pub radial: f32,
}

impl PlaqueGrid {
    /// 沿横轴的半宽（收拢弃牌照这个让位）
    pub fn half(&self) -> f32 {
        (self.cols.saturating_sub(1) as f32 * self.pitch_along) * 0.5 + self.along * 0.5
    }
    /// 沿径向的半宽（判"和弃牌撞不撞"用这个）
    pub fn radial_half(&self) -> f32 {
        (self.rows.saturating_sub(1) as f32 * self.pitch_radial) * 0.5 + self.radial * 0.5
    }
}

/// 径向最多铺多宽：以 `PLAQUE_R` 为中线，两头都不能出牌墙内沿。
///
/// - 侧家（1/3）：径向那条边是牌宽 40 mm，两排 88 mm → 放得下，
///   **4 个徽章走 2×2**，沿边占宽从 184 mm 降到 132 mm（弃牌少撤 49 mm）
/// - 上下家（0/2）：径向那条边是牌长 62 mm，两排 202 mm → 放不下，只能一排
///
/// 用户 2026-11-19："侧家换两排。"
fn max_radial_span() -> f32 {
    let wall_inner = crate::scene::WALL_RING - crate::scene::TILE_T / 2.0 - 0.002;
    2.0 * (wall_inner - PLAQUE_R)
}

/// 挑一种最"窄"的摆法。
fn grid_for(seat: usize, count: usize, w: f32, h: f32) -> PlaqueGrid {
    let (pitch_along, along) = row_axis(seat, w, h);
    // 径向尺寸就是另一条边的长度
    let radial = if matches!(seat, 1 | 3) { w } else { h };
    let pitch_radial = radial + PLAQUE_GAP;
    let count = count.max(1);
    let mut best: Option<PlaqueGrid> = None;
    for cols in 1..=count {
        let rows = count.div_ceil(cols);
        let span = (rows - 1) as f32 * pitch_radial + radial;
        if span > max_radial_span() {
            continue;
        }
        let g = PlaqueGrid { cols, rows, pitch_along, pitch_radial, along, radial };
        if best.map(|b| g.half() < b.half()).unwrap_or(true) {
            best = Some(g);
        }
    }
    // 全都塞不下（番名特别多）：退回单列，宁可窄、让它往深处长
    best.unwrap_or(PlaqueGrid {
        cols: 1,
        rows: count,
        pitch_along,
        pitch_radial,
        along,
        radial,
    })
}

/// 一排结算牌沿"座位横轴"占多宽（米，半宽）。
///
/// 收拢弃牌得照着它让位 —— 写死一个数的话，番数一多那排牌就戳进弃牌里
/// （用户 2026-11-18："侧边玩家胡牌后，弃牌区让开的空间不够"）。
pub fn row_half(seat: usize, count: usize, w: f32, h: f32) -> f32 {
    grid_for(seat, count, w, h).half()
}

/// 这一局结算牌要占的那条带子：`(哪一家, 沿横轴的半宽)`。没有结算牌 = `None`。
///
/// 赢家是谁就清谁那一侧；荒庄没有赢家，清玩家自己这一侧（结算牌摆在玩家面前）。
pub fn band_half(result: Option<&RoundResult>) -> Option<(usize, f32)> {
    match result? {
        RoundResult::Win(w) => Some((
            w.seat,
            row_half(w.seat, w.fan.len(), PLAQUE_W, PLAQUE_H),
        )),
        RoundResult::Draw => Some((0, row_half(0, 1, DRAW_W, PLAQUE_H))),
    }
}

/// 落牌的节奏：一块一块往下按，不是一排放上去。
const DROP_STAGGER: f32 = 0.11;
const DROP_SECS: f32 = 0.13;
const DROP_FROM: f32 = 0.045;

// --- 铜牌上的数字 -------------------------------------------------------
//
// 用户看过第一版（风字 + 座位名 + 「本局/累计」两行）："太复杂。结算牌的位置本身
// 就代表了玩家风向，所以不需要再写风。只显示本局的得分数值就可以了。"
//
// 所以铜牌上**只有一个数**，居中。位置就是身份（四块板在四个风位上）。
/// 数字的高度（米）；中心就在牌面正中
pub const SCORE_H: f32 = 0.034;
/// 一个字模格（烘出来是 12 × 20 mm，白色字形，颜色由材质给）
pub const DIGIT_W: f32 = 0.020;
pub const DIGIT_H: f32 = 0.020;

/// 字模下标：0..9 是数字，10 = `+`，11 = `-`，12 = `×`。
///
/// 跟着 `PlateAssets.digits` 的顺序走（那份是 `digit_0..9` + `sign_plus/minus/times`）。
pub fn glyph_of(ch: char) -> Option<usize> {
    match ch {
        '0'..='9' => Some(ch as usize - '0' as usize),
        '+' => Some(10),
        '-' => Some(11),
        '×' => Some(12),
        '余' => Some(13),
        '欠' => Some(14),
        '添' => Some(15),
        '扣' => Some(16),
        _ => None,
    }
}

/// 一局分怎么写成字：**「添 / 扣」，不用正负号**（用户 2026-11-18 定）。
///
/// 「余 / 欠」是**累计**的说法（账上还剩多少），「添 / 扣」是**这一手**的动作
/// （进了多少、出了多少）—— 两种账不能混着说。
pub fn score_text(v: i32) -> String {
    match v {
        0 => "0".to_string(),
        v if v > 0 => format!("添{v}"),
        v => format!("扣{}", -v),
    }
}

/// 累计分怎么写成字：**用「余 / 欠」，不用正负号**（用户 2026-11-18 定）。
pub fn total_text(v: i32) -> String {
    match v {
        0 => "0".to_string(),
        v if v > 0 => format!("余{v}"),
        v => format!("欠{}", -v),
    }
}

/// 番名 → 贴图。词汇表是死的那批（跟 `tools/gen-settle-labels.py` 的 `FANS` 一一对应）。
const FANS: [&str; 13] = [
    "胡牌", "缺门", "暗杠", "明杠", "庄家", "夹张", "边张", "吊张", "青龙", "圈风刻",
    "杠上开花", "放铳", "自摸",
];

#[derive(Resource)]
pub struct SettleAssets {
    /// 牌身：侧面那一圈颜色（正面整张都是烘好的贴图）
    body: Handle<StandardMaterial>,
    /// 每种牌面一份材质（贴图不同，不能共用）
    mats: Vec<(&'static str, Handle<StandardMaterial>)>,
    draw_mat: Handle<StandardMaterial>,
}

impl SettleAssets {
    fn face(&self, name: &str) -> Option<&Handle<StandardMaterial>> {
        self.mats
            .iter()
            .find(|(n, _)| *n == name)
            .map(|(_, h)| h)
    }
}

/// 上一次摆出来的是哪一套（内容没变就不重建 —— 重建会把落牌动画重演一遍）
#[derive(Resource, Default)]
pub struct SettleShown {
    key: Option<String>,
    /// 已经"摆完了"的那一套（用来在换局时收掉）
    spawned: bool,
}

#[derive(Component)]
pub struct SettlePlaque;

/// 刚落桌的牌：从空中轻轻按下去（不是掉下来 —— 有人把它放在桌上）。
#[derive(Component)]
pub struct Laying {
    t: f32,
    delay: f32,
    rest_y: f32,
}

pub fn spawn(commands: &mut Commands, server: &AssetServer, materials: &mut Assets<StandardMaterial>) {
    let faces: Vec<(&'static str, Handle<Image>)> = FANS
        .iter()
        .map(|n| (*n, server.load(format!("textures/labels/plaque_{n}.png"))))
        .collect();
    // 牌身：**浅木**（`#B08A56`）。为什么不跟桌框一样用红木：红木对台呢只有
    // 1.12:1，牌子躺在台呢上会糊成一片（算过）；浅木靠亮度和投影才立得住。
    // 面板是烘在贴图里的黑漆，周围一圈透明，露出来的就是这块浅木。
    let body = materials.add(StandardMaterial {
        base_color: Color::srgb(0.69, 0.54, 0.34),
        perceptual_roughness: 0.62,
        ..default()
    });
    let mut mats = Vec::with_capacity(faces.len());
    for (name, tex) in &faces {
        mats.push((
            *name,
            materials.add(StandardMaterial {
                base_color_texture: Some(tex.clone()),
                base_color: Color::WHITE,
                // 贴图**四周是透明的**：黑漆面板嵌在木头上，露出的木边由牌身给
                alpha_mode: AlphaMode::Blend,
                cull_mode: None,
                perceptual_roughness: 0.62,
                ..default()
            }),
        ));
    }
    let draw = server.load("textures/labels/plaque_draw.png");
    let draw_mat = materials.add(StandardMaterial {
        base_color_texture: Some(draw),
        base_color: Color::WHITE,
        perceptual_roughness: 0.35,
        ..default()
    });
    commands.insert_resource(SettleAssets {
        body,
        mats,
        draw_mat,
    });
    commands.init_resource::<SettleShown>();
    commands.init_resource::<TotalsShown>();
}

// --- 名牌右边的累计分 -----------------------------------------------------
//
// 累计分挂在**名牌上**（用户："如果玩家想看累计分数，我觉得干脆和玩家名字放在一起"）。
// 名字是烘好的贴图，右边留了一格暗槽（`tools/gen-table-labels.py::plate`），
// 数字用和铜牌同一套字模拼 —— 只是这里贴在平躺的名牌上，不需要那 180° 的 UV。
/// 累计分那个数：**跟名字一样大**（用户："积分字体大小与名字相同"）。
///
/// 牌上的名字是 60 px 烘的（2.8 px/mm → 字号 21.4 mm）；字模那张图里字形是
/// 0.86 em 画的，所以缩放 = 21.4 / (0.86 × 20) ≈ 1.24。
pub const TOTAL_EM: f32 = 0.0250;
/// 名牌上"余/欠 + 数字"这一串**左端**的位置（名牌局部坐标，米）。
/// 名牌 160 × 44 mm：名字右对齐到 46%（局部 -6.4 mm），这一串从正中（0）起，
/// 和名字之间留 6.4 mm —— 用户："名字与积分之间距离太大"。
pub const TOTAL_LEFT: f32 = 0.0;
/// 这一串能用的宽度（米）：到右边留 8 mm 边
pub const TOTAL_ROOM: f32 = 0.072;
pub const TOTAL_Z: f32 = 0.0;

/// 一个字模的步进（按格宽的倍数）：数字窄（≈0.62 em），汉字满格（1.0 em）。
///
/// 格是正方形的，数字墨迹只有 8~9 mm，按整格推进会排成"1 2"两下里。
pub fn advance(ch: char) -> f32 {
    if ch.is_ascii_digit() { 0.62 } else { 1.0 }
}

#[derive(Resource)]
pub struct TotalsAssets {
    mesh: Handle<Mesh>,
    mats: Vec<Handle<StandardMaterial>>,
}

#[derive(Component)]
pub struct TotalDigit;

/// 上一次摆出来的累计分。
///
/// 以前是 `Local`，回主菜单时清不掉 —— 桌上还挂着上一将的余/欠。
/// 做成资源，进牌局/回菜单时能被显式作废。
#[derive(Resource, Default)]
pub struct TotalsShown(pub Option<[i32; 4]>);

pub fn spawn_totals(
    commands: &mut Commands,
    server: &AssetServer,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
) {
    // 和 `digit_*` 同一批图，但这里**不转 UV**：名牌是平躺的 Plane3d，字朝玩家读
    let mesh = meshes.add(
        Plane3d::default()
            .mesh()
            .size(DIGIT_W * DIGIT_H / DIGIT_H, DIGIT_H),
    );
    let mut mats = Vec::new();
    for name in ["0", "1", "2", "3", "4", "5", "6", "7", "8", "9"]
        .into_iter()
        .chain(["plus", "minus", "times", "yu", "qian", "tian", "kou"])
    {
        let file = if name.len() == 1 {
            format!("textures/labels/digit_{name}.png")
        } else {
            format!("textures/labels/sign_{name}.png")
        };
        let tex: Handle<Image> = server.load(file);
        mats.push(materials.add(StandardMaterial {
            base_color_texture: Some(tex),
            base_color: Color::srgb(0.784, 0.643, 0.376),
            alpha_mode: AlphaMode::Blend,
            unlit: true,
            cull_mode: None,
            ..default()
        }));
    }
    commands.insert_resource(TotalsAssets { mesh, mats });
}

/// 累计分变了就重摆那四个数（一局一次，别的帧直接返回）。
pub fn sync_totals(
    mut commands: Commands,
    table: Res<Table>,
    assets: Option<Res<TotalsAssets>>,
    plates: Query<(Entity, &SeatPlate)>,
    children: Query<&Children>,
    digits: Query<(), With<TotalDigit>>,
    mut shown: ResMut<TotalsShown>,
) {
    let Some(assets) = assets else {
        return;
    };
    let (_, total) = crate::play::scores(&table);
    if shown.0.as_ref() == Some(&total) {
        return;
    }
    shown.0 = Some(total);
    for (entity, plate) in &plates {
        if let Ok(kids) = children.get(entity) {
            for kid in kids.iter() {
                if digits.contains(kid) {
                    commands.entity(kid).despawn();
                }
            }
        }
        let seat = plate.0;
        let text = total_text(total[seat]);
        // 字模是 0.86 em 画的，先换算成"和名字同一个字号"
        let mut k = TOTAL_EM / (0.86 * DIGIT_H);
        let span: f32 = text.chars().map(advance).sum::<f32>() * DIGIT_W * k;
        if span > TOTAL_ROOM {
            k *= TOTAL_ROOM / span;
        }
        let cell = DIGIT_W * k;
        let mut x = TOTAL_LEFT;
        for ch in text.chars() {
            let Some(g) = glyph_of(ch) else {
                continue;
            };
            let w = advance(ch) * cell;
            commands.entity(entity).with_children(|parent| {
                parent.spawn((
                    TotalDigit,
                    Mesh3d(assets.mesh.clone()),
                    MeshMaterial3d(assets.mats[g].clone()),
                    Transform::from_xyz(x + w / 2.0, 0.0004, TOTAL_Z)
                        .with_scale(Vec3::new(k, k, 1.0)),
                ));
            });
            x += w;
        }
    }
}

/// 这一局要摆的那一套（描述，不含实体）。
///
/// `key` 用来判断"要不要重摆"：圈局 + 座位 + 番名列表。只比字符串，不比实体。
fn wanted(table: &Table) -> (String, Plaques) {
    let plaques = settle_plaques(table);
    let (da, dr) = crate::debug_layout::plaque_offset();
    // 偏移也算进 key：调一下就得重摆，否则实体还停在老位置
    let key = match &plaques {
        Plaques::None => String::new(),
        Plaques::Draw => format!("draw:{}:{da:.3}:{dr:.3}", table.series.round_no),
        Plaques::Fan { seat, names } => format!(
            "fan:{}:{}:{}:{da:.3}:{dr:.3}",
            table.series.round_no,
            seat,
            names.join(",")
        ),
    };
    (key, plaques)
}

pub fn sync_settle(
    mut commands: Commands,
    table: Res<Table>,
    assets: Option<Res<SettleAssets>>,
    mut meshes: ResMut<Assets<Mesh>>,
    existing: Query<Entity, With<SettlePlaque>>,
    mut shown: ResMut<SettleShown>,
) {
    let Some(assets) = assets else {
        return;
    };
    let (key, plaques) = wanted(&table);
    // 牌局进行中不摆；一局结束才出现
    let active = table.game.phase == Phase::Ended;
    let key = if active { key } else { String::new() };
    if shown.key.as_deref() == Some(key.as_str()) && shown.spawned == active {
        return;
    }
    // 内容真的变了才清空重摆
    for e in &existing {
        commands.entity(e).despawn();
    }
    shown.key = Some(key.clone());
    shown.spawned = active;
    if !active {
        return;
    }

    match plaques {
        Plaques::None => {}
        Plaques::Draw => {
            // `count` 必须是 1：整排居中的公式是 `index - (count-1)/2`，
            // 传 0 就等于把这一块推出去**半格**（用户报的"没有居中"就是这个）。
            spawn_plaque(
                &mut commands, &mut meshes, &assets, 0, 0.0, DRAW_W, PLAQUE_H,
                assets.draw_mat.clone(), assets.body.clone(), 1,
            );
        }
        Plaques::Fan { seat, names } => {
            let n = names.len();
            for (i, name) in names.iter().enumerate() {
                let Some(mat) = assets.face(name) else {
                    warn!("结算牌：没有「{name}」这张牌面");
                    continue;
                };
                spawn_plaque(
                    &mut commands, &mut meshes, &assets, seat, i as f32, PLAQUE_W, PLAQUE_H,
                    mat.clone(), assets.body.clone(), n,
                );
            }
        }
    }
}

/// 摆一块牌。`index`/`count` 决定它在那一排里的位置（整排居中）。
#[allow(clippy::too_many_arguments)]
fn spawn_plaque(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    _assets: &SettleAssets,
    seat: usize,
    index: f32,
    w: f32,
    h: f32,
    face: Handle<StandardMaterial>,
    body: Handle<StandardMaterial>,
    count: usize,
) {
    // 步距按**这一排沿哪条轴**算（见 `row_axis`）；摆法按"最窄"的网格来
    let grid = grid_for(seat, count.max(1), w, h);
    let idx = index as usize;
    let col = idx % grid.cols;
    let row = idx / grid.cols;
    let t = col as f32 - (grid.cols as f32 - 1.0) / 2.0;
    let radial = row as f32 - (grid.rows as f32 - 1.0) / 2.0;
    // 一排牌往哪边排：位置按座位换边（在赢家那一侧），但**顺序永远是玩家眼里的
    // 从左到右**（引擎报的番名第一项在最左）。跟着 `seat_facing` 转会 180° 翻转，
    // 对家赢的那一排就变成从右往左读 —— 牌面是给人看的，不是给 AI 看的。
    let (dir, base) = match seat {
        1 => (Vec3::Z, Vec3::new(PLAQUE_R, 0.0, 0.0)),
        2 => (Vec3::X, Vec3::new(0.0, 0.0, -PLAQUE_R)),
        3 => (Vec3::Z, Vec3::new(-PLAQUE_R, 0.0, 0.0)),
        _ => (Vec3::X, Vec3::new(0.0, 0.0, PLAQUE_R)),
    };
    // 径向：以 PLAQUE_R 为中线，按排数上下展开
    let outward = base.normalize_or_zero();
    let (da, dr) = crate::debug_layout::plaque_offset();
    let pos = base + dir * (t * grid.pitch_along + da) + outward * (radial * grid.pitch_radial + dr)
        + Vec3::Y * TABLE_TOP_Y;
    let rest_y = TABLE_TOP_Y + PLAQUE_T / 2.0;
    commands
        .spawn((
            SettlePlaque,
            Mesh3d(meshes.add(Cuboid::new(w, PLAQUE_T, h))),
            MeshMaterial3d(body),
            Transform::from_translation(Vec3::new(pos.x, rest_y + DROP_FROM, pos.z)),
            Visibility::default(),
            Laying {
                t: 0.0,
                delay: DROP_STAGGER * index,
                rest_y,
            },
        ))
        .with_children(|parent| {
            // 牌面：贴在顶上的一层薄片（`Plane3d` 默认就躺在 XZ、法线朝上）
            parent.spawn((
                Mesh3d(meshes.add(Plane3d::default().mesh().size(w - 0.0006, h - 0.0006))),
                MeshMaterial3d(face),
                Transform::from_xyz(0.0, PLAQUE_T / 2.0 + 0.0002, 0.0),
            ));
        });
}

/// 落牌：延迟之后从 `+45 mm` 按到桌面上，带一点减速。
pub fn animate_settle(time: Res<Time>, mut q: Query<(&mut Laying, &mut Transform)>) {
    let dt = time.delta_secs();
    for (mut l, mut tf) in &mut q {
        if l.delay > 0.0 {
            l.delay -= dt;
            continue;
        }
        l.t += dt;
        let k = (l.t / DROP_SECS).clamp(0.0, 1.0);
        // 缓出：按下去是"放"，不是"砸"，末段慢下来
        let ease = 1.0 - (1.0 - k) * (1.0 - k);
        tf.translation.y = l.rest_y + DROP_FROM * (1.0 - ease);
        if k >= 1.0 {
            tf.translation.y = l.rest_y;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn table() -> Table {
        let seats = crate::play::seats();
        let game = majiang_core::engine::Game::new(majiang_core::rules::Rules::shanxi(), 7, seats, 0);
        Table::new(game, false, false)
    }

    /// 结算牌那一排和收拢后的弃牌之间还剩多宽（米，负数 = 压上了）。
    ///
    /// 转成"座位本地坐标"再比：两张都是轴对齐的矩形，本地 x 是横轴、本地 z 是径向。
    fn gap(seat: usize, count: usize, total: usize) -> f32 {
        let facing = crate::scene::seat_facing(seat);
        let (row, radial) = (facing * Vec3::X, facing * Vec3::Z);
        let half = row_half(seat, count, PLAQUE_W, PLAQUE_H);
        // 那排牌自己：横轴半宽 `half`，径向半宽按**实际网格**算
        // （4 个徽章从 1×4 改成 2×2 以后径向铺得更宽，这里不跟着改就是自欺欺人）
        let plaque_radial = grid_for(seat, count, PLAQUE_W, PLAQUE_H).radial_half();
        let mut worst = f32::INFINITY;
        for i in 0..total {
            let p = crate::scene::discard_pose_gathered(seat, i, total, half).translation;
            // 横轴方向：两组弃牌分在 ±，取绝对值
            let dr = p.dot(row).abs()
                - (half + crate::scene::TILE_W / 2.0);
            // 径向方向：弃牌是 31 × 43 躺平，径向占 43
            let dz = (p.dot(radial) - PLAQUE_R).abs()
                - (plaque_radial + crate::scene::TILE_H / 2.0);
            // 两个方向都错开才算分开：取两者中大的那个（负 = 两个方向都压着）
            worst = worst.min(dr.max(dz));
        }
        worst
    }

    /// 收拢弃牌得给结算牌让够地方 —— 番数越多那排牌越长，让位就得越宽。
    ///
    /// 用户 2026-11-18："侧边玩家胡牌后，弃牌区让开的空间不够"。
    /// 原来让位宽度写死 175 mm，3 番时只剩 25 mm、4 番时那排牌直接戳进弃牌里。
    ///
    /// 两条线：
    /// - **永远不许重叠**（`g >= 0`）；
    /// - 常见范围内（12 张以内）必须让够 `DISCARD_CLEARANCE`。
    ///
    /// 为什么会分两条：收拢后的弃牌**最多摊两排**（排一多就往桌心走，会撞进旁边
    /// 那家的弃牌带 —— 用户报过）。两排 + 大番（结算牌那排很长）+ 17 张以上，
    /// 在 0.9 m 的桌面上是装不下 45 mm 的，只能在"紧一点"和"压到邻居"之间选一个。
    #[test]
    fn 收拢弃牌给结算牌让够地方() {
        for seat in 0..4 {
            for count in 1..=8 {
                for total in 1..=crate::scene::DISCARD_CAP {
                    let half = row_half(seat, count, PLAQUE_W, PLAQUE_H);
                    let g = gap(seat, count, total);
                    assert!(
                        g >= -1e-4,
                        "座位{seat} {count}番 {total}张弃牌：压到结算牌上了（重叠 {:.1} mm）",
                        -g * 1000.0
                    );
                    // 7 番以上那排牌自己就顶到牌墙了，让不出 45 mm；那时只要不重叠
                    if total <= 12 && half < 0.15 {
                        // 留 2 mm 余量：牌本身有倒角，43 mm 和 45 mm 看不出来
                        assert!(
                            g >= crate::scene::DISCARD_CLEARANCE - 0.002,
                            "座位{seat} {count}番 {total}张弃牌：只剩 {:.1} mm（要 {:.1} mm）",
                            g * 1000.0,
                            crate::scene::DISCARD_CLEARANCE * 1000.0
                        );
                    }
                }
            }
        }
    }

    /// 番数多到那排牌比整条带子还长的时候，宁可挤一点也不能把弃牌推出台呢。
    #[test]
    fn 弃牌不会被推出台呢() {
        for seat in 0..4 {
            for count in 1..=11 {
                for total in 1..=crate::scene::DISCARD_CAP {
                    let half = row_half(seat, count, PLAQUE_W, PLAQUE_H);
                    for i in 0..total {
                        let p = crate::scene::discard_pose_gathered(seat, i, total, half)
                            .translation;
                        let facing = crate::scene::seat_facing(seat);
                        let along = p.dot(facing * Vec3::X).abs()
                            + crate::scene::TILE_W / 2.0;
                        assert!(
                            along <= crate::scene::TABLE_SIZE / 2.0,
                            "座位{seat} {count}番 {total}张弃牌：第{i}张到了 {:.1} mm，出桌了",
                            along * 1000.0
                        );
                    }
                }
            }
        }
    }

    /// 牌局进行中：一块牌都不摆。
    #[test]
    fn 打牌途中不摆结算牌() {
        let t = table();
        assert_ne!(t.game.phase, Phase::Ended);
        assert!(t.game.result.is_none());
        assert!(matches!(settle_plaques(&t), Plaques::None));
    }

    /// 胡牌：赢家那一侧的番名按引擎给的顺序摆，一个不多一个不少。
    #[test]
    fn 胡牌摆的是引擎报的番名() {
        use majiang_core::engine::{RoundResult, WinResult};
        let mut t = table();
        t.game.phase = Phase::Ended;
        t.game.result = Some(RoundResult::Win(WinResult {
            seat: 2,
            self_draw: true,
            from: None,
            tile: majiang_core::tile::Tile::new(0),
            hand: Vec::new(),
            melds: Vec::new(),
            after_kong: false,
            base: 4,
            fan: vec![
                majiang_core::score::Fan { name: "胡牌", value: majiang_core::score::FanValue::Points(1) },
                majiang_core::score::Fan { name: "缺门", value: majiang_core::score::FanValue::Points(2) },
                majiang_core::score::Fan { name: "自摸", value: majiang_core::score::FanValue::Double },
            ],
        }));
        match settle_plaques(&t) {
            Plaques::Fan { seat, names } => {
                assert_eq!(seat, 2);
                assert_eq!(names, vec!["胡牌", "缺门", "自摸"]);
            }
            other => panic!("应该是番牌，实际 {other:?}"),
        }
    }

    /// 荒庄：一块宽牌，没有番名。
    #[test]
    fn 荒庄只摆一块() {
        use majiang_core::engine::RoundResult;
        let mut t = table();
        t.game.phase = Phase::Ended;
        t.game.result = Some(RoundResult::Draw);
        assert!(matches!(settle_plaques(&t), Plaques::Draw));
    }

    /// 每一块牌的贴图都得烘出来 —— 番名清单是手写的，改名就会漏在这里。
    #[test]
    fn 番牌贴图都在() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../assets/textures/labels");
        for name in FANS {
            let path = root.join(format!("plaque_{name}.png"));
            let len = std::fs::metadata(&path)
                .unwrap_or_else(|e| panic!("{} 读不到：{e}", path.display()))
                .len();
            assert!(len > 3000, "{} 只有 {len} 字节", path.display());
        }
        assert!(root.join("plaque_draw.png").exists(), "荒庄那块牌没有烘");
    }

    /// 牌名清单必须覆盖引擎能报出来的所有番名 —— 少一个，那一局就少一块牌。
    #[test]
    fn 番名清单覆盖引擎的词汇表() {
        // 引擎里 `Fan::points("…")` 的字符串全集（含 `Wait::label`）
        let engine = ["胡牌", "缺门", "暗杠", "明杠", "庄家", "夹张", "边张", "吊张",
                      "青龙", "圈风刻", "杠上开花", "放铳", "自摸"];
        for name in engine {
            assert!(FANS.contains(&name), "引擎会报「{name}」，但 FANS 里没有");
        }
    }
}

#[cfg(test)]
mod plaque_grid_tests {
    use super::*;

    /// 侧家（1/3）的结算牌**换两排**：沿边占宽从 1×4 的 184 mm 降到 2×2 的 132 mm，
    /// 弃牌要撤的距离跟着从 245 mm 降到 196 mm —— 正好挤进牌墙内沿（199 mm）里。
    #[test]
    fn 侧家两个一排_上下家仍然一排() {
        // 4 个徽章：侧家 2×2，上下家 4×1
        let side = grid_for(1, 4, PLAQUE_W, PLAQUE_H);
        assert_eq!((side.cols, side.rows), (2, 2), "侧家 4 块应该 2×2");
        let top = grid_for(0, 4, PLAQUE_W, PLAQUE_H);
        assert_eq!((top.cols, top.rows), (4, 1), "上下家 4 块应该 4×1（径向放不下两排）");
        // 侧家的行数永远 ≤ 2（3 排会顶到牌墙）
        for n in 1..=11 {
            let g = grid_for(1, n, PLAQUE_W, PLAQUE_H);
            assert!(g.rows <= 2, "侧家 {n} 块排了 {} 排，超过两排", g.rows);
            let wall_inner = crate::scene::WALL_RING - crate::scene::TILE_T / 2.0 - 0.002;
            let outer = PLAQUE_R + g.radial_half();
            assert!(
                outer <= wall_inner,
                "侧家 {n} 块的外沿 {outer:.3} 顶进牌墙（内沿 {wall_inner:.3}）"
            );
        }
    }
}
