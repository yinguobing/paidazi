//! `talk` 的测试（从 `mod.rs` 拆出来，2026-11-26 检视 P1-11）。

use super::*;

fn table() -> Table {
    use majiang_core::engine::{Game, SeatSpec};
    use majiang_core::rules::Rules;
    let seats: Vec<SeatSpec> = ["你", "老炮", "苏苏", "老陈"]
        .iter()
        .map(|n| SeatSpec::new(*n))
        .collect();
    let mut game = Game::new(Rules::koudian(), 7, seats, 0);
    game.start();
    Table::new(game, false, false)
}

fn pitched(mode: Mode) -> Speech {
    let mut s = Speech::new(&Settings::default());
    s.mode = mode;
    s
}

/// 读档恢复：这一局牌河已经有牌了，就不该再补一句"本局开始"
/// （用户 2026-11-27："恢复中断牌局时，会播放开局 AI 台词"）。
#[test]
fn 恢复的牌局不补开场白() {
    let mut t = table();
    // 新开的一局：还没人打牌
    assert!(!mid_hand(&t));
    // 打到一半：有人打了一张
    t.game.players[0]
        .discards
        .push(majiang_core::tile::Tile::new(0));
    assert!(mid_hand(&t), "牌河有牌 = 已经在打");
}

/// 字幕开着时不再往左上角那块状态牌上打同一句（用户 2026-11-27 报的重复）。
#[test]
fn 字幕开着就不重复打toast() {
    let mut s = pitched(Mode::Live);
    assert!(s.subtitles, "默认开");
    let mut prefs = Settings {
        subtitles: Some(false),
        ..Settings::default()
    };
    s.apply(&prefs);
    assert!(!s.subtitles, "关掉字幕 → 左上角接替");
    prefs.subtitles = None;
    s.apply(&prefs);
    assert!(s.subtitles, "没调过 = 默认开");
}

/// 换局要把队列和记账清干净：上一局排队等播的、刚说过的都不带进新局
/// （2026-11-26 检视 P2-6）。
#[test]
fn 换局清干净队列() {
    let mut s = pitched(Mode::Live);
    s.pending.push_back(Pending {
        id: 1,
        handle: Handle::default(),
        secs: 1.0,
        seat: 2,
        prio: 10,
        text: "上一局的尾巴".into(),
        queued_at: 0.0,
    });
    s.recent.push_back("刚说过的一句".into());
    s.last_line_end = 12.0;
    s.restart();
    assert!(s.pending.is_empty(), "排队的句子不能带进新局");
    assert!(s.recent.is_empty(), "\"刚说过\"的记账也要清");
    assert_eq!(s.last_line_end, 0.0, "留白计时重置");
}

/// 换局之后，上一局的回答必须丢掉（2026-11-26 检视 P0-2）。
#[test]
fn 换局丢掉上局的回答() {
    let mut s = pitched(Mode::Live);
    let stale = Verdict {
        id: 1,
        epoch: s.epoch,
        seat: 2,
        stage: Stage::Settle,
        user_text: "【本局结束】".into(),
        at: 0.0,
        asked_at: 0.0,
        raw: r#"{"say":"上局我手气差"}"#.into(),
        say: Some("上局我手气差".into()),
        why: String::new(),
        chars: 9,
        secs: 0.5,
    };
    assert!(s.accepts(&stale), "同一局：认");
    s.restart();
    assert_eq!(s.epoch, 1, "换局代次 +1");
    assert!(!s.accepts(&stale), "上一局的回答：丢");
}

/// 说话=关：不问判断器，也不播。
#[test]
fn 关了就一句不说() {
    let s = pitched(Mode::Off);
    assert!(s.judge_holdoff(2, 100.0).is_some(), "关着就不该问");
}

/// 没有判断器（没 key）：不问，但也不崩。
#[test]
fn 没有渠道就不问() {
    let s = pitched(Mode::Live);
    assert!(s.judge_holdoff(2, 100.0).is_some());
}

/// 一个在飞的问题：等它回来再问下一件；卡死 8 秒就放行。
#[test]
fn 一次只问一件() {
    let mut s = pitched(Mode::Live);
    s.judges[2] = Some(Judge::stub());
    assert!(s.judge_holdoff(2, 100.0).is_none(), "有渠道、没在忙就该问");
    assert!(s.judge_holdoff(1, 100.0).is_some(), "没开的座位不问");
    s.judging[2] = true;
    s.judge_ask_at[2] = 100.0;
    assert!(s.judge_holdoff(2, 100.5).is_some(), "一次只问一件");
    assert!(s.judge_holdoff(2, 109.0).is_none(), "卡太久要放行");
}

