//! 牌局：一张桌子、怎么开局、一局打完怎么走。
//!
//! 这里只放"跟牌局本身有关"的东西：`Table`（引擎 + 交互状态）、建局、
//! 发牌计划、换局/重开一将、结算文案。表现层的三块拆出去了：
//!
//! - [`crate::audio`]：声音与声音时钟
//! - [`crate::motion`]：桌上的动作（入场/滑位/落地/庆祝）
//! - [`crate::input`]：鼠标键盘
//! - [`crate::driver`]：AI 节奏与"想多久"
//! - [`crate::plate`]：桌边名牌
//!
//! 玩家能自摸就自摸、能报听就报听；能碰能胡时走底部按钮。

use bevy::prelude::*;

use majiang_core::engine::{Action, Game, Pending, Phase, RoundResult, SeatSpec};
use majiang_core::rules::Rules;
use majiang_core::tile::Tile;

use crate::audio::{AudioClock, DelayedSfx, SoundBank, VoiceBank};
use crate::deal::DealPlan;
use crate::driver::SettingsFile;
use crate::motion::anim_scale;
use crate::rounds::Series;
use crate::scene::{self, TileAssets};
use crate::tuning::tuning;

/// 规则预设：`MJ3D_RULE=shanxi|taiyuan|yuci|changzhi`，默认山西。
///
/// 四套预设的差异（报听、缺门、七对、十三幺、立四锁牌）引擎里全都实现了，
/// 之前只是开局写死成山西 —— 这一步把它接出来。
/// 洗牌种子。
///
/// 引擎本身是确定的：同一个 seed 洗出同一副牌墙（corpus 重放靠这个）。但**开局**
/// 不该确定 —— 以前这里写死 1000，每次启动都是同一副牌。
/// 默认取系统时间，`MJ3D_SEED=12345` 可以固定下来复现某一副牌。
fn shuffle_seed(round_no: u32) -> u32 {
    let base = tuning().seed.unwrap_or_else(|| {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default();
        // 纳秒低位变得最快；混上秒，连续启动也不会撞
        (now.as_secs() as u32).rotate_left(13) ^ now.subsec_nanos()
    });
    // 同一进程里换局也要换牌墙
    base.wrapping_add(round_no)
}

fn rules_from_env() -> Rules {
    let key = &tuning().rule;
    let rules = Rules::preset(key).unwrap_or_else(|| {
        warn!("未知规则 {key}，用山西");
        Rules::shanxi()
    });
    // 圈风刻是本机规矩，不在 JS 预设里（`fan` 只放旧引擎有的那些番值）。
    // 这桌玩圈风：`MJ3D_CIRCLE_WIND=0` 可以关掉对照，别的数字就是改番值。
    rules.with_circle_wind(tuning().circle_wind)
}

/// AI 想多久（秒），来自 `Tuning`。
fn ai_delay_secs() -> f32 {
    tuning().ai_delay_secs()
}

/// 四家的名字（座位 0 是玩家）。界面文案、日志、结算都从这里取。
pub const SEAT_NAMES: [&str; 4] = ["你", "老炮", "苏苏", "老陈"];

/// 这一桌的四家：玩家是座位 0，其余三个是 AI。
///
/// 座位表只在这一个函数里拼 —— 以前有 9 处手写，改个名字要改 9 遍。
pub fn seats() -> Vec<SeatSpec> {
    SEAT_NAMES.iter().map(|name| SeatSpec::new(*name)).collect()
}

