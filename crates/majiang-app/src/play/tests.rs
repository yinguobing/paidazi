//! 那张桌子的测试。
//!
//! 拆模块之前这些测试跟 `play.rs` 长在一起；现在代码分到了 audio/motion/input/driver/plate，
//! 测试**留在一处**是有意的：很多用例要同时摆"牌局状态 + 声音时钟 + 动画组件"，
//! 拆散以后每个文件都得重复搭一遍桌子。

use super::*;
use crate::audio::*;
use crate::driver::*;
use crate::input::*;
use crate::motion::*;
use crate::plate::*;
use crate::scene::{TILE_T, TILE_W, TileView};
use majiang_ai::{Difficulty, Persona, choose_claim, choose_turn_action};
use majiang_core::engine::TurnOptions;
use majiang_core::engine::{Event, EventKind, RoundResult};
use majiang_core::meld::{Meld, MeldKind};
use majiang_core::tile::from_counts;

fn tile_at(pos: Vec3, yaw_deg: f32) -> GlobalTransform {
    Transform::from_translation(pos)
        .with_rotation(Quat::from_rotation_y(yaw_deg.to_radians()))
        .into()
}

/// 造一个"轮到玩家出牌"的表，用来量单击判定。
fn my_turn(declare_tiles: Vec<Tile>) -> Table {
    let seats = crate::play::seats();
    let mut game = Game::new(Rules::shanxi(), 7, seats, 0);
    game.pending = Some(Pending::Turn {
        seat: 0,
        drawn: None,
        after_pong: false,
        after_kong: false,
        options: TurnOptions {
            discard: true,
            declare: !declare_tiles.is_empty(),
            declare_tiles,
            ..Default::default()
        },
    });
    Table::new(game, false, false)
}

/// 滑动曲线：两头慢、中间快。起步慢是重点 —— 缓出曲线第一帧就冲掉大半，
/// 短距离看着就是"啪一下"。
#[test]
fn 滑动曲线两头慢() {
    assert_eq!(slide_k(0.0), 0.0);
    assert_eq!(slide_k(1.0), 1.0);
    // 单调
    let mut last = -1.0;
    for i in 0..=10 {
        let k = slide_k(i as f32 / 10.0);
        assert!(k > last, "进度该单调上升");
        last = k;
    }
    // 前半段比匀速慢（不是一上来就冲出去），后半段比匀速快
    assert!(slide_k(0.25) < 0.25, "起步要慢：{}", slide_k(0.25));
    assert!(slide_k(0.75) > 0.75, "收尾要快：{}", slide_k(0.75));
    // 起点/终点
    let from = Vec3::new(0.1, 0.0, 0.0);
    let to = Vec3::new(0.2, 0.0, 0.0);
    assert_eq!(slide_pos(from, to, 0.0, 0.0), from);
    assert_eq!(slide_pos(from, to, 1.0, 0.0), to);
    // 走一步是一步，不会跳
    assert!((slide_pos(from, to, 0.5, 0.0) - Vec3::new(0.15, 0.0, 0.0)).length() < 1e-6);
}

/// 没打完的一局，谁点「下一局」都不算一局：圈/庄/累计分一格都不许动。
///
/// 机关板翻下去要 0.4 s，这半秒里它还算"可按"；手快连点两下，第二下就会拿
/// `result = None` 去记分。
#[test]
fn 没打完的牌局不能点下一局() {
    let seats = seats();
    let mut game = Game::new(Rules::shanxi(), 5, seats, 0);
    game.start();
    let mut table = Table::new(game, false, false);
    let before = (table.series.round_no, table.game.dealer, table.scene);
    next_round(&mut table);
    assert_eq!(
        (table.series.round_no, table.game.dealer, table.scene),
        before,
        "牌局没结束，不该换局"
    );
    assert!(matches!(table.game.pending, Some(Pending::Turn { .. })));
}

/// 能不能点：只有**自己手里**的牌。弃牌、牌墙、副露、别人的手牌都不行。
///
/// 这条 bug 的来历：拾取只看"座位 0 + 牌面朝上"，而自己的弃牌两条都满足 ——
/// 于是鼠标压在自己弃牌上会抬 4 mm，点下去还会按牌面从手里打一张出去。
#[test]
fn 只有自己手里的牌能点() {
    let view = |seat: Option<usize>, face_up: bool| TileView {
        tile: Tile::new(0),
        face_up,
        seat,
        base: Vec3::ZERO,
        base_rot: Quat::IDENTITY,
    };
    // 自己手里（手牌层，面朝上）
    assert!(pickable(&view(Some(0), true), true), "自己的手牌该能点");
    // 自己的弃牌：面朝上、座位 0 —— 就是这条骗过了旧判断
    assert!(!pickable(&view(Some(0), true), false), "桌上的弃牌不该能点");
    // 牌墙：没有座位
    assert!(!pickable(&view(None, false), false), "牌墙不该能点");
    // 别家的手牌：世界层、背朝上
    assert!(!pickable(&view(Some(1), false), true), "别人手牌不该能点");
    // 一局结束时别家摊开的牌：面朝上了，但不在自己手里
    assert!(
        !pickable(&view(Some(1), true), true),
        "摊开的别人手牌也不该能点"
    );
    // 自己的副露：不在手里
    assert!(!pickable(&view(Some(0), true), false), "副露不该能点");
    // 报听扣倒的手牌：在手里但背朝上（正常局面里不会出现，兜一层）
    assert!(!pickable(&view(Some(0), false), true), "扣倒的牌不该能点");
}

/// 点桌上的弃牌 = 什么都不发生（以前会按牌面从手里打出去一张）。
///
/// 这条走**真系统** `click_select`：把 hover 指到自己的一张弃牌上，按一次左键，
/// 断言牌局日志没长 —— 只看纯函数 `pickable` 不够，问题是"谁能进 hover"。
#[test]
fn 点桌上的弃牌不会打出手里的牌() {
    use bevy::ecs::system::RunSystemOnce;

    // 造"轮到自己、手里有牌"的局面：庄家起手打完一张，轮回来
    let mut game = Game::new(Rules::shanxi(), 13, seats(), 0);
    game.start();
    let first = game.players[0].last_drawn.expect("庄家起手多一张");
    game.act(0, Action::discard(first)).expect("打出去");
    // 让另外三家各走一步，轮回到座位 0
    for _ in 0..12 {
        let Some(Pending::Turn { seat, .. }) = game.pending.clone() else {
            break;
        };
        let tile = from_counts(&game.players[seat].hand)
            .first()
            .copied()
            .expect("手里有牌");
        if matches!(game.pending, Some(Pending::Turn { seat: 0, .. })) {
            break;
        }
        let _ = game.act(seat, Action::discard(tile));
    }
    // 必须先确认"确实轮到自己" —— 不然 `click_outcome` 本来就会 Ignore，
    // 这条测试会假绿
    assert!(
        matches!(game.pending, Some(Pending::Turn { seat: 0, .. })),
        "没轮到自己，这条测试就白测了"
    );
    let log_len = game.log.len();
    let hand_len = game.players[0].hand_size();
    // 拿一张**手里真有**的牌面：真实场景就是这样（桌上那张弃牌是 3 筒，
    // 手里又摸进来一张 3 筒），点桌子上的那张，手里这张就没了
    let victim = from_counts(&game.players[0].hand)[0];

    let mut world = World::new();
    world.insert_resource(crate::flow::BoardGate::open());
    world.insert_resource(Table::new(game, false, false)); // 玩家自己打：不 autoplay
    world.insert_resource(ButtonInput::<MouseButton>::default());
    world.insert_resource(crate::ui::BarLayout { rects: Vec::new() });

    // 一张"自己的弃牌"：座位 0、面朝上、**没有** `InHand`
    let discard = world
        .spawn((
            TileView {
                tile: victim,
                face_up: true,
                seat: Some(0),
                base: Vec3::ZERO,
                base_rot: Quat::IDENTITY,
            },
            scene::Pose::default(),
        ))
        .id();
    world.resource_mut::<Table>().hover = Some(discard);
    world
        .resource_mut::<ButtonInput<MouseButton>>()
        .press(MouseButton::Left);

    world.run_system_once(click_select).unwrap();

    let table = world.resource::<Table>();
    assert_eq!(
        table.game.log.len(),
        log_len,
        "点弃牌不该产生任何动作（日志不能变长）"
    );
    assert_eq!(
        world.resource::<Table>().game.players[0].hand_size(),
        hand_len,
        "手牌一张都不该少 —— 以前这里会打出去一张同名牌"
    );

    // 反向兜底：**真手牌**（带 `InHand`）点下去照常打出 —— 别把正常玩法也堵了
    let hand_tile = world
        .spawn((
            TileView {
                tile: victim,
                face_up: true,
                seat: Some(0),
                base: Vec3::ZERO,
                base_rot: Quat::IDENTITY,
            },
            scene::Pose::default(),
            InHand,
        ))
        .id();
    world.resource_mut::<Table>().hover = Some(hand_tile);
    world.run_system_once(click_select).unwrap();
    assert_eq!(
        world.resource::<Table>().game.players[0].hand_size(),
        hand_len - 1,
        "点自己的手牌应该打出这一张"
    );
}

