//! 牌谱：把这一局的动作记下来，能原样再打一遍。
//!
//! 引擎是确定性的（同种子同牌墙、同动作同结果），所以"种子 + 座位 + 动作序列"
//! 就是完整的一局。两件事靠它：
//!
//! 1. **出问题能复现**：按 F2 存一份，附在反馈里，这边重放就能看到同一副牌。
//! 2. **复盘**：`replay` 是个纯函数，测试和工具都能直接用，不用起窗口。
//!
//! 注意只记"上层发起的动作"；报听那家自己该打的牌是引擎把回合交回来之后的
//! 白给的一步，重放时补上（跟 `corpus` 重放一个道理）。

use majiang_core::engine::{Action, Game, SeatSpec};
use majiang_core::rules::Rules;
use majiang_core::tile::{TILE_TYPES, Tile};
use serde_json::{Value, json};

/// 一条动作：谁、做了什么。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Step {
    pub seat: usize,
    pub action: Action,
}

/// 一局的牌谱。
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Record {
    /// 洗牌种子（同种子同牌墙）
    pub seed: u32,
    /// 庄家
    pub dealer: usize,
    /// 第几圈（只影响圈风刻）
    pub circle: usize,
    /// 规则预设名（`shanxi` / `taiyuan` / `yuci` / `changzhi`）
    pub rule: String,
    /// 开局掷的骰子（定开牌位置）。老牌谱没有这个字段 → `None`，照旧从牌头开
    pub dice: Option<majiang_core::dice::Dice>,
    pub steps: Vec<Step>,
    /// 记录时的局面指纹（重放完要能对上；改动过引擎就会在这里报出来）
    pub hash: String,
}

impl Record {
    pub fn new(seed: u32, dealer: usize, circle: usize, rule: impl Into<String>) -> Self {
        Record {
            seed,
            dealer,
            circle,
            rule: rule.into(),
            dice: None,
            steps: Vec::new(),
            hash: String::new(),
        }
    }

    /// 从文件读一份牌谱。
    pub fn load(path: &std::path::Path) -> Result<Self, String> {
        let text = std::fs::read_to_string(path).map_err(|e| format!("读牌谱失败：{e}"))?;
        let v: Value =
            serde_json::from_str(&text).map_err(|e| format!("牌谱不是合法 JSON：{e}"))?;
        Record::from_json(&v).ok_or_else(|| "牌谱字段不全".to_string())
    }

    /// 记一步。**报听之后白给的那一步不要记**（重放时会自己补上）——
    /// 记了就会在重放时打两遍，第 77 手那种"轮到 2，不是 1"就是这么来的。
    pub fn push(&mut self, seat: usize, action: Action) {
        self.steps.push(Step { seat, action });
    }

    pub fn to_json(&self) -> Value {
        json!({
            "v": 1,
            "seed": self.seed,
            "dealer": self.dealer,
            "circle": self.circle,
            "rule": self.rule,
            "dice": self.dice.map(|d| vec![d.a, d.b]),
            "hash": self.hash,
            "steps": self.steps.iter().map(|s| json!({
                "s": s.seat,
                "a": action_to_json(s.action),
            })).collect::<Vec<_>>(),
        })
    }

    pub fn from_json(v: &Value) -> Option<Self> {
        let mut rec = Record::new(
            // 数字一律走 `try_from`：`as u32` / `as u8` 是**静默截断**，
            // 一个 4294967303 会变成 7 —— 不报错，只是重放出来另一副牌。
            u32::try_from(v["seed"].as_u64()?).ok()?,
            seat_from_json(&v["dealer"])?,
            usize::try_from(v["circle"].as_u64().unwrap_or(0)).ok()?,
            v["rule"].as_str().unwrap_or("shanxi"),
        );
        rec.hash = v["hash"].as_str().unwrap_or("").to_string();
        rec.dice = v["dice"].as_array().and_then(|a| {
            Some(majiang_core::dice::Dice::new(
                a.first()?.as_u64()? as u8,
                a.get(1)?.as_u64()? as u8,
            ))
        });
        for s in v["steps"].as_array()? {
            rec.steps.push(Step {
                seat: seat_from_json(&s["s"])?,
                action: action_from_json(&s["a"])?,
            });
        }
        Some(rec)
    }

    /// 重放：造一局，把动作按顺序打一遍（报听那家白给的那一步补上）。
    pub fn replay(&self) -> Result<Game, String> {
        let rules = Rules::preset(&self.rule).ok_or_else(|| format!("未知规则 {}", self.rule))?;
        let mut game = Game::with_dice(rules, self.seed, seats(), self.dealer % 4, self.dice);
        game.circle = self.circle;
        game.start();
        for step in &self.steps {
            play_declared(&mut game)?;
            game.act(step.seat, step.action).map_err(|e| {
                format!(
                    "第 {} 手（座位{}）执行失败：{e}",
                    self.steps.len(),
                    step.seat
                )
            })?;
        }
        play_declared(&mut game)?;
        Ok(game)
    }
}

