//! 牌局状态机。只管规则与流程，不含任何 AI 或界面逻辑。
//!
//! 驱动方式：引擎暴露 `pending`（现在等谁做什么），上层每拿到 pending 就
//! 要么问玩家、要么问 AI，然后 `act(seat, action)`。这样 AI 和真人可以自由替换。
//!
//! 一次动作返回**事件数组**，渲染层只订阅事件 —— 3D 里这个模式更值钱，
//! 动画、音效、AI 说话全部挂在事件上。

use std::collections::VecDeque;

use sha2::{Digest, Sha256};

use crate::hand::{WinOpts, is_winning, winning_tiles};
use crate::meld::{Meld, MeldKind};
use crate::rng::{Rng, shuffle};
use crate::rules::{Quemen, Rules, is_quemen};
use crate::score::{Fan, score_win};
use crate::tile::{Counts, TILE_TYPES, Tile, from_counts, full_wall, total};

pub const SEAT_NAMES: [&str; 4] = ["东", "南", "西", "北"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Idle,
    Turn,
    Claim,
    Ended,
}

impl Phase {
    pub fn as_str(self) -> &'static str {
        match self {
            Phase::Idle => "idle",
            Phase::Turn => "turn",
            Phase::Claim => "claim",
            Phase::Ended => "ended",
        }
    }
}

/// 杠的三种形态。明杠是从弃牌里拿的，暗杠是自己手里四张，补杠是"碰了再补一张"。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KongKind {
    Open,
    Concealed,
    Added,
}

impl KongKind {
    pub fn as_str(self) -> &'static str {
        match self {
            KongKind::Open => "open",
            KongKind::Concealed => "concealed",
            KongKind::Added => "added",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EventKind {
    Draw,
    Discard,
    Declare,
    Pong,
    Kong,
    RobKongWindow,
    Pass,
    Win,
    End,
}

impl EventKind {
    /// 旧引擎里的事件名，corpus 指纹按这个拼。
    pub fn as_str(self) -> &'static str {
        match self {
            EventKind::Draw => "draw",
            EventKind::Discard => "discard",
            EventKind::Declare => "declare",
            EventKind::Pong => "pong",
            EventKind::Kong => "kong",
            EventKind::RobKongWindow => "rob_kong_window",
            EventKind::Pass => "pass",
            EventKind::Win => "win",
            EventKind::End => "end",
        }
    }
}

/// 一个事件。`kind` 决定它是什么，其余字段按类型填。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Event {
    pub kind: EventKind,
    pub seat: Option<usize>,
    pub tile: Option<Tile>,
    pub self_draw: bool,
    pub replacement: bool,
    pub kong_kind: Option<KongKind>,
    pub from: Option<usize>,
    pub reason: Option<&'static str>,
}

impl Event {
    fn new(kind: EventKind) -> Self {
        Event {
            kind,
            seat: None,
            tile: None,
            self_draw: false,
            replacement: false,
            kong_kind: None,
            from: None,
            reason: None,
        }
    }

    fn at(mut self, seat: usize) -> Self {
        self.seat = Some(seat);
        self
    }

    fn with_tile(mut self, tile: Tile) -> Self {
        self.tile = Some(tile);
        self
    }

    fn with_from(mut self, from: usize) -> Self {
        self.from = Some(from);
        self
    }

    /// 指纹里每个事件压成一段，例如 "discard05" / "win05z"。
    pub fn hash_segment(&self) -> String {
        format!(
            "{}{}{}{}",
            self.kind.as_str(),
            self.seat.map(|s| s.to_string()).unwrap_or_default(),
            self.tile.map(|t| t.id().to_string()).unwrap_or_default(),
            if self.self_draw { "z" } else { "" }
        )
    }
}

/// 一家。`hand` 是 34 长度计数（不含副露），`locked` 是立四里起手锁定的牌。
#[derive(Clone, Debug)]
pub struct Player {
    pub seat: usize,
    pub name: String,
    pub hand: Counts,
    pub melds: Vec<Meld>,
    pub discards: Vec<Tile>,
    /// 报听（上架）
    pub declared: bool,
    /// 立四：起手锁定、听牌前不可打出的牌
    pub locked: Vec<Tile>,
    pub score: i32,
    pub last_drawn: Option<Tile>,
}

impl Player {
    pub fn hand_size(&self) -> usize {
        total(&self.hand)
    }
}

/// 轮到自己时可以做什么。`options` 决定 UI 上出现哪些按钮。
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TurnOptions {
    pub discard: bool,
    pub win: bool,
    /// 牌已经成了，但没报听不能胡 —— UI 要说明这一点
    pub win_undeclared: bool,
    pub declare: bool,
    pub declare_tiles: Vec<Tile>,
    pub kong: Vec<KongOption>,
    /// 报听之后手牌锁死：这一步只能打这一张。
    ///
    /// 引擎**不再**替报听的人出牌（`set_turn` 以前会连着摸打一整套）。
    /// 那样一次动作能把整局跑完，界面上只能看到"一顿然后终局"。
    /// 现在报听的人也走 `Pending::Turn`，只是选项被锁到唯一一张上，
    /// 上层可以一张一张演、一张一张念牌。
    pub forced: Option<Tile>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KongOption {
    pub tile: Tile,
    pub kind: KongKind,
}

/// 别人打牌之后，自己能做什么。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ClaimOptions {
    pub win: bool,
    pub pong: bool,
    pub kong: bool,
}

/// 现在等谁、等什么。
#[derive(Clone, Debug, PartialEq)]
pub enum Pending {
    Turn {
        seat: usize,
        drawn: Option<Tile>,
        after_pong: bool,
        after_kong: bool,
        options: TurnOptions,
    },
    Claim {
        seat: usize,
        from: usize,
        tile: Tile,
        rob_kong: bool,
        options: ClaimOptions,
    },
}

