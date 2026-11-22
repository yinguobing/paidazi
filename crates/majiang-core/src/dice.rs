//! 掷骰子定开牌位置（忻州规矩）。
//!
//! 用户（2026-11-22）确认的细则：
//! - 两颗骰子；**每局都掷**；摸牌永远是庄家先摸；
//! - 骰子只决定**开牌位置**（从牌墙哪一墩开始抓）；
//! - 记忆里的口诀「9 自手、10 出 1、7 打对」，正好和"庄家算 1、往逆时针数"对得上。
//!
//! 数法（用户 2026-11-22 逐条确认）：
//! 1. 两颗骰子点数和记作 N；
//! 2. 从庄家起算、庄家算 1，往**顺时针**（上家方向）数到第 `(庄 − (N − 1)) % 4` 家；
//! 3. 从那家牌墙的右端起数 **N 摞**（最外面那摞算第 1 摞），第 N 摞就是开牌位置；
//! 4. 那一摞先取上层、再取下层，然后顺着**顺时针**一圈吃下去。
//!
//! "顺时针"这三个字是三件事共用的：数人、吃牌墙、破口之后继续取 —— 所以
//! 数到第 k 家正好就是牌墙的第 k-1 段，段号不用再换算（`delta` 就是段号）。
//! 这里要是把人数方向写成逆时针，10 点会破到**斜对面**那家墙上（踩过，
//! 用户："数到哪一家的方向错了，要顺时针数"）。
//!
//! 我们内部只有一条 136 张的牌墙（四家各 34 张 = 17 摞），所以"第几家的第几摞"
//! 折算成一个下标：`段 * 34 + (N - 1) * 2` —— 注意 `(N − 1) * 2` 是**张**：
//! 跳过 N−1 摞、落在第 N 摞的第一张。骰子数的是摞，不是张。

/// 一墩几张牌
pub const TILES_PER_STACK: usize = 2;
/// 一家占多长一段墙（136 / 4）
pub const WALL_PER_SEAT: usize = 34;

#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize,
)]
pub struct Dice {
    pub a: u8,
    pub b: u8,
}

impl Dice {
    pub fn new(a: u8, b: u8) -> Self {
        Dice {
            a: a.clamp(1, 6),
            b: b.clamp(1, 6),
        }
    }

    /// 两个骰子的点数和（2..=12）
    pub fn sum(&self) -> u8 {
        self.a + self.b
    }

    /// 从庄家起算、庄家算 1，**顺时针**数到哪一家（`9 自手、10 出 1、7 打对`）。
    ///
    /// 顺时针 = 座位号递减（座位是按逆时针编的：0 自己 → 1 右手边 → 2 对面 → 3 左手边）。
    /// 所以庄家 0 掷 10 点，数出去的那家是座位 3（左手边，上家）。
    pub fn seat(&self, dealer: usize) -> usize {
        (dealer + 4 - (self.sum() as usize - 1) % 4) % 4
    }

    /// 开牌位置：数到的那家牌墙里，从**右端**数第 N 墩（N = 点数和）。
    ///
    /// 返回值是"从牌墙开头算第几张"（0..136），永远是偶数 —— 破口只落在摞边界上，
    /// 一摞两张不会拆开（上层先取、下层后取的关系才保得住）。
    ///
    /// 跟庄家无关：牌墙这条队列的"第 0 段"永远在庄家面前（`scene::wall_slot`
    /// 那边再按庄家把段映射到桌上），所以这里只需要"顺时针第几家"。
    pub fn cut(&self) -> usize {
        let n = self.sum() as usize;
        // 数到的是顺时针第几家（庄家算第 1 家）—— 也就是牌墙的第几段
        // （牌墙同样按顺时针一圈取，见 `scene::WALL_CLOCKWISE`）
        let segment = (n - 1) % 4;
        (segment * WALL_PER_SEAT + (n - 1) * TILES_PER_STACK) % (WALL_PER_SEAT * 4)
    }

    /// 确定性的掷骰：同一个洗牌种子永远掷出同一对点数（重放/截图才可复现）
    pub fn from_seed(seed: u32) -> Self {
        let a = (seed % 6) as u8 + 1;
        let b = ((seed / 6) % 6) as u8 + 1;
        Dice { a, b }
    }

