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
        }
    }
}

/// 本机加的那几条规矩 —— **不是**旧引擎的配置项。
///
/// 跟 `fan` 分开放是有意的：`fan` 里的数字要跟旧 JS 引擎逐项对得上（corpus 重放
/// 和数值基线靠的就是它），而"这张桌子玩不玩某项"是本机的选择。
/// 混在同一个字段里的话，回放和真桌面只能靠环境变量分开，
/// 说不清那个数字到底是"预设写的"还是"本机开的"。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct HouseRules {
    /// 圈风刻（本圈那张风牌成刻）记几分；0 = 不算，跟旧引擎一致。
    /// 只认圈风，不做门风 —— 所以没有"门风刻"这一项。
    pub circle_wind: i32,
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
    /// 牌墙尾部留最后几墩不摸（`8` = 16 张）
    pub reserve_dun: u8,
    /// 每家起手张数（庄家多摸一张）
    pub deal_count: u8,
    /// 立四玩法：起手必须锁定的张数（太原为 4）
    pub locked_tiles: u8,
    /// 留给上层：这一局 AI 是否开思考
    pub thinking: bool,
    pub fan: FanValues,
    /// 本机规矩（旧引擎没有的那些），预设里一律关着
    pub house: HouseRules,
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
            reserve_dun: 8,
            deal_count: 13,
            locked_tiles: 0,
            thinking: false,
            fan: FanValues::default(),
            house: HouseRules::default(),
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

    /// 打开圈风刻（本机规矩）。`points` 是要记的番值，0 = 关。
    ///
    /// 预设里一律是 0（跟旧引擎一致），客户端按自家玩法盖上来 ——
    /// 这样"JS 预设有几分"和"这桌开不开"是两件事，回放和真桌面不会互相牵扯。
    pub fn with_circle_wind(mut self, points: i32) -> Self {
        self.house.circle_wind = points;
        self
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
/// 牌尾要留几张不许摸。
///
/// **跟开了几个杠无关。** 旧实现还带一条"每开一个杠多留 1 墩"，杠从牌尾补牌、
/// 多留 2 张，于是有杠的局面荒庄时桌上会剩 16 + 2×杠数 张 —— 用户 2026-11-18
/// 定的规矩是"无论有没有杠都只留 16 张"，所以那一档去掉了：杠照样从牌尾补，
/// 补掉的就补掉了，牌墙剩 16 张时该荒庄就荒庄。
pub fn reserve_tiles(rules: &Rules) -> usize {
    rules.reserve_dun as usize * 2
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

    /// 本机规矩不许混进预设：四个预设都要跟旧 JS 引擎一样（圈风关着）。
    ///
    /// corpus 重放和数值基线靠这条 —— 哪天有人"顺手"在预设里打开一项番，
    /// 这里先红。
    #[test]
    fn 预设不动本机规矩() {
        let off = HouseRules::default();
        assert_eq!(off.circle_wind, 0);
        for key in ["shanxi", "taiyuan", "yuci", "changzhi"] {
            let rules = Rules::preset(key).unwrap();
            assert_eq!(rules.house, off, "{key} 的本机规矩被动过");
        }
    }

    /// 圈风刻的番值由本机给：换个数就换个数，不是写死的 2。
    #[test]
    fn 本机可以自己定圈风刻值() {
        let rules = Rules::shanxi().with_circle_wind(3);
        assert_eq!(rules.house.circle_wind, 3);
        assert_eq!(rules.fan, FanValues::default(), "fan 不该被本机规矩带跑");
        assert_eq!(Rules::shanxi().with_circle_wind(0).house.circle_wind, 0);
    }

    /// 牌尾永远留 16 张 —— **有没有杠都一样**。
    ///
    /// 16 张是用户 2026-11-18 说的山西规矩："每一局结束时，必须保留牌墙尾部的
    /// 16 张牌"。以前抄的是旧版的 7 墩（14 张），少 2 张；再加上"每杠多留 1 墩"
    /// 那一档，有杠的局面又变成 16 + 2×杠数。现在两条都定了：8 墩、不随杠变。
    #[test]
    fn 牌尾永远留十六张() {
        let r = Rules::shanxi();
        assert_eq!(reserve_tiles(&r), 16, "8 墩 = 16 张");
        // 四个预设都走这条（其余三个是 `..Self::shanxi()`）
        for preset in [
            Rules::shanxi(),
            Rules::taiyuan(),
            Rules::yuci(),
            Rules::changzhi(),
        ] {
            assert_eq!(preset.reserve_dun, 8, "{} 的牌尾保留", preset.name);
            assert_eq!(reserve_tiles(&preset), 16, "{} 的牌尾张数", preset.name);
        }
    }
}
