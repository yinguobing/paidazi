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

use crate::deal::DealPlan;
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
/// 规矩名 → `Rules::preset` 认的那个键（`&'static str`，好存进 `Table`）。
///
/// 牌谱里存的是**这个名字**，重放时 `Rules::preset(&record.rule)` 按它取规矩。
/// 直接存 `Rules { name }` 那个显示名（"山西麻将"）是不行的 —— preset 不认。
pub fn rule_key_of(key: &str) -> &'static str {
    match key {
        "koudian" => "koudian",
        "taiyuan" => "taiyuan",
        "yuci" => "yuci",
        "changzhi" => "changzhi",
        _ => "shanxi",
    }
}

fn rules_from(key: &str) -> Rules {
    let rules = Rules::preset(key).unwrap_or_else(|| {
        warn!("未知规则 {key}，用山西");
        Rules::shanxi()
    });
    // 圈风刻是本机规矩，不在 JS 预设里（`fan` 只放旧引擎有的那些番值）。
    // 这桌玩圈风：`MJ3D_CIRCLE_WIND=0` 可以关掉对照，别的数字就是改番值。
    //
    // **扣点子是点数制，没有圈风刻这一项**（按点数算钱，不数番），所以不套。
    let rules = if rules.scoring == majiang_core::rules::Scoring::Fan {
        rules.with_circle_wind(tuning().circle_wind)
    } else {
        rules
    };
    // 缺门：用户 2026-11-23 说"先做不限、留个设置入口"。
    // 入口就在这儿 —— 环境变量 `MJ3D_QUEMEN=hard|bonus|off` 或设置文件 `quemen=...`。
    // 设置的优先于环境变量（跟难度、音量那几项一个口径）
    let want = crate::settings::load().quemen.or(tuning().quemen);
    match want {
        Some(q) => rules.with_quemen(q),
        None => rules,
    }
}

/// AI 想多久（秒），来自 `Tuning`。
fn ai_delay_secs() -> f32 {
    tuning().ai_delay_secs()
}

/// 四家的名字（座位 0 是玩家）。界面文案、日志、结算都从这里取。
/// 四家的名字。座位 3 是「陈老师」——**不是「老陈」**：
/// 那是老炮嘴里叫的，界面上得用正经称呼（退休语文老师，苏苏的二姨夫）。
/// 台词里按关系分层：老炮叫老陈、苏苏叫二姨夫、系统叫陈老师。
pub const SEAT_NAMES: [&str; 4] = ["你", "老炮", "苏苏", "陈老师"];

/// 这一桌的四家：玩家是座位 0，其余三个是 AI。
///
/// 座位表只在这一个函数里拼 —— 以前有 9 处手写，改个名字要改 9 遍。
pub fn seats() -> Vec<SeatSpec> {
    SEAT_NAMES.iter().map(|name| SeatSpec::new(*name)).collect()
}

/// 场景代次：**每次"桌面重来"都换一个号**（新一局、新的一将、点"新开一局"）。
///
/// 为什么不用 `round_no`：`round_no` 在新开一局时会回到 0，和上一局开头撞号 ——
/// 于是"牌墙从下面长出来"这套入场动画在新开一局时不演（用户 2026-11-20 报的）。
/// 代次是单调递增的，撞不上。
static SCENE_ID: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

