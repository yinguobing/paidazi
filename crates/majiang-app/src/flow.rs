//! 桌面这一帧"处在什么阶段、谁允许动手"的**唯一来源**。
//!
//! 以前这件事被拆在七个地方表达：`Table.game.phase`（打没打完）、`Table.dirty`（要不要重摆）、
//! `Table.deal_busy`（发牌演完没有）、`Table.hold`（加载界面扣着没有）、
//! `RoundChange.busy()`（正在收桌）、`SettleView.switch`（正在换结算视图）、
//! `MenuLeave.active`（正在离场）。每个系统自己挑一两个来推，于是：
//!
//! - `dealing()` 本来是"发牌中别点"，又被当成"别出按钮""别让 AI 动"；
//! - 一个早退要挡三件事，改一处得在四个文件里找出口；
//! - 漏推一次就是"牌瞬间消失""按钮提前亮"这类 bug（2026-11-20 连着出了两个）。
//!
//! 现在：桌面自己的过渡（收桌 / 发牌）由 [`Flow`] 一个时间轴拥有，菜单离场和结算
//! 换视图各自还是局部状态；[`BoardGate`] 每帧从这些状态**算一次**，所有消费方
//! （输入、AI、按钮表、机关、筹码、重建、结算牌）都读它，不许再自己推断。

use bevy::prelude::*;

use crate::play::Table;
use crate::settle::SettleView;

/// 桌面这一段在演什么。只描述"看得见的那一层"，不描述引擎走到哪一步。
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Stage {
    /// 牌局进行中：引擎说了算。
    #[default]
    Idle,
    /// 停在主菜单（桌上可能摆着存档那一局）。
    Menu,
    /// 菜单离场：镜头在动，牌先收起来。
    Leaving,
    /// 换局收桌：旧牌正往台呢下面沉。
    Collecting,
    /// 发牌动画（含墙升起、停顿、飞牌）。
    Dealing,
    /// 结算两视图之间切换（牌河 ⇄ 成就牌）。
    Switching,
    /// 一局已结束：摊牌、结算牌、铜牌。
    Settling,
}

/// 桌面自己的过渡时间轴：一段一段演，一次只演一段。
///
/// 以前收桌是 `RoundChange.elapsed/total`，发牌是 `Table.deal_busy: Timer`，
/// 而且后者要手工加上前者的时长（`begin_round_change` 里 `set_duration(+0.75)`）——
/// 两个计时器各写一遍同一个节拍，改一处忘一处就是 bug。现在只有这一条时间轴：
/// 谁开始演，谁 `play(阶段, 时长)`；每帧 `advance` 推；到点把阶段交回 `Idle`，
/// 并在这一帧留下 `finished`，让收尾的系统（重建、翻面）知道自己该动了。
#[derive(Resource, Default, Debug, Clone, Copy)]
pub struct Flow {
    stage: Stage,
    /// 这一段已经演了多久
    t: f32,
    /// 这一段总共多长（秒，已按动画倍率缩放）
    dur: f32,
    /// 这一帧刚演完的阶段（只留一帧）
    finished: Option<Stage>,
    /// 这一帧刚开演的阶段（只留一帧）
    started: Option<Stage>,
    /// 见过的最新场景代次（换局就是它变了）
    pub seen_scene: Option<u32>,
}

impl Flow {
    /// 开始演一段。同帧再调会直接换段（旧的 `finished` 作废）。
    pub fn play(&mut self, stage: Stage, dur: f32) {
        self.stage = stage;
        self.t = 0.0;
        self.dur = dur.max(0.0);
        self.started = Some(stage);
        self.finished = None;
    }

    /// 造一个"已经见过某一代"的时间轴（安装牌局/测试用）。
    pub fn with_seen(scene: u32) -> Self {
        Self {
            seen_scene: Some(scene),
            ..Default::default()
        }
    }

    /// 停手（回到 Idle）。
    pub fn stop(&mut self) {
        if self.busy() {
            self.finished = Some(self.stage);
        }
        self.stage = Stage::Idle;
        self.t = 0.0;
        self.dur = 0.0;
    }

    pub fn stage(&self) -> Stage {
        self.stage
    }

    pub fn busy(&self) -> bool {
        self.stage != Stage::Idle
    }

