//! 牌的基础表示。34 种牌，每种 4 张，共 136 张（山西麻将无花牌）。
//!
//! id 编码：
//!   0..8   一万 .. 九万      (m = 万)
//!   9..17  一筒 .. 九筒      (p = 筒/饼)
//!  18..26  一条 .. 九条      (s = 条/索)
//!  27..33  东 南 西 北 中 发 白 (z = 字)
//!
//! 这套编号是从旧引擎原样搬过来的，`assets/faces` 里的牌面文件名前缀也是它。

use std::fmt;

/// 牌的种类数。
pub const TILE_TYPES: usize = 34;
/// 字牌的起始编号。
pub const HONOR_BASE: usize = 27;

/// 四个风牌的字面，顺序就是风序：东 南 西 北。
///
/// 圈、座位方位、"东圈"这种说法都从这里取 —— 以前 core 里算番写
/// `HONOR_BASE + circle`，app 里另有一份同样的字面表，各改各的迟早会错开。
pub const WIND_NAMES: [&str; 4] = ["东", "南", "西", "北"];

/// 第 `wind` 张风牌（0=东 1=南 2=西 3=北）。越界按北风处理。
pub const fn wind_tile(wind: usize) -> Tile {
    let w = if wind < 4 { wind } else { 3 };
    Tile::new((HONOR_BASE + w) as u8)
}

/// 34 种牌的计数数组。手牌、副露判定、向听计算都围着它转。
pub type Counts = [u8; TILE_TYPES];

pub const NAMES: [&str; TILE_TYPES] = [
    "一万", "二万", "三万", "四万", "五万", "六万", "七万", "八万", "九万", "一筒", "二筒", "三筒",
    "四筒", "五筒", "六筒", "七筒", "八筒", "九筒", "一条", "二条", "三条", "四条", "五条", "六条",
    "七条", "八条", "九条", "东风", "南风", "西风", "北风", "红中", "发财", "白板",
];

pub const SHORT: [&str; TILE_TYPES] = [
    "1m", "2m", "3m", "4m", "5m", "6m", "7m", "8m", "9m", "1p", "2p", "3p", "4p", "5p", "6p", "7p",
    "8p", "9p", "1s", "2s", "3s", "4s", "5s", "6s", "7s", "8s", "9s", "E", "S", "W", "N", "C", "F",
    "B",
];

/// 花色。缺门只看数牌三门，字牌不算一门。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Suit {
    Man,
    Pin,
    Sou,
    Honor,
}

impl Suit {
    pub const fn letter(self) -> char {
        match self {
            Suit::Man => 'm',
            Suit::Pin => 'p',
            Suit::Sou => 's',
            Suit::Honor => 'z',
        }
    }
}

/// 一张牌（按种类，不区分四张里的哪一张）。
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub struct Tile(u8);

impl Tile {
    /// 按编号造牌。编号越界直接 panic —— 牌 id 越界是编程错误，不是运行时输入。
    pub const fn new(id: u8) -> Self {
        assert!(id < TILE_TYPES as u8, "非法牌 id");
        Tile(id)
    }

    pub const fn id(self) -> usize {
        self.0 as usize
    }

    pub const fn suit(self) -> Suit {
        match self.0 {
            0..=8 => Suit::Man,
            9..=17 => Suit::Pin,
            18..=26 => Suit::Sou,
            _ => Suit::Honor,
        }
    }

    /// 数牌返回 1..9，字牌返回 0。
    pub const fn rank(self) -> u8 {
        if (self.0 as usize) < HONOR_BASE {
            (self.0 % 9) + 1
        } else {
            0
        }
    }

    /// 是不是字牌（东南西北中发白）。
    pub const fn is_honor(self) -> bool {
        self.0 as usize >= HONOR_BASE
    }

    pub const fn is_terminal(self) -> bool {
        !self.is_honor() && (self.rank() == 1 || self.rank() == 9)
    }

    /// 幺九牌：一九数牌 + 全部字牌。
    pub const fn is_terminal_or_honor(self) -> bool {
        self.is_honor() || self.is_terminal()
    }

    /// 这张牌的**点数** —— 扣点子按这个算钱：数牌按牌面（六筒 = 6 点），
    /// 风牌字牌一律 10 点（东南西北中发白）。
    pub const fn points(self) -> i32 {
        if self.is_honor() {
            10
        } else {
            self.rank() as i32
        }
    }

    /// 牌的完整中文名，例如 "五万"。
    pub fn name(self) -> &'static str {
        NAMES[self.id()]
    }

    /// 紧凑写法，例如 "5m"。调试和测试用。
    pub fn short(self) -> &'static str {
        SHORT[self.id()]
    }
}

