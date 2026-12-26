//! 桌沿外侧的挂件：从桌框上"长"出去的实物。
//!
//! 为什么挂在桌外：台呢上每一寸都被牌局占着（牌墙、弃牌、手里那排、四块机关），
//! 再往里塞东西迟早抢位置；而两侧**没有人坐**（老炮、老陈是 AI，桌边只有名牌），
//! 两块侧沿一直是空的。信息挂在那儿，既在桌上（有木料、有投影、随相机透视走），
//! 又不跟牌局争桌面。
//!
//! 第一件是**侧托板上的圈/局**：字直接印在木托板上，竖排。
//! 用户判过"象牙小牌"那个方案不行：字小、外形跟手牌像、抢注意力 —— 所以没有牌子，
//! 只有漆在木头上的一列字，颜色用漆红，跟玩家名字的象牙色分开。
//! 圈和局是**两块板**，中间断开：一道分隔线会被读成「一」。
//!
//! 数字是烘好的 32 张透明小图（`tools/gen-table-labels.py`），运行时只换材质贴图 ——
//! 3D 视图里 `Text2d` 一行字都画不出来，这是这个项目里排 3D 字的唯一办法。
//!
//! 还有一件事别忘了：吊灯的光池只罩住桌面（外角 54°），托板在池子外沿，
//! 会比桌面暗一档。就让它暗着 —— 它是"角落里的记分牌"，不是主角。

use bevy::prelude::*;
use majiang_core::engine::Game;

use crate::play::Table;
use crate::rounds::Series;

/// 每块托板从桌框外沿往外伸多少（米）。一列竖排，所以窄。
pub const TRAY_PROTRUDE: f32 = 0.032;
/// 每块托板沿桌沿方向多长（三格：第 / 数字 / 圈或局）。
pub const TRAY_LEN: f32 = 0.054;
/// 两块板中间空出多少（米）。空着才读得出是"两块木头"，而不是一段隔断。
pub const TRAY_GAP: f32 = 0.012;
/// 托板多厚。顶面跟桌沿齐平（`RIM_TOP_Y`）—— "长出来"的感觉全靠这一条。
pub const TRAY_THICK: f32 = 0.012;
/// 托板在桌沿上的位置（沿 z 轴，+z 是玩家这一侧）。放在近端：离相机近、读得清，
/// 中段是老炮的名牌，近端是空的。
pub const TRAY_Z: f32 = 0.25;
/// 数字那一格多大（26 × 15 mm）：两个字的数字（十一…三十二）横着排。
pub const NUM_SIZE: Vec2 = Vec2::new(0.024, 0.015);
/// 两块板各自的中心 z：远的（负 z）是「圈」，近的是「局」。
pub fn board_z(i: usize) -> f32 {
    let away = TRAY_GAP / 2.0 + TRAY_LEN / 2.0;
    match i {
        0 => -away,
        _ => away,
    }
}
/// 烘好的数字有几张（一 … 三十二）。连庄会把局数顶到十六以上，所以多烘一些。
pub const NUMERALS: u32 = 32;

/// 局牌的两个数：`(第几圈, 第几局)`。
///
/// **圈**：东南西北都坐过庄算一圈 —— 引擎里就是 `Game::circle`（0 = 东圈），
/// 它只在"四个庄位坐满"时 +1，所以不是风、也不该跟桌心的方位字重复。
/// **局**：这一将里的第几手（`Series::round_no`，连庄也涨，所以会超过十六）。
pub fn numbers(game: &Game, series: &Series) -> (u32, u32) {
    (game.circle as u32 + 1, series.round_no + 1)
}

/// 右侧桌沿那块托板 + 局牌。
///
/// 主菜单里要把它收起来：还没开局的桌子上挂着"第一圈 第一局"是假的。
#[derive(Component)]
pub struct SideBoard;

/// 主菜单要收起来的"桌上陈设"（侧托板、座位上的私人物品……）。
///
/// 用同一个标记让 `menu::sync_sideboard` 只认一种查询，不必每加一件东西
/// 就改一次 `Or<(...)>`。
#[derive(Component)]
pub struct TableDressing;

/// 局牌用的材质与贴图。
#[derive(Resource)]
pub struct Plaque {
    numerals: Vec<Handle<Image>>,
    /// `[圈, 局]` 两个数字格子的材质
    nums: [Handle<StandardMaterial>; 2],
    /// 上一次显示的数，用来判断要不要换贴图
    shown: Option<(u32, u32)>,
}

impl Plaque {
    /// 这个数该用哪张贴图（越界就夹到最后一张，别 panic）。
    fn numeral(&self, n: u32) -> Option<Handle<Image>> {
        let idx = n.clamp(1, NUMERALS) as usize - 1;
        self.numerals.get(idx).cloned()
    }
}

