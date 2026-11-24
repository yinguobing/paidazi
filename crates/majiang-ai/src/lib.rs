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
use majiang_core::hand::{DiscardEval, evaluate_discard, shanten, winning_tiles};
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
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Difficulty {
    /// 兔子：无害。不看有效张、不弃和、把危险度打个对折（会打危险牌），
    /// 报听门槛也高（宁可继续改牌型）。给新手一个可以骗的对手。
    Rabbit,
    /// 狐狸：狡猾。向听 + 有效张 + 危险度 + 该弃和时弃和 —— 一直以来的默认档。
    #[default]
    Fox,
    /// 鹰：看得远。同一套评估，但更在意安全牌（危险度加权 ×1.4）、
    /// 报听更果断（门槛 0），防守更早。
    Eagle,
}

impl Difficulty {
    /// 全三档，从易到难 —— 设置里的左右键就按这个顺序循环。
    pub const ALL: [Difficulty; 3] = [Difficulty::Rabbit, Difficulty::Fox, Difficulty::Eagle];

    pub fn label(self) -> &'static str {
        match self {
            Difficulty::Rabbit => "兔子",
            Difficulty::Fox => "狐狸",
            Difficulty::Eagle => "鹰",
        }
    }

    /// 设置文件 / 环境变量里的名字（`MJ3D_DIFFICULTY=rabbit`）
    pub fn key(self) -> &'static str {
        match self {
            Difficulty::Rabbit => "rabbit",
            Difficulty::Fox => "fox",
            Difficulty::Eagle => "eagle",
        }
    }

    pub fn from_key(text: &str) -> Option<Self> {
        let text = text.trim();
        Self::ALL.into_iter().find(|d| d.key() == text)
    }

    /// 一句话说清它是怎么打牌的（设置页那一行的说明用）。
    ///
    /// 用户 2026-11-23 定的口径：不用动物名重复一遍，写**行为**——
    /// 「兔子 · 守株待兔」「狐狸 · 谨慎多疑」「鹰 · 高瞻远瞩」。
    pub fn idiom(self) -> &'static str {
        match self {
            Difficulty::Rabbit => "守株待兔",
            Difficulty::Fox => "谨慎多疑",
            Difficulty::Eagle => "眼观六路",
        }
    }

    /// 设置里那一排的小图标（跟文字一起给出，别只放图标 —— 三个动物很容易被
    /// 当成"桌上的三个人"，而桌上那三位是老炮/老陈/苏苏）。
    pub fn icon(self) -> &'static str {
        match self {
            Difficulty::Rabbit => "textures/difficulty/rabbit.png",
            Difficulty::Fox => "textures/difficulty/fox.png",
            Difficulty::Eagle => "textures/difficulty/eagle.png",
        }
    }

    /// 看不看有效张（顺带决定**允不允许弃和**）
    pub fn use_ukeire(self) -> bool {
        !matches!(self, Difficulty::Rabbit)
    }

    /// 报听的门槛：报听之后手牌锁死，有效张为 0 还不如继续改牌型。
    pub fn declare_min(self) -> i32 {
        match self {
            Difficulty::Rabbit => 3,
            Difficulty::Fox => 1,
            Difficulty::Eagle => 0,
        }
    }

    /// 危险度的加权：兔子不在乎（会喂牌），鹰比狐狸更怕放铳。
    pub fn risk_scale(self) -> f64 {
        match self {
            Difficulty::Rabbit => 0.5,
            Difficulty::Fox => 1.0,
            Difficulty::Eagle => 1.4,
        }
    }
}