/// 紧凑写法：一个字一张牌，重复几次就几张。
///
/// 2026-11-25 用户："牌河、手牌我们需要一个精简的表达方式，现在一条一条列出
/// 字符冗余。" 原来的十四张牌是「一万 五万 五万 九万 …（14 张）」44 个字，
/// 现在是 24 个，一张不多一张不少。
#[test]
fn 手牌压成数字串() {
    use majiang_core::tile::Tile;
    let ids = [0u8, 4, 4, 8, 10, 11, 13, 15, 18, 19, 24, 26, 29, 29];
    let counts = counts_of(&ids.iter().map(|i| Tile::new(*i)).collect::<Vec<_>>());
    assert_eq!(compact(&counts), "万 1559 · 筒 2357 · 条 1279 · 字 西西");
    // 字牌按 东南西北中发白 各一个字
    let z = counts_of(&[Tile::new(27), Tile::new(31), Tile::new(33)]);
    assert_eq!(compact(&z), "字 东中白");
    // 空花色不写
    let w = counts_of(&[Tile::new(3)]);
    assert_eq!(compact(&w), "万 4");
    assert_eq!(compact(&counts_of(&[])), "（空）");
    assert_eq!(compact_tile(Tile::new(21)), "4条");
    assert_eq!(compact_tile(Tile::new(29)), "西");
}

/// 阶段 1：一局的不变量都在，且**只在这一条里**。
///
/// 2026-11-25 用户："第一阶段：牌局刚刚开始……局数，谁坐庄，各玩家手头积分 ——
/// 这些信息不需要每条 message 都带。"
#[test]
fn 开局带局数庄家积分和上一局() {
    let t = table();
    let s = opening(&t, 1, "无，本将第一局");
    for want in [
        "【开局】",
        "东圈",
        "第 1 局",
        "庄家",
        &format!("牌墙 {} 张", t.game.drawable()),
        // 座位 0 的称呼是玩家自己输入的名字（2026-11-26 起不再叫"玩家"）
        &format!(
            "【座次】你（老炮）往右：苏苏 · 陈老师 · {}",
            crate::player::name()
        ),
        "【积分】",
        "【上一局】无，本将第一局",
        "【起手】",
    ] {
        assert!(s.contains(want), "开局缺 {want}：{s}");
    }
    // 起手牌是 13 张，压成数字串以后不再是"一张一个词"
    let hand = compact(&t.game.players[1].hand);
    assert!(s.contains(&hand), "起手要和自己的手牌一致");
    assert!(!s.contains("一万"), "别把一张牌写成两个字：{s}");
}

/// 阶段 2：只给变化的东西 —— 墙/巡、事件、我的牌、牌河。
///
/// 局数、庄家、积分、副露明细、报听状态都不该再出现：它们要么在【开局】里，
/// 要么"变了才说"。
#[test]
fn 行牌只发变化() {
    let t = table();
    let s = step(&t, 1, "玩家打出一张一筒（明面上头一回见，生张）", "");
    assert!(
        s.starts_with(&format!("【墙 {} · 第 1 巡】", t.game.drawable())),
        "{s}"
    );
    assert!(s.contains("【我】"), "{s}");
    assert!(s.contains("【河】还没人打过"), "{s}");
    for banned in [
        "【这一局】",
        "【桌上】",
        "【态势】",
        "【副露】",
        "【我的牌】",
    ] {
        assert!(!s.contains(banned), "行牌消息里还有 {banned}：{s}");
    }
    // 被跳过的变化要在下一条里补上
    let s = step(&t, 1, "苏苏打出一张一筒", "老炮碰一筒、玩家报听");
    assert!(
        s.contains("苏苏打出一张一筒（另 老炮碰一筒、玩家报听）"),
        "{s}"
    );
}

/// 上次发出去之后多了哪些副露、谁报了听 —— 问不成之前不许记账。
#[test]
fn 补上漏发的副露和报听() {
    let mut t = table();
    let mut s = pitched(Mode::Live);
    t.game.players[1].melds.push(majiang_core::meld::Meld::new(
        MeldKind::Pong,
        Tile::new(1),
        2,
    ));
    t.game.players[3].declared = true;
    let (text, melds, declared) = s.catch_up(&t, 2);
    assert_eq!(text, "老炮碰二万、陈老师报听");
    assert_eq!(melds[1], 1);
    assert!(declared[3]);
    // 记上账以后就不该再说一遍（记账按座位：只对问过的那个座位生效）
    s.seen_melds[2] = melds;
    s.seen_declared[2] = declared;
    assert_eq!(s.catch_up(&t, 2).0, "");
    assert_eq!(
        s.catch_up(&t, 1).0,
        "老炮碰二万、陈老师报听",
        "另一个座位还没被告知过，得再说一次"
    );
}