impl fmt::Display for Tile {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

impl From<Tile> for u8 {
    fn from(t: Tile) -> u8 {
        t.0
    }
}

/// 完整牌墙：136 张，未洗。
pub fn full_wall() -> Vec<Tile> {
    let mut wall = Vec::with_capacity(136);
    for id in 0..TILE_TYPES as u8 {
        let tile = Tile::new(id);
        for _ in 0..4 {
            wall.push(tile);
        }
    }
    wall
}

/// 从牌列表生成 34 长度的计数数组。
pub fn to_counts(tiles: &[Tile]) -> Counts {
    let mut c = [0u8; TILE_TYPES];
    for t in tiles {
        c[t.id()] += 1;
    }
    c
}

/// 计数数组转回牌列表（升序）。
pub fn from_counts(counts: &Counts) -> Vec<Tile> {
    let mut out = Vec::new();
    for (id, &n) in counts.iter().enumerate() {
        for _ in 0..n {
            out.push(Tile::new(id as u8));
        }
    }
    out
}

/// 计数数组的总张数。
pub fn total(counts: &Counts) -> usize {
    counts.iter().map(|&n| n as usize).sum()
}

/// 计数数组的字符串形式，例如 "123m 456p 东东"。测试输出用。
pub fn counts_to_string(counts: &Counts) -> String {
    let mut parts: Vec<String> = Vec::new();
    for (suit, base) in [(Suit::Man, 0), (Suit::Pin, 9), (Suit::Sou, 18)] {
        let mut run = String::new();
        for i in 0..9 {
            for _ in 0..counts[base + i] {
                run.push((b'1' + i as u8) as char);
            }
        }
        if !run.is_empty() {
            run.push(suit.letter());
            parts.push(run);
        }
    }
    let honor_chars = ['东', '南', '西', '北', '中', '发', '白'];
    let mut honors = String::new();
    for (i, ch) in honor_chars.iter().enumerate() {
        for _ in 0..counts[HONOR_BASE + i] {
            honors.push(*ch);
        }
    }
    if !honors.is_empty() {
        parts.push(honors);
    }
    if parts.is_empty() {
        "(空)".to_string()
    } else {
        parts.join(" ")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 风牌编号和字面表要对得上：算番、方位字、"东圈"都从这里取。
    #[test]
    fn 风牌编号和字面对得上() {
        assert_eq!(wind_tile(0).name(), "东风");
        assert_eq!(wind_tile(1).name(), "南风");
        assert_eq!(wind_tile(2).name(), "西风");
        assert_eq!(wind_tile(3).name(), "北风");
        assert_eq!(wind_tile(4), wind_tile(3), "越界按北风");
        for (i, name) in WIND_NAMES.iter().enumerate() {
            assert!(
                wind_tile(i).name().starts_with(name),
                "{i} 号风对不上 {name}"
            );
        }
    }

    #[test]
    fn 牌墙_136_张每种_4_张() {
        let wall = full_wall();
        assert_eq!(wall.len(), 136);
        let c = to_counts(&wall);
        for (id, &n) in c.iter().enumerate() {
            assert_eq!(n, 4, "牌 {} 张数不对", id);
        }
    }

    #[test]
    fn 花色与序数() {
        assert_eq!(Tile::new(0).suit(), Suit::Man);
        assert_eq!(Tile::new(0).rank(), 1);
        assert_eq!(Tile::new(17).suit(), Suit::Pin);
        assert_eq!(Tile::new(26).suit(), Suit::Sou);
        assert_eq!(Tile::new(26).rank(), 9);
        assert_eq!(Tile::new(27).suit(), Suit::Honor);
        assert_eq!(Tile::new(27).rank(), 0);
        assert!(Tile::new(33).is_honor());
        assert_eq!(Tile::new(0).name(), "一万");
        assert_eq!(Tile::new(33).name(), "白板");
        assert_eq!(Tile::new(13).short(), "5p");
    }

    #[test]
    fn 计数往返() {
        let tiles = [Tile::new(0), Tile::new(0), Tile::new(33), Tile::new(13)];
        let c = to_counts(&tiles);
        assert_eq!(c[0], 2);
        assert_eq!(counts_to_string(&c), "11m 5p 白");
        assert_eq!(
            from_counts(&c),
            vec![Tile::new(0), Tile::new(0), Tile::new(13), Tile::new(33)]
        );
        assert_eq!(counts_to_string(&[0u8; TILE_TYPES]), "(空)");
    }
}