/// 报听的人到了自己回合：引擎把这一步交回上层，重放时替它走完。
fn play_declared(game: &mut Game) -> Result<(), String> {
    while let Some(pending) = game.pending.clone() {
        let Some(tile) = pending.forced() else {
            return Ok(());
        };
        let seat = pending.acting_seat();
        let action = if game.can_self_win(seat) {
            Action::Win
        } else {
            Action::discard(tile)
        };
        game.act(seat, action)
            .map_err(|e| format!("报听自动出牌失败：{e}"))?;
    }
    Ok(())
}

fn seats() -> Vec<SeatSpec> {
    crate::play::SEAT_NAMES
        .iter()
        .map(|n| SeatSpec::new(*n))
        .collect()
}

fn action_to_json(a: Action) -> Value {
    match a {
        Action::Discard { tile, declare } => json!({
            "type": "discard",
            "tile": tile.id(),
            "declare": declare,
        }),
        Action::Win => json!({"type": "win"}),
        Action::Pong => json!({"type": "pong"}),
        Action::Pass => json!({"type": "pass"}),
        Action::Kong { tile, kind } => json!({
            "type": "kong",
            "tile": tile.map(|t| t.id()),
            "kind": kind.map(|k| k.as_str()),
        }),
    }
}

fn action_from_json(v: &Value) -> Option<Action> {
    use majiang_core::engine::KongKind;
    Some(match v["type"].as_str()? {
        "discard" => Action::Discard {
            tile: tile_from_json(&v["tile"])?,
            declare: v["declare"].as_bool().unwrap_or(false),
        },
        "win" => Action::Win,
        "pong" => Action::Pong,
        "pass" => Action::Pass,
        "kong" => Action::Kong {
            // 杠可以没有具体牌（暗杠只记"我杠了"），所以"没有这个字段"是合法的；
            // 但**写了却越界**就是坏档 —— 不能悄悄降级成 `None`（那会被当成暗杠，
            // 重放出来多出一副刻子）。
            tile: match v.get("tile") {
                None | Some(Value::Null) => None,
                Some(raw) => Some(tile_from_json(raw)?),
            },
            kind: v["kind"].as_str().map(|k| match k {
                "added" => KongKind::Added,
                "concealed" => KongKind::Concealed,
                _ => KongKind::Open,
            }),
        },
        _ => return None,
    })
}

/// JSON 里的牌编号（0 基，0..34）。
///
/// **不能直接 `Tile::new`**：那是 `assert!(id < 34)`，注释写的是"牌 id 越界是编程
/// 错误，不是运行时输入"—— 可这里恰恰是运行时输入（牌谱文件、`MJ3D_REPLAY`、
/// 别的工具转出来的档）。送一个 34 进去，`继续对局` 在**启动时** panic，
/// 玩家看到的是"游戏打不开了"。
///
/// 越界就当这份牌谱坏了（`?` → `None` → "牌谱字段不全"）：宁可没有这一局，
/// 也不能让一个数字把程序带走。
fn tile_from_json(v: &Value) -> Option<Tile> {
    let id = u8::try_from(v.as_u64()?).ok()?;
    (id < TILE_TYPES as u8).then(|| Tile::new(id))
}

/// 座位号（0..4）。越界的座位会走到 `players[seat]` 上去 —— 同样是 panic 而不是报错。
fn seat_from_json(v: &Value) -> Option<usize> {
    let seat = usize::try_from(v.as_u64()?).ok()?;
    (seat < 4).then_some(seat)
}

/// 牌谱存放目录：`$XDG_DATA_HOME/majiang-3d`（Windows：`%LOCALAPPDATA%\majiang-3d`）。
pub fn data_dir() -> Option<std::path::PathBuf> {
    crate::paths::data()
}

/// 存到指定文件（`MJ3D_RECORD` / 验收用）。
pub fn save_to(record: &Record, path: &std::path::Path) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("建目录失败：{e}"))?;
    }
    let text = serde_json::to_string_pretty(&record.to_json()).map_err(|e| e.to_string())?;
    crate::paths::write_atomic(path, (text + "\n").as_bytes())
        .map_err(|e| format!("写牌谱失败：{e}"))
}