    /// 0..1：这一段演到哪儿了。
    pub fn progress(&self) -> f32 {
        if self.dur <= 0.0 {
            1.0
        } else {
            (self.t / self.dur).clamp(0.0, 1.0)
        }
    }

    pub fn elapsed(&self) -> f32 {
        self.t
    }

    /// 推一帧；刚演完的那一段会留在 `finished` 里（下一帧被清掉）。
    pub fn advance_by(&mut self, dt: f32) {
        if !self.busy() {
            self.finished = None;
            self.started = None;
            return;
        }
        self.t += dt;
        if self.t >= self.dur {
            self.finished = Some(self.stage);
            self.stage = Stage::Idle;
            self.t = 0.0;
            self.dur = 0.0;
        }
    }

    /// 取走"这一帧刚演完"的阶段（只给一次）。
    pub fn take_finished(&mut self) -> Option<Stage> {
        self.finished.take()
    }

    /// 取走"这一帧刚开演"的阶段（只给一次）。
    pub fn take_started(&mut self) -> Option<Stage> {
        self.started.take()
    }
}

/// 每帧推一次时间轴（**唯一**的 tick）。排在两条游戏链之前。
pub fn advance(time: Res<Time>, mut flow: ResMut<Flow>) {
    flow.advance_by(time.delta_secs());
}

/// 桌子的门禁。**唯一的写者是 [`update_gate`]**；其他系统只读。
#[derive(Resource, Clone, Copy, Debug, PartialEq, Eq)]
pub struct BoardGate {
    pub stage: Stage,
    /// 能点牌、点机关（发牌/收桌/离场时不许）
    pub input: bool,
    /// 能出现动作按钮 / 机关动作面（同上，另外换视图时也先不换）
    pub actions: bool,
    /// 这一帧允许重建桌面（收桌那 0.75 s 不许 —— 旧牌还得留着往下沉）
    pub rebuild: bool,
    /// 桌上该不该有牌（离场那 0.9 s 收起来，入席后再摆）
    pub pieces: bool,
    /// 结算视图：false = 牌河，true = 成就牌
    pub plaques: bool,
    /// 赢家那侧的弃牌正往下沉（换到成就牌的那半段）
    pub sink: bool,
    /// 看成就牌时，赢家那侧的弃牌整排藏起来（`Some(seat)`）
    pub hide: Option<usize>,
}

impl Default for BoardGate {
    fn default() -> Self {
        Self {
            stage: Stage::Idle,
            input: true,
            actions: true,
            rebuild: true,
            pieces: true,
            plaques: false,
            sink: false,
            hide: None,
        }
    }
}

impl BoardGate {
    /// 牌局正常进行的那套门禁（测试里造默认值用）。
    pub fn open() -> Self {
        Self::default()
    }

    /// 菜单里、或者离场中：不许动手。
    pub fn interactive(&self) -> bool {
        self.input && self.actions
    }
}

/// 推导门禁的全部输入。抽出来是为了能纯函数测试。
#[derive(Clone, Copy, Debug)]
pub struct GateInput {
    pub in_menu: bool,
    pub leaving: bool,
    /// 离场之后**还是接着打这一局**（Esc 回菜单再点继续）：桌子原样留着，
    /// 只在"要开新局（会重新 install_game）"时把牌收掉。
    ///
    /// 用户 2026-11-20 报的："ESC 回菜单，再点继续，桌面上的牌瞬间消失，
    /// 镜头对准桌面停住之后牌又瞬间出现" —— 就是离场时无条件收桌造成的。
    pub resume: bool,
    /// 菜单里挂着一个"要新开的局"（点了新开一局/开始一局，还没 `install_game`）。
    ///
    /// 这一段桌面必须一直是空的：离场演完（`leave.active = false`）到状态切进 Play
    /// 之间还有一帧，那时 `in_menu` 已经成立、旧桌子还在 —— 门禁一放行，
    /// `sync_scene` 就把**上一局**整桌摆回来闪一下（用户 2026-11-20："新开一局，
    /// 镜头移到桌面，上一局牌一闪而过"）。
    pub fresh_pending: bool,
    pub collecting: bool,
    pub dealing: bool,
    pub switching: bool,
    pub ended: bool,
    pub hold: bool,
    pub plaques: bool,
    pub sink: bool,
    pub hide: Option<usize>,
}