pub fn next_scene_id() -> u32 {
    SCENE_ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

/// 整个牌局 + 交互状态。
#[derive(Resource)]
pub struct Table {
    /// 这张桌子现在是第几"代"（见 `next_scene_id`）
    pub scene: u32,
    pub game: Game,
    /// 鼠标悬停的牌（实体）
    pub hover: Option<Entity>,
    /// 悬停那张是什么牌（提示要用；实体每帧重取，牌面不用）
    pub hover_tile: Option<Tile>,
    /// 报听模式：先按「报听」，下一次点牌就是用这张报听，而不是直接打出
    pub declare_mode: bool,
    /// 选杠模式：同时有两组以上能杠时，先按「杠」，再把候选的牌抬起来点。
    ///
    /// 以前 `resolve(Kong)` 永远取 `options.kong.first()`：手里有暗杠就永远轮不到
    /// 补杠，两个暗杠也永远杠编号小的那个 —— 玩家没得选，还看不出杠的是哪组。
    pub kong_mode: bool,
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
    /// 游戏里按 `[` `]` 调，调完写回 `~/.config/paidazi/settings.conf`
    pub ai_base_ms: f32,
    /// 屏幕上短暂提示一行字（调设置时用），`(文字, 剩余秒数)`
    pub toast: Option<(String, f32)>,
    pub autoplay: bool,
    pub result_logged: bool,
    /// 这一桌的规矩（`Rules::preset` 的键：`shanxi` / `taiyuan` / `yuci` / `changzhi`）。
    ///
    /// 存在桌上而不是每局重读 `tuning().rule`：那是**环境变量**，菜单里选的规矩
    /// 根本不在里面。换局时重读一次，第 2 局起的牌谱就记成山西 —— 重放换规矩。
    pub rule_key: &'static str,
    /// 开局发牌动画的计划。重建场景时演一次，演完取走。
    pub deal: Option<DealPlan>,
    /// 这一局还没掷的骰子（`begin_deal` 里塞进来，`dice_scene` 负责生成实体）
    pub dice_toss: Option<majiang_core::dice::Dice>,
    /// 这一局的牌谱（种子 + 动作序列）。F2 存一份，出问题能原样复现。
    pub record: crate::replay::Record,
    /// 听牌提示档位（`H` 循环切换；存进 settings.conf）
    pub hint: crate::hint::Hint,
    /// 加载界面还扣着：谁都不许动。3D 那一两秒黑屏期间，牌局已经建好了，
    /// 这时候让 AI 出牌会把发牌动画的牌局搅乱（等发牌时牌已经打出去了）
    pub hold: bool,
    /// 打牌那一家这一手演完了没有（见 `motion::claim_gate`）。
    ///
    /// 响应窗口在"打牌"那一步就开了，可打牌牵连的动画（牌飞进牌河、
    /// 手牌补位）比 AI 的响应下限长。重建是"全删重摆"，所以谁先落子，
    /// 谁的动画就当场被掐断 —— 这一位就是"等牌落定再响应"的那道闸。
    pub claims_ready: bool,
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
            declare_mode: false,
            kong_mode: false,
            series: Series::default(),
            scene: next_scene_id(),
            dirty: true,
            ai_timer: Timer::from_seconds(0.0, TimerMode::Once),
            pace_key: None,
            pace_action: None,
            pace_seq: 0,
            ai_base_ms: ai_delay_secs() * 1000.0,
            toast: None,
            autoplay,
            result_logged: false,
            rule_key: "shanxi",
            deal: None,
            dice_toss: None,
            hold,
            claims_ready: true,
        }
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
    boot: &crate::boot::BootAssets,
    rule_key: &str,
) -> DealPlan {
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
                    table.rule_key = rule_key_of(&record.rule);
                    table.record = record;
                    // 装世界这件事只走 `session::install_game` —— 顺手把音量设置也带上
                    crate::session::install_game(commands, asset_server, boot, table);
                    return DealPlan {
                        steps: Vec::new(),
                        lead_in: 0.0,
                    };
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
        "生效设置：规则 {} · 缺门 {} · 动画倍率 {}× · 帧率上限 {} · 摸牌停顿 {:.0}ms · AI 基准 {:.0}ms",
        t.rule,
        match rules.quemen {
            majiang_core::rules::Quemen::Off => "不挑门",
            majiang_core::rules::Quemen::Hard => "必须缺一门",
            majiang_core::rules::Quemen::Bonus => "缺门加分",
        },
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
    // 骰子：定开牌位置（忻州规矩，两颗、每局掷）。默认由洗牌种子推出来（同种子同骰子），
    // `MJ3D_DICE=3,6` 可以手工指定，验收/截图用。
    let dice = std::env::var("MJ3D_DICE")
        .ok()
        .and_then(|v| majiang_core::dice::Dice::parse(&v))
        .unwrap_or_else(|| majiang_core::dice::Dice::from_seed(seed));
    info!(
        // 数**摞**不数张：N 点 = 从那家墙的右端数第 N 摞，从那一摞开始拿
        "骰子 {} + {} = {} 点 · 顺时针数到{}家，破口在其墙右数第 {} 摞（切 {} 张）",
        dice.a,
        dice.b,
        dice.sum(),
        SEAT_NAMES[dice.seat(dealer)],
        dice.sum(),
        dice.cut()
    );
    let mut game = Game::with_dice(rules, seed, seats, dealer, Some(dice));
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

    // 只为了拍摄/截图：把玩家手牌换成一幅已经听牌的 13 张（等五筒，余三张），
    // 并停住回合 —— 这样"报听之后在等什么"那条提示有东西可显示。
    if tuning().hand_tenpai {
        let mut hand = [0u8; 34];
        hand[18..27].fill(1); // 一条到九条
        hand[9] = 1;
        hand[10] = 1;
        hand[11] = 1; // 一筒二筒三筒
        hand[13] = 1; // 单吊五筒
        game.players[0].hand = hand;
        game.players[0].last_drawn = None;
        game.players[0].declared = true;
        game.pending = None; // 停住：录像时不会自己往下打
        info!("拍摄模式：玩家手牌换成听牌（等五筒），回合停住");
    }

    // 发牌动画不在这儿挂：开局那一秒 3D 还可能画不出来（黑屏），
    // 由加载界面（boot）等到画面真的出来之后再 begin_deal
    let mut table = Table::new(game, tuning().autoplay, true);
    // 记住这一桌用的规矩：换局时照抄（牌谱里也要记这个，不是 `tuning().rule` ——
    // 那是环境变量，菜单里选的规矩不在里面）
    table.rule_key = rule_key_of(rule_key);
    // `MJ3D_ROUND=12` 直接从第 13 局开打（验收侧板上的两位数/三位数字）
    table.series.round_no = tuning().round;
    // `MJ3D_DRAW_DEMO=1`：开局就摆成荒庄 —— 真荒庄要把牌墙摸穿，验收时等不起
    if tuning().draw_demo {
        table.game.result = Some(RoundResult::Draw);
        table.game.phase = majiang_core::engine::Phase::Ended;
    }
    table.record =
        crate::replay::Record::new(seed, dealer, tuning().circle, table.rule_key.to_string());
    table.record.dice = Some(dice);
    // 装世界只有一份清单（见 `session::install_game`）：牌局 + 音效库 + 环境声 +
    // 念牌音 + 混音(带玩家设置) + 时钟。以前这段在这里、重放分支、
    // 从存档继续分支各写一遍，三份还不一样
    crate::session::install_game(commands, asset_server, boot, table);
    deal
}

