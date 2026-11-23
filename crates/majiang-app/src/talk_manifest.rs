//! 预录台词清单：座位 / 节拍 / 文件 / 时长。
//!
//! **别手改**：生成工具是 `tools/bake-talk.sh`（台词在
//! `majiang-talk/src/persona.rs` 的 `SEATS[*].lines`）。
//!
//! 时长是**原始**时长；老陈的 0.9 倍速在播放时再折，别在这里预先除。

pub struct Take {
    pub seat: usize,
    pub kind: &'static str,
    pub file: &'static str,
    pub seconds: f32,
}

pub const TAKES: &[Take] = &[
    Take {
        seat: 1,
        kind: "deadwall",
        file: "talk/1-deadwall-0.ogg",
        seconds: 1.88,
    },
    Take {
        seat: 1,
        kind: "deadwall",
        file: "talk/1-deadwall-1.ogg",
        seconds: 1.80,
    },
    Take {
        seat: 1,
        kind: "declare",
        file: "talk/1-declare-0.ogg",
        seconds: 0.88,
    },
    Take {
        seat: 1,
        kind: "declare",
        file: "talk/1-declare-1.ogg",
        seconds: 1.64,
    },
    Take {
        seat: 1,
        kind: "declare",
        file: "talk/1-declare-2.ogg",
        seconds: 1.36,
    },
    Take {
        seat: 1,
        kind: "kong",
        file: "talk/1-kong-0.ogg",
        seconds: 1.12,
    },
    Take {
        seat: 1,
        kind: "kong",
        file: "talk/1-kong-1.ogg",
        seconds: 1.48,
    },
    Take {
        seat: 1,
        kind: "kong",
        file: "talk/1-kong-2.ogg",
        seconds: 1.48,
    },
    Take {
        seat: 1,
        kind: "lose",
        file: "talk/1-lose-0.ogg",
        seconds: 1.88,
    },
    Take {
        seat: 1,
        kind: "lose",
        file: "talk/1-lose-1.ogg",
        seconds: 1.56,
    },
    Take {
        seat: 1,
        kind: "pong",
        file: "talk/1-pong-0.ogg",
        seconds: 1.52,
    },
    Take {
        seat: 1,
        kind: "pong",
        file: "talk/1-pong-1.ogg",
        seconds: 1.28,
    },
    Take {
        seat: 1,
        kind: "pong",
        file: "talk/1-pong-2.ogg",
        seconds: 1.56,
    },
    Take {
        seat: 1,
        kind: "win",
        file: "talk/1-win-0.ogg",
        seconds: 1.08,
    },
    Take {
        seat: 1,
        kind: "win",
        file: "talk/1-win-1.ogg",
        seconds: 1.56,
    },
    Take {
        seat: 1,
        kind: "zimo",
        file: "talk/1-zimo-0.ogg",
        seconds: 2.12,
    },
    Take {
        seat: 1,
        kind: "zimo",
        file: "talk/1-zimo-1.ogg",
        seconds: 1.84,
    },
    Take {
        seat: 2,
        kind: "deadwall",
        file: "talk/2-deadwall-0.ogg",
        seconds: 1.28,
    },
    Take {
        seat: 2,
        kind: "deadwall",
        file: "talk/2-deadwall-1.ogg",
        seconds: 1.24,
    },
    Take {
        seat: 2,
        kind: "declare",
        file: "talk/2-declare-0.ogg",
        seconds: 1.36,
    },
    Take {
        seat: 2,
        kind: "declare",
        file: "talk/2-declare-1.ogg",
        seconds: 1.28,
    },
    Take {
        seat: 2,
        kind: "kong",
        file: "talk/2-kong-0.ogg",
        seconds: 1.44,
    },
    Take {
        seat: 2,
        kind: "kong",
        file: "talk/2-kong-1.ogg",
        seconds: 1.12,
    },
    Take {
        seat: 2,
        kind: "lose",
        file: "talk/2-lose-0.ogg",
        seconds: 1.12,
    },
    Take {
        seat: 2,
        kind: "lose",
        file: "talk/2-lose-1.ogg",
        seconds: 0.96,
    },
    Take {
        seat: 2,
        kind: "pong",
        file: "talk/2-pong-0.ogg",
        seconds: 1.76,
    },
    Take {
        seat: 2,
        kind: "pong",
        file: "talk/2-pong-1.ogg",
        seconds: 1.60,
    },
    Take {
        seat: 2,
        kind: "win",
        file: "talk/2-win-0.ogg",
        seconds: 1.08,
    },
    Take {
        seat: 2,
        kind: "win",
        file: "talk/2-win-1.ogg",
        seconds: 0.92,
    },
    Take {
        seat: 2,
        kind: "zimo",
        file: "talk/2-zimo-0.ogg",
        seconds: 1.52,
    },
    Take {
        seat: 2,
        kind: "zimo",
        file: "talk/2-zimo-1.ogg",
        seconds: 1.56,
    },
    Take {
        seat: 3,
        kind: "deadwall",
        file: "talk/3-deadwall-0.ogg",
        seconds: 0.88,
    },
    Take {
        seat: 3,
        kind: "deadwall",
        file: "talk/3-deadwall-1.ogg",
        seconds: 0.80,
    },
    Take {
        seat: 3,
        kind: "declare",
        file: "talk/3-declare-0.ogg",
        seconds: 0.72,
    },
    Take {
        seat: 3,
        kind: "declare",
        file: "talk/3-declare-1.ogg",
        seconds: 0.72,
    },
    Take {
        seat: 3,
        kind: "kong",
        file: "talk/3-kong-0.ogg",
        seconds: 1.32,
    },
    Take {
        seat: 3,
        kind: "kong",
        file: "talk/3-kong-1.ogg",
        seconds: 0.88,
    },
    Take {
        seat: 3,
        kind: "lose",
        file: "talk/3-lose-0.ogg",
        seconds: 0.76,
    },
    Take {
        seat: 3,
        kind: "lose",
        file: "talk/3-lose-1.ogg",
        seconds: 0.76,
    },
    Take {
        seat: 3,
        kind: "pong",
        file: "talk/3-pong-0.ogg",
        seconds: 0.76,
    },
    Take {
        seat: 3,
        kind: "pong",
        file: "talk/3-pong-1.ogg",
        seconds: 0.76,
    },
    Take {
        seat: 3,
        kind: "win",
        file: "talk/3-win-0.ogg",
        seconds: 0.76,
    },
    Take {
        seat: 3,
        kind: "win",
        file: "talk/3-win-1.ogg",
        seconds: 0.84,
    },
    Take {
        seat: 3,
        kind: "zimo",
        file: "talk/3-zimo-0.ogg",
        seconds: 0.76,
    },
    Take {
        seat: 3,
        kind: "zimo",
        file: "talk/3-zimo-1.ogg",
        seconds: 0.88,
    },
];