/// 门禁的推导规则（纯函数）。改阶段语义只改这里。
pub fn derive(i: GateInput) -> BoardGate {
    let stage = if i.leaving {
        Stage::Leaving
    } else if i.in_menu {
        Stage::Menu
    } else if i.collecting {
        Stage::Collecting
    } else if i.dealing {
        Stage::Dealing
    } else if i.switching {
        Stage::Switching
    } else if i.ended {
        Stage::Settling
    } else {
        Stage::Idle
    };
    // 能动手的阶段：牌局进行中、一局结束（要能点赢家那侧换视图、点「继续」）、
    // 换视图（可以再点一下反向）。其余都在演动画，手先别动。
    let playable = matches!(stage, Stage::Idle | Stage::Settling | Stage::Switching);
    BoardGate {
        stage,
        input: playable && !i.hold,
        actions: playable && !i.hold,
        // 收桌那一段**不重建**：旧牌还要在桌上沉下去；离场要重建（把牌收干净）
        rebuild: stage != Stage::Collecting,
        // 离场要不要收桌：只有"这一走会换成另一局"才收（开新局）。
        // 接着打的那一路，牌得从菜单一路留到坐姿，镜头推过去时桌上一直有牌。
        // 另外"要新开一局"这段时间（含离场演完到切进 Play 的那一帧）也一直空着。
        pieces: !((i.leaving && !i.resume) || i.fresh_pending),
        plaques: i.plaques,
        sink: i.sink,
        hide: i.hide,
    }
}

