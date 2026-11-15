//! 副露（碰、杠）。

use crate::tile::Tile;

/// 副露的种类。`Kong` 是别人打出来杠的（明杠），`Ankong` 是自己手里四张（暗杠），
/// `Added` 是"碰了之后再补一张"（补杠）。三者在算番上分了明杠 1 / 暗杠 2 两档。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MeldKind {
    Pong,
    Kong,
    Ankong,
    Added,
}

impl MeldKind {
    /// 旧引擎里的字符串形式，corpus 的指纹就按这个拼。
    pub fn type_str(self) -> &'static str {
        match self {
            MeldKind::Pong => "pong",
            MeldKind::Kong => "kong",
            MeldKind::Ankong => "ankong",
            MeldKind::Added => "added",
        }
    }

    /// 这组副露在"场上可见"里占几张。
    pub fn visible_tiles(self) -> u8 {
        match self {
            MeldKind::Pong => 3,
            MeldKind::Kong | MeldKind::Ankong | MeldKind::Added => 4,
        }
    }

    pub fn is_kong(self) -> bool {
        matches!(self, MeldKind::Kong | MeldKind::Ankong | MeldKind::Added)
    }
}

/// 一组副露。`from` 是那张牌从谁那儿来的（暗杠是自己）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Meld {
    pub kind: MeldKind,
    pub tile: Tile,
    pub from: usize,
}

impl Meld {
    pub fn new(kind: MeldKind, tile: Tile, from: usize) -> Self {
        Meld { kind, tile, from }
    }
}