/// 在右侧桌沿的近端挂一块托板 + 局牌。
///
/// 由 `scene::spawn_table` 调用：那里才有桌身用的木料材质。
pub fn spawn(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    wood: &Handle<StandardMaterial>,
    server: &AssetServer,
) {
    let rim_out = crate::scene::TABLE_SIZE / 2.0 + crate::scene::RIM_W;
    // +1 mm：托板顶端跟桌沿顶面齐平，两块木头贴在一起时不会 z-fight
    let tray_top = crate::scene::RIM_TOP_Y + 0.001;
    let tray_x = rim_out + TRAY_PROTRUDE / 2.0;

    // 刻字和数字都是"透明贴图叠在木头上"：木头的清漆/纹理交给 3D，贴图只管漆字
    let mut decal = |tex: Handle<Image>| {
        materials.add(StandardMaterial {
            base_color_texture: Some(tex),
            base_color: Color::WHITE,
            alpha_mode: AlphaMode::Blend,
            // 双面：从侧面斜看时不该整块消失
            cull_mode: None,
            perceptual_roughness: 0.45,
            ..default()
        })
    };

    let numerals: Vec<Handle<Image>> = (1..=NUMERALS)
        .map(|n| server.load(format!("textures/labels/numeral_{n:02}.png")))
        .collect();
    let faces = [
        decal(server.load("textures/labels/tray_circle.png")),
        decal(server.load("textures/labels/tray_case.png")),
    ];
    let nums: [Handle<StandardMaterial>; 2] =
        [decal(numerals[0].clone()), decal(numerals[0].clone())];

    for i in 0..2 {
        commands
            .spawn((
                SideBoard,
                TableDressing,
                Mesh3d(meshes.add(Cuboid::new(TRAY_PROTRUDE, TRAY_THICK, TRAY_LEN))),
                MeshMaterial3d(wood.clone()),
                Transform::from_xyz(tray_x, tray_top - TRAY_THICK / 2.0, TRAY_Z + board_z(i)),
            ))
            .with_children(|board| {
                // 刻字：整块板一张透明贴图
                board.spawn((
                    Mesh3d(meshes.add(Plane3d::default().mesh().size(TRAY_PROTRUDE, TRAY_LEN))),
                    MeshMaterial3d(faces[i].clone()),
                    Transform::from_xyz(0.0, TRAY_THICK / 2.0 + 0.0002, 0.0),
                ));
                // 数字：贴在中间那一格
                board.spawn((
                    Mesh3d(meshes.add(Plane3d::default().mesh().size(NUM_SIZE.x, NUM_SIZE.y))),
                    MeshMaterial3d(nums[i].clone()),
                    Transform::from_xyz(0.0, TRAY_THICK / 2.0 + 0.0004, 0.0),
                ));
            });
    }

    commands.insert_resource(Plaque {
        numerals,
        nums,
        shown: None,
    });
}