/// 阶段 3：摊牌 + 结算，四家手牌全开，报听的人听的牌直接写出来。
///
/// 2026-11-25 用户："第三阶段：牌局结束。各家摊牌，手牌透明，积分结算。"
/// 这是提示词里听口禁令解除的那一刻，摊牌上就得有听口可看。
#[test]
fn 结算摊牌四家全开() {
    use majiang_core::engine::{RoundResult, WinResult};
    use majiang_core::tile::Tile;
    let mut t = table();
    // 老炮（座位 1）听五条：123456789万 + 123筒 + 5条
    t.game.players[1].hand = [0u8; 34];
    for id in [0usize, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 22] {
        t.game.players[1].hand[id] += 1;
    }
    t.game.players[1].declared = true;
    t.game.result = Some(RoundResult::Win(WinResult {
        seat: 0,
        self_draw: false,
        from: Some(3),
        tile: Tile::new(29),
        hand: Vec::new(),
        melds: Vec::new(),
        after_kong: false,
        base: 24,
        fan: Vec::new(),
        bao_three: true,
    }));
    let s = settle(&t, 1);
    assert!(
        s.contains(&format!(
            "【本局结束】{} 胡了陈老师的西风 · 平胡 · 24 点 · 一包三",
            crate::player::name()
        )),
        "{s}"
    );
    assert!(s.contains("【摊牌】"), "{s}");
    assert!(s.contains("老炮（你） 万 123456789 · 筒 123 · 条 5"), "{s}");
    assert!(s.contains("——胡"), "胡牌那家要标出来：{s}");
    assert!(s.contains("——听 5条"), "报听那家的听口要直接写：{s}");
    assert!(s.contains("【结算】本局"), "{s}");
    assert!(s.contains("累计"), "{s}");
}

/// 接话的人先挑正在想牌的那家。
#[test]
fn 接话的人先挑正在想牌的() {
    let mut t = table();
    t.game.pending = Some(majiang_core::engine::Pending::Turn {
        seat: 2,
        drawn: Some(Tile::new(0)),
        after_pong: false,
        after_kong: false,
        options: Default::default(),
    });
    assert_eq!(reply_seat(&t), 2);
    t.game.pending = Some(majiang_core::engine::Pending::Turn {
        seat: 3,
        drawn: Some(Tile::new(0)),
        after_pong: false,
        after_kong: false,
        options: Default::default(),
    });
    assert_eq!(reply_seat(&t), 1);
}

/// **底线**：解说说话不许拖慢牌局（`AudioClock` 不被它加时间）。
#[test]
fn 牌局不等解说() {
    use bevy::ecs::system::RunSystemOnce;
    use majiang_talk::cache::Cache;
    use majiang_talk::net::Fake;

    let mut world = World::new();
    world.insert_resource(Time::<()>::default());
    world.insert_resource(State::new(crate::AppState::Play));
    world.insert_resource(table());
    world.insert_resource(Mix::default());
    world.insert_resource(Assets::<AudioSource>::default());
    world.insert_resource(crate::audio::AudioClock::default());
    {
        let mut speech = pitched(Mode::Live);
        speech.scene = world.resource::<Table>().scene;
        speech.talking = vec![2];
        speech.worker = Some(majiang_talk::Talk::spawn(
            std::sync::Arc::new(Fake::ok("要")),
            Cache::new(None),
        ));
        speech.last_line_end = -5.0;
        let t = table();
        let v = Verdict {
            id: 7,
            epoch: speech.epoch,
            seat: 2,
            stage: Stage::Step,
            user_text: String::new(),
            at: 0.0,
            asked_at: 0.0,
            raw: String::new(),
            say: Some("这张我要了".to_string()),
            why: String::new(),
            chars: 5,
            secs: 0.0,
        };
        speech.speak_verdict(&t, &v, 0.0);
        world.insert_resource(speech);
    }
    for _ in 0..200 {
        world.run_system_once(tick).unwrap();
        if world.query::<&TalkVoice>().iter(&world).count() > 0 {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let clock = world.resource::<crate::audio::AudioClock>();
    assert_eq!(clock.until, 0.0, "解说的声音不许进音频时钟");
    assert_eq!(
        world.query::<&TalkVoice>().iter(&world).count(),
        1,
        "该有一句在说"
    );
}