/// 静止的牌一帧都不该被写：136 个 Transform 每帧全标成"改过"，
/// Bevy 的变更检测就白费了（B3 的初衷）。动了才写，而且只写那一次。
#[test]
fn 牌没动就不写_transform() {
    use bevy::ecs::system::{IntoSystem, RunSystemOnce, System};

    let mut world = World::new();
    world.insert_resource(crate::flow::BoardGate::open());
    let base = Vec3::new(0.10, 0.20, 0.30);
    let view = TileView {
        tile: Tile::new(0),
        face_up: true,
        seat: Some(0),
        base,
        base_rot: Quat::IDENTITY,
    };
    let entity = world
        .spawn((
            view,
            scene::Pose::default(),
            Transform::from_translation(base),
        ))
        .id();
    // 数一帧里有多少张牌被标成"Transform 改过"
    let mut changed =
        IntoSystem::into_system(|q: Query<&Transform, Changed<Transform>>| q.iter().count());
    changed.initialize(&mut world);
    let _ = changed.run((), &mut world).unwrap(); // 吃掉 spawn 那一下

    world.run_system_once(apply_pose).unwrap();
    assert_eq!(
        changed.run((), &mut world).unwrap(),
        0,
        "静止的牌不该被写 Transform"
    );

    // 抬起来：这一帧要写，而且只写一次
    world.get_mut::<scene::Pose>(entity).unwrap().lift = 0.01;
    world.run_system_once(apply_pose).unwrap();
    assert_eq!(
        changed.run((), &mut world).unwrap(),
        1,
        "抬起来了就该写一次"
    );
    assert_eq!(
        world.get::<Transform>(entity).unwrap().translation,
        base + Vec3::Y * 0.01
    );

    // 同样的值再来一帧：不该再写
    world.run_system_once(apply_pose).unwrap();
    assert_eq!(changed.run((), &mut world).unwrap(), 0, "值没变又写了一遍");
}

/// 入场还是从下面升上来（试过从上面跳，用户否掉了）。
#[test]
fn 入场从下面升上来() {
    let entry = HAND_ENTRY_OFFSET;
    assert!(entry.y < 0.0, "入场要从下面上来：{entry:?}");
    assert_eq!(entry.x, 0.0, "就从目标格正下方升上来");
}

/// 圈/局文案只有一个来源：HUD、日志、结算牌都用它。
#[test]
fn 圈局文案() {
    assert_eq!(round_label(0, 0), "东圈 · 第 1 局");
    assert_eq!(round_label(1, 2), "南圈 · 第 3 局");
    assert_eq!(round_label(3, 15), "北圈 · 第 16 局");
}

/// 四家的分：本局来自引擎，累计是上一将带过来的 + 本局。
#[test]
fn 四家分数来自引擎和累计() {
    let mut t = my_turn(Vec::new());
    t.game.players[0].score = 7;
    t.game.players[1].score = -3;
    t.series.carry = [10, 20, 30, 40];
    let (now, total) = scores(&t);
    assert_eq!(now, [7, -3, 0, 0]);
    assert_eq!(total, [17, 17, 30, 40]);
}

/// 换局以后，**上一将攒下的分不能再进本局**。
///
/// 以前 `start_round` 会把 `series.carry` 抄进 `players[i].score`，于是
/// 结算牌上的"本局"其实是"累计 + 本局"、名牌上的累计又把这笔加了一遍，
/// 而且每换一局 `finish_round` 再加一遍 —— 越滚越大。
/// 用户 2026-11-18 报的"我胡牌，为何扣我 5 分"就是它：赢家那一格显示的是
/// 之前几局欠下的账。
#[test]
fn 换局以后本局分从零开始() {
    let mut t = my_turn(Vec::new());
    t.series.carry = [10, 20, 30, 40];
    t.game.phase = Phase::Ended;
    t.game.result = win_by(0);
    // 这一局：我（0）自摸 5 分，三家各付 5
    t.game.players[0].score = 15;
    for p in t.game.players.iter_mut().skip(1) {
        p.score = -5;
    }

    next_round(&mut t);

    assert_eq!(
        t.series.carry,
        [25, 15, 25, 35],
        "累计 = 原来带的 + 这一局（只有一遍）"
    );
    for (i, p) in t.game.players.iter().enumerate() {
        assert_eq!(p.score, 0, "座位 {i}：新一局的分要从 0 起算，不能带着累计");
    }
    let (now, total) = scores(&t);
    assert_eq!(now, [0; 4], "刚开局谁都没进账");
    assert_eq!(total, [25, 15, 25, 35], "累计分原样挂着");
}

/// 换局以后，牌谱要能重放出**桌上这一副牌**：骰子（开牌位置）必须记进 `Record`。
///
/// 踩过（2026-11-22 审查）：`start_round` 建了新牌谱却没把骰子写进去 ——
/// 只有 `start_game` 写了那一行。于是**第 2 局起**每一份中途存档、每一张牌谱都是
/// "没破口"的那副牌：墙按原序摆，手牌跟屏幕上完全不同。继续对局回来，
/// 玩家的牌变了，日志里只有一句 WARN「存档指纹不一致：记录 … / 现在 …」。
///
/// 这条测试同时钉住两件事：骰子记进去了，并且**重放出来的局面指纹等于现在这副**。
/// 后者比单看 `dice.is_some()` 狠 —— 以后 `Record` 再漏记别的什么（圈风、规则、
/// 庄家），指纹一样会对不上。
#[test]
fn 换局以后牌谱记得骰子() {
    let mut t = my_turn(Vec::new());
    t.game.phase = Phase::Ended;
    t.game.result = win_by(0);

    next_round(&mut t);

    assert!(
        t.record.dice.is_some(),
        "第 2 局的牌谱里没记骰子：重放出来的是一副没切过的墙"
    );
    let replayed = t.record.replay().expect("牌谱重放失败");
    assert_eq!(
        replayed.state_hash(),
        t.game.state_hash(),
        "牌谱重放出来的牌局跟现在桌上这副不一样（player 手牌/弃牌/牌墙有一处对不上）"
    );
}

/// 赢家那一格必须是加分 —— 结算牌上"添"的就是他。
#[test]
fn 结算牌上赢家是加分() {
    let mut t = my_turn(Vec::new());
    // 之前几局我欠了 10 分，这一局点炮胡了 5 分
    t.series.carry = [-10, -18, 22, 6];
    t.game.players[0].score = 5;
    t.game.players[2].score = -5;
    let (now, total) = scores(&t);
    assert_eq!(now, [5, 0, -5, 0], "本局：我 +5，放铳的苏苏 -5");
    assert_eq!(total, [-5, -18, 17, 6], "累计 = 之前欠的 + 这一局");
    assert_eq!(crate::settle::score_text(now[0]), "添5");
    assert_eq!(crate::settle::score_text(now[2]), "扣5");
    assert_eq!(crate::settle::total_text(total[0]), "欠5");
}

/// 各项分数行格式统一：HUD 的"本局/累计"和结算的"分数/总分"同一份实现。
#[test]
fn 分数行格式一致() {
    let line = score_line("本局", |i| (i as i32 + 1) * 10);
    assert_eq!(
        line,
        format!(
            "本局 {} 10 / {} 20 / {} 30 / {} 40",
            SEAT_NAMES[0], SEAT_NAMES[1], SEAT_NAMES[2], SEAT_NAMES[3]
        )
    );
    assert_eq!(round_label(0, 0), "东圈 · 第 1 局");
    assert_eq!(round_label(3, 11), "北圈 · 第 12 局");
}