impl Pending {
    /// 现在**该谁动手**：`Turn` 是轮到他出牌，`Claim` 是被问"要不要碰/杠/胡"的那家。
    ///
    /// 想表达"轮到谁（回合）"请用 [`Pending::turn_seat`] —— 这两个语义不一样，
    /// 以前只有一个 `seat()`，结果界面把"被问的人"当成了"轮到的人"
    /// （上家一弃牌，能碰的下家先亮，见 `docs/PLAN.md` 26）。
    pub fn acting_seat(&self) -> usize {
        match self {
            Pending::Turn { seat, .. } | Pending::Claim { seat, .. } => *seat,
        }
    }

    /// **回合**落在谁身上：只有 `Turn` 有回合，`Claim`（询问窗）期间是 `None`。
    ///
    /// 界面上的"高亮谁"、"轮到谁思考"用这个，别用 `acting_seat`。
    pub fn turn_seat(&self) -> Option<usize> {
        match self {
            Pending::Turn { seat, .. } => Some(*seat),
            Pending::Claim { .. } => None,
        }
    }

    pub fn kind_str(&self) -> &'static str {
        match self {
            Pending::Turn { .. } => "turn",
            Pending::Claim { .. } => "claim",
        }
    }

    /// 轮到报听的人：这一步只能打这一张（`None` = 可以自己挑）。
    pub fn forced(&self) -> Option<Tile> {
        match self {
            Pending::Turn { options, .. } => options.forced,
            Pending::Claim { .. } => None,
        }
    }
}

/// 上层交给引擎的动作。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    /// 打出一张；`declare` = 同时报听
    Discard {
        tile: Tile,
        declare: bool,
    },
    /// 胡（自摸或点炮）
    Win,
    /// 杠。牌和对子由引擎推断（旧版踩过"客户端只发 type 和 tile"的坑）。
    Kong {
        tile: Option<Tile>,
        kind: Option<KongKind>,
    },
    Pong,
    Pass,
}

impl Action {
    pub fn discard(tile: Tile) -> Self {
        Action::Discard {
            tile,
            declare: false,
        }
    }

