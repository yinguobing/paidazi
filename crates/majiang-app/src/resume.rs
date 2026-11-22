//! 退出写盘 / 下次继续：把"当前这一局"存到磁盘。
//!
//! 引擎是确定性的（种子 + 动作序列 → 同一副牌），所以存的东西很小：牌谱 + 系列赛的账。
//! 格式故意和牌谱分开：牌谱是给人复现问题用的（只读、带指纹），这里还要带
//! 「第几局、庄家、余欠」这些跨局的东西。

use majiang_core::engine::Game;

use crate::replay::Record;

/// 存盘内容
#[derive(Clone, Debug, Default)]
pub struct Saved {
    pub record: Record,
    /// 系列赛：已经打了几局、庄家轮到谁、四家余欠
    pub round_no: u32,
    pub zhuang_done: usize,
    pub carry: [i32; 4],
    /// 已经打完了就不该"继续"
    pub match_over: bool,
}

/// 文件放哪：跟 `settings.conf` 同一个目录（Windows 上是 `%APPDATA%\majiang-3d`）。
pub fn path() -> Option<std::path::PathBuf> {
    crate::paths::config().map(|dir| dir.join("resume.json"))
}

/// 当前局面要不要存。
///
/// **一局打完也要存**（一将打完另说，那个由 `save_session` 直接清档）。
///
/// 之前这里是"打完就不存"，于是出现一个死循环：结算画面上退出 → 不写盘 →
/// 磁盘上留着**这一局中途**的旧存档 → 下次「继续对局」把你扔回同一局的中途 →
/// 打完再退出 → 又是那一份旧存档。用户："每次开局继续，都卡在同一局。"
///
/// 现在的语义是：磁盘上永远记着"打到哪儿了"。牌谱重放出来是 `Ended` 的话，
/// `table_from_saved` 会直接开下一局（见那里的说明）。
pub fn should_save(_game: &Game) -> bool {
    true
}

/// 把这一局写进磁盘。失败就算了（只读目录之类），游戏照常。
pub fn save(saved: &Saved) -> Option<std::path::PathBuf> {
    let path = path()?;
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let v = serde_json::json!({
        "version": 1,
        "record": saved.record.to_json(),
        "series": {
            "round_no": saved.round_no,
            "zhuang_done": saved.zhuang_done,
            "carry": saved.carry,
            "match_over": saved.match_over,
        }
    });
    let text = serde_json::to_string_pretty(&v).ok()?;
    // 原子写：写一半出事不能把上一份存档先截断（见 `paths::write_atomic`）
    crate::paths::write_atomic(&path, text.as_bytes()).ok()?;
    Some(path)
}

/// 读回来。文件不在 / 坏掉 / 版本不对 → None（当作没有存档）。
pub fn load() -> Option<Saved> {
    let path = path()?;
    let text = std::fs::read_to_string(path).ok()?;
    let v: serde_json::Value = serde_json::from_str(&text).ok()?;
    // 版本号以前是写了不读：新版本写的档被旧版本打开，字段对不上也能"继续"。
    // 现在只认 1 —— 以后的格式变了就改这个数，旧版本会老老实实说"没有存档"。
    if v.get("version")?.as_u64()? != 1 {
        return None;
    }
    let record = Record::from_json(v.get("record")?)?;
    // 先试着重放一遍：引擎行为变过 / 文件被改过就当没有存档
    record.replay().ok()?;
    // `series` 是同一版就开始写的，缺了就是文件坏了。以前这里 `unwrap_or(0)`，
    // 一份丢了字段的档会被当成"第 1 局、四家不欠账"接着打 —— 局数和分数当场倒退。
    let series = v.get("series")?;
    Some(Saved {
        record: record.clone(),
        // 后面这几个字段照旧给默认值：少一个 `match_over` 不该让整份档作废，
        // 但 `series` 这一层不能缺（缺了说明文件被截断/改坏了）。
        round_no: series.get("round_no").and_then(|x| x.as_u64()).unwrap_or(0) as u32,
        zhuang_done: series
            .get("zhuang_done")
            .and_then(|x| x.as_u64())
            .unwrap_or(0) as usize,
        carry: {
            let mut carry = [0i32; 4];
            if let Some(arr) = series.get("carry").and_then(|x| x.as_array()) {
                for (i, v) in arr.iter().take(4).enumerate() {
                    carry[i] = v.as_i64().unwrap_or(0) as i32;
                }
            }
            carry
        },
        match_over: series
            .get("match_over")
            .and_then(|x| x.as_bool())
            .unwrap_or(false),
    })
}

/// 删掉存档（"新开一局"、或者一将打完）
pub fn clear() {
    if let Some(path) = path() {
        let _ = std::fs::remove_file(path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use majiang_core::engine::SeatSpec;

    fn started() -> Game {
        let rules = majiang_core::rules::Rules::preset("shanxi").unwrap();
        let seats: Vec<SeatSpec> = crate::play::SEAT_NAMES
            .iter()
            .map(|n| SeatSpec::new(*n))
            .collect();
        let mut game = Game::new(rules, 7, seats, 0);
        game.start();
        game
    }

    #[test]
    fn 刚发完牌的局可以存() {
        // 只测判据，不碰真实配置目录：牌已经发了就该能继续（重放 0 步也是同一副牌）
        assert!(should_save(&started()), "刚发完牌的局应该能存");
    }

    /// 打完的一局**要**存：不存就是"结算画面退出 → 磁盘上留着这一局中途的旧档 →
    /// 下次继续又回到同一局"的死循环。是否"该继续"由 `table_from_saved` 判断
    /// （打完就直接开下一局）。
    #[test]
    fn 打完的局也要存() {
        let mut game = started();
        game.phase = majiang_core::engine::Phase::Ended;
        let ev = majiang_core::engine::Event {
            kind: majiang_core::engine::EventKind::Draw,
            seat: Some(0),
            tile: None,
            self_draw: true,
            replacement: false,
            kong_kind: None,
            from: None,
            reason: None,
        };
        game.log.push(ev.clone());
        game.log.push(ev);
        assert!(
            should_save(&game),
            "打完的一局必须还能存 —— 否则继续会回到旧档"
        );
    }
}