/// 造一个"某家胡了"的结算结果（只关心座位，别的字段随便填）。
fn win_by(seat: usize) -> Option<RoundResult> {
    Some(RoundResult::Win(majiang_core::engine::WinResult {
        seat,
        self_draw: true,
        from: None,
        tile: Tile::new(0),
        hand: vec![Tile::new(0)],
        melds: Vec::new(),
        after_kong: false,
        base: 4,
        fan: Vec::new(),
        bao_three: false,
    }))
}

/// 换局：圈、庄位、累计分都要跟着走，新牌局也要带着圈走（算番要用）。
#[test]
fn 换局会把圈和庄家带进新牌局() {
    let mut t = my_turn(Vec::new());
    t.game.circle = 2; // 西圈
    t.series.zhuang_done = 1;
    t.game.dealer = 1;
    t.game.phase = Phase::Ended;
    t.game.result = win_by(2); // 别家胡：下庄
    for p in t.game.players.iter_mut() {
        p.score = 3;
    }
    t.game.circle = 2;

    next_round(&mut t);
    assert_eq!(t.game.dealer, 2, "别家胡，庄家换下家");
    assert_eq!(t.series.zhuang_done, 2, "庄位 +1");
    assert_eq!(t.game.circle, 2, "新牌局要带着圈（算番靠它）");
    assert_eq!(t.series.carry, [3; 4], "本局的分进累计");

    // 北圈的第四个庄位坐完：一将打完，不再开新局
    let mut t = my_turn(Vec::new());
    t.game.circle = 3;
    t.series.zhuang_done = 3;
    t.game.dealer = 3;
    t.game.phase = Phase::Ended;
    t.game.result = win_by(0);
    t.game.players[0].score = 5;
    next_round(&mut t);
    assert!(t.series.match_over, "四圈打完就是一将结束");
    assert_eq!(t.series.carry[0], 5, "最后一局的分也要进累计");
}

/// 牌墙一圈是按**顺时针**取的，而且一墩里先取上层（不然上层那张会悬空）。
#[test]
fn 牌墙顺时针一圈且先取上层() {
    let at = |i: usize| scene::wall_slot(i, 0, 0).expect("取不到").translation;
    let per = scene::WALL_SIDE_TILES;

    // 起点：自己面前那段、靠右手那一头
    let first = at(0);
    assert!(first.z > 0.2 && first.x > 0.15, "从自己这段的右手那头起手");

    // 一墩两张：同一个位置，先上层后下层
    let second = at(1);
    assert!(
        (first.x - second.x).abs() < 1e-4 && (first.z - second.z).abs() < 1e-4,
        "前两张是同一墩"
    );
    assert!(
        first.y > second.y + TILE_T * 0.5,
        "先取上层再取下层 —— 反过来的话上层那张会悬空"
    );

    // 顺时针：近 → 左 → 对 → 右
    assert!(at(per).x < -0.2, "自己这段之后接左手边");
    assert!(at(per * 2).z < -0.2, "左手边之后接对面");
    assert!(at(per * 3).x > 0.2, "对面之后接右手边");
    // 一整圈是连着的：相邻两张最多隔一个墙角的距离
    for i in 1..scene::WALL_TOTAL {
        let step = (at(i) - at(i - 1)).length();
        assert!(
            step < scene::TILE_PITCH * 3.0,
            "第 {i} 张跟前一张隔了 {step:.3} m，断了"
        );
    }
}

/// 牌墙从**庄家**那段起算：庄家换人，开牌的位置跟着转，方向还是顺时针。
#[test]
fn 牌墙从庄家那段开牌() {
    let start = |dealer: usize| scene::wall_slot(0, dealer, 0).expect("取不到").translation;
    // 座位 0 面的近侧、座位 1 右手、座位 2 对面、座位 3 左手
    assert!(start(0).z > 0.2, "庄家 0：从自己面前起");
    assert!(start(1).x > 0.2, "庄家 1：从右手那段起");
    assert!(start(2).z < -0.2, "庄家 2：从对面那段起");
    assert!(start(3).x < -0.2, "庄家 3：从左手那段起");
    // 方向还是同一个顺时针圈：近 → 左 → 对 → 右 → 近
    // 所以庄家 1（右手那段）的下一段是近侧，庄家 2（对面）的下一段是右手那段
    let next = |dealer: usize| {
        scene::wall_slot(scene::WALL_SIDE_TILES, dealer, 0)
            .expect("取不到")
            .translation
    };
    assert!(next(1).z > 0.2, "庄家 1 之后是近侧");
    assert!(next(2).x > 0.2, "庄家 2 之后是右手那段");
    assert!(next(3).z < -0.2, "庄家 3 之后是对面");
}

/// 骰子决定**破口在哪一家的墙上**：数到谁，就从谁那面墙的右端数 N 墩破开。
#[test]
fn 骰子决定破口在哪一家墙上() {
    use majiang_core::dice::Dice;
    // 座位 0 面朝 -z：自己是 +z 的近侧，右手边是 +x
    let side = |a: u8, b: u8| {
        let cut = Dice::new(a, b).cut();
        let p = scene::wall_slot(0, 0, cut).expect("取不到").translation;
        // 侧边的墙沿着 z 铺开，不能只看 |z| 大不大，得比 |x| 和 |z|
        if p.z.abs() > p.x.abs() {
            if p.z > 0.0 { "近" } else { "对" }
        } else if p.x > 0.0 {
            "右"
        } else {
            "左"
        }
    };
    assert_eq!(side(4, 5), "近", "9 点 = 自手");
    // 数人是**顺时针**的：右手边（座位 1）的下一个是屏幕左边（座位 3）
    assert_eq!(side(4, 6), "左", "10 点 = 出 1（左手边，上家）");
    assert_eq!(side(3, 4), "对", "7 点 = 打对");
    assert_eq!(side(1, 1), "左", "2 点也数到左手边那家");

    // 数 N 墩：9 点 = 自己那条墙从右端数第 9 墩（下限在第 9 墩的上层）
    let cut = Dice::new(4, 5).cut();
    let got = scene::wall_slot(0, 0, cut).expect("取不到").translation;
    let want = scene::wall_pose(0, 8, scene::WALL_SIDE_TILES, 1).translation;
    assert!(
        (got - want).length() < 1e-6,
        "破口不在自己墙的第 9 墩：{got:?} vs {want:?}"
    );

    // 没掷骰子（cut = 0）还是从庄家面前的第一摞开始
    let plain = scene::wall_slot(0, 0, 0).expect("取不到").translation;
    assert!(plain.z > 0.2, "没有骰子时从自己面前起");
}

/// 骰子点数数的是**摞**（墩），不是张：N 点就从右端数第 N 摞开始拿。
///
/// 用户 2026-11-22："骰子数字 6，意味着从第 6 摞开始拿牌，不是第 6 张。"
/// 这条把 2..=12 每个和值都过一遍：第一张牌必须落在"数到的那家墙的右数第 N 摞、
/// 上层"。位置用 `wall_pose` 反查，不靠函数内部怎么算。
#[test]
fn 数到第几摞就从第几摞开始() {
    use majiang_core::dice::Dice;
    /// 世界坐标 → (哪一段, 第几摞, 上层还是下层)
    fn locate(p: bevy::prelude::Vec3) -> (usize, usize, usize) {
        for side in 0..4 {
            for stack in 0..scene::WALL_SIDE_TILES / 2 {
                for layer in 0..2 {
                    let want =
                        scene::wall_pose(side, stack, scene::WALL_SIDE_TILES, layer).translation;
                    if (want - p).length() < 1e-5 {
                        return (side, stack, layer);
                    }
                }
            }
        }
        panic!("这个位置不在牌墙上：{p:?}");
    }
    // 座位 0 面朝 -z：0 = 近（自己），1 = 右手边，2 = 对面，3 = 左手边
    for n in 2..=12u8 {
        let a = (n - 1).min(6);
        let dice = Dice::new(a, n - a);
        assert_eq!(dice.sum(), n);
        let cut = dice.cut();
        let first = scene::wall_slot(0, 0, cut).expect("取不到").translation;
        let (side, stack, layer) = locate(first);
        let side_name = ["近", "右", "对", "左"][side];
        // 数到的那一家：庄家算 1，往下家方向数
        let seat = dice.seat(0);
        assert_eq!(
            side,
            seat, // WALL_CLOCKWISE[0] = 0 → 座位号就是段号（庄家 0 时）
            "{n} 点数到的家不对：座位 {seat}，破口落到了{side_name}侧"
        );
        // 从右端起数第 N 摞：17 摞 1 起算，第 N 摞 = stack 17 - N（0 起），先取上层
        assert_eq!(
            stack,
            17 - n as usize,
            "{n} 点应从右数第 {n} 摞起，实际落在第 {} 摞",
            17 - stack
        );
        assert_eq!(layer, 1, "{n} 点的破口该先拿上层那张");
    }
}