/// **我这双眼睛看得见的所有牌**（34 张计数）。
///
/// 跟 `Game::seen_by()` 的区别：那个是"场上亮出来的牌"（四家的弃牌和副露），
/// 用来算有效张时还要单独加自己的手牌。**判危险要看的是"还有几张没露面"**，
/// 所以这里把自己手里那几张也算进去 —— 我攥着两张五万，对家就不可能再有四张。
///
/// 这是"不许偷看"的边界：只数自己的手牌 + 所有人亮出来的牌，不碰别人暗牌。
pub fn visible_counts(game: &Game, seat: usize) -> Counts {
    let mut seen = game.seen_by();
    for (i, &n) in game.players[seat].hand.iter().enumerate() {
        seen[i] += n;
    }
    seen
}

/// 壁：某张牌四张全见了，含它的搭子就不存在 —— 这是**逻辑**，不是启发式。
///
/// 一张牌 `t` 被两面听，只有两种搭子：`(t-2,t-1)` 和 `(t+1,t+2)`。两边的牌只要
/// 有一张已经绝张（4 张全见），这个搭子就搭不起来。两个都被堵死时，`t` 只剩
/// 嵌张/单吊/对碰能听 —— 安全度大降。
///
/// 返回一个 ≤1 的系数（越小越安全）。
fn wall_factor(tile: Tile, visible: &Counts) -> f64 {
    if visible[tile.id()] >= 4 {
        return 0.0; // 自己绝张：四张都在明面/手里，不可能再有人等它
    }
    if tile.is_honor() {
        return 1.0;
    }
    let suit = tile.id() / 9;
    let rank = (tile.id() % 9) as i32 + 1;
    let blocked_or_missing = |a: i32, b: i32| -> bool {
        for r in [a, b] {
            if !(1..=9).contains(&r) {
                return true; // 出界的搭子本来就不存在
            }
            let id = suit * 9 + (r - 1) as usize;
            if visible[id] >= 4 {
                return true;
            }
        }
        false
    };
    let blocked = [(-2, -1), (1, 2)]
        .iter()
        .filter(|(a, b)| blocked_or_missing(rank + a, rank + b))
        .count();
    match blocked {
        2 => 0.45, // 两面听法全没了，只剩嵌张/单吊
        1 => 0.75, // 少一半
        _ => 1.0,
    }
}

/// 这家对手"现在有多危险"。只看公开信息：
/// 报听 = 1.0（确定在等牌）；副露每多一组加一点（牌姿露出来了）；
/// 没报听也没副露 = 0（牌桌上没人像在等牌，就别自己吓自己）。
///
/// **不要给底板**：第一版给了 0.25 的底，结果开局就人人自危 —— 缺门率 50%→34%、
/// 摸 16 张听牌 45.5%→42.2%、荒庄率 6.5%→7.8%，全在往坏处走。危险度只有在
/// "有人露了牌姿/报了听"之后才该压过效率。
fn threat_of(p: &majiang_core::engine::Player) -> f64 {
    if p.declared {
        return 1.0;
    }
    (p.melds.len() as f64 * 0.15).min(0.45)
}

/// 一个对手读出来的线索：他打过哪些牌（原样安全牌 + 筋）。
struct OppRead {
    /// 他打过几张（>0 就是"他打过这张"）
    river: Counts,
    /// 筋：他打过 r，则同花色 r±3 是筋（两面听法被削掉一半）
    suji: [bool; TILE_TYPES],
    /// 这家现在像不像在等牌（报听 1.0 / 副露 0.15×组数）
    threat: f64,
}

impl OppRead {
    fn new(p: &majiang_core::engine::Player) -> OppRead {
        let mut river = [0u8; TILE_TYPES];
        let mut suji = [false; TILE_TYPES];
        for d in &p.discards {
            river[d.id()] += 1;
            if d.is_honor() {
                continue;
            }
            let suit = d.id() / 9;
            let rank = (d.id() % 9) as i32;
            for dr in [-3, 3] {
                let r = rank + dr;
                if (0..9).contains(&r) {
                    suji[suit * 9 + r as usize] = true;
                }
            }
        }
        OppRead {
            river,
            suji,
            threat: threat_of(p),
        }
    }
}

