//! 纯规则：牌、胡牌判定、对局状态机、算分。不依赖 Bevy，可在无窗口环境跑测试。

pub mod dice;
pub mod engine;
pub mod hand;
pub mod meld;
pub mod rng;
pub mod rules;
pub mod score;
pub mod tile;

pub use hand::*;
pub use meld::*;
pub use rules::*;
pub use tile::*;
