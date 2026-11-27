//! 给判断器看的牌桌消息（纯函数，能不起窗口直接测）。
//!
//! 从 `talk.rs` 拆出来（2026-11-26 检视 P1-11）：这一半只做"把牌桌翻译成人话"，
//! 不碰网络、不碰 Bevy。

use super::*;

/// 把一条事件写成一句话，喂给判断器。
pub(crate) fn event_line(
    table: &Table,
    ev: &majiang_core::engine::Event,
    seat: usize,
) -> Option<String> {
    use majiang_core::engine::EventKind as K;
    let who = judge_name(seat);
    let other = ev.from.map(judge_name);
    let tile = ev.tile.map(|t| t.name()).unwrap_or("");
    // 出牌要交代"这张生不生"：生张敢打才叫冒险。明面 = 河里 + 副露。
    let seen = ev
        .tile
        .map(|t| table.game.seen_by()[t.id()].saturating_sub(1))
        .unwrap_or(0);
    let line = match ev.kind {
        K::Discard => {
            if seen == 0 {
                format!("{who}打出一张{tile}（明面上头一回见，生张）")
            } else {
                format!("{who}打出一张{tile}（明面上此前见过 {seen} 张）")
            }
        }
        K::Pong => match other {
            Some(from) => format!("{who}碰了{from}的{tile}"),
            None => format!("{who}碰了{tile}"),
        },
        K::Kong => match other {
            Some(from) => format!("{who}杠了{from}的{tile}"),
            None => format!("{who}杠了{tile}"),
        },
        K::Declare => format!("{who}报听了"),
        K::Win if ev.self_draw => format!("{who}自摸胡了"),
        K::Win => match other {
            Some(from) => format!("{who}胡了{from}打出的{tile}"),
            None => format!("{who}胡了"),
        },
        K::Draw => return None,
        _ => return None,
    };
    Some(line)
}

/// 紧凑写法：`万 1559 · 筒 2357 · 条 1279 · 字 西西`，空的花色不写。
///
/// 2026-11-25 用户："牌河、手牌我们需要一个精简的表达方式，现在一条一条列出字符冗余。"
/// 一个字一张牌，同一个数字出现几次就是几张 —— 信息一点不丢，字符少一半以上。
pub(crate) fn compact(counts: &[u8; 34]) -> String {
    const HONORS: [char; 7] = ['东', '南', '西', '北', '中', '发', '白'];
    let mut groups: Vec<String> = Vec::new();
    for (base, suit) in [(0usize, '万'), (9, '筒'), (18, '条')] {
        let mut digits = String::new();
        for (rank, n) in counts[base..base + 9].iter().enumerate() {
            for _ in 0..*n {
                digits.push(char::from(b'1' + rank as u8));
            }
        }
        if !digits.is_empty() {
            groups.push(format!("{suit} {digits}"));
        }
    }
    let mut honors = String::new();
    for (i, ch) in HONORS.iter().enumerate() {
        for _ in 0..counts[27 + i] {
            honors.push(*ch);
        }
    }
    if !honors.is_empty() {
        groups.push(format!("字 {honors}"));
    }
    if groups.is_empty() {
        "（空）".to_string()
    } else {
        groups.join(" · ")
    }
}

/// 一张牌的紧凑写法（听口用）：`4条` / `东`。
pub(crate) fn compact_tile(t: Tile) -> String {
    const HONORS: [char; 7] = ['东', '南', '西', '北', '中', '发', '白'];
    match t.suit() {
        majiang_core::tile::Suit::Honor => HONORS[t.id() - 27].to_string(),
        _ => {
            let suit = ['万', '筒', '条'][t.id() / 9];
            format!("{}{suit}", t.rank())
        }
    }
}

/// 一堆牌按 34 种数一数。
pub(crate) fn counts_of(tiles: &[Tile]) -> [u8; 34] {
    let mut c = [0u8; 34];
    for t in tiles {
        c[t.id()] += 1;
    }
    c
}

/// 这一手的牌河：`玩家 万 9 筒 1 条 347 字 东南 · 老炮 …`。
pub(crate) fn river_compact(table: &Table) -> String {
    let total: usize = table.game.players.iter().map(|p| p.discards.len()).sum();
    if total == 0 {
        return "还没人打过".to_string();
    }
    (0..4)
        .map(|s| {
            let p = &table.game.players[s];
            if p.discards.is_empty() {
                format!("{} 还没打过", judge_name(s))
            } else {
                format!("{} {}", judge_name(s), compact(&counts_of(&p.discards)))
            }
        })
        .collect::<Vec<_>>()
        .join(" · ")
}