/// 发牌从破口那一墩开始，顺着牌墙一圈一张张走，不断档。
#[test]
fn 发牌从破口开始走一圈() {
    use majiang_core::dice::Dice;
    let cut = Dice::new(4, 6).cut(); // 10 点 → 左手边（上家）那家的墙
    let at = |i: usize| scene::wall_slot(i, 0, cut).expect("取不到").translation;
    let want = scene::wall_pose(3, 7, scene::WALL_SIDE_TILES, 1).translation;
    assert!(
        (at(0) - want).length() < 1e-6,
        "第一张不在左手那家的破口：{:?} vs {want:?}",
        at(0)
    );
    for i in 1..scene::WALL_TOTAL {
        let step = (at(i) - at(i - 1)).length();
        assert!(
            step < scene::TILE_PITCH * 3.0,
            "第 {i} 张跟前一张隔了 {step:.3} m，破口之后断了"
        );
    }
}

/// 桌面标签的亮度层级：印点/印字 < 庄家金 / 报听暖红 < 轮到谁最亮。
#[test]
fn 桌面标签的亮度层级() {
    let alpha = |c: Color| c.alpha();

    // 桌心方位字：印字 < 庄家 < 轮到谁
    let idle = wind_tint(false, 0.0, 1.0);
    let dealer = wind_tint(true, 0.0, 1.0);
    let active = wind_tint(false, 1.0, 1.0);
    assert!(
        alpha(idle) < alpha(dealer) && alpha(dealer) < alpha(active),
        "方位字层级不对：{:.2} {:.2} {:.2}",
        alpha(idle),
        alpha(dealer),
        alpha(active)
    );
    // 平滑过渡扫的就是这个参数，亮度要一路往上
    let mut last = -1.0;
    for i in 0..=5 {
        let a = alpha(wind_tint(false, i as f32 / 5.0, 1.0));
        assert!(a > last, "方位字亮度该单调上升");
        last = a;
    }

    // 名牌：平时 < 庄家金 / 报听暖红 < 轮到谁最亮
    let idle = nameplate_tint(false, false, 0.0, 1.0);
    let dealer = nameplate_tint(true, false, 0.0, 1.0);
    let declared = nameplate_tint(false, true, 0.0, 1.0);
    let active = nameplate_tint(false, false, 1.0, 1.0);
    assert!(alpha(idle) < alpha(dealer), "庄家要比平时亮");
    assert!(alpha(idle) < alpha(declared), "报听要比平时亮");
    assert!(alpha(dealer) < alpha(active) && alpha(declared) < alpha(active));
}

/// 桌心四个方位字围着桌心，边栏三块名牌在牌墙外面那条空边上。
#[test]
fn 桌心方位字和边栏名牌的位置() {
    for seat in 0..4 {
        let p = scene::wind_glyph_pose(seat).translation;
        let r = (p.x * p.x + p.z * p.z).sqrt();
        assert!(
            (r - scene::WIND_TEXT_RADIUS).abs() < 1e-3,
            "方位字离桌心 {r:.4}"
        );
        assert!(p.y < 0.01, "方位字要贴在台呢上");
    }
    // 四个字是一圈，两两不叠：邻角的空隙 = 半径 × √2 − 面片边长
    let gap = scene::WIND_TEXT_RADIUS * std::f32::consts::SQRT_2 - scene::WIND_QUAD_SIZE;
    assert!(gap > 0.03, "四个字挤在一起了（空隙 {gap:.3}）");
    let mut plates = Vec::new();
    for seat in 1..4 {
        let p = scene::seat_plate_pose(seat).translation;
        let r = (p.x * p.x + p.z * p.z).sqrt();
        assert!(
            (r - scene::SEAT_PLATE_RADIUS).abs() < 1e-3,
            "名牌离桌心 {r:.4}"
        );
        // 牌墙的牌中心在 0.315、半张牌长 0.0216 —— 名牌必须整个在墙外面。
        // 每块都朝自己那一家，所以径向占的是**牌高**的一半
        let half = scene::SEAT_PLATE_SIZE.1 / 2.0;
        assert!(
            r - half > 0.315 + scene::TILE_H / 2.0,
            "名牌压到牌墙上了（内沿 {:.3}）",
            r - half
        );
        plates.push(p);
    }
    for i in 0..3 {
        for j in i + 1..3 {
            assert!(plates[i].distance(plates[j]) > 0.1, "两块名牌挤在一起了");
        }
    }
}

/// 摊牌：从"立着"插值到"躺平"，四家都得躺平、牌面朝上。
#[test]
fn 摊牌四家都躺平() {
    for seat in 0..4 {
        let from = scene::hand_pose(seat, 0, 13);
        let to = scene::hand_reveal_pose(seat, 0, 13);
        let (_, r) = fall_pose(
            from.translation,
            to.translation,
            from.rotation,
            to.rotation,
            1.0,
        );
        let face = r * Vec3::Z;
        assert!(face.y > 0.95, "座位 {seat} 摊牌后牌面没朝上：{face:?}");
        let (_, r0) = fall_pose(
            from.translation,
            to.translation,
            from.rotation,
            to.rotation,
            0.0,
        );
        assert!(r0.angle_between(from.rotation) < 1e-6);
    }
}
/// 飞牌走抛物线：两端贴地，中间抬起来 —— 直线飞会横穿牌墙。
#[test]
fn 飞牌走抛物线() {
    assert!(arc_lift(0.0).abs() < 1e-6);
    assert!((arc_lift(0.5) - 1.0).abs() < 1e-6, "中间最高");
    assert!(arc_lift(1.0).abs() < 1e-6);
    // 前半程单调上升
    let mut last = -1.0;
    for i in 0..=5 {
        let v = arc_lift(i as f32 / 10.0);
        assert!(v >= last, "前半程不该往下走");
        last = v;
    }

    // 同一段飞行：中途的位置要比直线高，两端不动
    let base = Vec3::new(0.0, 0.0, 0.0);
    let offset = Vec3::new(0.42, 0.0, 0.30);
    let straight = appear_pos(base, offset, 0.5);
    let arced = appear_pos_arc(base, offset, 0.08, 0.5);
    assert!(arced.y - straight.y > 0.07, "中途要抬起来越过牌墙");
    assert!((appear_pos_arc(base, offset, 0.08, 0.0) - (base + offset)).length() < 1e-6);
    assert!((appear_pos_arc(base, offset, 0.08, 1.0) - base).length() < 1e-6);

    // 拱高按水平距离给：都得比牌墙（两张牌高）高出一截
    let short = flight_arc(Vec3::new(0.05, 0.0, 0.0));
    let long = flight_arc(Vec3::new(0.7, 0.0, 0.4));
    assert!(short >= 2.0 * TILE_T, "短距离也得越过牌墙");
    assert!(long > short, "长距离拱得更高");
    assert!(long <= 0.18, "别拱成气球");
}

#[test]
fn 入场动画从偏移处缓出到静止位置() {
    let base = Vec3::new(1.0, 0.0, -2.0);
    let offset = Vec3::new(0.0, 0.06, 0.26);
    assert!((appear_pos(base, offset, 0.0) - (base + offset)).length() < 1e-6);
    assert!((appear_pos(base, offset, 1.0) - base).length() < 1e-6);
    // 越界也夹住，不会飞出去
    assert!((appear_pos(base, offset, 2.0) - base).length() < 1e-6);
    // 中点是单调逼近，且靠后段更慢（缓出）
    let a = appear_pos(base, offset, 0.25);
    let b = appear_pos(base, offset, 0.5);
    let c = appear_pos(base, offset, 0.75);
    let dist = |p: Vec3| (p - base).length();
    assert!(dist(a) > dist(b) && dist(b) > dist(c));
    assert!(dist(b) - dist(c) < dist(a) - dist(b), "缓出应该是越来越慢");
}

