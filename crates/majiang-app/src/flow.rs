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
//! 现在只留一个 [`BoardGate`]：每帧由 [`update_gate`] 从上面那些状态**算一次**，
//! 所有消费方（输入、AI、按钮表、机关、筹码、重建、结算牌）都读它，不许再自己推断。
//! 新加一个阶段只改这一个文件。

use bevy::prelude::*;

use crate::motion::RoundChange;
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
        pieces: !i.leaving,
        plaques: i.plaques,
        sink: i.sink,
        hide: i.hide,
    }
}

/// 每帧算一次门禁。只写 [`BoardGate`] 一个资源。
pub fn update_gate(
    state: Option<Res<State<crate::AppState>>>,
    leave: Option<Res<crate::menu::MenuLeave>>,
    change: Option<Res<RoundChange>>,
    view: Option<Res<SettleView>>,
    table: Option<Res<Table>>,
    mut gate: ResMut<BoardGate>,
) {
    let in_menu = state
        .as_ref()
        .is_none_or(|s| *s.get() != crate::AppState::Play);
    let leaving = leave.as_ref().is_some_and(|l| l.active);
    let collecting = change.as_ref().is_some_and(|c| c.busy());
    let (dealing, hold, ended) = match table.as_deref() {
        Some(t) => (
            t.deal_busy.is_some(),
            t.hold,
            t.game.phase == majiang_core::engine::Phase::Ended,
        ),
        None => (false, false, false),
    };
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
    let want = derive(GateInput {
        in_menu,
        leaving,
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

    /// 离场要重建（把牌收干净），但那一帧不该摆牌。
    #[test]
    fn 离场时重建但不摆牌() {
        let g = derive(GateInput {
            leaving: true,
            ..input()
        });
        assert!(!g.pieces);
        assert!(g.rebuild, "离场要靠重建把牌收掉");
        assert!(!g.interactive());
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