/// 圈/局变了就换数字的贴图。
pub fn sync_plaque(
    table: Res<Table>,
    mut plaque: ResMut<Plaque>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let want = numbers(&table.game, &table.series);
    if plaque.shown == Some(want) {
        return;
    }
    plaque.shown = Some(want);
    if crate::tuning::tuning().trace {
        info!("局牌：第 {} 圈 · 第 {} 局", want.0, want.1);
    }
    for (i, n) in [want.0, want.1].into_iter().enumerate() {
        let Some(tex) = plaque.numeral(n) else {
            continue;
        };
        if let Some(mut material) = materials.get_mut(&plaque.nums[i]) {
            material.base_color_texture = Some(tex);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use majiang_core::engine::SeatSpec;
    use majiang_core::rules::Rules;

    fn game() -> Game {
        let seats: Vec<SeatSpec> = ["你", "老炮", "苏苏", "老陈"]
            .iter()
            .map(|n| SeatSpec::new(*n))
            .collect();
        Game::new(Rules::shanxi(), 7, seats, 0)
    }

    /// 两个数都是"从 1 数"：新开一将是第 1 圈第 1 局。
    #[test]
    fn 新牌局是第一圈第一局() {
        let g = game();
        let s = Series::default();
        assert_eq!(numbers(&g, &s), (1, 1));
    }

    /// 圈跟着引擎的 `circle` 走（东南西北都坐过庄才 +1），不是风、不是局数。
    #[test]
    fn 圈按坐满四个庄算() {
        let mut g = game();
        let mut s = Series::default();
        for circle in 0..4 {
            g.circle = circle;
            assert_eq!(numbers(&g, &s).0, circle as u32 + 1);
        }
        // 局是这一将里的第几手，连庄也涨
        s.round_no = 7;
        assert_eq!(numbers(&g, &s), (4, 8));
    }

    /// 数字有 32 张（十六以上留给连庄），越界夹到最后一张而不是 panic。
    #[test]
    fn 数字够用且越界不炸() {
        assert_eq!(NUMERALS, 32);
        let plaque = Plaque {
            numerals: (1..=NUMERALS).map(|_| Handle::<Image>::default()).collect(),
            nums: [
                Handle::<StandardMaterial>::default(),
                Handle::<StandardMaterial>::default(),
            ],
            shown: None,
        };
        assert!(plaque.numeral(1).is_some());
        assert!(plaque.numeral(32).is_some());
        assert!(plaque.numeral(99).is_some(), "越界夹到最后一张");
    }

    /// 圈/局变了要真的换掉材质上的贴图 —— 光改 `shown` 是没用的，
    /// 这条测的是"换贴图"那一步（改了不生效的话牌上永远是一）。
    #[test]
    fn 数字变了就换贴图() {
        use bevy::ecs::system::RunSystemOnce;

        let mut world = World::new();
        let mut materials = Assets::<StandardMaterial>::default();
        // 32 张互不相同的贴图句柄（内容无所谓，测的是"哪个句柄被挂上去"）
        let mut images = Assets::<Image>::default();
        let numerals: Vec<Handle<Image>> = (1..=NUMERALS)
            .map(|_| images.add(Image::default()))
            .collect();
        let nums = [
            materials.add(StandardMaterial::default()),
            materials.add(StandardMaterial::default()),
        ];
        world.insert_resource(materials);
        world.insert_resource(Plaque {
            numerals: numerals.clone(),
            nums,
            shown: None,
        });

        let mut game = game();
        game.circle = 1;
        let mut table = Table::new(game, false, false);
        table.series.round_no = 5;
        world.insert_resource(table);

        world.run_system_once(sync_plaque).unwrap();

        let materials = world.resource::<Assets<StandardMaterial>>();
        let shown = world.resource::<Plaque>().shown;
        assert_eq!(shown, Some((2, 6)), "第 2 圈 · 第 6 局");
        // 圈用第 2 张（二），局用第 6 张（六）
        assert_eq!(
            materials
                .get(&world.resource::<Plaque>().nums[0])
                .unwrap()
                .base_color_texture,
            Some(numerals[1].clone())
        );
        assert_eq!(
            materials
                .get(&world.resource::<Plaque>().nums[1])
                .unwrap()
                .base_color_texture,
            Some(numerals[5].clone())
        );
    }

    /// 两位数、三位数的局数（「十三」「二十一」）也得换到对的那张图上：
    /// 侧板每格只放得下一个数字，这是设计上唯一没在屏幕上看过的东西。
    #[test]
    fn 两位数局数也换对了() {
        use bevy::ecs::system::RunSystemOnce;

        let mut world = World::new();
        let mut materials = Assets::<StandardMaterial>::default();
        let mut images = Assets::<Image>::default();
        let numerals: Vec<Handle<Image>> = (1..=NUMERALS)
            .map(|_| images.add(Image::default()))
            .collect();
        let nums = [
            materials.add(StandardMaterial::default()),
            materials.add(StandardMaterial::default()),
        ];
        world.insert_resource(materials);
        world.insert_resource(Plaque {
            numerals: numerals.clone(),
            nums,
            shown: None,
        });

        let mut game = game();
        game.circle = 2; // 第三圈
        let mut table = Table::new(game, false, false);
        table.series.round_no = 12; // 第十三局
        world.insert_resource(table);

        world.run_system_once(sync_plaque).unwrap();
        let materials = world.resource::<Assets<StandardMaterial>>();
        let plaque = world.resource::<Plaque>();
        assert_eq!(plaque.shown, Some((3, 13)));
        assert_eq!(
            materials.get(&plaque.nums[1]).unwrap().base_color_texture,
            Some(numerals[12].clone()),
            "第 13 局用 numeral_13（十三）"
        );

        // 连庄能把局数顶过二十：二十一 三个字，图也得有
        world.resource_mut::<Table>().series.round_no = 20;
        world.run_system_once(sync_plaque).unwrap();
        let materials = world.resource::<Assets<StandardMaterial>>();
        let plaque = world.resource::<Plaque>();
        assert_eq!(plaque.shown, Some((3, 21)));
        assert_eq!(
            materials.get(&plaque.nums[1]).unwrap().base_color_texture,
            Some(numerals[20].clone()),
            "第 21 局用 numeral_21（二十一）"
        );
    }

    /// 烘出来的贴图都得在：牌面一张、数字 32 张。
    #[test]
    fn 贴图都在() {
        let root =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/textures/labels");
        for name in ["tray_circle.png".to_string(), "tray_case.png".to_string()]
            .into_iter()
            .chain((1..=NUMERALS).map(|n| format!("numeral_{n:02}.png")))
        {
            let path = root.join(&name);
            let len = std::fs::metadata(&path)
                .unwrap_or_else(|e| panic!("{} 读不到：{e}", path.display()))
                .len();
            assert!(len > 500, "{} 只有 {len} 字节，像是没烘", path.display());
        }
    }
}