/// 整个牌局 + 交互状态。
#[derive(Resource)]
pub struct Table {
    pub game: Game,
    /// 鼠标悬停的牌（实体）
    pub hover: Option<Entity>,
    /// 报听模式：先按「报听」，下一次点牌就是用这张报听，而不是直接打出
    pub declare_mode: bool,
    /// 跨局的状态：第几局、本圈坐了几个庄位、一将打完没有、累计分
    pub series: Series,
    /// 引擎状态变了，需要重建桌上的牌
    pub dirty: bool,
    /// AI 这一次决策的计时器（时长按动作分档算，见 `pacing`）
    pub ai_timer: Timer,
    /// 这次决策对应的局面：`(座位, 类型, 日志长度)`。变了就是新的一手
    pub pace_key: Option<(usize, &'static str, usize)>,
    /// 这一手已经算好的动作（先算、再等、最后才落下去）
    pub pace_action: Option<Action>,
    /// 决策序号，用来给"手速抖动"当种子（确定性）
    pub pace_seq: u32,
    /// AI 出牌的基准思考时长（毫秒）。启动时取 `MJ3D_AI_DELAY_MS` 或存档，
    /// 游戏里按 `[` `]` 调，调完写回 `~/.config/majiang-3d/settings.conf`
    pub ai_base_ms: f32,
    /// 屏幕上短暂提示一行字（调设置时用），`(文字, 剩余秒数)`
    pub toast: Option<(String, f32)>,
    pub autoplay: bool,
    pub result_logged: bool,
    /// 刚开局/换局，欠一声洗牌
    pub shuffle_pending: bool,
    /// 开局发牌动画的计划。重建场景时演一次，演完取走。
    pub deal: Option<DealPlan>,
    /// 发牌动画还没演完（这段时间不接受点击，AI 也不出牌 ——
    /// 牌还在半空中就轮到人出牌，看着就像在打飞牌）
    pub deal_busy: Option<Timer>,
    /// 加载界面还扣着：谁都不许动。3D 那一两秒黑屏期间，牌局已经建好了，
    /// 这时候让 AI 出牌会把发牌动画的牌局搅乱（等发牌时牌已经打出去了）
    pub hold: bool,
}

impl Table {
    /// 造一张桌子。加载界面还扣着时 `hold = true`（AI 和点击都不许动）。
    ///
    /// 构造只留这一个入口：测试、开局、换局都走它，加字段不用满仓库找字面量（踩过）。
    pub fn new(game: Game, autoplay: bool, hold: bool) -> Self {
        Table {
            game,
            hover: None,
            declare_mode: false,
            series: Series::default(),
            dirty: true,
            ai_timer: Timer::from_seconds(0.0, TimerMode::Once),
            pace_key: None,
            pace_action: None,
            pace_seq: 0,
            ai_base_ms: ai_delay_secs() * 1000.0,
            toast: None,
            autoplay,
            result_logged: false,
            shuffle_pending: false,
            deal: None,
            deal_busy: None,
            hold,
        }
    }

    /// 现在不能接受输入（发牌动画中，或加载界面还扣着）。
    pub fn dealing(&self) -> bool {
        self.hold || self.deal_busy.is_some()
    }

