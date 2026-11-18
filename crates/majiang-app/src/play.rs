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

/// 规则预设：菜单选的优先，命令行/默认值兜底（`MJ3D_RULE`）。
fn rules_from(key: &str) -> Rules {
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
    /// 悬停那张是什么牌（提示要用；实体每帧重取，牌面不用）
    pub hover_tile: Option<Tile>,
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
    /// 这一局的牌谱（种子 + 动作序列）。F2 存一份，出问题能原样复现。
    pub record: crate::replay::Record,
    /// 听牌提示档位（`H` 循环切换；存进 settings.conf）
    pub hint: crate::hint::Hint,
    /// 暂停（`Esc`）：AI 不动、点击不响应，屏幕上压一层说明
    pub paused: bool,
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
            hover_tile: None,
            record: crate::replay::Record::default(),
            hint: crate::hint::Hint::default(),
            paused: false,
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
    asset_server: &AssetServer,
    bank: SoundBank,
    voice: Option<VoiceBank>,
    rule_key: &str,
) -> DealPlan {
    commands.insert_resource(bank);
    // 环境声（虫鸣/风叶/溪流）不卡加载界面：一共 400 KB，撤屏之后才铺，
    // 那时已经解码完了。句柄先在启动时就挂上，`AssetServer` 按路径去重。
    commands.insert_resource(crate::ambience::Ambience::load(asset_server));
    if let Some(voice) = voice {
        commands.insert_resource(voice);
    }

    // `MJ3D_REPLAY=牌谱.json`：直接把这局牌重放出来（验收牌谱 / 复现问题用）
    if let Some(path) = &tuning().replay_path {
        match crate::replay::Record::load(std::path::Path::new(path)) {
            Ok(record) => match record.replay() {
                Ok(game) => {
                    // 指纹对不上说明引擎行为变了（或者牌谱被改过）：不拦，但要喊出来
                    if !record.hash.is_empty() && game.state_hash() != record.hash {
                        warn!(
                            "重放之后指纹不一致：记录 {} / 现在 {}",
                            record.hash,
                            game.state_hash()
                        );
                    }
                    info!(
                        "重放牌谱：{}（{} 手，种子 {}）",
                        path,
                        record.steps.len(),
                        record.seed
                    );
                    let mut table = Table::new(game, tuning().autoplay, false);
                    table.record = record;
                    let prefs = crate::settings::load();
                    table.hint = prefs.hint.unwrap_or(tuning().hint);
                    commands.insert_resource(table);
                    commands.insert_resource(crate::driver::Prefs(prefs));
                    commands.init_resource::<crate::audio::Mix>();
                    commands.init_resource::<DelayedSfx>();
                    commands.init_resource::<AudioClock>();
                    commands.insert_resource(SettingsFile(crate::settings::path()));
                    return DealPlan { steps: Vec::new() };
                }
                Err(err) => warn!("重放失败，退回正常开局：{err}"),
            },
            Err(err) => warn!("读牌谱失败，退回正常开局：{err}"),
        }
    }

    let seats = seats();
    let rules = rules_from(rule_key);
    let seed = shuffle_seed(0);
    info!("开局 · 洗牌种子 {seed}（MJ3D_SEED={seed} 可复现这一副牌）");
    // 启动把这些"会让手感和平时不一样"的开关打出来 —— 排查"怎么这么慢"时第一眼看这里
    let t = tuning();
    info!(
        "生效设置：规则 {} · 动画倍率 {}× · 帧率上限 {} · 摸牌停顿 {:.0}ms · AI 基准 {:.0}ms",
        t.rule,
        t.anim_scale,
        if t.fps_cap == 0 {
            "不限".to_string()
        } else {
            t.fps_cap.to_string()
        },
        t.draw_pause_base() * 1000.0,
        t.ai_delay_secs() * 1000.0
    );
    if (t.anim_scale - 1.0).abs() > f32::EPSILON {
        warn!(
            "动画倍率 {}× 是验收用的（MJ3D_ANIM_SCALE）：正常玩会慢 {} 倍，去掉这个环境变量再跑",
            t.anim_scale, t.anim_scale
        );
    }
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
    // `MJ3D_ROUND=12` 直接从第 13 局开打（验收侧板上的两位数/三位数字）
    table.series.round_no = tuning().round;
    // `MJ3D_DRAW_DEMO=1`：开局就摆成荒庄 —— 真荒庄要把牌墙摸穿，验收时等不起
    if tuning().draw_demo {
        table.game.result = Some(RoundResult::Draw);
        table.game.phase = majiang_core::engine::Phase::Ended;
    }
    table.record = crate::replay::Record::new(seed, dealer, tuning().circle, tuning().rule.clone());
    // 玩家在游戏里调过的设置优先于环境变量（环境变量只是默认值）
    let prefs = crate::settings::load();
    if let Some(ms) = prefs.ai_delay_ms {
        table.ai_base_ms = ms.clamp(0.0, 3000.0);
    }
    // 环境变量是最低一档默认值，玩家存过的优先
    table.hint = prefs.hint.unwrap_or(tuning().hint);
    let mut mix = crate::audio::Mix::default();
    if let Some(v) = prefs.sfx_volume {
        mix.sfx = v.clamp(0.0, 1.5);
    }
    if let Some(v) = prefs.voice_volume {
        mix.voice = v.clamp(0.0, 1.5);
    }
    if let Some(v) = prefs.ambience_volume {
        mix.ambience = v.clamp(0.0, 1.5);
    }
    commands.insert_resource(mix);
    commands.insert_resource(crate::driver::Prefs(prefs));
    table.paused = tuning().start_paused;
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
    // 多留的一手：`total()` 按基准飞行时长（`deal::FLY`）算，而实际每张的时长看距离，
    // 最远的那张会比基准多出 `FLY_MAX - FLY`，手牌层那半还要再等它飞完才升上来。
    let headroom = 0.24 + (crate::deal::FLY_MAX - crate::deal::FLY);
    Timer::from_seconds((plan.total() + headroom) * anim_scale(), TimerMode::Once)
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
/// 执行一个动作，同时记进牌谱。
///
/// 报听那家"只能打刚摸的那张"是引擎把回合交回来之后的白给一步，
/// 重放时会自己补上 —— 这里不记，记了会打两遍。
pub fn apply_action(table: &mut Table, seat: usize, action: Action) -> Result<(), String> {
    let forced = table
        .game
        .pending
        .as_ref()
        .and_then(|p| p.forced())
        .is_some();
    table.game.act(seat, action).map_err(|e| e.0)?;
    if !forced {
        table.record.push(seat, action);
    }
    Ok(())
}

/// `F2`：把这一局的牌谱存到 `~/.local/share/majiang-3d/`。
///
/// 顺手把当前局面指纹写进去：重放对不上，就说明牌局已经跟记录不是一回事了。
pub fn dump_replay(keys: Res<ButtonInput<KeyCode>>, mut table: ResMut<Table>) {
    if !keys.just_pressed(KeyCode::F2) {
        return;
    }
    table.record.hash = table.game.state_hash();
    match crate::replay::save(&table.record) {
        Ok(path) => {
            info!(
                "牌谱已存：{}（{} 手）",
                path.display(),
                table.record.steps.len()
            );
            table.toast = Some((format!("牌谱已存：{}", path.display()), 4.0));
        }
        Err(err) => {
            warn!("牌谱保存失败：{err}");
            table.toast = Some((format!("牌谱保存失败：{err}"), 4.0));
        }
    }
}

pub fn log_result(mut table: ResMut<Table>) {
    if table.result_logged || table.game.phase != Phase::Ended {
        return;
    }
    table.result_logged = true;
    // `MJ3D_RECORD=path`：一局打完自动存一份（自播验收用；平时按 F2）
    if let Some(path) = &tuning().record_path {
        table.record.hash = table.game.state_hash();
        match crate::replay::save_to(&table.record, std::path::Path::new(path)) {
            Ok(()) => info!("牌谱已存：{path}（{} 手）", table.record.steps.len()),
            Err(err) => warn!("牌谱保存失败：{err}"),
        }
    }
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
    // 账目留在日志里：本局的和累计的各一行（`MJ3D_TRACE` 之外也该看得到，
    // 用户问"为什么扣我分"的时候，回答靠的是这两行）
    let (now, total) = scores(&table);
    info!(
        "弃牌张数 {}",
        table
            .game
            .players
            .iter()
            .map(|p| p.discards.len().to_string())
            .collect::<Vec<_>>()
            .join(" / ")
    );
    info!("{}", score_line("本局", |i| now[i]));
    info!("{}", score_line("累计", |i| total[i]));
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
    // **`players[i].score` 永远是"这一局的分"，不是累计。**
    //
    // 以前这里把 `series.carry` 抄进 `players[i].score` 当起点，于是：
    // 名牌上的累计 = carry + (carry + 本局) —— 之前几局的分被算了两遍，
    // 而且每换一局 `finish_round` 又把 carry 加一遍，越滚越大
    // （用户 2026-11-18："我胡牌，为何扣我5分"——那张截图里我明明是赢家）。
    // 累计只在 `Series::carry` 里攒，显示的时候由 `scores()` 相加。

    table.record = crate::replay::Record::new(seed, dealer, circle, tuning().rule.clone());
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

/// 四家的分：`(本局, 累计)`。
///
/// 本局 = 引擎记在这一局上的分；累计 = 这一将之前带过来的（`series.carry`）+ 本局。
/// 铜牌上两行都要：一行是这局的账，一行是这一将的总账。
pub fn scores(table: &Table) -> ([i32; 4], [i32; 4]) {
    let now: [i32; 4] = std::array::from_fn(|i| table.game.players[i].score);
    let total: [i32; 4] = std::array::from_fn(|i| table.series.carry[i] + now[i]);
    (now, total)
}

/// 结算牌要摆什么 —— 给 `settle.rs` 用，跟屏幕文案（`settlement`）分开：
/// 牌子是实物，只需要"哪个番种、摆在谁那边"，不需要拼句子。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Plaques {
    /// 没有人赢也没有荒庄（开局、打牌中）
    #[default]
    None,
    /// 胡牌：赢家那一侧摆这些番牌（顺序就是引擎给的顺序）
    Fan {
        seat: usize,
        names: Vec<&'static str>,
    },
    /// 荒庄：赢家那一侧（没有赢家就玩家自己这边）摆一块「荒庄」牌
    Draw,
}

/// 这一局结束该摆哪些牌。纯函数，跟着引擎的结果走，不猜。
pub fn settle_plaques(table: &Table) -> Plaques {
    match &table.game.result {
        Some(RoundResult::Win(w)) => Plaques::Fan {
            seat: w.seat,
            names: w.fan.iter().map(|f| f.name).collect(),
        },
        Some(RoundResult::Draw) => Plaques::Draw,
        None => Plaques::None,
    }
}

#[cfg(test)]
mod tests;

/// 这一局在桌面上留下的东西（回主菜单时要一起收掉）。
type RoundDebris = (
    With<crate::scene::TileView>,
    With<crate::motion::DiscardMarker>,
    With<crate::settle::SettlePlaque>,
    With<crate::chips::Chip>,
);

/// 离开牌局回主菜单：桌面上所有"这一局的东西"都收掉。
///
/// 收的是牌局产物，**不收桌子本身**（桌子、灯、机关、名牌都是启动时摆好的）。
/// 机关钮要顺便翻回去 —— 结算时它们翻上来显示账，回菜单还立着就是一桌"打完没收"。
pub fn teardown(
    mut commands: Commands,
    tiles: Query<Entity, Or<RoundDebris>>,
    ui: Query<Entity, With<crate::ui::UiRoot>>,
    digits: Query<Entity, With<crate::settle::TotalDigit>>,
    mut totals: Option<ResMut<crate::settle::TotalsShown>>,
    mut plates: Query<&mut crate::mechanism::Plate>,
) {
    for entity in &tiles {
        commands.entity(entity).despawn();
    }
    for entity in &ui {
        commands.entity(entity).despawn();
    }
    // 名牌上的余/欠是上一将的账，别留在菜单里；顺手把"上次摆过什么"作废，
    // 下一局就算分还是同一个数也会重新摆
    for entity in &digits {
        commands.entity(entity).despawn();
    }
    if let Some(totals) = totals.as_deref_mut() {
        totals.0 = None;
    }
    for mut plate in &mut plates {
        plate.action = None;
        plate.target = 0.0;
    }
    commands.remove_resource::<Table>();
}