/// 第几巡：本局已经打出去多少张 ÷ 4 + 1。
pub(crate) fn turns(table: &Table) -> usize {
    let thrown: usize = table.game.players.iter().map(|p| p.discards.len()).sum();
    thrown / 4 + 1
}

/// 积分写法：`玩家 +8 · 老炮 -4 · 苏苏 0`。
pub(crate) fn score_pairs(round: impl Fn(usize) -> i32) -> String {
    (0..4)
        .map(|i| {
            let n = round(i);
            if n == 0 {
                format!("{} 0", judge_name(i))
            } else {
                format!("{} {:+}", judge_name(i), n)
            }
        })
        .collect::<Vec<_>>()
        .join(" · ")
}

/// 阶段 1：一局开始。
///
/// 2026-11-25 用户："第一阶段：牌局刚刚开始，可以携带上一局的信息，本局的固定不变
/// 信息，例如局数，谁坐庄，各玩家手头积分 —— 这些信息不需要每条 message 都带。"
pub(crate) fn opening(table: &Table, seat: usize, last_round: &str) -> String {
    let f = facts(table);
    let right: Vec<&'static str> = (1..4).map(|k| judge_name((seat + k) % 4)).collect();
    let (_, total) = crate::play::scores(table);
    let mut out = format!(
        "【开局】{} · 第 {} 局 · 庄家 {} · 牌墙 {} 张\n\
         【座次】你（{}）往右：{}\n\
         【积分】{}\n\
         【上一局】{}\n\
         【起手】{}",
        f.circle,
        f.round,
        judge_name(f.dealer),
        f.wall,
        judge_name(seat),
        right.join(" · "),
        score_pairs(|i| total[i]),
        last_round,
        compact(&table.game.players[seat].hand),
    );
    // 万一【开局】来晚了（判断器还在写上一局的结算），河里已经有的牌也得给出来，
    // 否则这几张牌在对话里就凭空消失了。
    if table.game.players.iter().any(|p| !p.discards.is_empty()) {
        out.push_str(&format!("\n【河】{}", river_compact(table)));
    }
    out
}

/// 阶段 2：行牌中的一步 —— 墙/巡、事件（加上此前漏发的变化）、我的牌、牌河。
pub(crate) fn step(table: &Table, seat: usize, event: &str, also: &str) -> String {
    let head = if also.is_empty() {
        event.to_string()
    } else {
        format!("{event}（另 {also}）")
    };
    format!(
        "【墙 {} · 第 {} 巡】{head}\n【我】{}\n【河】{}",
        table.game.drawable(),
        turns(table),
        compact(&table.game.players[seat].hand),
        river_compact(table),
    )
}

/// 一局怎么收的场：`老炮 自摸五万 · 七对 · 24 点`。
pub(crate) fn last_round_text(table: &Table) -> String {
    use majiang_core::engine::RoundResult;
    match &table.game.result {
        Some(RoundResult::Win(w)) => {
            let how = if w.self_draw {
                "自摸".to_string()
            } else {
                match w.from {
                    Some(f) => format!("胡了{}的{}", judge_name(f), w.tile.name()),
                    None => "胡了".to_string(),
                }
            };
            let fan = if w.fan.is_empty() {
                "平胡".to_string()
            } else {
                w.fan.iter().map(|f| f.name).collect::<Vec<_>>().join("、")
            };
            let bao = if w.bao_three { " · 一包三" } else { "" };
            format!(
                "{} {} {} · {} · {} 点{}",
                judge_name(w.seat),
                how,
                w.tile.name(),
                fan,
                w.base,
                bao
            )
        }
        Some(RoundResult::Draw) => "荒庄，牌墙摸完没人胡".to_string(),
        None => "无，本将第一局".to_string(),
    }
}

