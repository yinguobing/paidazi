//! 流程级测试：**门禁**在真实系统里跟不跟得上。
//!
//! 这些用例跑的是真系统（`flow::update_gate` + `play::tick_deal` +
//! `motion::begin_round_change` / `finish_round_change`），不是纯函数。
//! 原因很实在：2026-11-20 连着两个 bug（「继续」和「听」同时亮、收桌那半秒
//! 按钮提前出来）都发生在"阶段和门禁"这条缝上，纯函数测不到。

use bevy::ecs::system::RunSystemOnce;
use bevy::prelude::*;

use majiang_app::flow::{self, BoardGate, Flow, Stage};
use majiang_app::play::{Table, next_round, seats};
use majiang_core::engine::{Game, Phase, RoundResult};
use majiang_core::rules::Rules;

/// 一张"已经打完"的桌子：结算态、荒庄（不依赖谁胡了）。
fn ended_table() -> Table {
    let mut game = Game::new(Rules::shanxi(), 11, seats(), 0);
    game.start();
    game.phase = Phase::Ended;
    game.result = Some(RoundResult::Draw);
    Table::new(game, false, false)
}

/// 桌面世界：门禁 + 换局收桌需要的全部资源，外加一张"旧牌"。
fn world() -> World {
    let mut world = World::new();
    world.insert_resource(Time::<()>::default());
    world.insert_resource(BoardGate::open());
    world.insert_resource(State::<majiang_app::AppState>::new(
        majiang_app::AppState::Play,
    ));
    world.insert_resource(majiang_app::menu::MenuLeave::default());
    world.insert_resource(Flow::default());
    world.insert_resource(majiang_app::settle::SettleView::default());
    world.insert_resource(ended_table());
    // 桌上得有一张牌，`begin_round_change` 才会演收桌
    world.spawn((
        majiang_app::scene::TileView {
            tile: majiang_core::tile::Tile::new(0),
            face_up: true,
            seat: Some(0),
            base: Vec3::ZERO,
            base_rot: Quat::IDENTITY,
        },
        Transform::default(),
    ));
    world
}

/// 跑一帧（按真实顺序：门禁 → 发牌计时 → 收桌开始/结束）。
fn step(world: &mut World, dt: f32) {
    world
        .resource_mut::<Time<()>>()
        .advance_by(std::time::Duration::from_secs_f32(dt));
    // 真顺序：时间轴推一帧 → 早一次门禁（给输入/按钮用）→ 收桌开始/结束 →
    // 重建（同步场景）→ 再算一次门禁。这里只跑到"收桌结束"，重建由 `sync_scene`
    // 在做，测试里用"发牌那一段已经起来"来代替。
    world.run_system_once(flow::advance).unwrap();
    world.run_system_once(flow::update_gate).unwrap();
    world.run_system_once(majiang_app::motion::begin_round_change).unwrap();
    world.run_system_once(majiang_app::motion::finish_round_change).unwrap();
    // 收桌演完、`finish` 已经把发牌那一段接上；真 app 里紧接着 `sync_scene`
    // 会把发牌计划取走（这里手动取走，模拟那一步）。
    if world.resource::<Flow>().stage() == Stage::Dealing
        && world.resource::<Table>().deal.is_some()
    {
        world.resource_mut::<Table>().deal = None;
    }
    world.run_system_once(flow::update_gate).unwrap();
}

/// **核心回归**：点「继续」到发完牌之前，一颗动作按钮都不许出来。
///
/// 用户 2026-11-20 的截图就是这条没守住：收桌那一秒桌面还在演旧的一局，
/// 按钮表已经算出新一局的「听」了。现在门禁从"收桌中 / 发牌中"直接给 false。
#[test]
fn 换局整段不许出动作按钮() {
    let mut world = world();
    // 先跑一帧：换局收桌要"见过上一代"，第一帧只记账（和真实游戏一样，
    // 结算画面已经摆了几秒，`RoundChange` 早记住了这一代）
    step(&mut world, 0.01);
    next_round(&mut world.resource_mut::<Table>());

    let mut saw_collecting = false;
    let mut saw_dealing = false;
    let mut actions_at = None;
    for i in 0..140 {
        step(&mut world, 0.05);
        let gate = *world.resource::<BoardGate>();
        let table = world.resource::<Table>();
        match gate.stage {
            Stage::Collecting => saw_collecting = true,
            Stage::Dealing => saw_dealing = true,
            _ => {}
        }
        // 关键断言：发牌没结束之前，动作按钮必须是空的
        if gate.stage == Stage::Dealing {
            assert!(
                majiang_app::ui::buttons_for(table, &gate).is_empty(),
                "发牌还没演完就出按钮了（第 {i} 帧，stage={:?}）",
                gate.stage
            );
        }
        if gate.actions && actions_at.is_none() {
            actions_at = Some(i as f32 * 0.05);
        }
    }
    assert!(saw_collecting, "换局应当先演收桌（Collecting）");
    assert!(saw_dealing, "收完桌该进发牌（Dealing）");
    let at = actions_at.expect("发完牌以后该恢复动作");
    assert!(
        at > 3.0,
        "动作恢复得太早：{at:.2}s（收桌 0.75 + 墙 + 发牌，怎么也得 3 s 以上）"
    );
    let gate = *world.resource::<BoardGate>();
    assert_eq!(gate.stage, Stage::Idle, "演完该回到 Idle");
    assert!(gate.interactive());
}

