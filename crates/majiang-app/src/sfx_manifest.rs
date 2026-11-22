//! 音效清单 —— **由 `tools/sfx-import.py` 生成，别手改**。
//!
//! 每一组都可以有多个 take，播放时随机挑一个；响度已经在生成阶段对齐过
//! （起音后 60 ms 的 RMS），所以这里只有文件名，没有音量。

pub const TILE_TAKES: &[&str] = &[
    "sfx/tile_01.ogg",
    "sfx/tile_02.ogg",
    "sfx/tile_03.ogg",
    "sfx/tile_04.ogg",
    "sfx/tile_05.ogg",
    "sfx/tile_06.ogg",
    "sfx/tile_07.ogg",
    "sfx/tile_08.ogg",
];

pub const DRAW_TAKES: &[&str] = &["sfx/draw_01.ogg", "sfx/draw_02.ogg", "sfx/draw_03.ogg"];

pub const PONG_TAKES: &[&str] = &["sfx/pong.ogg"];

pub const KONG_TAKES: &[&str] = &["sfx/kong.ogg"];

pub const SHUFFLE_TAKES: &[&str] = &["sfx/shuffle.ogg"];

pub const WIN_TAKES: &[&str] = &["sfx/win.ogg"];

pub const TING_TAKES: &[&str] = &["sfx/ting.ogg"];

pub const DEADWALL_TAKES: &[&str] = &["sfx/deadwall.ogg"];

/// 骰子落地（开局掷骰子）。CC0，见 `assets/NOTICE.md`。
pub const DICE_TAKES: &[&str] = &["sfx/dice.ogg"];

/// 牌墙升起（开局/换局那一下桌面机关）。CC0，见 `assets/NOTICE.md`。
pub const WALL_RISE_TAKES: &[&str] = &["sfx/wall_rise.ogg"];
