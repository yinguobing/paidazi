//! 把话术库导出成 JSON，给离线烘焙用（`tools/bake-talk-clone.py`）。
//!
//! 为什么不直接在 Python 里解析 `persona.rs`：台词是 Rust 字面量，解析器一改就坏。
//! 导出一次 JSON，两边只有一个契约（座位 / 键 / 文本），改台词只改 Rust 一处。
//!
//! ```text
//! cargo run -q -p majiang-talk --example dump_lines > /tmp/talk-lines.json
//! ```

use majiang_talk::persona::SEATS;

fn main() {
    let mut out = String::from("{\"seats\":[");
    for (i, p) in SEATS.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push_str(&format!(
            "{{\"seat\":{},\"name\":\"{}\",\"voice\":\"{}\",\"speed\":{},\"lines\":[",
            p.seat, p.name, p.voice, p.speed
        ));
        for (j, (key, lines)) in p.lines.iter().enumerate() {
            if j > 0 {
                out.push(',');
            }
            out.push_str(&format!(
                "{{\"key\":\"{}\",\"texts\":[{}]}}",
                key,
                lines
                    .iter()
                    .map(|s| format!("\"{s}\""))
                    .collect::<Vec<_>>()
                    .join(",")
            ));
        }
        out.push_str("]}");
    }
    out.push_str("],\"tiles\":[");
    // 34 张牌名（念牌音要念的就是这些）
    for i in 0..34u8 {
        if i > 0 {
            out.push(',');
        }
        out.push_str(&format!("\"{}\"", majiang_core::tile::Tile::new(i).name()));
    }
    out.push_str("]}");
    println!("{out}");
}
