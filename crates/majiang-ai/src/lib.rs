//! AI 出牌决策。纯本地计算，不调模型 —— 一局一百多次摸打，
//! 每次几百毫秒的模型延迟会把游戏拖死。牌力在这里，嘴在 personality 层。
//!
//! 这份实现是旧引擎 `src/ai.mjs` 的逐行移植，**决策必须一模一样**：
//! `tests/corpus_decisions.rs` 拿 corpus 里 563 步真人记录对答案，
//! 少算一项有效张、把 `>` 写成 `>=`，测试都会当场抓住。
//!
//! 旧版 AI 里没有任何随机数（`Math.random` 只在洗牌里用），所以这里的比对不需要
//! 替换随机序列：同种子、同性格、同局面，两边必然选同一张牌。

use majiang_core::engine::{Action, Game, KongKind, KongOption, Pending};
use majiang_core::hand::{DiscardEval, evaluate_discard, shanten};
use majiang_core::rules::Quemen;
use majiang_core::tile::{Counts, TILE_TYPES, Tile};

/// 三个 AI 的性格。数值只影响取舍，不改规则。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Persona {
    /// 老炮：凶。爱碰爱杠，报听最早，放铳也最多
    Laopo,
    /// 老陈：守。不碰不杠，卡牌，专等你放铳
    Laochen,
    /// 苏苏：算得最清。有效张数权重最高，嘴上装弱
    Susu,
}

/// 性格参数。
#[derive(Clone, Copy, Debug)]
pub struct PersonaParams {
    pub name: &'static str,
    /// 几乎不怕放铳（老炮 0.45）/ 极度在意安全牌（老陈 2.2）
    pub risk_weight: f64,
    /// 有效张数的权重：苏苏最高
    pub efficiency: f64,
    /// 见碰就碰（<0.8）/ 能不碰就不碰（>1）
    pub pong_caution: f64,
}

impl Persona {
    pub fn params(self) -> PersonaParams {
        match self {
            Persona::Laopo => PersonaParams {
                name: "老炮",
                risk_weight: 0.45,
                efficiency: 3.2,
                pong_caution: 0.5,
            },
            Persona::Laochen => PersonaParams {
                name: "老陈",
                risk_weight: 2.2,
                efficiency: 2.6,
                pong_caution: 1.6,
            },
            Persona::Susu => PersonaParams {
                name: "苏苏",
                risk_weight: 1.0,
                efficiency: 3.9,
                pong_caution: 1.2,
            },
        }
    }

    /// corpus 里按座位轮换的性格顺序。
    pub fn for_seat(seat: usize) -> Persona {
        match seat % 3 {
            0 => Persona::Laopo,
            1 => Persona::Susu,
            _ => Persona::Laochen,
        }
    }

    pub fn parse(key: &str) -> Option<Persona> {
        match key {
            "laopo" => Some(Persona::Laopo),
            "laochen" => Some(Persona::Laochen),
            "susu" => Some(Persona::Susu),
            _ => None,
        }
    }
}

/// 难度档。差别只在"看不看有效牌"和"多早报听"：
///
/// * `Easy`   —— 只看向听数，同向听数的牌靠危险度挑。这就是修复有效牌
///   之前的真实行为，实测摸 16 张只有 27% 成牌，陪玩够用。
/// * `Normal` —— 向听 + 有效牌 + 危险度。实测成牌率 45%，会认真做牌。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Difficulty {
    Easy,
    Normal,
}

impl Difficulty {
    pub fn use_ukeire(self) -> bool {
        matches!(self, Difficulty::Normal)
    }

    /// 报听的门槛：报听之后手牌锁死，有效张为 0 还不如继续改牌型。
    pub fn declare_min(self) -> i32 {
        match self {
            Difficulty::Easy => 3,
            Difficulty::Normal => 1,
        }
    }
}

/// 这张牌相对"安全"的粗略估计。0 = 很安全，1 = 很危险。
///
/// 没有真正的危险度表，只按牌型分档：字牌、幺九偏安全，中张危险。
/// 场上已经打光过的牌天然安全。
pub fn base_danger(tile: Tile) -> f64 {
    if tile.is_honor() {
        0.15
    } else {
        match tile.rank() {
            1 | 9 => 0.3,
            2 | 8 => 0.45,
            3 | 7 => 0.6,
            _ => 0.8,
        }
    }
}