    /// 加载界面撤了，可以开始打了。
    pub fn release(&mut self) {
        self.hold = false;
    }
}

/// 开局：建牌局、挂音效、发牌。
///
/// 由加载界面（`boot::boot_gate`）在素材落地之后调用 —— 不放在 `Startup`，
/// 是因为开局的那一秒就要用牌面和字体，异步素材还没到。
pub fn start_game(
    commands: &mut Commands,
    _assets: &TileAssets,
    _asset_server: &AssetServer,
    bank: SoundBank,
    voice: Option<VoiceBank>,
) -> DealPlan {
    commands.insert_resource(bank);
    if let Some(voice) = voice {
        commands.insert_resource(voice);
    }

    let seats = seats();
    let rules = rules_from_env();
    let seed = shuffle_seed(0);
    info!("开局 · 洗牌种子 {seed}（MJ3D_SEED={seed} 可复现这一副牌）");
    // 第一局的庄家。`MJ3D_DEALER=2` 可以直接坐对面开牌（验收牌墙从庄家那段起）
    let dealer = tuning().dealer;
    let mut game = Game::new(rules, seed, seats, dealer);
    // 一将从东圈开始；`MJ3D_CIRCLE=1` 可以直接从南圈开打（验收圈风刻/圈的字）
    game.circle = tuning().circle;
    // 发牌计划要在 start() 之前算 —— 发完牌牌墙就短了
    let deal = DealPlan::for_game(&game);
    game.start();
    if tuning().kong_at_start {
        kong_at_start(&mut game);
    }
    // 只为了验收：开局就把指定的人标成报听（`MJ3D_DECLARE=all` 能直接复现四个人都听牌）
    let declare_demo = tuning().declare_at_start;
    for (seat, player) in game.players.iter_mut().enumerate() {
        player.declared = declare_demo.covers(seat);
    }

    // 发牌动画不在这儿挂：开局那一秒 3D 还可能画不出来（黑屏），
    // 由加载界面（boot）等到画面真的出来之后再 begin_deal
    let mut table = Table::new(game, tuning().autoplay, true);
    // 玩家在游戏里调过的节奏优先于环境变量（环境变量只是默认值）
    if let Some(ms) = crate::settings::load().ai_delay_ms {
        table.ai_base_ms = ms.clamp(0.0, 3000.0);
    }
    table.shuffle_pending = true;
    commands.insert_resource(table);
    commands.init_resource::<DelayedSfx>();
    commands.init_resource::<AudioClock>();
    commands.insert_resource(SettingsFile(crate::settings::path()));
    deal
}

/// 开局发牌动画要不要演。`MJ3D_NO_DEAL=1` 关掉：开局立刻就能打（调别的东西时省时间）。
fn deal_animation_on() -> bool {
    !tuning().no_deal
}

/// 发牌动画该占多久：最后一张飞完，再留一手（玩家手牌那半段是升上来的）。
fn deal_busy_timer(plan: &DealPlan) -> Timer {
    Timer::from_seconds((plan.total() + 0.24) * anim_scale(), TimerMode::Once)
}

/// 把发牌动画挂上去（`MJ3D_NO_DEAL` 时不演）。
pub fn begin_deal(table: &mut Table, plan: DealPlan) {
    if !deal_animation_on() {
        return;
    }
    table.deal_busy = Some(deal_busy_timer(&plan));
    table.deal = Some(plan);
    table.dirty = true;
}

/// `MJ3D_KONG_AT_START`：开局先替玩家暗杠一次。
///
/// 杠要摸到四张同样的牌才可能有，自播时几乎碰不上（实测 2000 局零次），
/// 可"杠后从牌尾补一张"这条路上摆过一张悬空的牌 —— 得能随手复现。
fn kong_at_start(game: &mut Game) {
    let mut hand = [0u8; 34];
    hand[0] = 4;
    for tile in hand.iter_mut().skip(1).take(10) {
        *tile = 1;
    }
    game.players[0].hand = hand;
    game.phase = Phase::Turn;
    game.turn = 0;
    game.pending = Some(Pending::Turn {
        seat: 0,
        drawn: None,
        after_pong: false,
        after_kong: false,
        options: game.turn_options(0),
    });
    let _ = game.act(
        0,
        Action::Kong {
            tile: Some(Tile::new(0)),
            kind: Some(majiang_core::engine::KongKind::Concealed),
        },
    );
}

/// 发牌动画演完之前，不接受点击、AI 也不出牌。
pub fn tick_deal(time: Res<Time>, mut table: ResMut<Table>) {
    let Some(timer) = table.deal_busy.as_mut() else {
        return;
    };
    timer.tick(time.delta());
    if timer.is_finished() {
        table.deal_busy = None;
    }
}

/// 牌局结束后打一行结果，方便命令行验收。
pub fn log_result(mut table: ResMut<Table>) {
    if table.result_logged || table.game.phase != Phase::Ended {
        return;
    }
    table.result_logged = true;
    if let Some(RoundResult::Win(w)) = &table.game.result {
        info!(
            "{}（庄家 {}）胡牌：座位 {} {}（底分 {}，{} 番种）",
            round_label(table.game.circle, table.series.round_no),
            SEAT_NAMES[table.game.dealer],
            w.seat,
            if w.self_draw { "自摸" } else { "点炮" },
            w.base,
            w.fan.len()
        );
    } else if matches!(table.game.result, Some(RoundResult::Draw)) {
        info!(
            "{} 荒庄",
            round_label(table.game.circle, table.series.round_no)
        );
    }
}

/// 开下一局：走庄、记分、进圈都交给 `rounds::Series`，这里只负责建牌局。
pub fn next_round(table: &mut Table) {
    if table.series.match_over {
        return;
    }
    let scores: [i32; 4] = std::array::from_fn(|i| table.game.players[i].score);
    let next = table.series.finish_round(
        table.game.result.as_ref(),
        table.game.dealer,
        table.game.circle,
        |i| scores[i],
    );
    let Some(next) = next else {
        // 北圈也坐完了：一将结束，累计分这时候才算齐
        let total = table.series.totals(|_| 0);
        info!("一将打完（四圈）· {}", score_line("总分", |i| total[i]));
        return;
    };
    start_round(table, next.dealer, next.circle);
}

/// 一将打完以后重开：分数清零、从东圈、东家重来。
pub fn new_match(table: &mut Table) {
    table.series.reset();
    start_round(table, 0, 0);
}

/// 造一局新牌并开始发牌。庄家/圈由调用方决定（换局、重开一将都走这里）。
fn start_round(table: &mut Table, dealer: usize, circle: usize) {
    let seats = seats();
    let rules = table.game.rules.clone();
    let seed = shuffle_seed(table.series.round_no);
    info!(
        "{} · 庄家 {} · 洗牌种子 {seed}（MJ3D_SEED 可复现）",
        round_label(circle, table.series.round_no),
        SEAT_NAMES[dealer]
    );
    let mut game = Game::new(rules, seed, seats, dealer);
    game.circle = circle;
    let deal = DealPlan::for_game(&game);
    game.start();
    for (i, p) in game.players.iter_mut().enumerate() {
        p.score = table.series.carry[i];
    }

    table.game = game;
    table.declare_mode = false;
    table.hover = None;
    table.dirty = true;
    table.result_logged = false;
    table.shuffle_pending = true;
    begin_deal(table, deal);
    table.ai_timer.reset();
}

/// "东圈 · 第 3 局"：圈和局是一将里最先要看的两件事。
///
/// HUD、结算、日志都从这里取 —— 以前三处各拼一份，改一处就漏两处。
pub fn round_label(circle: usize, round_no: u32) -> String {
    format!("{} · 第 {} 局", scene::circle_name(circle), round_no + 1)
}

/// 一行分数：`"本局 你 12 / 老炮 -3 / 苏苏 5 / 老陈 0"`。
///
/// `score(i)` 给出第 i 家的数字。HUD 的"本局/累计"和结算的"分数/总分"共用一份格式，
/// 座位名只从 `SEAT_NAMES` 来（以前结算里是四个写死的名字）。
pub fn score_line(label: &str, score: impl Fn(usize) -> i32) -> String {
    let mut s = format!("{label} ");
    for (i, name) in SEAT_NAMES.iter().enumerate() {
        if i > 0 {
            s.push_str(" / ");
        }
        s.push_str(&format!("{name} {}", score(i)));
    }
    s
}

/// 结算面板要显示的内容：一行大字 + 下面几行小字。
///
/// 以前返回 `Vec<String>`，UI 靠 `i == 0` 猜哪行该用大字号；换成结构体以后
/// 排版由语义决定，多一行少一行都不会把字号带错。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Settlement {
    /// 大字：圈 · 第几局 · 胡法/荒庄 · 底分
    pub headline: String,
    /// 小字：番种、本局分数、（一将打完时）总分
    pub details: Vec<String>,
}

