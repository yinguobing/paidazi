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
use bevy::window::PrimaryWindow;
use majiang_core::engine::{Phase, RoundResult};

use crate::play::{Plaques, Table, settle_plaques};
use crate::scene::{SeatPlate, TABLE_TOP_Y};

/// 一块番牌的尺寸（米）：40 × 62 mm，厚 10 mm。
pub const PLAQUE_W: f32 = 0.040;
pub const PLAQUE_H: f32 = 0.062;
pub const PLAQUE_T: f32 = 0.010;
/// 牌与牌的缝
pub const PLAQUE_GAP: f32 = 0.008;
/// 结算徽章离桌心的距离：**和机关牌同一圈**（0.105），摆在它左右两边。
///
/// 用户 2026-11-19 定的新布局："把徽章牌放置在赢家所对应机关牌的两侧"。
/// 这样徽章落在 0.074~0.136 这一圈，和弃牌内排（0.173 起）隔了 37 mm，
/// 弃牌就完全不用避让了。
pub const PLAQUE_R: f32 = 0.105;
/// 荒庄牌：比番牌宽一点的一块（78 mm；120 mm 那版用户说"太宽了不好看"）。
pub const DRAW_W: f32 = 0.078;

/// 机关牌（方位字/动作牌）的边长、以及徽章离它多远起摆。
///
/// 用户 2026-11-19 定的布局：**结算徽章摆在赢家那一侧机关牌的两边**。
/// 这么做的好处是弃牌不用再收拢让位 —— 弃牌待在自己的两排里，徽章在机关那一圈
/// （径向 0.074~0.136），两边的径向上本来就隔着 37 mm。
const PLATE_SIZE: f32 = 0.090;
const PLATE_GAP: f32 = 0.010;

/// 一块徽章摆在哪：沿桌沿的偏移、离桌心的径向我。
#[derive(Clone, Copy, Debug)]
pub struct PlaqueSpot {
    pub along: f32,
    pub radial: f32,
}

/// 赢家那一侧、机关牌左右两边各一排，能摆几块就摆几块。
///
/// 阅读顺序保持"从左到右"：左边那排**离机关最远的先**，然后右边那排从近到远。
/// 侧家（1/3）径向只有 40 mm，能叠两排；上下家（0/2）径向 62 mm，只放得下一排。
pub fn plaque_spots(seat: usize, n: usize) -> Vec<PlaqueSpot> {
    // 摆在赢家那一侧的弃牌带里，**牌面一律朝玩家**（不再跟着座位转 90°）。
    //
    // 用户 2026-11-19："侧边玩家成就牌横过来也不好辨认。" 所以位置跟着赢家走，
    // **朝向永远是玩家的**：40 沿 X、62 沿 Z，正文竖排从下往上读都不必转脖子。
    let facing = crate::scene::seat_facing(seat);
    // 沿桌沿的步距：牌面的 40 或 62 那条边落在横向
    let lateral_size = if matches!(seat, 1 | 3) {
        PLAQUE_H
    } else {
        PLAQUE_W
    };
    let radial_size = if matches!(seat, 1 | 3) {
        PLAQUE_W
    } else {
        PLAQUE_H
    };
    let pitch_lateral = lateral_size + PLAQUE_GAP;
    let pitch_radial = radial_size + PLAQUE_GAP;

    // 弃牌带的径向：0.158（四风牌外沿 0.15、弃牌内排 0.173 之间）~ 牌墙内沿
    let wall_inner = crate::scene::WALL_RING - crate::scene::TILE_T / 2.0 - 0.004;
    let band_inner = 0.158;
    let rows_max = (((wall_inner - band_inner) - radial_size) / pitch_radial).floor() as usize + 1;
    let lateral_room = (0.282 - lateral_size / 2.0) * 2.0;
    let cols_max = (lateral_room / pitch_lateral).floor() as usize + 1;

    let rows = n.div_ceil(cols_max).clamp(1, rows_max.max(1));
    let cols = n.div_ceil(rows).min(cols_max).max(1);
    let band_mid = (band_inner + wall_inner) / 2.0;

    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let col = (i % cols) as f32 - (cols as f32 - 1.0) / 2.0;
        let row = (i / cols) as f32 - (rows as f32 - 1.0) / 2.0;
        let along = col * pitch_lateral;
        let radial = band_mid + row * pitch_radial;
        // 位置按赢家那一侧转，偏移是世界坐标算出来的
        let world = facing * Vec3::new(along, 0.0, radial);
        out.push(PlaqueSpot {
            along: world.x,
            radial: world.z,
        });
    }
    out
}