#[test]
fn 事件对得上念牌音() {
    // `Event::new` 在引擎里是私有的，这里直接构造结构体
    let ev = |kind: EventKind, seat: Option<usize>, tile: Option<Tile>| Event {
        kind,
        seat,
        tile,
        self_draw: false,
        replacement: false,
        kong_kind: None,
        from: None,
        reason: None,
    };
    assert_eq!(voice_clip(&ev(EventKind::Draw, Some(0), None)), None);
    assert_eq!(
        voice_clip(&ev(EventKind::Discard, Some(2), Some(Tile::new(9)))),
        Some(VoiceClip::Tile(9))
    );
    assert_eq!(
        voice_clip(&ev(EventKind::Pong, Some(1), None)),
        Some(VoiceClip::Pong)
    );
    assert_eq!(
        voice_clip(&ev(EventKind::Kong, Some(1), None)),
        Some(VoiceClip::Kong)
    );
    assert_eq!(
        voice_clip(&ev(EventKind::Declare, Some(0), None)),
        Some(VoiceClip::Ting)
    );
    let mut win = ev(EventKind::Win, Some(0), None);
    assert_eq!(voice_clip(&win), Some(VoiceClip::Hu));
    win.self_draw = true;
    assert_eq!(voice_clip(&win), Some(VoiceClip::Zimo));
    // 弃牌事件没带牌就不念
    assert_eq!(voice_clip(&ev(EventKind::Discard, Some(0), None)), None);
}

#[test]
fn 单击手牌就是打出() {
    let t = my_turn(vec![]);
    let tile = Tile::new(3);
    assert_eq!(
        click_outcome(&t, Some(0), true, tile),
        ClickOutcome::Discard(tile)
    );
}

#[test]
fn 别人的牌和没轮到自己都不响应() {
    let t = my_turn(vec![]);
    let tile = Tile::new(3);
    // 别人的手牌
    assert_eq!(click_outcome(&t, Some(2), true, tile), ClickOutcome::Ignore);
    // 牌背（不是自己的明牌）
    assert_eq!(
        click_outcome(&t, Some(0), false, tile),
        ClickOutcome::Ignore
    );
    // 不是自己回合
    let mut idle = my_turn(vec![]);
    idle.game.pending = None;
    assert_eq!(
        click_outcome(&idle, Some(0), true, tile),
        ClickOutcome::Ignore
    );
}

#[test]
fn 报听模式点合法牌走报听点别的取消() {
    let mut t = my_turn(vec![Tile::new(5)]);
    t.declare_mode = true;
    assert_eq!(
        click_outcome(&t, Some(0), true, Tile::new(5)),
        ClickOutcome::Declare(Tile::new(5))
    );
    assert_eq!(
        click_outcome(&t, Some(0), true, Tile::new(9)),
        ClickOutcome::DeclareRefused(Tile::new(9))
    );
    // 没进报听模式，点同一张牌就是普通打出
    t.declare_mode = false;
    assert_eq!(
        click_outcome(&t, Some(0), true, Tile::new(5)),
        ClickOutcome::Discard(Tile::new(5))
    );
}

#[test]
fn 玩家路径能打完一整局() {
    // 用界面上那套逻辑（player_discard + 能胡就胡/能报听就报听）把一局走完，
    // 证明"轮到谁"的判断不会把玩家的动作吃掉。
    let seats = seats();
    let mut game = Game::new(Rules::shanxi(), 11, seats, 0);
    game.start();

    let mut steps = 0;
    while let Some(pending) = game.pending.clone() {
        steps += 1;
        assert!(steps < 3000, "牌局卡住了");
        let seat = pending.acting_seat();
        if seat == 0 {
            match &pending {
                Pending::Turn { .. } => {
                    if game.can_self_win(0) {
                        game.act(0, Action::Win).unwrap();
                    } else if let Some(tile) = best_declare_tile(&game, 0) {
                        game.act(0, Action::declare(tile)).unwrap();
                    } else {
                        let tile = from_counts(&game.players[0].hand)[0];
                        player_discard(&mut game, tile).unwrap();
                    }
                }
                Pending::Claim { options, .. } => {
                    let action = if options.win {
                        Action::Win
                    } else {
                        Action::Pass
                    };
                    game.act(0, action).unwrap();
                }
            }
        } else {
            let persona = Persona::for_seat(seat);
            let action = match &pending {
                Pending::Turn { .. } => choose_turn_action(&game, seat, persona, Difficulty::Fox),
                Pending::Claim { .. } => choose_claim(&game, seat, persona),
            };
            game.act(seat, action).unwrap();
        }
    }
    assert!(game.result.is_some(), "一局应当以胡牌或荒庄结束");
}

#[test]
fn 音量默认值和开关() {
    // 语音默认满音量；音效也是 1.0 —— 素材在生成阶段已经按响度对齐过
    // （落桌比人声低 8 dB），不需要在播放时再压一档
    let mix = crate::audio::Mix::default();
    assert!((mix.voice - 1.0).abs() < 1e-6);
    assert!((mix.sfx - 1.0).abs() < 1e-6);
    // 负数当成没填，退回默认（`MJ3D_VOICE_VOL=-1` 时还是 1.0）
    let t = crate::tuning::Tuning {
        voice_vol: None,
        sfx_vol: Some(0.3),
        ..crate::tuning::Tuning::default()
    };
    assert!((t.voice_volume() - 1.0).abs() < 1e-6);
    assert!((t.sfx_volume() - 0.3).abs() < 1e-6);
}

#[test]
fn 事件都该有对应的声音() {
    use majiang_core::engine::{Event, EventKind};
    use std::collections::BTreeSet;

    let kinds = [
        EventKind::Draw,
        EventKind::Discard,
        EventKind::Declare,
        EventKind::Pong,
        EventKind::Kong,
        EventKind::RobKongWindow,
        EventKind::Pass,
        EventKind::Win,
        EventKind::End,
    ];
    let mut mapped = BTreeSet::new();
    for kind in kinds {
        let event = Event {
            kind,
            seat: None,
            tile: None,
            self_draw: false,
            replacement: false,
            kong_kind: None,
            from: None,
            reason: None,
        };
        if let Some(sfx) = sfx_for(&event) {
            mapped.insert(sfx);
        }
    }
    // 每个动作都要有自己的声音：碰和杠不再跟出牌共用同一个采样
    for want in [
        Sfx::Tile,
        Sfx::Draw,
        Sfx::Pong,
        Sfx::Kong,
        Sfx::Win,
        Sfx::Ting,
    ] {
        assert!(mapped.contains(&want), "{want:?} 要响");
    }
    // 荒庄是 End + reason，单独测
    let draw_end = Event {
        kind: EventKind::End,
        seat: None,
        tile: None,
        self_draw: false,
        replacement: false,
        kong_kind: None,
        from: None,
        reason: Some("荒庄"),
    };
    assert_eq!(sfx_for(&draw_end), Some(Sfx::DeadWall));
    // 纯信息类事件（pass / 杠后窗口）不出声
    for kind in [EventKind::Pass, EventKind::RobKongWindow] {
        let e = Event {
            kind,
            seat: None,
            tile: None,
            self_draw: false,
            replacement: false,
            kong_kind: None,
            from: None,
            reason: None,
        };
        assert_eq!(sfx_for(&e), None, "{kind:?} 不该有声音");
    }
}

/// 每类音效都得有增益、而且听得见（不能是 0）。
#[test]
fn 每类音效都有音量() {
    for sfx in [
        Sfx::Tile,
        Sfx::Draw,
        Sfx::Pong,
        Sfx::Kong,
        Sfx::Shuffle,
        Sfx::Win,
        Sfx::Ting,
        Sfx::DeadWall,
    ] {
        let g = sfx_gain(sfx);
        assert!(g > 0.5 && g <= 2.0, "{sfx:?} 增益 {g} 不合理");
    }
}