/// 弃和的门槛（见 `choose_discard` 里那段注释）。
const FOLD_THREAT: f64 = 1.0;
const FOLD_TRIGGER: f64 = 0.55;
const FOLD_PERSONA_MIN_RISK: f64 = 1.0;

/// 危险度的工作表：可见矩阵 + 每个对手读出来的线索，一次算好给所有候选牌用。
/// 扣点子（点数制）对"危险"的两条改写 —— 这两条都是**逻辑**，不是启发式：
///
/// 1. 别人打的牌不到门槛点数**根本不能胡**（点炮要 ≥6），所以打低点数的牌是
///    绝对安全牌，危险度就是 0；
/// 2. 自己还没报听时打出够门槛的牌，被胡了要**一包三**（赔三家），
///    所以同样一张牌的风险是平常的三倍。
#[derive(Clone, Copy, Debug)]
struct PointRisk {
    /// 点炮门槛（扣点子：6）
    min_deal_in: i32,
    /// 打够门槛的牌被胡时要赔几家（一包三 = 3，否则 1）
    payout: f64,
}

impl PointRisk {
    fn of(game: &Game, seat: usize) -> Option<PointRisk> {
        let rules = &game.rules;
        if rules.scoring != majiang_core::rules::Scoring::Points {
            return None;
        }
        let min = rules.points.min_deal_in;
        if min <= 0 {
            return None;
        }
        // 报听的人点炮只赔自己那一份；没报听的人才有一包三
        let payout = if rules.points.bao_three && !game.players[seat].declared {
            3.0
        } else {
            1.0
        };
        Some(PointRisk {
            min_deal_in: min,
            payout,
        })
    }
}

struct DangerTable {
    visible: Counts,
    opps: Vec<OppRead>,
    /// 扣点子那两条（番制是 `None`，行为跟以前一模一样）
    points: Option<PointRisk>,
}

impl DangerTable {
    fn new(game: &Game, seat: usize) -> DangerTable {
        DangerTable {
            visible: visible_counts(game, seat),
            opps: game
                .players
                .iter()
                .filter(|p| p.seat != seat)
                .map(OppRead::new)
                .collect(),
            points: PointRisk::of(game, seat),
        }
    }

    /// 全桌威胁之和（报听 1.0/家，副露 0.15/组，封顶 1.6）。
    fn threat_total(&self) -> f64 {
        self.opps.iter().map(|o| o.threat).sum::<f64>().min(1.6)
    }