/// 一排结算牌沿"座位横轴"占多宽（米，半宽）。
///
/// 收拢弃牌得照着它让位 —— 写死一个数的话，番数一多那排牌就戳进弃牌里
/// （用户 2026-11-18："侧边玩家胡牌后，弃牌区让开的空间不够"）。
pub fn row_half(seat: usize, count: usize, w: f32, h: f32) -> f32 {
    // 现在徽章摆在机关两侧：横向占宽 = 两侧各一排的总长
    let along = if matches!(seat, 1 | 3) { h } else { w };
    let pitch = along + PLAQUE_GAP;
    let start = PLATE_SIZE / 2.0 + PLATE_GAP;
    let per_side = (count as f32 / 2.0).ceil();
    start + per_side * pitch
}

/// 这一局结算牌要占的那条带子：`(哪一家, 沿横轴的半宽)`。没有结算牌 = `None`。
///
/// 赢家是谁就清谁那一侧；荒庄没有赢家，清玩家自己这一侧（结算牌摆在玩家面前）。
pub fn band_half(result: Option<&RoundResult>) -> Option<(usize, f32)> {
    match result? {
        RoundResult::Win(w) => Some((w.seat, row_half(w.seat, w.fan.len(), PLAQUE_W, PLAQUE_H))),
        RoundResult::Draw => Some((0, row_half(0, 1, DRAW_W, PLAQUE_H))),
    }
}

/// 落牌的节奏：一块一块往下按，不是一排放上去。
const DROP_STAGGER: f32 = 0.11;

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
pub const FANS: [&str; 17] = [
    "胡牌",
    "缺门",
    "暗杠",
    "明杠",
    "庄家",
    "夹张",
    "边张",
    "吊张",
    "青龙",
    "圈风刻",
    "杠上开花",
    "放铳",
    "自摸",
    // 扣点子那套的三个龙胡 + 暗杠暗抠（番制不会用到，但词汇表是一份，一起烘）
    "七对",
    "一条龙",
    "清一色",
    "暗杠暗抠",
];