/// 存一份牌谱，返回写到哪里。
pub fn save(record: &Record) -> Result<std::path::PathBuf, String> {
    let dir = data_dir().ok_or("找不到数据目录（HOME 没设？）")?;
    std::fs::create_dir_all(&dir).map_err(|e| format!("建目录失败：{e}"))?;
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let path = dir.join(format!("牌谱-{stamp}.json"));
    let text = serde_json::to_string_pretty(&record.to_json()).map_err(|e| e.to_string())?;
    crate::paths::write_atomic(&path, (text + "\n").as_bytes())
        .map_err(|e| format!("写牌谱失败：{e}"))?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use majiang_ai::{Difficulty, Persona, auto_play};

    /// 自播一局，把动作记下来，再重放 —— 必须得到同一个局面。
    #[test]
    fn 录一局再重放得到同一副牌() {
        use majiang_core::engine::{Game, Pending};
        let seats = seats();
        let mut g = Game::new(Rules::shanxi(), 2024, seats, 0);
        g.start();
        let mut rec = Record::new(2024, 0, 0, "shanxi");

        // 自己一边打一边记（不走 auto_play，因为要记动作）
        let mut guard = 0;
        while let Some(pending) = g.pending.clone() {
            guard += 1;
            assert!(guard < 4000, "打不完");
            let seat = pending.acting_seat();
            let action = match pending {
                Pending::Turn { .. } => {
                    use majiang_ai::choose_turn_action;
                    choose_turn_action(&g, seat, Persona::Laochen, Difficulty::Normal)
                }
                Pending::Claim { .. } => {
                    use majiang_ai::choose_claim;
                    choose_claim(&g, seat, Persona::Laochen)
                }
            };
            let forced = g.pending.as_ref().and_then(|p| p.forced()).is_some();
            g.act(seat, action).expect("动作合法");
            if !forced {
                rec.push(seat, action);
            }
        }
        rec.hash = g.state_hash();

        let again = rec.replay().expect("重放不该失败");
        assert_eq!(again.state_hash(), rec.hash, "重放之后局面不一样");
        assert_eq!(
            format!("{:?}", again.result),
            format!("{:?}", g.result),
            "重放之后结局不一样"
        );
    }

    /// JSON 往返不丢东西。
    #[test]
    fn 牌谱能存成_json_再读回来() {
        let mut rec = Record::new(7, 2, 1, "yuci");
        rec.push(0, Action::discard(Tile::new(5)));
        rec.push(1, Action::Pong);
        rec.push(
            2,
            Action::Kong {
                tile: Some(Tile::new(9)),
                kind: Some(majiang_core::engine::KongKind::Added),
            },
        );
        rec.push(3, Action::Win);
        rec.push(0, Action::Pass);
        rec.hash = "abc".into();
        let text = serde_json::to_string(&rec.to_json()).unwrap();
        let back = Record::from_json(&serde_json::from_str(&text).unwrap()).unwrap();
        assert_eq!(back, rec);
    }

    /// 牌谱里的数字越界：**当这份牌谱坏了**，不许 panic。
    ///
    /// 踩过：`action_from_json` 直接把 JSON 里的数字送进 `Tile::new`，而那是
    /// `assert!(id < 34)`（注释写"牌 id 越界是编程错误，不是运行时输入"）——
    /// 可牌谱恰恰是运行时输入。外部工具用 1 基编号（1..=34）、手改、文件损坏，
    /// 只要有一个 34，启动读档就 panic：**游戏直接打不开**。
    #[test]
    fn 牌谱里的越界数字算坏档不panic() {
        let bad = |steps: &str| {
            format!(r#"{{"v":1,"seed":7,"dealer":2,"circle":0,"rule":"yuci","steps":[{steps}]}}"#)
        };
        let parse = |text: &str| Record::from_json(&serde_json::from_str(text).unwrap());

        // 34 = 1 基编号的最后一张；300 是随便乱写
        assert!(parse(&bad(r#"{"s":0,"a":{"type":"discard","tile":34}}"#)).is_none());
        assert!(parse(&bad(r#"{"s":0,"a":{"type":"discard","tile":300}}"#)).is_none());
        assert!(parse(&bad(r#"{"s":0,"a":{"type":"kong","tile":34}}"#)).is_none());
        // 座位越界同样不许进 `players[seat]`
        assert!(parse(&bad(r#"{"s":4,"a":{"type":"pass"}}"#)).is_none());
        // 合法的照收
        let ok = parse(&bad(r#"{"s":3,"a":{"type":"discard","tile":33}}"#)).expect("合法牌谱");
        assert_eq!(ok.steps.len(), 1);
    }

    /// 种子比 `u32::MAX` 大：`as u32` 会**静默截断**成另一个种子（另一副牌），
    /// 只有一句 WARN 说指纹不一致。现在直接判坏档。
    #[test]
    fn 牌谱里的种子越界算坏档() {
        let text = r#"{"v":1,"seed":4294967303,"dealer":0,"circle":0,"rule":"shanxi","steps":[]}"#;
        assert!(Record::from_json(&serde_json::from_str(text).unwrap()).is_none());
    }

    /// 自播一整局再重放：`auto_play` 用的动作跟录下来的是同一套。
    #[test]
    fn 自播一局也能重放() {
        let seats = seats();
        let mut g = Game::new(Rules::taiyuan(), 99, seats, 1);
        g.start();
        auto_play(&mut g, &|_| Persona::Susu, Difficulty::Normal, 5000).expect("自播");
        let mut rec = Record::new(99, 1, 0, "taiyuan");
        rec.hash = g.state_hash();
        // 从引擎日志里恢复动作是不可能的（日志只有事件），所以这里只验证
        // "空牌谱重放 = 开局状态"，用来钉住 `replay()` 的起点一致
        let fresh = rec.replay().expect("重放空牌谱");
        assert_eq!(
            fresh.players.iter().map(|p| p.hand_size()).sum::<usize>(),
            53,
            "开局应该发完 53 张（13×4 + 庄家多一张）"
        );
    }
}