/// 每帧算一次门禁。只写 [`BoardGate`] 一个资源。
pub fn update_gate(
    state: Option<Res<State<crate::AppState>>>,
    leave: Option<Res<crate::menu::MenuLeave>>,
    flow: Option<Res<Flow>>,
    view: Option<Res<SettleView>>,
    table: Option<Res<Table>>,
    fresh: Option<Res<crate::session::FreshGame>>,
    mut gate: ResMut<BoardGate>,
) {
    let in_menu = state
        .as_ref()
        .is_none_or(|s| *s.get() != crate::AppState::Play);
    let leaving = leave.as_ref().is_some_and(|l| l.active);
    let (collecting, dealing) = match flow.as_deref() {
        Some(f) => (f.stage() == Stage::Collecting, f.stage() == Stage::Dealing),
        None => (false, false),
    };
    let (hold, ended) = match table.as_deref() {
        Some(t) => (t.hold, t.game.phase == majiang_core::engine::Phase::Ended),
        None => (false, false),
    };
    // 新一局已经建好、发牌计划还挂着（收桌前 / 还没重建）：这段也不能动手。
    // 收桌那一段优先级更高，会盖住它。
    let dealing = dealing || table.as_deref().is_some_and(|t| t.deal.is_some());
    let (plaques, switching, sink) = match view.as_deref() {
        Some(v) => (
            v.plaques,
            v.switch.is_some(),
            crate::settle::discards_sinking(v),
        ),
        None => (false, false, false),
    };
    // 看成就牌时赢家那侧的弃牌要整排藏掉（判定在 settle 里，落在这里）
    let hide = match (ended, view.as_deref()) {
        (true, Some(v)) if v.plaques => table.as_deref().and_then(|t| {
            t.game.result.as_ref().map(|r| match r {
                majiang_core::engine::RoundResult::Win(w) => w.seat,
                majiang_core::engine::RoundResult::Draw => 0,
            })
        }),
        _ => None,
    };
    // 这一走会新开一局（`FreshGame`）→ 桌子要收干净再重摆；否则是接着打，桌子留着
    let fresh_pending = fresh.as_deref().is_some_and(|f| f.0);
    let resume = table.is_some() && !fresh_pending;
    let want = derive(GateInput {
        in_menu,
        leaving,
        resume,
        fresh_pending,
        collecting,
        dealing,
        switching,
        ended,
        hold,
        plaques,
        sink,
        hide,
    });
    if *gate != want {
        *gate = want;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input() -> GateInput {
        GateInput {
            in_menu: false,
            leaving: false,
            resume: false,
            fresh_pending: false,
            collecting: false,
            dealing: false,
            switching: false,
            ended: false,
            hold: false,
            plaques: false,
            sink: false,
            hide: None,
        }
    }

    /// 正常牌局：什么都能动。
    #[test]
    fn 牌局进行中全开() {
        let g = derive(input());
        assert_eq!(g.stage, Stage::Idle);
        assert!(g.interactive() && g.rebuild && g.pieces);
    }

    /// 发牌/收桌/离场：手不能动，但该演什么演什么。
    #[test]
    fn 演动画的阶段不许动手() {
        for stage in [
            GateInput {
                dealing: true,
                ..input()
            },
            GateInput {
                collecting: true,
                ..input()
            },
            GateInput {
                leaving: true,
                ..input()
            },
            GateInput {
                in_menu: true,
                ..input()
            },
        ] {
            let g = derive(stage);
            assert!(!g.interactive(), "{:?} 还让人动手", g.stage);
        }
    }

    /// 收桌那一段**不能重建**：旧牌还得留在桌上往下沉。
    #[test]
    fn 收桌时不许重建但牌还在() {
        let g = derive(GateInput {
            collecting: true,
            ..input()
        });
        assert_eq!(g.stage, Stage::Collecting);
        assert!(g.pieces, "收桌时牌要看得见（正在沉）");
        assert!(!g.rebuild, "收桌时重建等于把牌瞬间删掉");
    }

    /// 开新局的离场：要重建（把牌收干净），那一帧不该摆牌。
    #[test]
    fn 新开局的离场把桌子收干净() {
        let g = derive(GateInput {
            leaving: true,
            resume: false,
            ..input()
        });
        assert!(!g.pieces);
        assert!(g.rebuild, "离场要靠重建把牌收掉");
        assert!(!g.interactive());
    }

    /// 点了"新开一局"之后：从离场到切进 Play 之间，桌面一直是空的。
    #[test]
    fn 要新开一局时桌面一直空着() {
        let leaving = derive(GateInput {
            in_menu: true,
            leaving: true,
            fresh_pending: true,
            ..input()
        });
        assert!(!leaving.pieces, "离场要收干净");
        // 离场演完、还没切进 Play 的那一帧：仍在菜单里，但旧桌子不能摆回来
        let gap = derive(GateInput {
            in_menu: true,
            leaving: false,
            fresh_pending: true,
            ..input()
        });
        assert!(
            !gap.pieces,
            "切进 Play 之前那一帧不许把上一局摆回来（用户报的\"一闪而过\"）"
        );
    }

    /// **接着打的离场**（Esc 回菜单再点继续）：桌子一点都不许动。
    ///
    /// 用户 2026-11-20："ESC 回菜单，再点继续，桌面上的牌瞬间消失，镜头对准桌面
    /// 停止移动后，牌瞬间出现。" 以前离场无条件收桌，就是这一路。
    #[test]
    fn 接着打的离场不动桌子() {
        let g = derive(GateInput {
            leaving: true,
            resume: true,
            ..input()
        });
        assert!(g.pieces, "接着打的那一路，牌得从菜单一路留到坐姿");
        assert!(!g.interactive(), "镜头在动，手还是不能动");
    }

    /// 一局结束：能动（点赢家那侧换视图、点「继续」）。
    #[test]
    fn 结算时能动() {
        let g = derive(GateInput {
            ended: true,
            ..input()
        });
        assert_eq!(g.stage, Stage::Settling);
        assert!(g.interactive());
    }

    /// 加载界面扣着的时候谁都不许动。
    #[test]
    fn 加载扣着时不许动手() {
        let g = derive(GateInput {
            hold: true,
            ..input()
        });
        assert!(!g.interactive());
    }

    /// 优先级：收桌 > 发牌 > 换视图 > 结算。
    ///
    /// 收桌时 `deal_busy` 也是 Some（我们把它延长了），所以"收桌"必须赢，
    /// 否则会一边沉一边被当成在发牌。
    #[test]
    fn 阶段优先级() {
        let g = derive(GateInput {
            collecting: true,
            dealing: true,
            switching: true,
            ended: true,
            ..input()
        });
        assert_eq!(g.stage, Stage::Collecting);
        let g = derive(GateInput {
            dealing: true,
            switching: true,
            ended: true,
            ..input()
        });
        assert_eq!(g.stage, Stage::Dealing);
        let g = derive(GateInput {
            switching: true,
            ended: true,
            ..input()
        });
        assert_eq!(g.stage, Stage::Switching);
    }
}