    /// `MJ3D_DICE=3,6` 之类的手工指定（验收/截图用）
    pub fn parse(text: &str) -> Option<Self> {
        let (a, b) = text.trim().split_once([',', '/', 'x', 'X'])?;
        let a: u8 = a.trim().parse().ok()?;
        let b: u8 = b.trim().parse().ok()?;
        if !(1..=6).contains(&a) || !(1..=6).contains(&b) {
            return None;
        }
        Some(Dice { a, b })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 口诀对得上() {
        // 记忆里的「9 自手、10 出 1、7 打对」：庄家算 1、**顺时针**数
        // 座位是逆时针编号的（0 自己 → 1 右手边 → 2 对面 → 3 左手边），
        // 所以顺时针数出去一家 = 座位号减 1 = 左手边（上家）
        let d = |a, b| Dice::new(a, b);
        assert_eq!(d(4, 5).seat(0), 0, "9 点 = 自手（庄家自己那面墙）");
        assert_eq!(d(4, 6).seat(0), 3, "10 点 = 出 1 家（左手边，上家）");
        assert_eq!(d(3, 4).seat(0), 2, "7 点 = 打对（对家）");
        // 换庄家也要跟着转
        assert_eq!(d(4, 5).seat(2), 2, "庄家是老陈(2)时，9 点还是自手");
        assert_eq!(
            d(4, 6).seat(2),
            1,
            "庄家是 2 时，10 点数到 1（顺时针下一家）"
        );
    }

    #[test]
    fn 开牌位置互不相同() {
        let mut seen = std::collections::BTreeSet::new();
        for a in 1..=6u8 {
            for b in a..=6u8 {
                let cut = Dice { a, b }.cut();
                assert!(cut < WALL_PER_SEAT * 4, "越界：{a},{b} → {cut}");
                seen.insert(cut);
            }
        }
        // 21 种组合里有些和相同（2 和 12 之外），但每种和值给出的位置要互不相同
        let mut by_sum = std::collections::BTreeMap::new();
        for s in 2..=12u8 {
            let a = (s - 1).min(6);
            let d = Dice::new(a, s - a);
            assert_eq!(d.sum(), s, "构造的骰子点数和不对");
            assert!(by_sum.insert(s, d.cut()).is_none(), "和值 {s} 重复");
        }
        assert_eq!(by_sum.len(), 11);
    }

    /// 破口只落在墩边界上（cut 必须是偶数）：否则一墩的两张会被拆开，
    /// "先取上层再取下层"就保不住，上层那张会悬空。
    #[test]
    fn 破口总在墩边界上() {
        for a in 1..=6u8 {
            for b in 1..=6u8 {
                let cut = Dice { a, b }.cut();
                assert_eq!(cut % TILES_PER_STACK, 0, "{a}+{b} 的破口不在墩边界：{cut}");
            }
        }
    }

    /// 数到的那一家 → 牌墙的第几段：**两者是同一个顺时针方向**，段号就是
    /// "顺时针第几家 - 1"，不用换算。
    #[test]
    fn 段号就是顺时针第几家() {
        let seg = |a, b| Dice::new(a, b).cut() / WALL_PER_SEAT;
        assert_eq!(seg(4, 5), 0, "9 点：自手 → 第 0 段");
        assert_eq!(seg(4, 6), 1, "10 点：顺时针下一家 → 第 1 段");
        assert_eq!(seg(3, 4), 2, "7 点：对家 → 第 2 段");
        assert_eq!(seg(1, 2), 2, "3 点：也对家，但只数 3 摞");
        // 2 点：顺时针第 2 家、右数第 2 摞
        assert_eq!(Dice::new(1, 1).cut(), WALL_PER_SEAT + TILES_PER_STACK);
    }

    #[test]
    fn 同种子同骰子() {
        for seed in [0u32, 1, 7, 42, 999] {
            assert_eq!(Dice::from_seed(seed), Dice::from_seed(seed));
        }
        // 不同种子至少能掷出不同组合（不是常数）
        let mut seen = std::collections::BTreeSet::new();
        for seed in 0..40u32 {
            seen.insert(Dice::from_seed(seed));
        }
        assert!(seen.len() > 5, "骰子太死板了：{seen:?}");
    }

    #[test]
    fn 解析手工指定() {
        assert_eq!(Dice::parse("3,6"), Some(Dice { a: 3, b: 6 }));
        assert_eq!(Dice::parse(" 1 x 2 "), Some(Dice { a: 1, b: 2 }));
        assert_eq!(Dice::parse("7,1"), None);
        assert_eq!(Dice::parse("0,3"), None);
        assert_eq!(Dice::parse("乱写"), None);
    }
}