/// 桌上有多危险：**只看打得出来的信息**。
///
/// 以前这里读别家的 `p.hand` 算向听 —— 那是偷看暗牌，AI 会"提前知道"对家快听牌了。
/// 现在只认两样看得见的东西：谁报了听（确定危险），谁副露多（露了牌姿，越来越近）。
fn table_pressure(game: &Game, seat: usize) -> f64 {
    let mut n: f64 = 0.0;
    for p in &game.players {
        if p.seat == seat {
            continue;
        }
        if p.declared {
            n += 1.0;
        } else {
            // 副露每多一组，牌姿就多露一分；四组封顶（再多也是同一手牌）
            n += (p.melds.len() as f64 * 0.18).min(0.5);
        }
    }
    n.min(1.6)
}

/// 有几个对手已经报听（这个数在桌面上是公开的）。
fn declared_opponents(game: &Game, seat: usize) -> usize {
    game.players
        .iter()
        .filter(|p| p.seat != seat && p.declared)
        .count()
}

/// 这张牌打出去的危险度（0..1）。
fn danger_of(tile: Tile, seen: &Counts) -> f64 {
    let left = 4 - seen[tile.id()] as i32;
    if left <= 0 {
        return 0.0; // 已经绝张，绝对安全
    }
    let mut d = base_danger(tile);
    if seen[tile.id()] >= 2 {
        d *= 0.5; // 已经见过两张，安全不少
    }
    d.min(1.0)
}

/// 缺门倾向：手里哪一门最少，打那门。软性缺门时用来加分。
fn quemen_bonus(game: &Game, hand: &Counts, tile: Tile) -> f64 {
    if game.rules.quemen == Quemen::Off {
        return 0.0;
    }
    if tile.is_honor() {
        return 0.0;
    }
    let mut counts = [0u8; 3];
    for (i, &n) in hand.iter().take(27).enumerate() {
        counts[i / 9] += n;
    }
    let suit = tile.id() / 9;
    let own = counts[suit];
    let min = *counts.iter().min().expect("三门");
    if counts.iter().filter(|&&c| c > 0).count() <= 2 {
        return 0.0; // 已经缺门了
    }
    if own == min { 0.6 } else { 0.0 }
}

/// 打牌评估的细节，调试与说话都用得上。
#[derive(Clone, Debug)]
pub struct Choice {
    pub tile: Tile,
    pub score: f64,
    pub eval: DiscardEval,
    pub danger: f64,
    pub ukeire: i32,
}

/// 选一张牌打出去。
fn choose_discard(
    game: &Game,
    seat: usize,
    persona: Persona,
    difficulty: Difficulty,
) -> (Action, Option<Choice>) {
    let pers = persona.params();
    let p = &game.players[seat];
    let meld_count = p.melds.len();
    let seen = game.seen_by();
    let pressure = table_pressure(game, seat);
    let win_opts = game.win_opts();

    // 先只算向听数（便宜），只在向听数最优的几个候选上算有效牌（贵）。
    // 有效牌要枚举 34 种牌各自重算向听，全量算会让每步决策慢十倍。
    let candidates: Vec<Tile> = (0..TILE_TYPES)
        .filter(|&t| p.hand[t] > 0)
        .map(|t| Tile::new(t as u8))
        .filter(|tile| !(game.rules.locked_tiles > 0 && !p.declared && p.locked.contains(tile)))
        .collect();

    let rough: Vec<(Tile, DiscardEval)> = candidates
        .iter()
        .map(|&tile| {
            (
                tile,
                evaluate_discard(&p.hand, tile, meld_count, win_opts, Some(&seen), false),
            )
        })
        .collect();

    let min_shanten = rough
        .iter()
        .map(|(_, ev)| ev.shanten)
        .min()
        .unwrap_or(i32::MAX);

    let mut best: Option<Choice> = None;
    for (tile, ev) in &rough {
        if ev.shanten != min_shanten {
            continue;
        }

        let full = if difficulty.use_ukeire() {
            evaluate_discard(&p.hand, *tile, meld_count, win_opts, Some(&seen), true)
        } else {
            DiscardEval {
                ukeire: 0,
                ..ev.clone()
            }
        };
        let danger = danger_of(*tile, &seen);
        let qb = quemen_bonus(game, &p.hand, *tile);

        // 向听数是硬门槛（上面已筛过），同向听时比有效牌，再扣危险度
        let score = pers.efficiency * full.ukeire as f64 * 0.35 + qb * 10.0
            - pers.risk_weight * danger * pressure * 12.0;

        if best.as_ref().is_none_or(|b| score > b.score) {
            best = Some(Choice {
                tile: *tile,
                score,
                eval: full.clone(),
                danger,
                ukeire: full.ukeire,
            });
        }
    }

    match best {
        // 极端情况（全是立牌），随便打一张能打的
        None => {
            let t = majiang_core::tile::from_counts(&p.hand)[0];
            (Action::discard(t), None)
        }
        Some(choice) => (Action::discard(choice.tile), Some(choice)),
    }
}