/// 阶段 3：一局打完 —— 摊牌 + 结算。
///
/// 2026-11-25 用户："第三阶段：牌局结束。各家摊牌，手牌透明，积分结算，各玩家可以
/// 自由发表评论。" 手牌全开是有意的：这时提示词里的听口禁令也解除了，
/// 说"你等的那张早没了"是复盘。
pub(crate) fn settle(table: &Table, seat: usize) -> String {
    use majiang_core::engine::RoundResult;
    let head = match &table.game.result {
        Some(RoundResult::Win(w)) => {
            let how = if w.self_draw {
                format!("自摸{}", w.tile.name())
            } else {
                match w.from {
                    Some(f) => format!("胡了{}的{}", judge_name(f), w.tile.name()),
                    None => "胡了".to_string(),
                }
            };
            let fan = if w.fan.is_empty() {
                "平胡".to_string()
            } else {
                w.fan.iter().map(|f| f.name).collect::<Vec<_>>().join("、")
            };
            let bao = if w.bao_three { " · 一包三" } else { "" };
            format!(
                "【本局结束】{} {} · {} · {} 点{}",
                judge_name(w.seat),
                how,
                fan,
                w.base,
                bao
            )
        }
        Some(RoundResult::Draw) => "【本局结束】荒庄，牌墙摸完了，没人胡".to_string(),
        None => "【本局结束】这一局没打完".to_string(),
    };
    let winner = match &table.game.result {
        Some(RoundResult::Win(w)) => Some(w.seat),
        _ => None,
    };
    let mut cards: Vec<String> = Vec::new();
    for s in 0..4 {
        let p = &table.game.players[s];
        let me = if s == seat { "（你）" } else { "" };
        let mut line = format!("{}{me} {}", judge_name(s), compact(&p.hand));
        if !p.melds.is_empty() {
            let melds: Vec<String> = p
                .melds
                .iter()
                .map(|m| match m.kind {
                    MeldKind::Pong => format!("碰{}", m.tile.name()),
                    MeldKind::Kong => format!("杠{}", m.tile.name()),
                    MeldKind::Added => format!("补杠{}", m.tile.name()),
                    MeldKind::Ankong => "暗杠".to_string(),
                })
                .collect();
            line.push_str(&format!("（{}）", melds.join("、")));
        }
        if winner == Some(s) {
            line.push_str("——胡");
        } else if p.declared {
            let waits = crate::hint::waits_of(&table.game, s);
            if waits.is_empty() {
                line.push_str("——报听了，等的牌没了");
            } else {
                let left: usize = waits.iter().map(|(_, n)| *n).sum();
                let names: Vec<String> = waits.iter().map(|(t, _)| compact_tile(*t)).collect();
                line.push_str(&format!("——听 {}（余 {left} 张）", names.join(" ")));
            }
        } else {
            line.push_str("——没报听");
        }
        cards.push(line);
    }
    let (now, total) = crate::play::scores(table);
    format!(
        "{head}\n【摊牌】{}\n【结算】本局 {} · 累计 {}",
        cards.join("\n　　　　"),
        score_pairs(|i| now[i]),
        score_pairs(|i| total[i]),
    )
}

/// 对 LLM 说话时怎么称呼某个座位（"你"在提示词里指的是说话人自己）。
pub(crate) fn judge_name(seat: usize) -> &'static str {
    if seat == 0 {
        // 2026-11-26 起座位 0 叫真名（开局输入，存在 settings.conf）。
        // 之前一律叫"玩家" —— 提示词里"玩家打出一张六筒"读起来像个占位符。
        crate::player::name()
    } else {
        SEAT_NAMES.get(seat).copied().unwrap_or("那家")
    }
}

pub(crate) fn facts(table: &Table) -> Facts {
    let (_, total) = crate::play::scores(table);
    let circle = ["东圈", "南圈", "西圈", "北圈"][table.game.circle.min(3)];
    Facts {
        round: table.series.round_no + 1,
        circle,
        dealer: table.game.dealer,
        wall: table.game.drawable(),
        seats: std::array::from_fn(|i| SeatFact {
            name: judge_name(i),
            declared: table.game.players[i].declared,
            melds: table.game.players[i].melds.len(),
            score: total[i],
        }),
    }
}

/// 谁来回你这句话：正在想牌的那家。
pub(crate) fn reply_seat(table: &Table) -> usize {
    if let Some(p) = &table.game.pending {
        let s = p.acting_seat();
        if s != 0 && s != 3 {
            return s;
        }
    }
    if let Some(s) = (1..3).find(|s| table.game.players[*s].declared) {
        return s;
    }
    1
}