/// 开局发牌动画要不要演。`MJ3D_NO_DEAL=1` 关掉：开局立刻就能打（调别的东西时省时间）。
fn deal_animation_on() -> bool {
    !tuning().no_deal
}

/// 发牌这一段的门禁要压多久：墙升起 + 停顿 + 发牌（正好洗牌声那么长）+ 一点余量。
///
/// 余量是给"最后一张实际飞得比基准长"留的（`fly_secs` 最远 0.30 s，基准 0.20 s）。
/// 这段时间里不发动作按钮、AI 不动 —— 牌还在半空就让人出牌，看着像在打飞牌。
pub fn dealing_secs(plan: &DealPlan) -> f32 {
    let headroom = 0.24 + (crate::deal::FLY_MAX - crate::deal::FLY);
    (plan.total() + headroom) * crate::motion::anim_scale()
}

/// 把发牌动画挂上去（`MJ3D_NO_DEAL` 时不演）。
pub fn begin_deal(table: &mut Table, plan: DealPlan) {
    if !deal_animation_on() {
        return;
    }
    // 骰子要在牌墙立起来之后才掷，掷完才摸牌：把发牌整段往后推
    let plan = if table.game.dice.is_some() {
        plan.with_lead_in(crate::dice_scene::DICE_WAIT)
    } else {
        plan
    };
    // 这一局的节拍：收桌 → 墙升起 → 停一下 → 发牌。将来问"怎么这么慢"，
    // 第一眼看这一行；改节奏只改 `timeline.rs` / `deal.rs` 的常量。
    if tuning().trace {
        let beat = crate::timeline::round_beat(&plan);
        let all: f32 = beat.iter().map(|(_, t)| *t).sum();
        info!(
            "本局节拍：{}（合计 {all:.2}s，动画倍率 {:.2}×）",
            beat.iter()
                .map(|(name, t)| format!("{name} {t:.2}s"))
                .collect::<Vec<_>>()
                .join(" → "),
            tuning().anim_scale
        );
    }

    table.deal = Some(plan);
    table.dice_toss = table.game.dice;
    table.dirty = true;
}

/// `MJ3D_KONG_AT_START`：开局先替玩家暗杠一次。
///
/// 杠要摸到四张同样的牌才可能有，自播时几乎碰不上（实测 2000 局零次），
/// 可"杠后从牌尾补一张"这条路上摆过一张悬空的牌 —— 得能随手复现。
/// `MJ3D_KONG_AT=<帧号>`：**进牌局之后第 N 帧**再替玩家暗杠一次。
///
/// 和 `MJ3D_KONG_AT_START` 的区别：那条在 `start_game` 里就把杠打完了，而近景系统
/// 进牌局时会把游标推到日志末尾（不重演历史）—— 于是杠的推镜**正好被跳过**，
/// 想拍杠牌特写时永远拍不到。这条晚几帧再杠，近景就能自然推过去。
pub fn kong_at_frame(mut table: Option<ResMut<Table>>, mut frames: Local<u32>) {
    let at: u32 = match std::env::var("MJ3D_KONG_AT")
        .ok()
        .and_then(|v| v.trim().parse::<u32>().ok())
    {
        Some(v) => v,
        None => return,
    };
    let Some(table) = table.as_mut() else {
        return;
    };
    *frames += 1;
    if *frames != at {
        return;
    }
    kong_at_start(&mut table.game);
    info!("强推暗杠（第 {at} 帧）");
}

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