/// 报听策略。数值是"什么时候值得把手牌锁死"的取舍，可以拿自播量出来。
///
/// 报听之后不能换张、不能碰杠，摸到什么都得打出去 —— 报得早就把自己钉在放铳位上。
/// 所以门槛不是"能不能听"，而是"这一听值不值"。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Policy {
    /// 在难度基准之上再加多少有效张才报听
    pub declare_bonus: i32,
    /// 桌上每有一个已报听的对手，门槛再加多少（别人听了，你报听放铳的概率成倍）
    pub declare_bonus_per_declared: i32,
}

impl Default for Policy {
    /// 2026-11-17 量出来的一档：自己先加一张的门槛，桌上每多一个已报听的对手再加两张。
    ///
    /// 1000 局自播（四家老陈，同种子序列）：
    ///
    /// | 门槛 | 荒庄 | 报听者放铳 | 报听/局 |
    /// |---|---|---|---|
    /// | 0,0（历史） | 4.8% | 30.0% | 2.02 |
    /// | 0,2 | 5.1% | 24.8% | 1.85 |
    /// | 1,2（现在） | 5.9% | 21.8% | 1.74 |
    /// | 2,2 | 6.9% | 19.4% | 1.64 |
    ///
    /// 报听之后手牌锁死，早就等于把自己钉在放铳位上；"别人听了你别急着听"
    /// 这一条几乎白赚（放铳少 5 个百分点、荒庄只多 0.3）。再往保守走，荒庄涨得比放铳降得快。
    fn default() -> Self {
        Policy {
            declare_bonus: 1,
            declare_bonus_per_declared: 2,
        }
    }
}

impl Policy {
    /// 历史策略（跟 JS 版一致的报听门槛）。只用来复现旧基线。
    pub fn legacy() -> Self {
        Policy {
            declare_bonus: 0,
            declare_bonus_per_declared: 0,
        }
    }

    /// 这一手要多少有效张才值得报听。
    fn declare_threshold(self, difficulty: Difficulty, declared_opponents: usize) -> i32 {
        difficulty.declare_min()
            + self.declare_bonus
            + self.declare_bonus_per_declared * declared_opponents as i32
    }
}

/// 轮到自己时该做什么。返回引擎能直接执行的动作。
pub fn choose_turn_action(
    game: &Game,
    seat: usize,
    persona: Persona,
    difficulty: Difficulty,
) -> Action {
    choose_turn_action_with(game, seat, persona, difficulty, Policy::default())
}

/// 同上，但报听门槛可以调（自播扫参数、以及游戏里用更保守的那一档）。
pub fn choose_turn_action_with(
    game: &Game,
    seat: usize,
    persona: Persona,
    difficulty: Difficulty,
    policy: Policy,
) -> Action {
    let p = &game.players[seat];
    let opts = match &game.pending {
        Some(Pending::Turn { options, .. }) => options.clone(),
        _ => return Action::discard(from_first(p)),
    };

    // 能自摸就自摸，别客气
    if opts.win {
        return Action::Win;
    }

    // 报听之后手牌锁死：这一步没有选择，就是刚摸的那张。
    // 引擎不再替报听的人出牌（那样一次动作能跑完整局，动画只能同一刻全演），
    // 所以每个调用方都会在这里拿到"唯一那一张"，自播和观战不用另写一套。
    if let Some(only) = opts.forced {
        return Action::discard(only);
    }

    // 能报听就报听（山西规矩：不报听胡不了）
    if opts.declare && !opts.declare_tiles.is_empty() {
        let meld_count = p.melds.len();
        let seen = game.seen_by();
        let win_opts = game.win_opts();
        let mut best_tile: Option<Tile> = None;
        let mut best_ukeire = -1;
        for t in &opts.declare_tiles {
            let ev = evaluate_discard(&p.hand, *t, meld_count, win_opts, Some(&seen), true);
            // 报听之后手牌锁死，所以有效张数就是全部指望
            if ev.ukeire > best_ukeire {
                best_ukeire = ev.ukeire;
                best_tile = Some(*t);
            }
        }
        // 关键：不报听就永远胡不了，所以只要有一张活口就必须报。
        // 早先写成"有效张 >= 2 才报"，结果听牌的人卡着不报，一局白打到底 ——
        // 荒庄率一度到 36%，而荒庄时四分之一的人是听牌状态。
        // 有效张为 0 表示听的牌已经全被别人看见，报了就锁死，不如继续改牌型。
        let threshold = policy.declare_threshold(difficulty, declared_opponents(game, seat));
        if let Some(tile) = best_tile
            && best_ukeire >= threshold
        {
            return Action::declare(tile);
        }
    }

    // 杠：在不破坏听牌的前提下杠
    if !opts.kong.is_empty()
        && let Some(k) = pick_kong(game, seat, &opts.kong)
    {
        return Action::Kong {
            tile: Some(k.tile),
            kind: Some(k.kind),
        };
    }

    choose_discard(game, seat, persona, difficulty).0
}