/// 按住 `[` / `]` 调节奏：一次一档 100 ms，到 0 和 3000 ms 就顶住不动。
#[test]
fn 按键调节奏() {
    let seats = seats();
    let game = Game::new(Rules::shanxi(), 7, seats, 0);
    let mut t = Table::new(game, false, false);
    t.ai_base_ms = 680.0;
    assert!(nudge_pace(&mut t, false, true), "快一档应当有变化");
    assert_eq!(t.ai_base_ms, 580.0);
    assert!(t.toast.is_some(), "调完要有一行提示");

    t.ai_base_ms = 0.0;
    assert!(!nudge_pace(&mut t, false, true), "已经瞬发了，再快没意义");
    assert_eq!(t.ai_base_ms, 0.0);

    t.ai_base_ms = 2950.0;
    assert!(nudge_pace(&mut t, true, false));
    assert_eq!(t.ai_base_ms, 3000.0, "上限 3 秒，别调到卡死");
    assert!(!nudge_pace(&mut t, true, false), "到顶了不再变");
    assert!(!nudge_pace(&mut t, false, false), "没按键不动");
}

/// 按 `]` 一档：AI 基准真的变小、存档真的写出来（写临时文件，不碰用户配置）。
#[test]
fn 按键调节奏会写进存档() {
    use bevy::ecs::system::RunSystemOnce;

    let mut world = World::new();
    world.insert_resource(crate::flow::BoardGate::open());
    world.insert_resource(Time::<()>::default());
    let mut keys = ButtonInput::<KeyCode>::default();
    keys.press(KeyCode::BracketRight);
    world.insert_resource(keys);
    let tmp = std::env::temp_dir().join("paidazi-test-settings.conf");
    world.insert_resource(SettingsFile(Some(tmp.clone())));
    world.insert_resource(crate::driver::Prefs(crate::settings::Settings::default()));
    let seats = seats();
    let game = Game::new(Rules::shanxi(), 7, seats, 0);
    let mut table = Table::new(game, false, false);
    table.ai_base_ms = 680.0;
    world.insert_resource(table);

    world.run_system_once(adjust_pace).unwrap();
    assert_eq!(world.resource::<Table>().ai_base_ms, 580.0);
    let text = std::fs::read_to_string(&tmp).expect("存档该写出来");
    assert!(text.contains("ai_delay_ms=580"), "存档内容：{text}");
    assert!(
        world.resource::<Table>().toast.is_some(),
        "调完要有一行提示"
    );
    let _ = std::fs::remove_file(&tmp);
}

/// `-` `=` 调牌声，按住 Shift 调念牌音；`H` 切听牌提示档位 —— 都要写进存档。
#[test]
fn 按键调音量和提示档位() {
    use crate::hint::Hint;
    use bevy::ecs::system::RunSystemOnce;

    let mut world = World::new();
    world.insert_resource(crate::flow::BoardGate::open());
    world.insert_resource(Time::<()>::default());
    let mut keys = ButtonInput::<KeyCode>::default();
    keys.press(KeyCode::Equal);
    world.insert_resource(keys);
    let tmp = std::env::temp_dir().join("majiang-3d-test-mix.conf");
    world.insert_resource(SettingsFile(Some(tmp.clone())));
    world.insert_resource(crate::driver::Prefs(crate::settings::Settings::default()));
    world.insert_resource(crate::audio::Mix::default());
    let game = Game::new(Rules::shanxi(), 7, seats(), 0);
    world.insert_resource(Table::new(game, false, false));

    world.run_system_once(adjust_mix).unwrap();
    assert!((world.resource::<crate::audio::Mix>().sfx - 1.05).abs() < 1e-6);
    let text = std::fs::read_to_string(&tmp).expect("存档该写出来");
    assert!(text.contains("sfx_volume=1.05"), "存档内容：{text}");
    let _ = std::fs::remove_file(&tmp);

    // `H`：off → tenpai → full
    let mut keys = ButtonInput::<KeyCode>::default();
    keys.press(KeyCode::KeyH);
    world.insert_resource(keys);
    world.run_system_once(adjust_mix).unwrap();
    assert_eq!(world.resource::<Table>().hint, Hint::Full);
    assert_eq!(
        world.resource::<crate::driver::Prefs>().0.hint,
        Some(Hint::Full)
    );
}

/// 玩家想很久，不该吃掉 AI 的思考时间。
///
/// 用户的报障："我摸牌后等的时间久一点，接下来的 AI 会快速出牌，动画都没了，
/// 似乎我等待的时间占用了它们的思考时间。" 这条用真的系统跑一遍：
/// 先让玩家的回合空转 30 秒，再出牌，然后量 AI 从"轮到它"到"它动手"用了多久。
#[test]
fn 玩家想很久不会吃掉ai的思考时间() {
    use bevy::ecs::system::RunSystemOnce;

    let seats = seats();
    let mut game = Game::new(Rules::shanxi(), 7, seats, 0);
    game.start();
    let drawn = game.players[0].last_drawn.expect("庄家起手多一张");
    let mut table = Table::new(game, false, false); // 玩家自己打，不 autoplay
    table.ai_base_ms = 1000.0;

    let mut world = World::new();
    world.insert_resource(crate::flow::BoardGate::open());
    world.insert_resource(Time::<()>::default());
    world.insert_resource(AudioClock::default());
    world.insert_resource(Prefs::default());
    world.insert_resource(table);

    // 玩家盯着手牌想了 30 秒，每 50 ms 跑一帧
    for _ in 0..600 {
        world
            .resource_mut::<Time<()>>()
            .advance_by(std::time::Duration::from_millis(50));
        world.run_system_once(ai_driver).unwrap();
    }

    // 玩家出牌
    {
        let mut t = world.resource_mut::<Table>();
        player_discard(&mut t.game, drawn).expect("打出去");
        t.dirty = true;
    }

    // 这一手算出来的等待时长，和它实际等了多久必须对得上
    let mut world = world;
    world.run_system_once(ai_driver).unwrap(); // 新的一手：起窗口
    let wait = world.resource::<Table>().ai_timer.duration().as_secs_f32();
    let before = world.resource::<Table>().game.log.len();
    let mut acted_ms = None;
    for i in 0..200 {
        world
            .resource_mut::<Time<()>>()
            .advance_by(std::time::Duration::from_millis(50));
        world.run_system_once(ai_driver).unwrap();
        if world.resource::<Table>().game.log.len() > before {
            acted_ms = Some((i + 1) * 50);
            break;
        }
    }
    let acted_ms = acted_ms.expect("AI 该动手了");
    let expected_ms = (wait * 1000.0) as u32;
    assert!(
        acted_ms + 60 >= expected_ms && acted_ms <= expected_ms + 60,
        "选手说等 {expected_ms} ms，实际 {acted_ms} ms —— 玩家的等待被算进去了"
    );
}

/// 一帧卡住半秒（切窗口回来、编译着色器）不该把 AI 的思考整个吃掉。
#[test]
fn 掉帧不会吃掉ai的思考时间() {
    use bevy::ecs::system::RunSystemOnce;

    let seats = seats();
    let mut game = Game::new(Rules::shanxi(), 7, seats, 0);
    game.start();
    let drawn = game.players[0].last_drawn.expect("庄家起手多一张");
    let mut table = Table::new(game, false, false);
    table.ai_base_ms = 1000.0;
    let mut world = World::new();
    world.insert_resource(crate::flow::BoardGate::open());
    world.insert_resource(Time::<()>::default());
    world.insert_resource(AudioClock::default());
    world.insert_resource(Prefs::default());
    world.insert_resource(table);

    // 玩家出牌，AI 进入"想"的阶段
    {
        let mut t = world.resource_mut::<Table>();
        player_discard(&mut t.game, drawn).expect("打出去");
        t.dirty = true;
    }
    world.run_system_once(ai_driver).unwrap(); // 起窗口
    let before = world.resource::<Table>().game.log.len();
    // 紧接着来一帧 5 秒的卡顿（切出去再切回来）
    world
        .resource_mut::<Time<()>>()
        .advance_by(std::time::Duration::from_secs(5));
    world.run_system_once(ai_driver).unwrap();
    assert_eq!(
        world.resource::<Table>().game.log.len(),
        before,
        "一帧卡 5 秒就替 AI 把牌打了 —— 思考时间被吃掉"
    );
}