/// `F2`：把这一局的牌谱存到 `~/.local/share/paidazi/`。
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
///
/// **只在一局真打完时才能走**。机关「继续」那块板翻下去要 0.4 s，这段时间它还算
/// "可按"（`p > 0.9`）；手快连点两下，第二下就会拿 `result = None` 去记分、
/// 把一将的圈/庄往前多推一格。所以这里先看 `phase`。
pub fn next_round(table: &mut Table) {
    if table.game.phase != Phase::Ended || table.series.match_over {
        return;
    }
    table.scene = next_scene_id();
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
///
/// 同样只认"一局真打完"（和 `next_round` 一个道理：机关板翻下去那 0.4 s 里连点两下，
/// 第二下会把刚开的一局再洗一遍）。
pub fn new_match(table: &mut Table) {
    if table.game.phase != Phase::Ended {
        return;
    }
    table.series.reset();
    start_round(table, 0, 0);
}

/// 造一局新牌并开始发牌。庄家/圈由调用方决定（换局、重开一将都走这里）。
fn start_round(table: &mut Table, dealer: usize, circle: usize) {
    let seats = seats();
    // **每局重读一次规矩**：设置页里改的"缺门"这类东西，下一局就该生效
    // （以前是克隆上一局的，改完要新开一局才认）。
    let rules = rules_from(table.rule_key);
    let seed = shuffle_seed(table.series.round_no);
    info!(
        "{} · 庄家 {} · 洗牌种子 {seed}（MJ3D_SEED 可复现）",
        round_label(circle, table.series.round_no),
        SEAT_NAMES[dealer]
    );
    let dice = majiang_core::dice::Dice::from_seed(seed);
    let mut game = Game::with_dice(rules, seed, seats, dealer, Some(dice));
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

    table.record = crate::replay::Record::new(seed, dealer, circle, table.rule_key.to_string());
    // 骰子（开牌位置）也得记进牌谱 —— 忘了这一行，第 2 局起的每一份存档/牌谱
    // 重放出来都是**没切过的那副墙**：手牌、弃牌全变（`Record::replay` 用
    // `Game::with_dice(…, self.dice)`，`None` 就是不转墙）。`start_game` 那边写了，
    // 这里漏了整整一版。
    table.record.dice = Some(dice);
    table.game = game;
    table.declare_mode = false;
    table.kong_mode = false;
    table.hover = None;
    table.dirty = true;
    table.result_logged = false;
    begin_deal(table, deal);
    table.ai_timer.reset();
    // 决策缓存也要清：`pace_key` 是 `(座位, 类型, 日志长度)`，新一局日志从 0 开始，
    // 万一第一手就结束（庄家天胡），键会和上一局撞上 —— 撞上以后 `ai_driver` 每帧
    // 都认为"这一手算过了"，`pace_action` 是 `None`，于是永远 return：牌局卡死。
    table.pace_key = None;
    table.pace_action = None;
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
pub type RoundDebris = (
    With<crate::scene::TileView>,
    With<crate::motion::DiscardMarker>,
    With<crate::settle::SettlePlaque>,
    With<crate::chips::Chip>,
    // 骰子：换局由 `dice_scene::toss_on_deal` 收，但"回菜单重新开一局"这条路
    // 根本不走换局，桌面上那两颗会孤零零留在菜单里
    With<crate::dice_scene::Die>,
    // 胡牌烟花：`update_sparks` 只在牌局里跑，离开牌局就没人再动它们 ——
    // 不在这儿收掉，回菜单会看见一堆亮色小方块**冻在桌心上方**，
    // 换局时又会跟着新一局继续飞（寿命最长 1.4 s，庆祝中途按 Esc 就能撞上）
    With<crate::motion::Spark>,
);

/// 收掉一局留下的东西（实体先收集好再传进来，方便在别的系统里复用）。
pub fn teardown_entities(
    commands: &mut Commands,
    entities: &[Entity],
    mut totals: Option<&mut crate::settle::TotalsShown>,
    plates: &mut Query<&mut crate::mechanism::Plate>,
) {
    for entity in entities {
        commands.entity(*entity).despawn();
    }
    if let Some(totals) = totals.as_mut() {
        totals.0 = None;
    }
    for mut plate in plates.iter_mut() {
        plate.action = None;
        plate.target = 0.0;
    }
    commands.remove_resource::<Table>();
}