    pub fn declare(tile: Tile) -> Self {
        Action::Discard {
            tile,
            declare: true,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WinResult {
    pub seat: usize,
    pub self_draw: bool,
    pub from: Option<usize>,
    pub tile: Tile,
    pub hand: Vec<Tile>,
    pub melds: Vec<Meld>,
    pub after_kong: bool,
    /// 底分（番制是底分 + 番；扣点子是"点数 + 龙胡加分"，自摸已经翻过倍）
    pub base: i32,
    pub fan: Vec<Fan>,
    /// 一包三：点炮那家没报听、打出的又是够门槛的牌，**一个人赔三份**（扣点子的规矩）——
    /// 赢家收三份，另外两家不进不出。
    pub bao_three: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RoundResult {
    Win(WinResult),
    Draw,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GameError(pub String);

impl std::fmt::Display for GameError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for GameError {}

#[derive(Clone, Debug)]
struct ClaimEntry {
    seat: usize,
    options: ClaimOptions,
}

#[derive(Clone, Debug)]
pub struct SeatSpec {
    pub name: String,
}

impl SeatSpec {
    pub fn new(name: impl Into<String>) -> Self {
        SeatSpec { name: name.into() }
    }
}

/// 一局牌。
pub struct Game {
    pub rules: Rules,
    pub seats: Vec<SeatSpec>,
    pub wall: VecDeque<Tile>,
    pub dealer: usize,
    /// 现在打的是哪一圈：0=东 1=南 2=西 3=北。只影响算番（圈风刻），
    /// 不影响任何合法性和状态机。客户端在开新一局时设进来。
    pub circle: usize,
    pub turn: usize,
    pub phase: Phase,
    pub pending: Option<Pending>,
    pub last_discard: Option<(usize, Tile)>,
    pub log: Vec<Event>,
    pub result: Option<RoundResult>,
    /// 开局掷的骰子（定开牌位置用；`None` = 没掷，按旧行为从牌头开始）
    pub dice: Option<crate::dice::Dice>,
    pub round_ended: bool,
    pub players: Vec<Player>,
    claim_queue: Vec<ClaimEntry>,
    claim_index: usize,
    rob_kong: Option<(usize, Tile)>,
}

impl Game {
    /// 造一局。`seed` 决定洗牌，与旧引擎同 seed 同牌墙。
    pub fn new(rules: Rules, seed: u32, seats: Vec<SeatSpec>, dealer: usize) -> Self {
        Self::with_dice(rules, seed, seats, dealer, None)
    }

    /// 这一局的牌墙是从原序第几张开牌的（骰子定的开牌位置）。
    ///
    /// 牌墙已经按它左旋过了，所以引擎里的第 0 张就是这里的第 `wall_cut()` 张。
    /// 渲染那边用 `scene::wall_slot(index, dealer, cut)` 把"引擎里的第几张"
    /// 换算回桌面上的位置 —— 缺了这个偏移，牌会从庄家面前那段开始取，
    /// 骰子等于白掷（用户 2026-11-22："现在还是从牌墙的第一摞开始的"）。
    pub fn wall_cut(&self) -> usize {
        match self.dice {
            Some(d) => d.cut(),
            None => 0,
        }
    }

    /// 带骰子的开局：洗牌之后按骰子点数把牌墙"切"到开牌位置。
    ///
    /// 忻州规矩（用户 2026-11-22 确认）：两颗骰子、每局都掷、只定开牌位置，
    /// 摸牌永远是庄家先摸。切牌 = 把牌墙左旋 `dice.cut()` 张，
    /// 之后照旧从庄家起轮流摸。
    pub fn with_dice(
        rules: Rules,
        seed: u32,
        seats: Vec<SeatSpec>,
        dealer: usize,
        dice: Option<crate::dice::Dice>,
    ) -> Self {
        let mut wall = full_wall();
        let mut rng = Rng::new(seed);
        shuffle(&mut wall, &mut rng);
        if let Some(d) = dice {
            let cut = d.cut();
            wall.rotate_left(cut);
        }

        let players = seats
            .iter()
            .enumerate()
            .map(|(i, s)| Player {
                seat: i,
                name: s.name.clone(),
                hand: [0u8; TILE_TYPES],
                melds: Vec::new(),
                discards: Vec::new(),
                declared: false,
                locked: Vec::new(),
                score: 0,
                last_drawn: None,
            })
            .collect();

        Game {
            rules,
            seats,
            wall: wall.into(),
            dealer,
            circle: 0,
            turn: dealer,
            phase: Phase::Idle,
            pending: None,
            last_discard: None,
            log: Vec::new(),
            result: None,
            round_ended: false,
            players,
            claim_queue: Vec::new(),
            claim_index: 0,
            rob_kong: None,
            dice,
        }
    }

    /// 默认的四家：玩家在东，三个 AI。
    pub fn default_seats() -> Vec<SeatSpec> {
        vec![
            SeatSpec::new("你"),
            SeatSpec::new("下家"),
            SeatSpec::new("对家"),
            SeatSpec::new("上家"),
        ]
    }

    // --- 工具 -----------------------------------------------------------

    pub fn kong_count_total(&self) -> usize {
        self.players
            .iter()
            .map(|p| p.melds.iter().filter(|m| m.kind.is_kong()).count())
            .sum()
    }

    /// 牌尾保留几张不许摸。扣点子按"一杠留七垛、两杠留八垛"多留，其余几套固定。
    pub fn reserve(&self) -> usize {
        crate::rules::reserve_tiles_with_kongs(&self.rules, self.kong_count_total())
    }

    pub fn wall_remain(&self) -> usize {
        self.wall.len()
    }

    /// 摸牌区还能摸几张（扣除牌尾保留）。
    pub fn drawable(&self) -> usize {
        self.wall.len().saturating_sub(self.reserve())
    }

    /// 这张牌按这套规矩**够不够胡的点数门槛**。
    ///
    /// 扣点子：点炮要 ≥6 点；自摸点数翻倍再比（所以自摸 3 点够、2 点不够）。
    /// 番制几套没有门槛，一律放行。
    pub fn points_ok(&self, tile: Tile, self_draw: bool) -> bool {
        if self.rules.scoring != crate::rules::Scoring::Points {
            return true;
        }
        let min = self.rules.points.min_deal_in;
        if min <= 0 {
            return true;
        }
        let got = if self_draw {
            tile.points() * self.rules.points.self_draw_mult
        } else {
            tile.points()
        };
        got >= min
    }

    pub fn win_opts(&self) -> WinOpts {
        WinOpts {
            seven_pairs: self.rules.seven_pairs,
            thirteen_orphans: self.rules.thirteen_orphans,
        }
    }

    fn emit(&mut self, ev: Event) {
        self.log.push(ev);
    }

    /// 某家手牌 + 副露 + 场上可见牌，给 AI 与界面共用。
    ///
    /// 注意：与旧引擎一致，这里不区分"谁在看" —— 只统计已经打出来和亮出来的牌。
    pub fn seen_by(&self) -> Counts {
        let mut seen = [0u8; TILE_TYPES];
        for p in &self.players {
            for t in &p.discards {
                seen[t.id()] += 1;
            }
            for m in &p.melds {
                seen[m.tile.id()] += m.kind.visible_tiles();
            }
        }
        seen
    }

    pub fn hand_size(&self, seat: usize) -> usize {
        self.players[seat].hand_size()
    }

    // --- 开局 -----------------------------------------------------------

    pub fn start(&mut self) {
        for _ in 0..self.rules.deal_count {
            for k in 0..4 {
                let p = (self.dealer + k) % 4;
                let tile = self.wall.pop_front().expect("牌墙不够发牌");
                self.players[p].hand[tile.id()] += 1;
            }
        }
        // 庄家多摸一张。这张也算"刚摸到的"：界面靠它把多出来的那张单独摆到最右边，
        // 另外天胡时 `Action::Win` 要用 `last_drawn`（以前这里是 None，天胡会报错）。
        let tile = self.wall.pop_front().expect("牌墙不够发牌");
        let dealer = self.dealer;
        self.players[dealer].hand[tile.id()] += 1;
        self.players[dealer].last_drawn = Some(tile);

        // 立四：起手四张锁定
        if self.rules.locked_tiles > 0 {
            for p in self.players.iter_mut() {
                let tiles = from_counts(&p.hand);
                p.locked = tiles
                    .into_iter()
                    .take(self.rules.locked_tiles as usize)
                    .collect();
            }
        }

        self.phase = Phase::Turn;
        self.turn = self.dealer;
        self.set_turn(self.dealer, true);
    }

    // --- 回合 -----------------------------------------------------------

    /// 进入某家的回合。`already_drew` 表示手上已经多一张（开局庄家）。
    pub fn set_turn(&mut self, seat: usize, already_drew: bool) {
        self.turn = seat;

        if !already_drew {
            if self.drawable() == 0 {
                self.end_draw();
                return;
            }
            let tile = self.wall.pop_front().expect("牌墙空了");
            self.players[seat].hand[tile.id()] += 1;
            self.players[seat].last_drawn = Some(tile);
            self.emit(Event::new(EventKind::Draw).at(seat).with_tile(tile));
        }

        // 报听的人**也**要停在这里等一步动作（见 `TurnOptions::forced`）。
        // 以前这里直接替他摸打、甚至替他和牌，一次动作能跑完小半局：
        // 上层拿到的是一串日志，动画只能同一刻全演，看起来就是"断断续续"。
        self.begin_turn(seat, false, false);
    }

    /// 把回合停在这一家，等上层给一个动作。`options` 里已经写好了他能做什么。
    fn begin_turn(&mut self, seat: usize, after_pong: bool, after_kong: bool) {
        self.phase = Phase::Turn;
        self.turn = seat;
        let options = self.turn_options(seat);
        self.pending = Some(Pending::Turn {
            seat,
            drawn: self.players[seat].last_drawn,
            after_pong,
            after_kong,
            options,
        });
    }

    /// 该家此刻可以做什么。
    pub fn turn_options(&self, seat: usize) -> TurnOptions {
        let p = &self.players[seat];
        // 报听的人：手牌已经锁死，能做的只有"打刚摸的这张"和"自摸"。
        // 报听之后不能碰、不能杠、不能再报 —— UI 和 AI 都靠这个 `forced` 少猜一层。
        if p.declared {
            let mut opts = TurnOptions {
                discard: true,
                win: self.can_draw_win(seat),
                forced: self.forced_discard(seat),
                ..Default::default()
            };
            // 扣点子：报听之后不能碰、不能换牌，**但可以杠**（不能影响胡牌）。
            // 另外几套（立四/榆次/长治）报听就锁死，什么都不给。
            if self.rules.declared_can_kong && self.rules.allow_kong && self.drawable() > 0 {
                opts.kong = self.kong_options(seat);
            }
            return opts;
        }

        let mut opts = TurnOptions {
            discard: true,
            ..Default::default()
        };

        // 自摸必须"摸到了"：碰完之后接着出牌（`after_pong`）手里已经是 3n+2，
        // 牌形可能正好是成的，但那一张不是摸来的 —— 界面以前照样给一个「胡」按钮，
        // 点下去引擎报「自摸时没有摸到的牌」（长治那种不要求报听的规矩里看得见）。
        opts.win = self.can_draw_win(seat);

        if !opts.win
            && self.rules.must_declare_tenpai
            && !p.declared
            && p.hand_size() % 3 == 2
            && is_winning(&p.hand, p.melds.len(), self.win_opts())
        {
            // 牌已经成了，但这套规矩要先报听才能胡 —— 界面上得说明白，
            // 否则玩家只会看到"我有胡牌的样子，却只能报听"。
            opts.win_undeclared = true;
        }

        // 报听：选一张打出去之后听牌（只给**真能胡**的听，见 `live_declare_candidates`）
        let declare_tiles = self.live_declare_candidates(seat);
        if !declare_tiles.is_empty() {
            opts.declare = true;
            opts.declare_tiles = declare_tiles;
        }

        // 杠（手上四张或补杠）。牌尾只剩保留区时不给：
        // 补牌得从牌尾拿，拿完荒庄就只剩 15 张了（见 `kong_replacement`）。
        if self.rules.allow_kong && self.drawable() > 0 {
            opts.kong = self.kong_options(seat);
        }
        opts
    }

    /// 这一家现在能开哪些杠（暗杠 / 补杠）。报听之后也只给这些，不给碰。
    fn kong_options(&self, seat: usize) -> Vec<KongOption> {
        let p = &self.players[seat];
        let mut out = Vec::new();
        for (t, &n) in p.hand.iter().enumerate() {
            if n == 4 {
                out.push(KongOption {
                    tile: Tile::new(t as u8),
                    kind: KongKind::Concealed,
                });
            }
        }
        for m in &p.melds {
            if m.kind == MeldKind::Pong && p.hand[m.tile.id()] >= 1 {
                out.push(KongOption {
                    tile: m.tile,
                    kind: KongKind::Added,
                });
            }
        }
        out
    }

    /// 这一手能不能自摸：牌形成 + 规矩允许 + **确实摸到了一张**。
    ///
    /// 三个条件的入口只有这一处 —— `turn_options` 给界面看的是它，`act(Win)`
    /// 校验用的也是它，两边不会各判一套。
    pub fn can_draw_win(&self, seat: usize) -> bool {
        self.players[seat].last_drawn.is_some() && self.can_self_win(seat)
    }

    /// 报听之后唯一能打的那张：刚摸到的那张。
    ///
    /// 没有"刚摸的"（比如有人手工摆了一个局面）就退到手里最后一张 ——
    /// 以前 `set_turn` 里的自动出牌也是这么退的，别在这里换一套规矩。
    pub fn forced_discard(&self, seat: usize) -> Option<Tile> {
        let p = &self.players[seat];
        if !p.declared {
            return None;
        }
        p.last_drawn
            .or_else(|| from_counts(&p.hand).last().copied())
    }

    /// 现在能报听的话，可以从手里打哪几张。
    pub fn declare_candidates(&self, seat: usize) -> Vec<Tile> {
        if !self.rules.must_declare_tenpai {
            return Vec::new();
        }
        let p = &self.players[seat];
        if p.declared {
            return Vec::new();
        }
        if p.hand_size() % 3 != 2 {
            return Vec::new(); // 必须是 3n+2
        }

        let meld_count = p.melds.len();
        let mut out = Vec::new();
        let mut c = p.hand;
        for t in 0..TILE_TYPES {
            if c[t] == 0 {
                continue;
            }
            // 立四：报听必须从锁定牌里打出一张
            if self.rules.locked_tiles > 0 && !p.locked.iter().any(|x| x.id() == t) {
                continue;
            }
            c[t] -= 1;
            if !winning_tiles(&c, meld_count, self.win_opts(), None).is_empty() {
                out.push(Tile::new(t as u8));
            }
            c[t] += 1;
        }
        out
    }

    /// 报听时**该给玩家看**的那几张：牌形上听、而且按规矩真能胡。
    ///
    /// `declare_candidates` 只看牌形。硬缺门（榆次）这种规矩不在牌形里，
    /// 于是会冒出一条"牌形上听、实际永远胡不了"的听 —— AI 照着报，手牌当场锁死，
    /// 摸到什么都不能胡（200 局里 421 次报听，194 次是这种死手）。
    ///
    /// 这里不直接改 `declare_candidates`：它是 `Game::declare` 的**合法性**判据，
    /// 改了连旧牌谱里的报听都重放不出来（corpus #3 第 36 手就是这种）。
    /// 违规的报听留给引擎照收（老档能重放），但界面和 AI 只提供真能胡的。
    pub fn live_declare_candidates(&self, seat: usize) -> Vec<Tile> {
        let c = self.players[seat].hand;
        self.declare_candidates(seat)
            .into_iter()
            .filter(|tile| {
                let mut rest = c;
                rest[tile.id()] -= 1;
                self.has_live_wait(seat, &rest, self.players[seat].melds.len())
            })
            .collect()
    }

    /// 这手 3n+1 的牌里，有没有**按规矩真能胡**的等张。
    ///
    /// 牌形成立还不够：缺门硬条件（榆次）要拿"手牌 + 那张"再算一遍
    /// （`satisfies_win_rules` 看的是整手牌用了哪几门数牌）。
    pub fn has_live_wait(&self, seat: usize, hand13: &Counts, meld_count: usize) -> bool {
        let mut c = *hand13;
        for tile in winning_tiles(hand13, meld_count, self.win_opts(), None) {
            // 只有 1、2 点的等张在这套规矩里等于"听死"：点炮不够 6 点，
            // 自摸翻倍也不够 2×2=4 —— 这种等张不算活着（不能靠它报听）
            if !self.points_ok(tile, true) && !self.points_ok(tile, false) {
                continue;
            }
            c[tile.id()] += 1;
            let ok = self.satisfies_win_rules(seat, &c);
            c[tile.id()] -= 1;
            if ok {
                return true;
            }
        }
        false
    }

    /// 是否满足胡牌的全部条件（含缺门硬条件）。
    pub fn satisfies_win_rules(&self, seat: usize, hand_counts: &Counts) -> bool {
        let p = &self.players[seat];
        !(self.rules.quemen == Quemen::Hard && !is_quemen(hand_counts, &p.melds))
    }

    pub fn can_self_win(&self, seat: usize) -> bool {
        let p = &self.players[seat];
        if p.hand_size() % 3 != 2 {
            return false;
        }
        if self.rules.must_declare_tenpai && !p.declared {
            return false;
        }
        if !is_winning(&p.hand, p.melds.len(), self.win_opts()) {
            return false;
        }
        // 点数门槛（扣点子）：自摸 1、2 点不够 —— 门槛算的是**胡的那张牌**
        if let Some(tile) = p.last_drawn
            && !self.points_ok(tile, true)
        {
            return false;
        }
        self.satisfies_win_rules(seat, &p.hand)
    }

    /// 别人打出 tile，seat 能不能胡。
    pub fn can_win_on(&self, seat: usize, tile: Tile) -> bool {
        let p = &self.players[seat];
        if self.rules.must_declare_tenpai && !p.declared {
            return false;
        }
        if p.hand[tile.id()] >= 4 {
            return false;
        }

        // 点数门槛（扣点子）：别人打的牌不到 6 点不能胡
        if !self.points_ok(tile, false) {
            return false;
        }

        let mut c = p.hand;
        c[tile.id()] += 1;
        if !is_winning(&c, p.melds.len(), self.win_opts()) {
            return false;
        }
        self.satisfies_win_rules(seat, &c)
    }

    // --- 动作 -----------------------------------------------------------

    /// 执行一个动作。返回这次动作产生的事件；出错返回 GameError。
    pub fn act(&mut self, seat: usize, action: Action) -> Result<Vec<Event>, GameError> {
        let pending = self
            .pending
            .as_ref()
            .ok_or_else(|| GameError("当前没有等待中的操作".into()))?;
        if pending.acting_seat() != seat {
            return Err(GameError(format!(
                "轮到 {}，不是 {}",
                pending.acting_seat(),
                seat
            )));
        }

        let start_len = self.log.len();
        match pending.clone() {
            Pending::Turn { .. } => self.act_turn(seat, action)?,
            Pending::Claim { .. } => self.act_claim(seat, action)?,
        }
        Ok(self.log[start_len..].to_vec())
    }

    fn act_turn(&mut self, seat: usize, action: Action) -> Result<(), GameError> {
        // 这一步有没有被锁到唯一一张（报听的人）
        let forced = match &self.pending {
            Some(Pending::Turn { options, .. }) => options.forced,
            _ => None,
        };
        if let Some(only) = forced {
            match action {
                Action::Discard { tile, .. } if tile == only => {}
                Action::Win if self.can_self_win(seat) => {}
                other => {
                    return Err(GameError(format!(
                        "报听之后只能打 {} 或自摸，不能 {other:?}",
                        only.name()
                    )));
                }
            }
        }
        match action {
            Action::Discard { tile, declare } => {
                if declare {
                    self.declare(seat, tile)?;
                } else {
                    self.do_discard(seat, tile)?;
                }
                Ok(())
            }
            Action::Win => {
                // **裁判在这里**：能胡不能胡由引擎自己判，不看调用方是不是已经查过
                // `turn_options`。以前这里一路走到 `win()`，于是"没报听""牌根本不成形"
                // 的动作也会被当成胡牌收下 —— 规矩引擎当裁判这一条就整个作废了。
                if !self.can_draw_win(seat) {
                    let p = &self.players[seat];
                    return Err(GameError(if p.last_drawn.is_none() {
                        "自摸时没有摸到的牌".into()
                    } else if self.rules.must_declare_tenpai && !p.declared {
                        "这套规矩要先报听才能胡".into()
                    } else {
                        "这手牌不能自摸".into()
                    }));
                }
                let tile = self.players[seat]
                    .last_drawn
                    .ok_or_else(|| GameError("自摸时没有摸到的牌".into()))?;
                // 杠后补的那张自摸 = 杠上开花，番种靠这个 `after_kong`。
                // 以前这里写死 `false`，只有"报听自动胡"那条路走对了。
                let after_kong = matches!(
                    self.pending,
                    Some(Pending::Turn {
                        after_kong: true,
                        ..
                    })
                );
                self.win(seat, true, tile, None, after_kong, false);
                Ok(())
            }
            Action::Kong { tile, kind } => {
                // 牌尾只剩保留的那 16 张：杠出去也没牌可补，而且补牌会把保留区吃掉一张
                // （荒庄要剩 16 张，见 `kong_replacement`）。干脆不认这个动作。
                if self.drawable() == 0 {
                    return Err(GameError("牌墙只剩保留的 16 张，不能再开杠".into()));
                }
                // 补杠还是暗杠，能推断就别指望调用方传对 ——
                // 旧版客户端曾经只发 {type:'kong', tile}，于是补杠被当成暗杠，
                // 按钮点了没反应。有这门牌的碰、手里还剩一张，那只能是补杠。
                let tile = tile.ok_or_else(|| GameError("杠的动作缺少牌".into()))?;
                let p = &self.players[seat];
                let can_add = p
                    .melds
                    .iter()
                    .any(|m| m.kind == MeldKind::Pong && m.tile == tile)
                    && p.hand[tile.id()] >= 1;
                if kind == Some(KongKind::Added) || (kind.is_none() && can_add) {
                    self.added_kong(seat, tile)?;
                } else {
                    self.concealed_kong(seat, tile)?;
                }
                Ok(())
            }
            Action::Pass => Err(GameError("自己回合不能过".into())),
            Action::Pong => Err(GameError("自己回合不能碰".into())),
        }
    }

    /// 打出一张牌。
    pub fn do_discard(&mut self, seat: usize, tile: Tile) -> Result<(), GameError> {
        let locked_on = self.rules.locked_tiles > 0;
        let p = &self.players[seat];
        if p.hand[tile.id()] == 0 {
            return Err(GameError(format!("{} 手里没有 {}", p.name, tile.name())));
        }
        if locked_on && !p.declared && p.locked.contains(&tile) {
            return Err(GameError(format!("{} 是立牌，听牌前不能打", tile.name())));
        }

        let p = &mut self.players[seat];
        p.hand[tile.id()] -= 1;
        p.discards.push(tile);
        p.last_drawn = None;
        self.last_discard = Some((seat, tile));
        self.emit(Event::new(EventKind::Discard).at(seat).with_tile(tile));

        self.open_claims(seat, tile);
        Ok(())
    }

    /// 报听：打出这张并宣布听牌。
    fn declare(&mut self, seat: usize, tile: Tile) -> Result<(), GameError> {
        let allowed = self.declare_candidates(seat);
        if !allowed.contains(&tile) {
            return Err(GameError(format!("{} 报听之后不听牌", tile.name())));
        }
        let p = &mut self.players[seat];
        p.declared = true;
        self.emit(Event::new(EventKind::Declare).at(seat).with_tile(tile));
        self.do_discard(seat, tile)
    }

    /// 打牌之后开启碰/杠/胡的响应窗口。
    pub fn open_claims(&mut self, from_seat: usize, tile: Tile) {
        let mut queue: Vec<ClaimEntry> = Vec::new();

        // 胡的优先级最高，按逆时针顺序
        for k in 1..=3 {
            let seat = (from_seat + k) % 4;
            if self.can_win_on(seat, tile) {
                queue.push(ClaimEntry {
                    seat,
                    options: ClaimOptions {
                        win: true,
                        pong: false,
                        kong: false,
                    },
                });
            }
        }

        // 碰、杠（报听之后不能碰杠）
        if self.rules.allow_pong || self.rules.allow_kong {
            for k in 1..=3 {
                let seat = (from_seat + k) % 4;
                let p = &self.players[seat];
                if p.declared {
                    continue;
                }
                let pong = self.rules.allow_pong && p.hand[tile.id()] >= 2;
                let kong = self.rules.allow_kong && p.hand[tile.id()] >= 3;
                if !pong && !kong {
                    continue;
                }
                // 胡优先：已经在队列里的同一家不再重复问碰
                if let Some(existing) = queue.iter_mut().find(|q| q.seat == seat) {
                    existing.options.pong = pong;
                    existing.options.kong = kong;
                    continue;
                }
                queue.push(ClaimEntry {
                    seat,
                    options: ClaimOptions {
                        win: false,
                        pong,
                        kong,
                    },
                });
            }
        }

        if queue.is_empty() {
            self.set_turn((from_seat + 1) % 4, false);
            return;
        }

        self.phase = Phase::Claim;
        self.claim_queue = queue;
        self.claim_index = 0;
        let first = &self.claim_queue[0];
        self.pending = Some(Pending::Claim {
            seat: first.seat,
            from: from_seat,
            tile,
            rob_kong: false,
            options: first.options,
        });
    }

    fn act_claim(&mut self, seat: usize, action: Action) -> Result<(), GameError> {
        let (from, tile, options, rob) = match self.pending.clone() {
            Some(Pending::Claim {
                from,
                tile,
                options,
                rob_kong,
                ..
            }) => (from, tile, options, rob_kong),
            _ => return Err(GameError("当前不是响应阶段".into())),
        };

        match action {
            Action::Pass => {
                self.emit(Event::new(EventKind::Pass).at(seat));
                self.next_claim();
                Ok(())
            }
            Action::Win => {
                // 同一个道理：响应窗口里轮不到胡的动作也不收
                if !options.win {
                    return Err(GameError("这手牌胡不了".into()));
                }
                self.win(seat, false, tile, Some(from), false, rob);
                Ok(())
            }
            Action::Pong if options.pong => {
                let p = &mut self.players[seat];
                p.hand[tile.id()] -= 2;
                p.melds.push(Meld::new(MeldKind::Pong, tile, from));
                // 牌从弃牌堆里拿走
                let src = &mut self.players[from].discards;
                if src.last() == Some(&tile) {
                    src.pop();
                }
                self.emit(
                    Event::new(EventKind::Pong)
                        .at(seat)
                        .with_tile(tile)
                        .with_from(from),
                );
                self.last_discard = None;
                self.set_turn_for_pong(seat);
                Ok(())
            }
            Action::Kong { .. } if options.kong => {
                let p = &mut self.players[seat];
                p.hand[tile.id()] -= 3;
                p.melds.push(Meld::new(MeldKind::Kong, tile, from));
                let src = &mut self.players[from].discards;
                if src.last() == Some(&tile) {
                    src.pop();
                }
                let mut ev = Event::new(EventKind::Kong)
                    .at(seat)
                    .with_tile(tile)
                    .with_from(from);
                ev.kong_kind = Some(KongKind::Open);
                self.emit(ev);
                self.last_discard = None;
                self.kong_replacement(seat);
                Ok(())
            }
            other => Err(GameError(format!("非法响应: {:?}", other))),
        }
    }

    fn next_claim(&mut self) {
        let was_rob = match &self.pending {
            Some(Pending::Claim { rob_kong, .. }) => *rob_kong,
            _ => false,
        };
        let (from, tile) = match &self.pending {
            Some(Pending::Claim { from, tile, .. }) => (*from, *tile),
            _ => return,
        };

        self.claim_index += 1;
        if self.claim_index >= self.claim_queue.len() {
            if was_rob {
                // 没人抢杠，杠继续
                if let Some((seat, tile)) = self.rob_kong.take() {
                    self.finish_added_kong(seat, tile).ok();
                }
            } else {
                self.set_turn((from + 1) % 4, false);
            }
            return;
        }
        let next = self.claim_queue[self.claim_index].clone();
        self.pending = Some(Pending::Claim {
            seat: next.seat,
            from,
            tile,
            rob_kong: was_rob,
            options: next.options,
        });
    }

    /// 碰之后直接进入自己的出牌，不再摸牌。
    fn set_turn_for_pong(&mut self, seat: usize) {
        self.players[seat].last_drawn = None;
        self.begin_turn(seat, true, false);
    }

    fn concealed_kong(&mut self, seat: usize, tile: Tile) -> Result<(), GameError> {
        let p = &mut self.players[seat];
        if p.hand[tile.id()] != 4 {
            return Err(GameError("不是四张，不能暗杠".into()));
        }
        p.hand[tile.id()] -= 4;
        p.melds.push(Meld::new(MeldKind::Ankong, tile, seat));
        let mut ev = Event::new(EventKind::Kong).at(seat).with_tile(tile);
        ev.kong_kind = Some(KongKind::Concealed);
        self.emit(ev);
        self.kong_replacement(seat);
        Ok(())
    }

    /// 补杠。补杠的那张牌可以被别人抢杠胡，所以先开一个只收胡的响应窗口。
    pub fn added_kong(&mut self, seat: usize, tile: Tile) -> Result<(), GameError> {
        let has_meld = self.players[seat]
            .melds
            .iter()
            .any(|m| m.kind == MeldKind::Pong && m.tile == tile);
        if !has_meld {
            return Err(GameError("没有这组碰".into()));
        }
        if self.players[seat].hand[tile.id()] < 1 {
            return Err(GameError("手里没有这张，不能补杠".into()));
        }

        let mut queue: Vec<ClaimEntry> = Vec::new();
        for k in 1..=3 {
            let s = (seat + k) % 4;
            if self.can_win_on(s, tile) {
                queue.push(ClaimEntry {
                    seat: s,
                    options: ClaimOptions {
                        win: true,
                        pong: false,
                        kong: false,
                    },
                });
            }
        }

        if !queue.is_empty() {
            self.phase = Phase::Claim;
            self.rob_kong = Some((seat, tile));
            self.claim_queue = queue;
            self.claim_index = 0;
            let first = &self.claim_queue[0];
            self.pending = Some(Pending::Claim {
                seat: first.seat,
                from: seat,
                tile,
                rob_kong: true,
                options: first.options,
            });
            self.emit(
                Event::new(EventKind::RobKongWindow)
                    .at(seat)
                    .with_tile(tile),
            );
            return Ok(());
        }

        self.finish_added_kong(seat, tile)
    }

    /// 没人抢杠，补杠生效。
    fn finish_added_kong(&mut self, seat: usize, tile: Tile) -> Result<(), GameError> {
        let p = &mut self.players[seat];
        p.hand[tile.id()] -= 1;
        let meld = p
            .melds
            .iter_mut()
            .find(|m| m.kind == MeldKind::Pong && m.tile == tile)
            .ok_or_else(|| GameError("补杠状态丢失".into()))?;
        meld.kind = MeldKind::Added;
        let mut ev = Event::new(EventKind::Kong).at(seat).with_tile(tile);
        ev.kong_kind = Some(KongKind::Added);
        self.emit(ev);
        self.kong_replacement(seat);
        Ok(())
    }

    /// 杠之后从牌尾补一张。
    fn kong_replacement(&mut self, seat: usize) {
        // 看的是 `drawable()`（扣掉牌尾保留的 16 张），不是"牌墙有没有牌"。
        // 只判 `is_empty()` 的话，牌尾那 16 张会被杠吃掉一张 —— 荒庄时桌上只剩 15 张，
        // 而 `docs/RULES.md` 和 `claims.rs` 都要求"无论有没有杠都留 16 张"。
        if self.drawable() == 0 {
            self.end_draw();
            return;
        }
        let tile = self.wall.pop_back().expect("牌墙空了");
        self.players[seat].hand[tile.id()] += 1;
        self.players[seat].last_drawn = Some(tile);
        let mut ev = Event::new(EventKind::Draw).at(seat).with_tile(tile);
        ev.replacement = true;
        self.emit(ev);

        // 报听的人也一样停一步（`forced` 会把他锁到这张补牌上），
        // 不再在这里替他胡/替他打。
        self.begin_turn(seat, false, true);
    }

    // --- 结束 -----------------------------------------------------------

    fn win(
        &mut self,
        seat: usize,
        self_draw: bool,
        tile: Tile,
        from: Option<usize>,
        after_kong: bool,
        rob_kong: bool,
    ) {
        if !self_draw {
            self.players[seat].hand[tile.id()] += 1;
            let from_seat = from.expect("放铳必须有放铳的人");
            if rob_kong {
                // 抢杠：那张牌还在补杠那家的**手里**（杠还没生效，`finish_added_kong`
                // 没跑）。以前这里只会去牌河 pop，抢杠时那张不在那儿 —— 扣了个寂寞：
                // 赢家手里多一张、补杠那家手里还留着一张，一局从 136 变成 137。
                let hand = &mut self.players[from_seat].hand;
                if hand[tile.id()] > 0 {
                    hand[tile.id()] -= 1;
                }
            } else {
                let src = &mut self.players[from_seat].discards;
                if src.last() == Some(&tile) {
                    src.pop();
                }
            }
        }
        self.phase = Phase::Ended;
        self.round_ended = true;
        self.pending = None;

        let counts = self.players[seat].hand;
        let melds = self.players[seat].melds.clone();
        let detail = score_win(
            &counts,
            &melds,
            Some(tile),
            self_draw,
            seat,
            self.dealer,
            self.circle,
            after_kong,
            &self.rules,
        );
        // 一包三：没报听的人点出够门槛的炮，被报听的人胡了 —— 他一个人赔三家。
        // 已报听的人点炮不包（各付各的）。番制几套没有这条。
        let bao_three = !self_draw
            && self.rules.scoring == crate::rules::Scoring::Points
            && self.rules.points.bao_three
            && self.rules.points.min_deal_in > 0
            && tile.points() >= self.rules.points.min_deal_in
            && from.is_some_and(|f| !self.players[f].declared);
        let result = WinResult {
            seat,
            self_draw,
            from: if self_draw { None } else { from },
            tile,
            hand: from_counts(&counts),
            melds,
            after_kong,
            base: detail.base,
            fan: detail.fan,
            bao_three,
        };
        let mut ev = Event::new(EventKind::Win).at(seat).with_tile(tile);
        ev.self_draw = self_draw;
        self.emit(ev);
        self.result = Some(RoundResult::Win(result));
        self.apply_scores();
    }

    fn end_draw(&mut self) {
        self.phase = Phase::Ended;
        self.round_ended = true;
        self.pending = None;
        let mut ev = Event::new(EventKind::End);
        ev.reason = Some("荒庄");
        self.emit(ev);
        self.result = Some(RoundResult::Draw);
    }

    fn apply_scores(&mut self) {
        let result = match &self.result {
            Some(RoundResult::Win(w)) => w.clone(),
            _ => return,
        };
        let (seat, base, self_draw, from) =
            (result.seat, result.base, result.self_draw, result.from);
        let bao = result.bao_three;

        if self_draw {
            // 自摸：三家各付一份
            for i in 0..4 {
                if i == seat {
                    continue;
                }
                self.players[i].score -= base;
                self.players[seat].score += base;
            }
        } else if let Some(from) = from {
            if bao {
                // 一包三：点炮那家一个人掏三份，**三份都进赢家**。
                //
                // 「帮另外两家出钱」说的是这个意思：另外两家这局不掏也不进 —— 他们本来
                // 该付的那两份由点炮的替他们付给赢家。以前这里把 base 分别加到了另外
                // 两家账上（他们白赚一份、赢家只拿一份），2026-12-02 玩家报的 bug。
                self.players[from].score -= base * 3;
                self.players[seat].score += base * 3;
            } else {
                // 点炮或抢杠：放铳的那家一个人付
                self.players[from].score -= base;
                self.players[seat].score += base;
            }
        }
    }

    // --- 指纹 -----------------------------------------------------------

    /// 整局状态的 SHA256 前 12 位。与旧引擎 `export-corpus.mjs` 的 `stateHash` 逐字节一致。
    ///
    /// 覆盖：牌墙张数、四家的手牌计数、副露、弃牌、报听状态，加上最近 8 个事件。
    pub fn state_hash(&self) -> String {
        let mut parts: Vec<String> = Vec::new();
        parts.push(self.wall.len().to_string());
        parts.push(total(&self.players[0].hand).to_string());
        for p in &self.players {
            parts.push(
                p.hand
                    .iter()
                    .map(|n| n.to_string())
                    .collect::<Vec<_>>()
                    .join(","),
            );
            parts.push(
                p.melds
                    .iter()
                    .map(|m| format!("{}{}", m.kind.type_str(), m.tile.id()))
                    .collect::<Vec<_>>()
                    .join("|"),
            );
            parts.push(
                p.discards
                    .iter()
                    .map(|t| t.id().to_string())
                    .collect::<Vec<_>>()
                    .join(","),
            );
            parts.push(if p.declared { "T" } else { "F" }.to_string());
        }
        let tail = if self.log.len() > 8 {
            &self.log[self.log.len() - 8..]
        } else {
            &self.log[..]
        };
        let evs = tail
            .iter()
            .map(|e| e.hash_segment())
            .collect::<Vec<_>>()
            .join(";");
        let payload = format!("{}##{}", parts.join("#"), evs);
        let digest = Sha256::digest(payload.as_bytes());
        let hex = digest
            .iter()
            .map(|b| format!("{:02x}", b))
            .collect::<String>();
        hex[..12].to_string()
    }
}
