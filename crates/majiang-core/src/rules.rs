//! 规则配置。山西各地差异都收在这里，引擎只读配置，不写死。
//!
//! 默认值按"通用山西"取：136 张、不能吃、必须报听才能胡、
//! 缺门加分（不是硬条件）、一人胡牌即结束。

use crate::meld::Meld;
use crate::tile::Counts;

/// 缺门怎么算。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Quemen {
    /// 缺门加分，不缺也能胡（山西、太原）
    Bonus,
    /// 必须缺一门才能胡（榆次）
    Hard,
    /// 不算（长治推倒胡）
    Off,
}

/// 番值。来自 `rules.fan`，改配置就换地方规矩。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FanValues {
    pub quemen: i32,
    pub kong_open: i32,
    pub kong_closed: i32,
    pub dealer: i32,
    pub deal_in: i32,
    pub wait: i32,
    pub qinglong: i32,
    pub kong_flower: i32,
    /// 圈风刻（本圈那张风牌成刻）。本地规矩：只认圈风，不认门风。
    /// 默认 0 = 不计 —— 旧引擎（JS 那套）没有风的概念，默认关着，
    /// 客户端要把这一项打开才玩圈风（`mj3d` 里是 2 分）。
    pub circle_wind: i32,
}

impl Default for FanValues {
    fn default() -> Self {
        FanValues {
            quemen: 1,
            kong_open: 1,
            kong_closed: 2,
            dealer: 1,
            deal_in: 1,
            wait: 1,
            qinglong: 5,
            kong_flower: 1,
            circle_wind: 0,
        }
    }
}

/// 一套规则。字段名沿用旧引擎的 camelCase 转 snake_case，含义不变。
#[derive(Clone, Debug, PartialEq)]
pub struct Rules {
    pub name: &'static str,
    /// 张数（136，含字牌无花牌）
    pub deck: u16,
    pub allow_chow: bool,
    pub allow_pong: bool,
    pub allow_kong: bool,
    /// 必须报听才能胡（"上架"）
    pub must_declare_tenpai: bool,
    pub quemen: Quemen,
    pub seven_pairs: bool,
    pub thirteen_orphans: bool,
    pub hidden_hand_only: bool,
    /// 一人胡牌即结束
    pub win_ends_round: bool,
    /// 开杠从牌墙尾部补牌
    pub kong_back_draw: bool,
    /// 牌墙留最后几墩
    pub reserve_dun: u8,
    /// 每杠多留 1 墩
    pub kong_adds_reserve: bool,
    /// 每家起手张数（庄家多摸一张）
    pub deal_count: u8,
    /// 立四玩法：起手必须锁定的张数（太原为 4）
    pub locked_tiles: u8,
    /// 留给上层：这一局 AI 是否开思考
    pub thinking: bool,
    pub fan: FanValues,
}

impl Rules {
    /// 通用山西（默认）
    pub fn shanxi() -> Self {
        Rules {
            name: "山西麻将",
            deck: 136,
            allow_chow: false,
            allow_pong: true,
            allow_kong: true,
            must_declare_tenpai: true,
            quemen: Quemen::Bonus,
            seven_pairs: true,
            thirteen_orphans: false,
            hidden_hand_only: false,
            win_ends_round: true,
            kong_back_draw: true,
            reserve_dun: 7,
            kong_adds_reserve: true,
            deal_count: 13,
            locked_tiles: 0,
            thinking: false,
            fan: FanValues::default(),
        }
    }

    /// 太原立四
    pub fn taiyuan() -> Self {
        Rules {
            name: "太原立四",
            locked_tiles: 4,
            thirteen_orphans: false,
            seven_pairs: false, // 立四明确不存在七对
            ..Self::shanxi()
        }
    }

    /// 晋中榆次
    pub fn yuci() -> Self {
        Rules {
            name: "榆次麻将",
            quemen: Quemen::Hard, // 必须缺一门才可胡
            seven_pairs: true,
            thirteen_orphans: true,
            ..Self::shanxi()
        }
    }

    /// 长治推倒胡
    pub fn changzhi() -> Self {
        Rules {
            name: "长治推倒胡",
            quemen: Quemen::Off,
            // "推倒胡"就是成牌即胡 —— 不报听、不锁牌、不挑门。
            // 旧引擎曾经让这个预设继承了 mustDeclareTenpai: true，
            // 名字叫推倒胡，实际还得先报听，名不副实。
            must_declare_tenpai: false,
            seven_pairs: true,
            thirteen_orphans: true,
            ..Self::shanxi()
        }
    }

    /// 按 corpus 里的 `rule` 字段取预设。
    pub fn preset(key: &str) -> Option<Rules> {
        match key {
            "shanxi" => Some(Rules::shanxi()),
            "taiyuan" => Some(Rules::taiyuan()),
            "yuci" => Some(Rules::yuci()),
            "changzhi" => Some(Rules::changzhi()),
            _ => None,
        }
    }
}

/// 牌墙保留张数。杠越多留得越多（立四规则：1 杠 7 墩、2 杠 8 墩……）。
pub fn reserve_tiles(rules: &Rules, kong_count: usize) -> usize {
    let dun = rules.reserve_dun as usize
        + if rules.kong_adds_reserve {
            kong_count
        } else {
            0
        };
    dun * 2
}

/// 手牌（含副露）实际用了哪几门数牌，返回位掩码（bit0=万 bit1=筒 bit2=条）。
fn used_suits(hand_counts: &Counts, melds: &[Meld]) -> u8 {
    let mut mask = 0u8;
    for (i, &n) in hand_counts.iter().take(27).enumerate() {
        if n > 0 {
            mask |= 1 << (i / 9);
        }
    }
    for m in melds {
        if m.tile.id() < 27 {
            mask |= 1 << (m.tile.id() / 9);
        }
    }
    mask
}

/// 是否缺一门（三门数牌里只用了一到两门）。字牌不算一门。
pub fn is_quemen(hand_counts: &Counts, melds: &[Meld]) -> bool {
    (used_suits(hand_counts, melds).count_ones() as usize) <= 2
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 四个预设的关键参数() {
        assert_eq!(Rules::shanxi().quemen, Quemen::Bonus);
        assert_eq!(Rules::taiyuan().locked_tiles, 4);
        assert!(!Rules::taiyuan().seven_pairs);
        assert_eq!(Rules::yuci().quemen, Quemen::Hard);
        assert!(Rules::yuci().thirteen_orphans);
        assert!(!Rules::changzhi().must_declare_tenpai);
        assert_eq!(Rules::preset("changzhi").unwrap().name, "长治推倒胡");
        assert!(Rules::preset("nope").is_none());
    }

    #[test]
    fn 杠多留一墩() {
        let r = Rules::shanxi();
        assert_eq!(reserve_tiles(&r, 0), 14);
        assert_eq!(reserve_tiles(&r, 2), 18);
    }
}