fn from_first(p: &majiang_core::engine::Player) -> Tile {
    majiang_core::tile::from_counts(&p.hand)[0]
}

/// 挑一个不亏的杠。
fn pick_kong(game: &Game, seat: usize, kongs: &[KongOption]) -> Option<KongOption> {
    let p = &game.players[seat];
    let meld_count = p.melds.len();
    let win_opts = game.win_opts();
    let current = shanten(&p.hand, meld_count, win_opts);

    for &k in kongs {
        let mut c = p.hand;
        match k.kind {
            KongKind::Concealed => {
                if c[k.tile.id()] != 4 {
                    continue;
                }
                c[k.tile.id()] -= 4;
            }
            _ => {
                if c[k.tile.id()] == 0 {
                    continue;
                }
                c[k.tile.id()] -= 1;
            }
        }
        let after = shanten(&c, meld_count + 1, win_opts);
        if after <= current {
            return Some(k);
        }
    }
    None
}

/// 别人打牌了，要不要碰/杠/胡。
pub fn choose_claim(game: &Game, seat: usize, persona: Persona) -> Action {
    let pers = persona.params();
    let p = &game.players[seat];
    let meld_count = p.melds.len();
    let win_opts = game.win_opts();

    let (tile, opts) = match &game.pending {
        Some(Pending::Claim { tile, options, .. }) => (*tile, *options),
        _ => return Action::Pass,
    };

    // 能胡就胡
    if opts.win {
        return Action::Win;
    }

    let current = shanten(&p.hand, meld_count, win_opts);

    // 杠：只在手牌已经不错时杠
    if opts.kong {
        let mut c = p.hand;
        c[tile.id()] -= 3;
        if shanten(&c, meld_count + 1, win_opts) <= current {
            return Action::Kong {
                tile: None,
                kind: None,
            };
        }
    }

    if opts.pong {
        let mut c = p.hand;
        c[tile.id()] -= 2;
        let after = shanten(&c, meld_count + 1, win_opts);
        let improves = after < current;
        let ties = after == current;

        // 性格：凶的多碰，稳的只在变好时碰，阴的几乎不碰
        let accept = improves || (ties && pers.pong_caution < 0.8);
        if accept {
            // 碰了会破坏缺门的话，稳的和阴的会犹豫
            if pers.pong_caution > 1.0 && game.rules.quemen != Quemen::Off && !tile.is_honor() {
                let mut counts = [0u8; 3];
                for (i, &n) in p.hand.iter().take(27).enumerate() {
                    counts[i / 9] += n;
                }
                if counts[tile.id() / 9] == 0 {
                    return Action::Pass;
                }
            }
            return Action::Pong;
        }
    }

    Action::Pass
}

/// 自动打完一整局（四个 AI），用于测试和"观战模式"。
pub fn auto_play(
    game: &mut Game,
    persona_of: &dyn Fn(usize) -> Persona,
    difficulty: Difficulty,
    max_steps: usize,
) -> Result<(), String> {
    if game.log.is_empty() {
        game.start();
    }
    let mut steps = 0;
    while let Some(pending) = game.pending.clone() {
        if steps >= max_steps {
            return Err("牌局没有终止，可能存在死循环".into());
        }
        steps += 1;
        let seat = pending.acting_seat();
        let persona = persona_of(seat);
        let action = match pending {
            Pending::Turn { .. } => choose_turn_action(game, seat, persona, difficulty),
            Pending::Claim { .. } => choose_claim(game, seat, persona),
        };
        game.act(seat, action)
            .map_err(|e| format!("座位{seat} 动作执行失败: {e}"))?;
    }
    Ok(())
}

/// 一局的简要统计结果，给自播体检用。
#[derive(Clone, Debug, Default)]
pub struct GameOutcome {
    pub win: bool,
    pub self_draw: bool,
    pub base: i32,
    pub fan_names: Vec<&'static str>,
}

impl GameOutcome {
    pub fn from_game(game: &Game) -> Self {
        match &game.result {
            Some(majiang_core::engine::RoundResult::Win(w)) => GameOutcome {
                win: true,
                self_draw: w.self_draw,
                base: w.base,
                fan_names: w.fan.iter().map(|f| f.name).collect(),
            },
            _ => GameOutcome::default(),
        }
    }
}