impl Settlement {
    /// 没有内容（开局、发牌中）—— 面板不该出现。
    pub fn is_empty(&self) -> bool {
        self.headline.is_empty()
    }
}

/// 这一局结束该显示什么。纯函数，方便测。
pub fn settlement(table: &Table) -> Settlement {
    let label = round_label(table.game.circle, table.series.round_no);
    let scores = score_line("分数", |i| table.game.players[i].score);
    let mut s = match &table.game.result {
        Some(RoundResult::Win(w)) => {
            let mut details = Vec::new();
            let fans: Vec<&str> = w.fan.iter().map(|f| f.name).collect();
            if !fans.is_empty() {
                details.push(fans.join("、"));
            }
            details.push(scores);
            Settlement {
                headline: format!(
                    "{label} · {}{}，底分 {}",
                    SEAT_NAMES[w.seat],
                    if w.self_draw { "自摸" } else { "胡牌" },
                    w.base
                ),
                details,
            }
        }
        Some(RoundResult::Draw) => Settlement {
            headline: format!("{label} · 荒庄（连庄）"),
            details: vec![scores],
        },
        _ => Settlement::default(),
    };
    if table.series.match_over && !s.is_empty() {
        s.details.push("一将打完（东 南 西 北四圈）".into());
        s.details.push(score_line("总分", |i| {
            table.series.carry[i] + table.game.players[i].score
        }));
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::*;
    use crate::driver::*;
    use crate::input::*;
    use crate::motion::*;
    use crate::plate::*;
    use crate::scene::{TILE_H, TILE_T, TILE_W, TileView};
    use majiang_ai::{Difficulty, Persona, choose_claim, choose_turn_action};
    use majiang_core::engine::TurnOptions;
    use majiang_core::engine::{Event, EventKind};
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

    /// 静止的牌一帧都不该被写：136 个 Transform 每帧全标成"改过"，
    /// Bevy 的变更检测就白费了（B3 的初衷）。动了才写，而且只写那一次。
    #[test]
    fn 牌没动就不写_transform() {
        use bevy::ecs::system::{IntoSystem, RunSystemOnce, System};

        let mut world = World::new();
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

    /// 结算面板写清楚哪一圈第几局；一将打完再给总分。
    #[test]
    fn 结算写清圈和局() {
        let mut t = my_turn(Vec::new());
        t.game.circle = 1;
        t.series.round_no = 2;
        t.game.phase = Phase::Ended;
        t.game.result = Some(RoundResult::Draw);
        let panel = settlement(&t);
        assert!(
            panel.headline.starts_with("南圈 · 第 3 局"),
            "圈和局要写在标题里：{panel:?}"
        );
        assert!(panel.headline.contains("荒庄"), "{panel:?}");
        assert!(
            !panel.details.iter().any(|l| l.contains("一将打完")),
            "{panel:?}"
        );

        t.series.carry = [10, 20, 30, 40];
        t.series.match_over = true;
        let panel = settlement(&t);
        assert!(
            panel.details.iter().any(|l| l.contains("一将打完")),
            "{panel:?}"
        );
        assert!(
            panel.details.last().unwrap().starts_with("总分 你 10"),
            "{panel:?}"
        );
    }

    /// 座位名只有一个来源：结算里不该出现写死的名字。
    #[test]
    fn 结算分数行用的是座位表() {
        let mut t = my_turn(Vec::new());
        t.game.phase = Phase::Ended;
        t.game.result = Some(RoundResult::Draw);
        t.game.players[0].score = 7;
        let panel = settlement(&t);
        let line = panel
            .details
            .iter()
            .find(|l| l.starts_with("分数"))
            .unwrap();
        for name in SEAT_NAMES {
            assert!(line.contains(name), "分数行要带上每个座位名：{line}");
        }
        assert!(line.contains("你 7"), "{line}");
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
        let at = |i: usize| scene::wall_slot(i, 0).expect("取不到").translation;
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
        let start = |dealer: usize| scene::wall_slot(0, dealer).expect("取不到").translation;
        // 座位 0 面的近侧、座位 1 右手、座位 2 对面、座位 3 左手
        assert!(start(0).z > 0.2, "庄家 0：从自己面前起");
        assert!(start(1).x > 0.2, "庄家 1：从右手那段起");
        assert!(start(2).z < -0.2, "庄家 2：从对面那段起");
        assert!(start(3).x < -0.2, "庄家 3：从左手那段起");
        // 方向还是同一个顺时针圈：近 → 左 → 对 → 右 → 近
        // 所以庄家 1（右手那段）的下一段是近侧，庄家 2（对面）的下一段是右手那段
        let next = |dealer: usize| {
            scene::wall_slot(scene::WALL_SIDE_TILES, dealer)
                .expect("取不到")
                .translation
        };
        assert!(next(1).z > 0.2, "庄家 1 之后是近侧");
        assert!(next(2).x > 0.2, "庄家 2 之后是右手那段");
        assert!(next(3).z < -0.2, "庄家 3 之后是对面");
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

    /// 摊牌是"立着的牌绕底边倒下、牌面翻上来"，不是复制一份平牌。
    #[test]
    fn 摊牌是倒下翻面() {
        let base = Vec3::new(0.1, TILE_H / 2.0, 0.42);
        let seat_rot = scene::seat_facing(0) * Quat::from_rotation_x(-8f32.to_radians());
        // k=0：还是原来立着的样子
        let (p0, r0) = fall_pose(base, seat_rot, 0.0);
        assert!((p0 - base).length() < 1e-6);
        assert!(r0.angle_between(seat_rot) < 1e-6);
        // k=1：躺平，牌面朝上（本地 +Z 变成世界 +Y），中心抬到半张牌厚
        let (p1, r1) = fall_pose(base, seat_rot, 1.0);
        let face = r1 * Vec3::Z;
        assert!(face.y > 0.95, "倒下之后牌面要朝上，实际 {face:?}");
        // 立着时本来就后仰 8°，底棱比桌面略低 1.5 mm，躺平后中心也就差这么点
        assert!(
            (p1.y - TILE_T / 2.0).abs() < 2e-3,
            "躺平后中心离桌 {:.4}",
            p1.y
        );
        // 躺平后整张牌都不该陷进桌子：按牌的最大半径算最低点
        // 牌的本地轴：宽 X、高 Y、厚 Z
        let half = Vec3::new(TILE_W / 2.0, TILE_H / 2.0, TILE_T / 2.0);
        for sx in [-1.0f32, 1.0] {
            for sy in [-1.0f32, 1.0] {
                for sz in [-1.0f32, 1.0] {
                    let corner = p1 + r1 * (half * Vec3::new(sx, sy, sz));
                    assert!(corner.y > -0.003, "倒下后有角陷进桌子：{:.4}", corner.y);
                }
            }
        }
        // 整个倒下过程中，牌的任何一角都不该陷进桌子（绕贴桌那条棱转，天然满足）
        for i in 0..=6 {
            let (p, r) = fall_pose(base, seat_rot, i as f32 / 6.0);
            for sx in [-1.0f32, 1.0] {
                for sy in [-1.0f32, 1.0] {
                    for sz in [-1.0f32, 1.0] {
                        let corner = p + r * (half * Vec3::new(sx, sy, sz));
                        assert!(corner.y > -0.003, "k={i} 时有角陷进桌子：{:.4}", corner.y);
                    }
                }
            }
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
            let seat = pending.seat();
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
                    Pending::Turn { .. } => {
                        choose_turn_action(&game, seat, persona, Difficulty::Normal)
                    }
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
        assert!((voice_volume() - 1.0).abs() < 1e-6);
        assert!((sfx_volume() - 1.0).abs() < 1e-6);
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
        world.insert_resource(Time::<()>::default());
        let mut keys = ButtonInput::<KeyCode>::default();
        keys.press(KeyCode::BracketRight);
        world.insert_resource(keys);
        let tmp = std::env::temp_dir().join("majiang-3d-test-settings.conf");
        world.insert_resource(SettingsFile(Some(tmp.clone())));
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
        world.insert_resource(Time::<()>::default());
        world.insert_resource(AudioClock::default());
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
        world.insert_resource(Time::<()>::default());
        world.insert_resource(AudioClock::default());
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

    /// 声音也有时长：念牌念 0.5 s，下一家就不能在 0.2 s 时动手。
    #[test]
    fn 等声音念完才动手() {
        use bevy::ecs::system::RunSystemOnce;

        let seats = seats();
        let mut game = Game::new(Rules::shanxi(), 7, seats, 0);
        game.start();
        let drawn = game.players[0].last_drawn.expect("庄家起手多一张");
        let mut table = Table::new(game, false, false);
        table.ai_base_ms = 100.0; // 手很快，好看出"等声音"那一段
        let mut world = World::new();
        world.insert_resource(Time::<()>::default());
        world.insert_resource(table);
        let mut clock = AudioClock::default();
        clock.add(0.0, 0.5); // 有人正在念牌，念到 0.5 s
        world.insert_resource(clock);

        {
            let mut t = world.resource_mut::<Table>();
            player_discard(&mut t.game, drawn).expect("打出去");
            t.dirty = true;
        }
        world.run_system_once(ai_driver).unwrap();
        let wait = world.resource::<Table>().ai_timer.duration().as_secs_f32();
        assert!(wait >= 0.5, "念牌要 0.5 s，AI 却只打算等 {wait:.2} s");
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
        assert!(crate::ui::buttons_for(&t).is_empty());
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
}