    /// 这张牌打出去的危险度（0..1）：**按对手分别读，再取"最难受的那个"**。
    fn of(&self, tile: Tile) -> f64 {
        let seen = &self.visible;
        let left = 4 - seen[tile.id()] as i32;
        if left <= 0 {
            return 0.0; // 绝张
        }
        // 扣点子：点数不够门槛的牌**谁都胡不了**（点炮要 ≥6 点），绝对安全
        if let Some(risk) = &self.points
            && tile.points() < risk.min_deal_in
        {
            return 0.0;
        }
        let mut threat = 0.0;
        for o in &self.opps {
            if o.threat <= 0.0 {
                continue; // 这家没露牌姿，不打紧
            }
            let mut f = o.threat;
            if o.river[tile.id()] > 0 {
                // 他打过这张：他要么已经有别的听法，要么这张对他没用。
                // 我们的规则**没有振听**，所以不能算绝对安全，给个大折扣而不是零。
                f *= 0.4;
            } else if o.suji[tile.id()] {
                // 筋：他打过 r，两面听 r±3 的搭子就少了 —— 这是先验，不是逻辑，
                // 系数只能在自播里调，不能拍脑袋。
                f *= 0.65;
            }
            threat += f;
        }
        let threat = threat.min(1.6);
        if threat <= 0.0 {
            return 0.0; // 桌上没人像在等牌：只比效率，不自己吓自己
        }
        let mut d = base_danger(tile) * wall_factor(tile, seen);
        if seen[tile.id()] >= 2 {
            d *= 0.5; // 见过两张，安全不少
        }
        let mut d = d * threat;
        // 一包三：没报听的人打够门槛的牌，被胡要赔三家 —— 风险三倍
        if let Some(risk) = &self.points {
            d *= risk.payout;
        }
        d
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

/// 有几个对手已经报听（这个数在桌面上是公开的）。
fn declared_opponents(game: &Game, seat: usize) -> usize {
    game.players
        .iter()
        .filter(|p| p.seat != seat && p.declared)
        .count()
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

/// 这一手有多"难"：最优动作与次优动作的分数差，归一到 0~1。
///
/// 0 = 两个选择几乎一样（真犹豫），1 = 一眼就好（果断）。
///
/// 为什么单独算一遍而不是从 `choose_discard` 里带出来：`Choice` 是私有的，
/// 而这里只要"分差"这一个数，顺手把候选分数重算一遍比改一串签名安全。
/// **打分公式必须和 `choose_discard` 保持一致**，否则"难度"会和真实决策错位。
pub fn turn_confidence(
    game: &Game,
    seat: usize,
    persona: Persona,
    difficulty: Difficulty,
) -> Option<f64> {
    let pers = persona.params();
    let p = &game.players[seat];
    let meld_count = p.melds.len();
    let seen = game.seen_by();
    let danger_table = DangerTable::new(game, seat);
    let win_opts = game.win_opts();

    // 能胡/能报听/能杠：这是"定式手"，不犹豫
    if let Some(Pending::Turn { options, .. }) = &game.pending
        && (options.win || !options.kong.is_empty() || !options.declare_tiles.is_empty())
    {
        return Some(1.0);
    }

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
    let min_shanten = rough.iter().map(|(_, ev)| ev.shanten).min()?;

    let mut best = f64::NEG_INFINITY;
    let mut second = f64::NEG_INFINITY;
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
        let danger = danger_table.of(*tile);
        let qb = quemen_bonus(game, &p.hand, *tile);
        let reserve = if danger_table.points.is_some() && danger_table.threat_total() <= 0.0 {
            let min = danger_table.points.map(|r| r.min_deal_in).unwrap_or(6);
            if tile.points() >= min { 0.6 } else { -0.6 }
        } else {
            0.0
        };
        let score = pers.efficiency * full.ukeire as f64 * 0.35 + qb * 10.0 + reserve
            - pers.risk_weight * difficulty.risk_scale() * danger * 12.0;
        if score > best {
            second = best;
            best = score;
        } else if score > second {
            second = score;
        }
    }
    if !best.is_finite() {
        return None;
    }
    if !second.is_finite() {
        return Some(1.0); // 只有一个候选：没得选，也就没什么可犹豫的
    }
    // 归一：分数是"有效张 × 效率"量级（几十），先按最好那一手的规模缩放，
    // 再用 1-e^-x 压到 0~1 —— 线性除法的折扣太大，实测全挤在 0.0~0.2，
    // 等于"每一手都很难"，停顿就变成了新的定时器。
    let scale = 0.08 * best.abs() + 1.5;
    let conf = 1.0 - (-(best - second) / scale).exp();
    Some(conf.clamp(0.0, 1.0))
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
    let danger_table = DangerTable::new(game, seat);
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
        let danger = danger_table.of(*tile);
        let qb = quemen_bonus(game, &p.hand, *tile);
        // 扣点子：**点数低的牌是铁安牌**（点炮胡不了），别现在打掉 —— 留着以后防守。
        // 反过来，点数够门槛的牌现在没人报听时打掉最划算（打晚了就是三倍风险）。
        // 这一项只在"还没人报听"时起作用，威胁一上来就交给危险度表去算。
        let reserve = if danger_table.points.is_some() && danger_table.threat_total() <= 0.0 {
            let min = danger_table.points.map(|r| r.min_deal_in).unwrap_or(6);
            if tile.points() >= min {
                0.6 // 现在打掉：安全窗口
            } else {
                -0.6 // 留着：以后靠它
            }
        } else {
            0.0
        };

        // 向听数是硬门槛（上面已筛过），同向听时比有效牌，再扣危险度
        let score = pers.efficiency * full.ukeire as f64 * 0.35 + qb * 10.0 + reserve
            - pers.risk_weight * difficulty.risk_scale() * danger * 12.0;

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

    // **弃和**：桌上已经有人报听、自己还没听牌时，允许为"安全"退一步向听。
    //
    // 为什么必须有这一步：上面的循环只在**同向听**的候选里比危险度 —— 也就是说
    // 只要手里是一向听，它永远会往听牌冲，安全牌再安全也进不了候选。实测（1500 局）
    // 光有危险度表，"未报听点炮"只从 50.7% 降到 49.9%，因为 AI 根本没在防守。
    //
    // 门槛给得保守：有人报听、自己 ≥1 向听、性格不是"不怕死"的老炮，才考虑弃和。
    // 三个旋钮：威胁够高、自己够远、手上那张"效率选择"够危险，才值得弃和。
    // 全部量过（800 局一轮）：门槛放开（只看 threat>=1）时荒庄率从 8% 涨到 15% ——
    // 人人弃和，牌墙摸完都没人胡，比放铳更糟。
    // 鹰在"威胁还没到满"的时候就开始收手：它的弃和门槛比狐狸低一档，
    // 也就是早一步不冲。兔子根本不弃和（`use_ukeire` 是 false）。
    let fold_threat = match difficulty {
        Difficulty::Eagle => FOLD_THREAT * 0.8,
        _ => FOLD_THREAT,
    };
    if difficulty.use_ukeire()
        && pers.risk_weight * difficulty.risk_scale() >= FOLD_PERSONA_MIN_RISK
        && danger_table.threat_total() >= fold_threat
        && min_shanten >= 1
        && best.as_ref().is_some_and(|b| b.danger >= FOLD_TRIGGER)
    {
        let mut fold: Option<(Tile, f64, bool)> = None; // (牌, 代价, 是否退向听)
        for (tile, ev) in &rough {
            let delta = ev.shanten - min_shanten;
            if delta > 1 {
                continue;
            }
            let cost = danger_table.of(*tile) + 0.18 * delta as f64;
            if fold.as_ref().is_none_or(|(_, best, _)| cost < *best) {
                fold = Some((*tile, cost, delta > 0));
            }
        }
        if let Some((tile, cost, regressed)) = fold {
            return (
                Action::discard(tile),
                Some(Choice {
                    tile,
                    score: -cost,
                    eval: evaluate_discard(&p.hand, tile, meld_count, win_opts, Some(&seen), false),
                    danger: danger_table.of(tile),
                    ukeire: if regressed { 0 } else { -1 },
                }),
            );
        }
    }

    match best {
        // 极端情况（手里没有"能打"的候选）：优先打一张**没锁**的。
        //
        // 以前这里直接 `from_counts(&p.hand)[0]` —— 在太原立四里那张很可能正是
        // 立牌，引擎会拒绝（"听牌前不能打"），而 `ai_driver` 拿到 Err 只会 warn，
        // 之后既不重算也不重试：整局停在那里再也不动。
        None => {
            let t = candidates
                .first()
                .copied()
                .unwrap_or_else(|| majiang_core::tile::from_counts(&p.hand)[0]);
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
        let mut best_score = f64::MIN;
        for t in &opts.declare_tiles {
            let ev = evaluate_discard(&p.hand, *t, meld_count, win_opts, Some(&seen), true);
            // 报听之后手牌锁死，所以有效张数就是全部指望。
            //
            // 扣点子要再分一层：听口里"别人打出来也能胡"的那些（点数 ≥6）比"只能自摸"
            // 的那些（3~5 点）值钱得多 —— 前者点炮、自摸两条路都能赢。以前只数有效张，
            // 于是 AI 会挑一个"看着张数更多、但全靠自摸"的听口（用户 2026-11-23 定的
            // "AI 不懂点数门槛"就是这一条）。
            let score = match point_wait_split(game, &p.hand, *t, meld_count, win_opts, &seen) {
                Some((by_discard, self_only)) => by_discard as f64 * 2.0 + self_only as f64,
                None => ev.ukeire as f64,
            };
            if score > best_score {
                best_score = score;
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

/// 扣点子的听口分档：打掉 `discard` 之后，别人打出来能胡、只能自摸的各有多少张存活。
///
/// 番制返回 `None`（不分档，调用方退回"只数有效张"的老口径）。
fn point_wait_split(
    game: &Game,
    hand: &Counts,
    discard: Tile,
    meld_count: usize,
    win_opts: majiang_core::hand::WinOpts,
    seen: &Counts,
) -> Option<(i32, i32)> {
    let rules = &game.rules;
    if rules.scoring != majiang_core::rules::Scoring::Points {
        return None;
    }
    let min = rules.points.min_deal_in.max(1);
    let self_min = rules.points.self_draw_mult.max(1);
    let mut rest = *hand;
    rest[discard.id()] -= 1;
    let (mut by_discard, mut self_only) = (0, 0);
    for tile in winning_tiles(&rest, meld_count, win_opts, None) {
        let left = 4 - seen[tile.id()] as i32;
        if left <= 0 {
            continue;
        }
        if tile.points() >= min {
            by_discard += left; // 点炮、自摸都能胡
        } else if tile.points() * self_min >= min {
            self_only += left; // 只有自摸能胡
        }
    }
    Some((by_discard, self_only))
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

#[cfg(test)]
mod tests {
    use super::*;
    use majiang_core::engine::SeatSpec;
    use majiang_core::rules::Rules;

    fn game() -> Game {
        let seats: Vec<SeatSpec> = ["A", "B", "C", "D"]
            .iter()
            .map(|n| SeatSpec::new(*n))
            .collect();
        let mut g = Game::new(Rules::shanxi(), 7, seats, 0);
        g.start();
        g
    }

    /// 可见矩阵必须把自己手里那几张算进去 —— 我攥着两张五万，对家就不可能再有四张。
    ///
    /// 这是 `seen_by()` 和"危险度用的可见牌"的分界线：前者给有效张用（自己手牌另行相加），
    /// 后者给危险度用（自己手牌也算已知）。
    #[test]
    fn 可见矩阵包含自己的手牌() {
        let g = game();
        let seen = g.seen_by();
        let visible = visible_counts(&g, 0);
        let own: u8 = g.players[0].hand.iter().sum();
        assert!(own > 0);
        let diff: i32 = (0..TILE_TYPES)
            .map(|i| visible[i] as i32 - seen[i] as i32)
            .sum();
        assert_eq!(diff, own as i32, "差额应当正好是自己的手牌张数");
    }

    /// 壁：某张四张全见 → 含它的两面搭子不存在。
    #[test]
    fn 壁让相邻的牌变安全() {
        let tile = Tile::new(1); // 二万（0 是一万）
        let mut visible = [0u8; TILE_TYPES];
        let open = wall_factor(tile, &visible);
        // 三万（id 2）四张全见 → (3,4) 这个两面搭子搭不起来
        visible[2] = 4;
        let blocked = wall_factor(tile, &visible);
        assert!(blocked < open, "有壁应该更安全：{blocked} < {open}");
        // 四张全见的那张牌自己：绝对安全
        assert_eq!(wall_factor(Tile::new(2), &visible), 0.0);
    }

    /// 没人露牌姿时危险度是 0：开局不该自己吓自己（实测给底板会让缺门率掉 15 个点）。
    #[test]
    fn 没人报听就不算危险() {
        let mut g = game();
        for p in &mut g.players {
            p.declared = false;
            p.melds.clear();
        }
        let table = DangerTable::new(&g, 0);
        assert_eq!(table.threat_total(), 0.0);
        assert_eq!(table.of(Tile::new(4)), 0.0);
    }

    /// 扣点子：**点数不到门槛的牌，谁都胡不了** —— 危险度必须是 0，
    /// 哪怕桌上三家都报了听。
    #[test]
    fn 扣点子_五点以下绝对安全() {
        let seats: Vec<SeatSpec> = ["A", "B", "C", "D"]
            .iter()
            .map(|n| SeatSpec::new(*n))
            .collect();
        let mut g = Game::new(Rules::koudian(), 7, seats, 0);
        g.start();
        // 三家全报听：威胁拉满
        for p in g.players.iter_mut().skip(1) {
            p.declared = true;
        }
        let table = DangerTable::new(&g, 0);
        assert!(table.threat_total() > 0.0);
        // 1~5 点的牌：点炮胡不了，危险度 0
        for id in [0u8, 1, 2, 3, 4, 9, 10, 11, 12, 13] {
            let tile = Tile::new(id);
            assert!(tile.points() <= 5);
            assert_eq!(
                table.of(tile),
                0.0,
                "{} 只有 {} 点，胡不了",
                tile.name(),
                tile.points()
            );
        }
        // 6 点以上（含字牌 10 点）：危险度 > 0
        for id in [5u8, 8, 14, 17, 26, 27, 33] {
            let tile = Tile::new(id);
            assert!(tile.points() >= 6);
            assert!(
                table.of(tile) > 0.0,
                "{} 有 {} 点，别人能胡",
                tile.name(),
                tile.points()
            );
        }
    }

    /// 一包三：没报听的人打够门槛的牌，风险是平常的三倍；报了听就只赔自己一份。
    #[test]
    fn 扣点子_一包三是三倍风险() {
        let seats: Vec<SeatSpec> = ["A", "B", "C", "D"]
            .iter()
            .map(|n| SeatSpec::new(*n))
            .collect();
        let mut g = Game::new(Rules::koudian(), 7, seats, 0);
        g.start();
        g.players[1].declared = true;

        let tile = Tile::new(7); // 八万：8 点
        g.players[0].declared = false;
        let undeclared = DangerTable::new(&g, 0).of(tile);
        g.players[0].declared = true;
        let declared = DangerTable::new(&g, 0).of(tile);
        assert!(undeclared > declared, "没报听的风险要高");
        assert!(
            (undeclared / declared - 3.0).abs() < 1e-9,
            "一包三该正好是三倍：{undeclared} vs {declared}"
        );
    }

    /// 报听时优先挑"别人打出来也能胡"的听口，而不是张数更多但只能自摸的。
    #[test]
    fn 扣点子_报听优先点炮能胡的听口() {
        let seats: Vec<SeatSpec> = ["A", "B", "C", "D"]
            .iter()
            .map(|n| SeatSpec::new(*n))
            .collect();
        let mut g = Game::new(Rules::koudian(), 3, seats, 0);
        g.start();
        for p in &mut g.players {
            p.hand = [0u8; 34];
            p.melds.clear();
            p.declared = false;
            p.last_drawn = None;
            p.discards.clear();
        }
        // 14 张：123m 456m 789m 45p 9p + 1p  ？—— 造两手：
        // 打 9p 听 3/6p（6p 点炮可胡、3p 只能自摸）
        // 打 4p 听 5p/9p（9p 点炮可胡…… 不，得让两边差异明显）
        //
        // 手里的牌：123m 456m 789m 45p 99p + 3p
        //   打 99p 里的 9p？不行，那是将。
        // 简化：123m 456m 789m 45p 9p 9p + 东 —— 打东听 3/6p
        //       123m 456m 789m 4p 5p 9p 9p + 东 一样…… 换一张：
        // 用"打 5p 听 4p/7p"（4p 只能自摸、7p 点炮可胡）做对照，
        // 看引擎给的两个候选里 AI 会不会挑点炮能胡的那个。
        g.players[0].hand = [0u8; 34];
        for id in [0u8, 1, 2, 3, 4, 5, 6, 7, 8, 12, 13, 17, 17, 27] {
            g.players[0].hand[id as usize] += 1;
        }
        g.players[0].last_drawn = Some(Tile::new(27)); // 摸东风
        g.turn = 0;
        g.pending = Some(Pending::Turn {
            seat: 0,
            drawn: Some(Tile::new(27)),
            after_pong: false,
            after_kong: false,
            options: g.turn_options(0),
        });
        let action = choose_turn_action(&g, 0, Persona::Laochen, Difficulty::Fox);
        let Action::Discard { tile, declare } = action else {
            panic!("该报听，实际 {action:?}");
        };
        assert!(declare, "该报听");
        // 打东听 3p/6p：6p 点炮能胡、3p 只能自摸
        assert_eq!(tile, Tile::new(27), "该打东风（听 3/6 筒）");
        let (by_discard, self_only) =
            point_wait_split(&g, &g.players[0].hand, tile, 0, g.win_opts(), &g.seen_by()).unwrap();
        assert!(by_discard > 0, "点炮能胡的等张应该 > 0");
        assert!(self_only > 0, "3 筒那种只能自摸的等张也在");
        assert!(
            by_discard >= self_only,
            "这个局面点炮能胡的张数应该不少于只能自摸的：{by_discard} vs {self_only}"
        );
    }

    /// 报听那家打过的牌，对他就更安全（我们没有振听，所以是折扣不是零）。
    #[test]
    fn 打过这张牌就更安全() {
        let mut g = game();
        g.players[1].declared = true;
        let tile = Tile::new(4); // 五万
        g.players[1].discards.clear();
        g.players[1].discards.push(Tile::new(4));
        let danger = DangerTable::new(&g, 0).of(tile);

        g.players[1].discards.clear();
        g.players[1].discards.push(Tile::new(0)); // 换成打过一万
        let worse = DangerTable::new(&g, 0).of(tile);
        assert!(
            danger < worse,
            "他打过五万，五万应该更安全：{danger} < {worse}"
        );
    }

    /// 筋：他打过一万 → 四万是筋（两面听四万的 2-3 搭子，被"打过一"削掉一半概率）。
    #[test]
    fn 筋比生牌安全() {
        let mut g = game();
        g.players[1].declared = true;
        g.players[1].discards.clear();
        g.players[1].discards.push(Tile::new(0)); // 一万
        let suji = DangerTable::new(&g, 0).of(Tile::new(3)); // 四万
        g.players[1].discards.clear();
        g.players[1].discards.push(Tile::new(8)); // 九万
        let fresh = DangerTable::new(&g, 0).of(Tile::new(3));
        assert!(suji < fresh, "四万对打过一万的人该更安全：{suji} < {fresh}");
    }

    /// **不许偷看**：把对手的暗牌整副对调，AI 的弃牌必须一模一样。
    ///
    /// 这条比注释管用 —— 以前这里真的读过 `p.hand` 算向听，正是被"只在可见信息上
    /// 做决策"这件事逼出来的。
    #[test]
    fn 换掉对手暗牌不改变决策() {
        let g = game();
        assert!(matches!(g.pending, Some(Pending::Turn { seat: 0, .. })));
        let a = choose_turn_action(&g, 0, Persona::Susu, Difficulty::Fox);

        // Game 没实现 Clone：拿同一副牌重开一局，再对调两家暗牌
        let mut other = game();
        let (h1, h2) = (other.players[1].hand, other.players[2].hand);
        other.players[1].hand = h2;
        other.players[2].hand = h1;
        let b = choose_turn_action(&other, 0, Persona::Susu, Difficulty::Fox);
        assert_eq!(a, b, "对手暗牌换了，决策却变了 —— 有人在偷看");
    }
}