#[derive(Resource)]
pub struct SettleAssets {
    /// 牌身：侧面那一圈颜色（正面整张都是烘好的贴图）
    body: Handle<StandardMaterial>,
    /// 每种牌面一份材质（贴图不同，不能共用）
    mats: Vec<(&'static str, Handle<StandardMaterial>)>,
}

impl SettleAssets {
    fn face(&self, name: &str) -> Option<&Handle<StandardMaterial>> {
        self.mats.iter().find(|(n, _)| *n == name).map(|(_, h)| h)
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

/// 结算时的两种视图：默认看牌河，点一下换成成就牌，再点换回来。
///
/// 用户 2026-11-19："成就牌与弃牌不会同时查看" —— 两者同时在场时，要么挤
/// （成就牌侵入中央风区），要么缩到看不清。切换是唯一能同时保住"看得清"和"不挤"的路。
#[derive(Resource, Debug, Default, Clone, Copy, PartialEq)]
pub struct SettleView {
    /// true = 看成就牌（赢家那侧的弃牌暂时收起）
    pub plaques: bool,
    /// 上一次重置时是哪一局：换局自动回到"看牌河"
    pub round: u32,
    /// 正在换内容的进度（秒）。**先沉下去再翻**：不是瞬间切，
    /// 否则牌河瞬间消失、成就牌却是"从空中落下"，两套动作连不起来（用户 2026-11-20）。
    pub switch: Option<Switch>,
}

/// 一次"换内容"：`to_plaques` 是这次要切到哪一面。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Switch {
    pub to_plaques: bool,
    /// 已经演了多久（秒）
    pub t: f32,
}

/// 旧内容沉进台呢用多久。
pub const SINK_SECS: f32 = crate::timeline::SETTLE_SINK;
/// 沉多深（米）：比牌厚大一点，沉完就在台呢下面看不见了
const PLAQUE_SINK: f32 = 0.060;
/// 升起前藏在台呢下面多深
const PLAQUE_RISE: f32 = 0.060;
/// 升上来用多久
const PLAQUE_RISE_SECS: f32 = crate::timeline::PLAQUE_RISE_SECS;
/// 沉的时长
const PLAQUE_SINK_SECS: f32 = crate::timeline::PLAQUE_SINK_SECS;
/// 沉完停一下，新的才升上来。
pub const SWITCH_GAP: f32 = 0.15;

/// 刚落桌的牌：从空中轻轻按下去（不是掉下来 —— 有人把它放在桌上）。
#[derive(Component)]
pub struct Laying {
    t: f32,
    delay: f32,
    rest_y: f32,
    /// 起点相对落点的偏移：升起 = -60 mm（从台呢下面上来），落下 = +45 mm
    from: f32,
    /// 时长（秒）
    dur: f32,
    /// 这次是**沉下去**（换内容时旧的那一组退场），演完停在下面
    sinking: bool,
}

impl Laying {
    /// 换局收桌：从**现在这个高度**直接往下沉（不管它刚才是在升还是在停）。
    ///
    /// 把 `rest_y` 挪到当前高度再按沉降算 —— 于是起点正好接住它现在的位置，
    /// 不会因为"原来还在升"先跳一下。沉 60 mm 一定没到台呢下面，看不出来。
    pub fn sink_from(&mut self, y: f32, scale: f32) {
        self.t = 0.0;
        self.delay = 0.0;
        self.rest_y = y;
        self.dur = PLAQUE_SINK_SECS * scale;
        self.sinking = true;
    }
}

pub fn spawn(
    commands: &mut Commands,
    server: &AssetServer,
    materials: &mut Assets<StandardMaterial>,
) {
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
    commands.insert_resource(SettleAssets { body, mats });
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
    // 压力测试：直接用 11 个真牌面铺满结算区，站"最糟那一侧"的座位
    if crate::debug_layout::stress() {
        let seat = crate::debug_layout::stress_seat();
        let names = crate::debug_layout::fake_fans();
        return (
            format!("stress:{seat}:{}", table.series.round_no),
            Plaques::Fan { seat, names },
        );
    }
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

#[allow(clippy::too_many_arguments)] // 系统参数多几个很正常（和 sync_scene 一样）
pub fn sync_settle(
    mut commands: Commands,
    table: Res<Table>,
    view: Res<SettleView>,
    assets: Option<Res<SettleAssets>>,
    mut meshes: ResMut<Assets<Mesh>>,
    existing: Query<Entity, With<SettlePlaque>>,
    mut shown: ResMut<SettleShown>,
    // 门禁：换局收桌那 0.75 s 里旧的一桌（含成就牌）还要留在桌上沉下去，先别删
    gate: Res<crate::flow::BoardGate>,
) {
    let Some(assets) = assets else {
        return;
    };
    if !gate.rebuild {
        return;
    }
    let (key, plaques) = wanted(&table);
    // 牌局进行中不摆；一局结束、而且玩家切到"看成就牌"时才出现
    // 切到牌河时，成就牌不立刻消失，而是**沉下去**（用户 2026-11-20 定的统一动作）
    let sinking = plaques_sinking(&view);
    let active =
        (table.game.phase == Phase::Ended && view.plaques) || crate::debug_layout::stress();
    let key = if active {
        format!("{key}:{}", if sinking { "sink" } else { "rise" })
    } else {
        String::new()
    };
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
            // 荒庄不再往桌上摆匾：改成翻**玩家那块机关**，背面印「荒庄 / 连庄」
            // （`mechanism::sync_plates`）。用户 2026-11-20 定的。
        }
        Plaques::Fan { seat, names } => {
            let n = names.len();
            // 机关两侧放得下的就那么多（上下家 8 块、侧家 12 块）。多出来的
            // 宁可**不摆**，也不能堆在同一个位置 —— 堆上去就是一团黑。
            let room = plaque_spots(seat, n).len();
            if n > room {
                warn!("结算牌 {n} 块，{seat} 号位机关两侧只放得下 {room} 块，多的不摆");
            }
            for (i, name) in names.iter().enumerate() {
                if i >= room {
                    break;
                }
                let Some(mat) = assets.face(name) else {
                    warn!("结算牌：没有「{name}」这张牌面");
                    continue;
                };
                spawn_plaque(
                    &mut commands,
                    &mut meshes,
                    &assets,
                    seat,
                    i as f32,
                    PLAQUE_W,
                    PLAQUE_H,
                    mat.clone(),
                    assets.body.clone(),
                    n,
                    sinking,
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
    sinking: bool,
) {
    // 摆法：赢家那一侧的弃牌带里，牌面朝玩家（`plaque_spots` 给的是世界坐标）
    let spots = plaque_spots(seat, count.max(1));
    let spot = spots.get(index as usize).copied().unwrap_or(PlaqueSpot {
        along: 0.0,
        radial: 0.235,
    });
    let (da, dr) = crate::debug_layout::plaque_offset();
    let off = crate::scene::seat_facing(seat) * Vec3::new(da, 0.0, dr);
    let pos = Vec3::new(spot.along, 0.0, spot.radial) + off + Vec3::Y * TABLE_TOP_Y;
    let rest_y = TABLE_TOP_Y + PLAQUE_T / 2.0;
    commands
        .spawn((
            SettlePlaque,
            Mesh3d(meshes.add(Cuboid::new(w, PLAQUE_T, h))),
            MeshMaterial3d(body.clone()),
            Transform::from_translation(Vec3::new(
                pos.x,
                rest_y + if sinking { 0.0 } else { -PLAQUE_RISE },
                pos.z,
            )),
            Visibility::default(),
            Laying {
                t: 0.0,
                // 沉的顺序按牌序，升的顺序也按牌序，两边读起来是一件事；
                // 但**沉要快**：整组得在 `SINK_SECS` 内沉完，否则最后几块还没动就翻面了
                delay: if sinking { 0.0 } else { DROP_STAGGER * index },
                rest_y,
                from: -PLAQUE_RISE,
                dur: if sinking {
                    PLAQUE_SINK_SECS
                } else {
                    PLAQUE_RISE_SECS
                },
                sinking,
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
        let k = (l.t / l.dur).clamp(0.0, 1.0);
        let ease = if l.sinking {
            // 沉：起步慢、后面快（用户 2026-11-20：抬一下是多余的，直接往下走）
            k * k * (3.0 - 2.0 * k)
        } else {
            // 升/落：末段慢下来
            1.0 - (1.0 - k) * (1.0 - k)
        };
        // 升起：从台呢下面上来（from = -60 mm → 0）；
        // 沉下去：从停住的位姿往下走（0 → -60 mm）。两者用同一个可见的位移。
        tf.translation.y = if l.sinking {
            l.rest_y - PLAQUE_SINK * ease
        } else {
            l.rest_y + l.from * (1.0 - ease)
        };
        if k >= 1.0 && !l.sinking {
            tf.translation.y = l.rest_y;
        }
    }
}

/// 推进"换内容"：旧内容沉完（`SINK_SECS`）就翻面，翻完新的升上来。
pub fn drive_view_switch(time: Res<Time>, mut table: ResMut<Table>, mut view: ResMut<SettleView>) {
    // 一局已经翻篇了（点了「继续」/换局）：换视图这件事作废。
    // 不收掉的话，收桌期间它还会翻一次面，白摆一桌牌。
    if table.game.phase != Phase::Ended {
        if view.switch.is_some() {
            view.switch = None;
        }
        return;
    }
    if advance_switch(&mut view, time.delta_secs()) {
        table.dirty = true;
    }
}

/// 牌河是不是正在沉下去：**正在切到成就牌**的那半段（这时牌河还是可见的）。
///
/// 之前这里写反了 —— 判成"从成就牌切回牌河"，于是牌河永远不沉、直接消失
/// （用户 2026-11-20："牌河还是只能看见升，看不见降"）。
pub fn discards_sinking(view: &SettleView) -> bool {
    !view.plaques && view.switch.is_some_and(|sw| sw.to_plaques)
}

/// 成就牌是不是正在沉下去：正在切回牌河的那半段。
pub fn plaques_sinking(view: &SettleView) -> bool {
    view.plaques && view.switch.is_some_and(|sw| !sw.to_plaques)
}

/// 推进换面：沉完就翻。返回"这一帧翻面了没有"（纯函数，好测）。
pub fn advance_switch(view: &mut SettleView, dt: f32) -> bool {
    let Some(mut sw) = view.switch else {
        return false;
    };
    sw.t += dt;
    if sw.t >= SINK_SECS {
        view.plaques = sw.to_plaques;
        view.switch = None;
        true
    } else {
        view.switch = Some(sw);
        false
    }
}

/// 点哪儿算"点在弃牌带上"：赢家那一侧的本地坐标（沿桌沿 |x| ≤ 170 mm、径向 150~310 mm）。
pub fn in_toggle_band(along: f32, radial: f32) -> bool {
    along.abs() <= 0.17 && (0.150..=0.310).contains(&radial)
}

/// 结算视图：点赢家那侧的牌河/成就牌就切换。
///
/// 用户 2026-11-19："将弃牌与成就牌做成可交互的，点击切换。" 所以不做额外的按钮 ——
/// 点那块地方本身。判定用"射线打到桌面再换算到赢家本地坐标"，不依赖实体拾取：
/// 结算时手牌本来就不可点，实体拾取那套用不上，而这块区域是一块固定的矩形。
pub fn click_toggle_view(
    state: Res<State<crate::AppState>>,
    mouse: Res<ButtonInput<MouseButton>>,
    windows: Query<&Window, With<PrimaryWindow>>,
    // 只认**主相机**。以前是 `iter().next()`（随便一台，`Without<WarmProbeCamera>`
    // 之后就剩主相机和手牌层相机），靠 archetype 顺序碰运气 —— 拿到手牌层那台，
    // 换算出来的射线指向桌面外面，点哪都不翻。
    cameras: Query<(&Camera, &GlobalTransform), With<crate::scene::MainCamera>>,
    mut table: ResMut<Table>,
    mut view: ResMut<SettleView>,
) {
    // 换局自动回到"看牌河"（`MJ3D_SETTLE_VIEW=plaques` 可以直接从成就牌视图看起，截图用）
    if view.round != table.series.round_no {
        view.round = table.series.round_no;
        view.plaques = std::env::var("MJ3D_SETTLE_VIEW").is_ok_and(|v| v == "plaques");
    }
    // **只在牌局里**。这一组系统的门禁是"有局"（`Table` + `Live`），而回菜单时
    // 那一局是故意留着的（再点「继续」还是它）—— 于是坐在菜单里点「设置」，
    // 射线打进赢家弃牌带，`view.switch` 被翻一次；回到牌局结算画面，视图已经自己变过了。
    if *state.get() != crate::AppState::Play
        || table.game.phase != Phase::Ended
        || !mouse.just_pressed(MouseButton::Left)
    {
        return;
    }
    let Some(window) = windows.single().ok() else {
        return;
    };
    let Some(cursor) = window.cursor_position() else {
        return;
    };
    let Some((cam, cam_tf)) = cameras.iter().next() else {
        return;
    };
    let Ok(ray) = cam.viewport_to_world(cam_tf, cursor) else {
        return;
    };
    // 射线与桌面（y = TABLE_TOP_Y）求交
    let denom = ray.direction.y;
    if denom.abs() < 1e-6 {
        return;
    }
    let t = (crate::scene::TABLE_TOP_Y - ray.origin.y) / denom;
    if t <= 0.0 {
        return;
    }
    let hit = ray.origin + *ray.direction * t;

    // 赢家那一侧的弃牌带：本地 |沿桌沿| ≤ 0.17、径向 0.15~0.31
    let seat = match table.game.result.as_ref() {
        Some(RoundResult::Win(w)) => w.seat,
        Some(RoundResult::Draw) => 0,
        None => return,
    };
    let local = crate::scene::seat_facing(seat).inverse() * hit;
    let along = local.x.abs();
    let radial = local.z;
    if in_toggle_band(along, radial) {
        // 半路再点一下就翻方向，不能卡在半截
        let to_plaques = match view.switch {
            Some(sw) => !sw.to_plaques,
            None => !view.plaques,
        };
        view.switch = Some(Switch { to_plaques, t: 0.0 });
        table.dirty = true;
        info!(
            "结算视图：切到{}",
            if to_plaques { "成就牌" } else { "牌河" }
        );
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    fn table() -> Table {
        let seats = crate::play::seats();
        let game =
            majiang_core::engine::Game::new(majiang_core::rules::Rules::shanxi(), 7, seats, 0);
        Table::new(game, false, false)
    }

    /// **成就牌视图**：牌铺在赢家那一侧的弃牌带里（径向 0.158~0.299），牌面朝玩家；
    /// 看成就牌时这一侧的弃牌会被 `hide_discards` 收起，所以两者不必同时在场。
    #[test]
    fn 成就牌铺得下且不出牌墙() {
        let wall_inner = crate::scene::WALL_RING - crate::scene::TILE_T / 2.0 - 0.004;
        for seat in 0..4 {
            for count in 1..=12 {
                let spots = plaque_spots(seat, count);
                assert_eq!(spots.len(), count, "座位{seat} {count} 块应该都摆得下");
                for (i, spot) in spots.iter().enumerate() {
                    // 牌面朝玩家 = 世界坐标里 40 沿 X、62 沿 Z
                    assert!(
                        spot.along.abs() + PLAQUE_W / 2.0 <= 0.30,
                        "座位{seat} {count} 块第 {i} 块横向出界：{:.3}",
                        spot.along
                    );
                    // 径向（这一家的本地 z）落在弃牌带里
                    let local = crate::scene::seat_facing(seat).inverse()
                        * Vec3::new(spot.along, 0.0, spot.radial);
                    let cz = local.z;
                    assert!(
                        cz + PLAQUE_H / 2.0 <= wall_inner && cz - PLAQUE_H / 2.0 >= 0.15,
                        "座位{seat} {count} 块第 {i} 块径向出界：{cz:.3}"
                    );
                }
                for i in 0..spots.len() {
                    for j in i + 1..spots.len() {
                        let (a, b) = (spots[i], spots[j]);
                        // 世界坐标：牌宽 40 沿 X、牌深 62 沿 Z
                        let dx = (a.along - b.along).abs();
                        let dz = (a.radial - b.radial).abs();
                        assert!(
                            dx >= PLAQUE_W - 1e-3 || dz >= PLAQUE_H - 1e-3,
                            "座位{seat} {count} 块：第 {i} 和第 {j} 块叠了"
                        );
                    }
                }
            }
        }
    }

    /// 12 块任何一家都摆得下（2 排 × 6 列），顺序左右对称。
    #[test]
    fn 成就牌容量十二块() {
        for seat in 0..4 {
            assert_eq!(plaque_spots(seat, 12).len(), 12, "{seat} 号位 12 块");
        }
        let s = plaque_spots(0, 4);
        assert!(s[0].along < 0.0 && s[1].along < 0.0, "前两块在左边");
        assert!(s[2].along > 0.0 && s[3].along > 0.0, "后两块在右边");
        // 侧家：位置转 90°，世界坐标里沿 z 排开
        let s1 = plaque_spots(1, 2);
        assert!((s1[0].along - s1[1].along).abs() < 1e-3, "两块在同一列");
        assert!((s1[0].radial - s1[1].radial).abs() > 0.03, "两块沿 z 分开");
    }

    /// 番数多到那排牌比整条带子还长的时候，宁可挤一点也不能把弃牌推出台呢。
    #[test]
    fn 弃牌不会被推出台呢() {
        for seat in 0..4 {
            for count in 1..=11 {
                for total in 1..=crate::scene::DISCARD_CAP {
                    let half = row_half(seat, count, PLAQUE_W, PLAQUE_H);
                    for i in 0..total {
                        let p =
                            crate::scene::discard_pose_gathered(seat, i, total, half).translation;
                        let facing = crate::scene::seat_facing(seat);
                        let along = p.dot(facing * Vec3::X).abs() + crate::scene::TILE_W / 2.0;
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

    /// 每种番名的牌面贴图都得在。
    #[test]
    fn 番牌贴图都在() {
        for name in FANS {
            let path = format!(
                "{}/../../assets/textures/labels/plaque_{name}.png",
                env!("CARGO_MANIFEST_DIR")
            );
            assert!(
                std::path::Path::new(&path).exists(),
                "缺少结算牌贴图 {path}"
            );
        }
    }

    /// 引擎报的番名必须都在 FANS 里（否则结算时那张牌没贴图）。
    #[test]
    fn 番名清单覆盖引擎的词汇表() {
        let engine = [
            "胡牌",
            "缺门",
            "暗杠",
            "明杠",
            "庄家",
            "夹张",
            "边张",
            "吊张",
            "青龙",
            "圈风刻",
            "杠上开花",
            "放铳",
            "自摸",
        ];
        for name in engine {
            assert!(FANS.contains(&name), "引擎会报「{name}」，但 FANS 里没有");
        }
    }

    /// 胡牌时摆的是引擎报的那几个番名（顺序不动）。
    #[test]
    fn 胡牌摆的是引擎报的番名() {
        let mut t = table();
        let names = vec![
            majiang_core::score::Fan {
                name: "胡牌",
                value: majiang_core::score::FanValue::Points(1),
            },
            majiang_core::score::Fan {
                name: "缺门",
                value: majiang_core::score::FanValue::Points(2),
            },
        ];
        t.game.result = Some(majiang_core::engine::RoundResult::Win(
            majiang_core::engine::WinResult {
                seat: 1,
                self_draw: true,
                from: None,
                tile: majiang_core::tile::Tile::new(0),
                hand: vec![majiang_core::tile::Tile::new(0)],
                melds: Vec::new(),
                after_kong: false,
                base: 3,
                fan: names,
                bao_three: false,
            },
        ));
        match settle_plaques(&t) {
            Plaques::Fan { seat, names } => {
                assert_eq!(seat, 1);
                assert_eq!(names, vec!["胡牌", "缺门"]);
            }
            other => panic!("应该摆番名：{other:?}"),
        }
    }

    /// 荒庄不再摆匾：结果写在玩家那块机关的背面（`mechanism` 里翻）。
    #[test]
    fn 荒庄不摆匾() {
        let mut t = table();
        t.game.result = Some(majiang_core::engine::RoundResult::Draw);
        assert!(matches!(settle_plaques(&t), Plaques::Draw));
    }
}

#[cfg(test)]
mod view_switch_tests {
    use super::*;

    /// 一次换面分两段：先沉（`SINK_SECS`），沉完才翻面。中途不能翻。
    #[test]
    fn 沉完才翻面() {
        let mut v = SettleView {
            plaques: false,
            round: 0,
            switch: Some(Switch {
                to_plaques: true,
                t: 0.0,
            }),
        };
        assert!(!advance_switch(&mut v, SINK_SECS * 0.5));
        assert!(!v.plaques, "沉到一半就翻面了");
        assert!(advance_switch(&mut v, SINK_SECS), "沉完该翻面");
        assert!(v.plaques);
        assert!(v.switch.is_none(), "翻完要把切换状态收掉");
    }

    /// 谁在沉，判据别搞反：切到成就牌时沉的是牌河，切回时沉的是成就牌。
    #[test]
    fn 沉的永远是要走的那一组() {
        let going_to_plaques = SettleView {
            plaques: false,
            round: 0,
            switch: Some(Switch {
                to_plaques: true,
                t: 0.0,
            }),
        };
        assert!(discards_sinking(&going_to_plaques), "切到成就牌时牌河该沉");
        assert!(
            !plaques_sinking(&going_to_plaques),
            "成就牌还没出来，不该在沉"
        );

        let going_to_river = SettleView {
            plaques: true,
            round: 0,
            switch: Some(Switch {
                to_plaques: false,
                t: 0.0,
            }),
        };
        assert!(plaques_sinking(&going_to_river), "切回牌河时成就牌该沉");
        assert!(!discards_sinking(&going_to_river), "牌河还没出来，不该在沉");

        // 没在切换的时候谁都不沉
        let idle = SettleView {
            plaques: false,
            round: 0,
            switch: None,
        };
        assert!(!discards_sinking(&idle) && !plaques_sinking(&idle));
    }

    /// 半路再点一下要翻方向，不能卡在半截。
    #[test]
    fn 半路反向() {
        let mut v = SettleView {
            plaques: false,
            round: 0,
            switch: Some(Switch {
                to_plaques: true,
                t: 0.1,
            }),
        };
        // 模拟点击：按当前目标取反
        let to = !v.switch.unwrap().to_plaques;
        v.switch = Some(Switch {
            to_plaques: to,
            t: 0.0,
        });
        assert!(!advance_switch(&mut v, 0.05));
        assert!(!v.plaques, "反向后不该翻到成就牌");
        assert!(advance_switch(&mut v, SINK_SECS));
        assert!(!v.plaques, "翻完应该还是牌河这一面");
        assert!(v.switch.is_none());
    }
}

#[cfg(test)]
mod toggle_band_tests {
    use super::*;

    /// 点在弃牌带里才算切换，桌心、牌墙外、手牌区都不算。
    #[test]
    fn 只有弃牌带能切换() {
        assert!(in_toggle_band(0.0, 0.235), "正中间应该算");
        assert!(in_toggle_band(-0.14, 0.16), "左边靠内一点也算");
        assert!(!in_toggle_band(0.0, 0.10), "桌心（机关那块）不该响应");
        assert!(!in_toggle_band(0.0, 0.35), "牌墙那一圈不该响应");
        assert!(!in_toggle_band(0.25, 0.235), "横向太远（邻家那侧）不该响应");
    }
}

#[cfg(test)]
mod laying_tests {
    use super::*;

    /// 收桌：不管成就牌刚才在升还是在停，都从**现在这个高度**往下沉（不回弹）。
    #[test]
    fn 收桌时成就牌从当前高度往下沉() {
        let rest = PLAQUE_T / 2.0;
        let mut l = Laying {
            t: 0.10,
            delay: 0.0,
            rest_y: rest,
            from: -PLAQUE_RISE,
            dur: PLAQUE_RISE_SECS,
            sinking: false,
        };
        let here = rest - 0.020; // 升到一半
        l.sink_from(here, 1.0);
        assert!(l.sinking, "应该扳到沉降");
        assert_eq!(l.rest_y, here, "起点要接住现在的高度，不能回弹到落点");
        assert_eq!(l.t, 0.0);
        assert_eq!(l.dur, PLAQUE_SINK_SECS);
        assert_eq!(l.delay, 0.0);
    }
}