/// 打牌那一家还在演（牌没落地 / 手牌没补完位）时，响应先等着。
///
/// 用户 2026-11-30："弃牌动画会被打断，例如碰，杠，听。"
/// 响应的下限是 0.35 s，可打牌那一下牵连的动画（牌飞 0.26 s + 手牌补位
/// 0.26 s 延迟 + 0.26 s 滑动）比它长；一落子重建就把没演完的动画删掉重摆。
#[test]
fn 打牌那家没演完时响应先等着() {
    use bevy::ecs::system::RunSystemOnce;

    let seats = seats();
    let mut game = Game::new(Rules::shanxi(), 7, seats, 0);
    game.start();
    // 造一个"座位 1 能碰"的响应窗口（挑一张他手里真有两张的牌）
    let tile = (0..34)
        .map(Tile::new)
        .find(|t| game.players[1].hand[t.id()] >= 2)
        .expect("开局总该有一对");
    game.phase = Phase::Claim;
    game.pending = Some(Pending::Claim {
        seat: 1,
        from: 0,
        tile,
        rob_kong: false,
        options: majiang_core::engine::ClaimOptions {
            win: false,
            pong: true,
            kong: false,
        },
    });
    let mut table = Table::new(game, false, false);
    table.ai_base_ms = 1000.0;
    table.claims_ready = false;

    let mut world = World::new();
    world.insert_resource(crate::flow::BoardGate::open());
    world.insert_resource(Time::<()>::default());
    world.insert_resource(AudioClock::default());
    world.insert_resource(Prefs::default());
    world.insert_resource(table);

    // 等 2 秒（远超过 0.35 s 的响应下限）：动作早算好了，但闸还关着
    let before = world.resource::<Table>().game.log.len();
    for _ in 0..40 {
        world
            .resource_mut::<Time<()>>()
            .advance_by(std::time::Duration::from_millis(50));
        world.run_system_once(ai_driver).unwrap();
    }
    assert_eq!(
        world.resource::<Table>().game.log.len(),
        before,
        "闸关着的时候不该落子（落了就把人家的动画删了）"
    );
    assert!(
        world.resource::<Table>().pace_action.is_some(),
        "这一手并没有丢：动作算好了在等闸开"
    );

    // 牌落定：下一帧就落子
    world.resource_mut::<Table>().claims_ready = true;
    world.run_system_once(ai_driver).unwrap();
    assert!(
        world.resource::<Table>().game.log.len() > before,
        "闸开了就该落子"
    );
}

/// 声音也有时长：念牌念 0.5 s，下一家就不能在 0.2 s 时动手。
#[test]
fn 说话不再当拍子_只在刚开口时让一下() {
    use bevy::ecs::system::RunSystemOnce;

    // 旧行为：声音念多久就等多久（语音当拍子）。
    // 新行为：只在别人**刚开口**的 0.45 秒内让一让、最多让 0.45 秒；
    // 说得久了照走 —— 两条动量，谁也不是谁的拍子。
    let seats = seats();
    let mut game = Game::new(Rules::shanxi(), 7, seats, 0);
    game.start();
    let drawn = game.players[0].last_drawn.expect("庄家起手多一张");
    let mut table = Table::new(game, false, false);
    table.ai_base_ms = 100.0; // 手很快，好看出"让步"那一段
    let mut world = World::new();
    world.insert_resource(crate::flow::BoardGate::open());
    world.insert_resource(Time::<()>::default());
    world.insert_resource(table);
    // 没有任何声音资源：一分钟前那句早就说完了
    world.insert_resource(AudioClock::default());
    world.insert_resource(Prefs::default());
    {
        let mut t = world.resource_mut::<Table>();
        player_discard(&mut t.game, drawn).expect("打出去");
        t.dirty = true;
    }
    world.run_system_once(ai_driver).unwrap();
    let wait = world.resource::<Table>().ai_timer.duration().as_secs_f32();
    assert!(wait <= 0.6, "没人说话时不该有额外的等待，实际 {wait:.2} s");
}

/// 延迟队列：到点才交出来，没到点的留在队里。
#[test]
fn 延迟音效到点才响() {
    let mut q = DelayedSfx::default();
    q.due.push(DueSound {
        at: 1.0,
        sfx: Some(Sfx::Draw),
        seat: Some(1),
        take: 0,
        speed: 1.0,
        volume: 1.0,
        voice: None,
    });
    q.due.push(DueSound {
        at: 2.0,
        sfx: Some(Sfx::Draw),
        seat: Some(2),
        take: 1,
        speed: 1.0,
        volume: 1.0,
        voice: None,
    });
    assert!(q.take_due(0.9).is_empty(), "还没到点");
    assert_eq!(q.take_due(1.5).len(), 1, "1.0 那条该响了");
    assert_eq!(q.due.len(), 1, "2.0 那条还得等着");
    assert_eq!(q.take_due(2.1).len(), 1);
    assert!(q.due.is_empty());
}

/// take 轮换必须落在范围内，而且不该总是同一个（否则"多变体"是假的）。
#[test]
fn take_轮换不越界也不总是同一个() {
    let n = 8;
    let picked: Vec<usize> = (1..=40).map(|s| take_index(s, n)).collect();
    assert!(picked.iter().all(|&i| i < n), "越界：{picked:?}");
    let distinct: std::collections::BTreeSet<_> = picked.iter().collect();
    assert!(
        distinct.len() >= 4,
        "40 次只挑到 {} 个 take",
        distinct.len()
    );
    assert_eq!(take_index(5, 1), 0, "只有一个 take 时永远用它");
    // 音高抖动在 ±3% 内，且不是一个常数
    let speeds: Vec<f32> = (1..=7).map(take_speed).collect();
    assert!(speeds.iter().all(|s| (0.968..=1.032).contains(s)));
    assert!(speeds.iter().any(|&s| (s - speeds[0]).abs() > 1e-3));
}

/// 座位方向：自己最响、对面最远；洗牌在桌心（没有座位）。
#[test]
fn 座位有远近() {
    assert_eq!(seat_gain(Some(0)), 1.0);
    assert_eq!(seat_gain(Some(1)), seat_gain(Some(3)), "左右对称");
    assert!(seat_gain(Some(2)) < seat_gain(Some(1)), "对面比左右轻");
    assert_eq!(sound_at(None).x, 0.0);
    assert_eq!(sound_at(None).z, 0.0);
}

/// 报听之后手牌锁死：这一步驱动会自己打刚摸的那张，点牌不该有反应，
/// 也不该弹一句"报听之后只能打 X"烦人。
#[test]
fn 报听之后点牌不响应() {
    let mut game = Game::new(Rules::shanxi(), 7, crate::play::seats(), 0);
    game.start();
    game.players[0].declared = true;
    let drawn = game.players[0].last_drawn.expect("庄家起手多摸一张");
    game.pending = Some(Pending::Turn {
        seat: 0,
        drawn: Some(drawn),
        after_pong: false,
        after_kong: false,
        options: game.turn_options(0),
    });
    let t = Table::new(game, false, false);
    assert_eq!(
        t.game.pending.as_ref().and_then(|p| p.forced()),
        Some(drawn)
    );
    let tile = drawn;
    assert_eq!(click_outcome(&t, Some(0), true, tile), ClickOutcome::Ignore);
    // 按钮栏也空着：没有可点的
    assert!(crate::ui::buttons_for(&t, &crate::flow::BoardGate::open()).is_empty());
}

/// 牌谱只记"决定"，不记报听之后白给的那一步（重放会自己补）。
#[test]
fn 牌谱不记报听自动出牌那一手() {
    let mut game = Game::new(Rules::shanxi(), 7, crate::play::seats(), 0);
    game.start();
    game.players[0].declared = true;
    let drawn = game.players[0].last_drawn.expect("庄家起手多一张");
    game.pending = Some(Pending::Turn {
        seat: 0,
        drawn: Some(drawn),
        after_pong: false,
        after_kong: false,
        options: game.turn_options(0),
    });
    let mut t = Table::new(game, false, false);
    apply_action(&mut t, 0, Action::discard(drawn)).expect("打出去");
    assert!(t.record.steps.is_empty(), "白给的那一步不该进牌谱");

    // 正常的一手要记
    let mut game = Game::new(Rules::shanxi(), 7, crate::play::seats(), 0);
    game.start();
    let drawn = game.players[0].last_drawn.expect("庄家起手多一张");
    let mut t = Table::new(game, false, false);
    apply_action(&mut t, 0, Action::discard(drawn)).expect("打出去");
    assert_eq!(t.record.steps.len(), 1);
    assert_eq!(t.record.steps[0].seat, 0);
}