/// 收桌那 0.75 s 里**不许重建**，但牌得还看得见（正在往下沉）。
#[test]
fn 收桌时门禁挡住重建但不收牌() {
    let mut world = world();
    step(&mut world, 0.01);
    next_round(&mut world.resource_mut::<Table>());

    let mut checked = 0;
    for _ in 0..60 {
        step(&mut world, 0.05);
        let busy = world.resource::<Flow>().stage() == Stage::Collecting;
        let gate = *world.resource::<BoardGate>();
        if busy {
            checked += 1;
            assert!(!gate.rebuild, "收桌时重建 = 旧牌瞬间消失");
            assert!(gate.pieces, "收桌时牌要留在桌上（正在沉）");
            assert!(!gate.input && !gate.actions);
        }
    }
    assert!(checked > 5, "居然没抓到收桌那几帧（{checked}）");
}

/// 新开一局的菜单离场：牌先收起来、谁都不许动；入席以后牌再回来。
#[test]
fn 新开局的离场收牌入席再摆() {
    let mut world = world();
    world.insert_resource(majiang_app::session::FreshGame(true));
    world.insert_resource(State::<majiang_app::AppState>::new(
        majiang_app::AppState::Menu,
    ));
    world
        .resource_mut::<majiang_app::menu::MenuLeave>()
        .active = true;
    step(&mut world, 0.05);
    let gate = *world.resource::<BoardGate>();
    assert_eq!(gate.stage, Stage::Leaving);
    assert!(!gate.pieces, "要换局了，离场那 0.9 s 先收干净");
    assert!(!gate.interactive());

    // 镜头到位：状态切 Play、离场结束。
    // `session::enter_play` 在这一刻把新局装进桌面、并把 `FreshGame` 清掉 —— 测试里
    // 手工补这两步（不然门禁会一直以为"还没装"，桌面永远是空的）。
    *world.resource_mut::<State<majiang_app::AppState>>() =
        State::new(majiang_app::AppState::Play);
    world.resource_mut::<majiang_app::session::FreshGame>().0 = false;
    world
        .resource_mut::<majiang_app::menu::MenuLeave>()
        .active = false;
    step(&mut world, 0.05);
    let gate = *world.resource::<BoardGate>();
    assert!(gate.pieces, "入席以后牌要摆回来");
}

/// **接着打**的菜单离场（Esc 回菜单 → 继续）：桌上一张牌都不许动。
///
/// 用户 2026-11-20："ESC 回菜单，再点继续，桌面上的牌瞬间消失，镜头对准桌面
/// 停止移动后，牌瞬间出现。" 门禁以前无条件收桌，说的就是这一路。
#[test]
fn 接着打的离场桌上留着牌() {
    let mut world = world();
    world.insert_resource(State::<majiang_app::AppState>::new(
        majiang_app::AppState::Menu,
    ));
    world
        .resource_mut::<majiang_app::menu::MenuLeave>()
        .active = true;
    step(&mut world, 0.05);
    let gate = *world.resource::<BoardGate>();
    assert_eq!(gate.stage, Stage::Leaving);
    assert!(gate.pieces, "接着打的那一路，镜头推过去时桌上得一直有牌");
    assert!(!gate.interactive(), "镜头在动，手不能动");
}

/// 一局结束：能动（点赢家那侧换视图、点「继续」），但按钮只有「下一局」。
#[test]
fn 结算时只给下一局() {
    let mut world = world();
    // 把桌面自己造的那张"旧牌"收掉，只留结算态
    let tile = world
        .query_filtered::<Entity, With<majiang_app::scene::TileView>>()
        .single(&world)
        .unwrap();
    world.despawn(tile);
    step(&mut world, 0.05);
    let gate = *world.resource::<BoardGate>();
    let labels: Vec<&str> = majiang_app::ui::buttons_for(world.resource::<Table>(), &gate)
        .iter()
        .map(|b| b.label)
        .collect();
    assert_eq!(gate.stage, Stage::Settling);
    assert!(gate.interactive(), "结算画面要点得动");
    assert_eq!(labels, vec!["下一局"]);
}