#[test]
fn 没轮到自己就打不出牌() {
    let seats = vec![SeatSpec::new(SEAT_NAMES[0])];
    let mut game = Game::new(Rules::shanxi(), 3, seats, 0);
    // 直接打牌：pending 为空，应当被拦下
    let tile = Tile::new(0);
    assert!(player_discard(&mut game, tile).is_err());
}

#[test]
fn 射线正对牌面能命中() {
    let tf = tile_at(Vec3::new(0.0, 0.0, 0.0), 0.0);
    // 从牌面正前方 10 cm 往 -z 打
    let ray = Ray3d::new(Vec3::new(0.0, 0.0, 0.1), Dir3::NEG_Z);
    assert!(ray_hits_tile(&ray, &tf).is_some());
}

#[test]
fn 偏出命中盒就落空() {
    let tf = tile_at(Vec3::ZERO, 0.0);
    let half = TILE_W / 2.0;
    // 偏出牌宽一大截：打不到
    let ray = Ray3d::new(Vec3::new(half + 0.02, 0.0, 0.1), Dir3::NEG_Z);
    assert!(ray_hits_tile(&ray, &tf).is_none());
    // 稍微往里一点还在盒里
    let ray = Ray3d::new(Vec3::new(half - 0.001, 0.0, 0.1), Dir3::NEG_Z);
    assert!(ray_hits_tile(&ray, &tf).is_some());
}

#[test]
fn 命中盒比模型大_1_5_mm() {
    let tf = tile_at(Vec3::ZERO, 0.0);
    let edge = TILE_W / 2.0 + 0.0015;
    // 刚好在余量里：还能点到
    let ray = Ray3d::new(Vec3::new(edge - 0.0005, 0.0, 0.1), Dir3::NEG_Z);
    assert!(ray_hits_tile(&ray, &tf).is_some());
    // 再往外 0.5 mm：落空
    let ray = Ray3d::new(Vec3::new(edge + 0.0005, 0.0, 0.1), Dir3::NEG_Z);
    assert!(ray_hits_tile(&ray, &tf).is_none());
}

#[test]
fn 背后打过来也要能命中() {
    let tf = tile_at(Vec3::ZERO, 0.0);
    let ray = Ray3d::new(Vec3::new(0.0, 0.0, -0.1), Dir3::Z);
    assert!(ray_hits_tile(&ray, &tf).is_some());
}

#[test]
fn 转过的牌按本地坐标判() {
    // 牌绕 y 转 90°：本地 z 指向世界 x。从世界 +x 方向打才命中正中间
    let tf = tile_at(Vec3::ZERO, 90.0);
    let ray = Ray3d::new(Vec3::new(0.1, 0.0, 0.0), Dir3::NEG_X);
    assert!(ray_hits_tile(&ray, &tf).is_some());
    // 从世界 +z 方向打，是牌的窄边（半厚 + 命中余量），稍微偏一点就落空
    let ray = Ray3d::new(Vec3::new(TILE_T / 2.0 + 0.002, 0.0, 0.1), Dir3::NEG_Z);
    assert!(ray_hits_tile(&ray, &tf).is_none());
}

/// 同时有两组能杠时，先让玩家选 —— 不许替他杠第一组。
///
/// 以前 `resolve(Kong)` 一律 `options.kong.first()`：手里有暗杠就永远补不了杠，
/// 两个暗杠也永远杠编号小的那个。用户 2026-11-23 定的交互：点「杠」把候选牌抬起来，
/// 点哪张杠哪组。
#[test]
fn 两组能杠时先让玩家选() {
    let seats = seats();
    let mut game = Game::new(Rules::shanxi(), 7, seats, 0);
    game.start();
    for p in &mut game.players {
        p.hand = [0u8; 34];
        p.melds.clear();
        p.discards.clear();
        p.declared = false;
    }
    // 座位 0：四张东（暗杠）+ 碰过的五万 + 手里一张五万（补杠）
    game.players[0].hand[27] = 4; // 东
    game.players[0].hand[4] = 1; // 五万
    game.players[0].hand[0] = 1;
    game.players[0].hand[1] = 1;
    game.players[0].hand[2] = 1;
    game.players[0].hand[9] = 1;
    game.players[0].hand[10] = 1;
    game.players[0].hand[11] = 1;
    game.players[0].melds = vec![Meld::new(MeldKind::Pong, Tile::new(4), 1)];
    game.phase = Phase::Turn;
    game.pending = Some(Pending::Turn {
        seat: 0,
        drawn: None,
        after_pong: false,
        after_kong: false,
        options: game.turn_options(0),
    });
    let mut t = Table::new(game, false, false);
    let kong = t.game.turn_options(0).kong.clone();
    assert_eq!(kong.len(), 2, "该有两组能杠：{kong:?}");

    // 第一下：进选杠模式，**什么都不发生**
    crate::ui::resolve(&mut t, crate::ui::ButtonAction::Kong).expect("进模式");
    assert!(t.kong_mode, "该进入选杠模式");
    assert_eq!(t.game.players[0].melds.len(), 1, "还没杠");
    assert_eq!(t.game.players[0].hand[27], 4, "四张东还在手里");

    // 选杠模式下：能杠的那张点得下去，别的牌点了只取消、不出牌
    assert!(matches!(
        crate::input::click_outcome(&t, Some(0), true, Tile::new(4)),
        crate::input::ClickOutcome::Kong(x) if x.id() == 4
    ));
    assert!(matches!(
        crate::input::click_outcome(&t, Some(0), true, Tile::new(0)),
        crate::input::ClickOutcome::KongRefused(_)
    ));

    // 再点一下「杠」= 取消
    crate::ui::resolve(&mut t, crate::ui::ButtonAction::Kong).expect("取消");
    assert!(!t.kong_mode, "该退出选杠模式");

    // 重新进模式，然后点五万那一张 → 杠的应该是**补杠**，不是东风
    crate::ui::resolve(&mut t, crate::ui::ButtonAction::Kong).expect("进模式");
    let action = crate::input::player_kong(&mut t.game, Tile::new(4)).expect("杠五万");
    assert!(
        matches!(action, majiang_core::engine::Action::Kong { tile: Some(x), .. } if x.id() == 4),
        "杠的该是五万：{action:?}"
    );
    assert!(
        t.game.players[0]
            .melds
            .iter()
            .any(|m| m.tile.id() == 4 && m.kind == MeldKind::Added),
        "五万该变成补杠：{:?}",
        t.game.players[0].melds
    );
    assert_eq!(t.game.players[0].hand[27], 4, "东风四张一张没动");
}

/// 只有一组能杠时不进模式：点了就杠，别多摁一下。
#[test]
fn 只有一组能杠时点了就杠() {
    let seats = seats();
    let mut game = Game::new(Rules::shanxi(), 7, seats, 0);
    game.start();
    for p in &mut game.players {
        p.hand = [0u8; 34];
        p.melds.clear();
        p.discards.clear();
        p.declared = false;
    }
    game.players[0].hand[27] = 4; // 四张东
    game.players[0].hand[0] = 1;
    game.players[0].hand[1] = 1;
    game.players[0].hand[2] = 1;
    game.players[0].hand[9] = 1;
    game.players[0].hand[10] = 1;
    game.players[0].hand[11] = 1;
    game.players[0].hand[18] = 1;
    game.players[0].hand[19] = 1;
    game.phase = Phase::Turn;
    game.pending = Some(Pending::Turn {
        seat: 0,
        drawn: None,
        after_pong: false,
        after_kong: false,
        options: game.turn_options(0),
    });
    let mut t = Table::new(game, false, false);
    assert_eq!(t.game.turn_options(0).kong.len(), 1);
    crate::ui::resolve(&mut t, crate::ui::ButtonAction::Kong).expect("直接杠");
    assert!(!t.kong_mode, "一组就不进模式了");
    assert_eq!(t.game.players[0].hand[27], 0, "四张东该杠掉了");
    assert!(
        t.game.players[0].melds.iter().any(|m| m.kind.is_kong()),
        "该有杠：{:?}",
        t.game.players[0].melds
    );
}
