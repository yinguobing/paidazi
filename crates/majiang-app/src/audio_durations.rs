#![allow(clippy::approx_constant)]

//! 每段音频多长（秒）—— **由 `tools/gen-audio-durations.py` 生成，别手改**。
//!
//! Bevy 的 `AudioSource` 只有字节、不给时长，所以时长在生成阶段量好写进来。
//! 节奏要用它：念牌念了 0.5 s，下一家就不该在 0.2 s 的时候摸牌。

/// 按路径排好序，方便二分。
pub const DURATIONS: &[(&str, f32)] = &[
    ("sfx/ambience/insects.ogg", 8.807),
    ("sfx/ambience/leaves.ogg", 7.557),
    ("sfx/ambience/stream.ogg", 6.807),
    ("sfx/deadwall.ogg", 0.8),
    ("sfx/dice.ogg", 0.95),
    ("sfx/draw_01.ogg", 0.2),
    ("sfx/draw_02.ogg", 0.198),
    ("sfx/draw_03.ogg", 0.196),
    ("sfx/kong.ogg", 0.309),
    ("sfx/pong.ogg", 0.273),
    ("sfx/shuffle.ogg", 2.0),
    ("sfx/tile_01.ogg", 0.194),
    ("sfx/tile_02.ogg", 0.194),
    ("sfx/tile_03.ogg", 0.194),
    ("sfx/tile_04.ogg", 0.194),
    ("sfx/tile_05.ogg", 0.194),
    ("sfx/tile_06.ogg", 0.194),
    ("sfx/tile_07.ogg", 0.194),
    ("sfx/tile_08.ogg", 0.194),
    ("sfx/ting.ogg", 0.45),
    ("sfx/wall_rise.ogg", 0.85),
    ("sfx/win.ogg", 1.1),
    ("talk/1-bao-0.ogg", 1.84),
    ("talk/1-bao-1.ogg", 1.426),
    ("talk/1-bao-2.ogg", 0.927),
    ("talk/1-brag-0.ogg", 1.224),
    ("talk/1-brag-1.ogg", 0.763),
    ("talk/1-calc-0.ogg", 1.384),
    ("talk/1-calc-1.ogg", 0.601),
    ("talk/1-care-0.ogg", 1.213),
    ("talk/1-care-1.ogg", 0.787),
    ("talk/1-danger-0.ogg", 1.193),
    ("talk/1-danger-1.ogg", 0.956),
    ("talk/1-danger-2.ogg", 0.965),
    ("talk/1-deadwall-0.ogg", 0.952),
    ("talk/1-deadwall-1.ogg", 1.424),
    ("talk/1-declare-0.ogg", 0.604),
    ("talk/1-declare-1.ogg", 1.022),
    ("talk/1-declare-2.ogg", 1.068),
    ("talk/1-hit-0.ogg", 1.14),
    ("talk/1-hit-1.ogg", 1.136),
    ("talk/1-hit-2.ogg", 0.955),
    ("talk/1-kong-0.ogg", 0.497),
    ("talk/1-kong-1.ogg", 0.659),
    ("talk/1-kong-2.ogg", 1.109),
    ("talk/1-late-0.ogg", 1.291),
    ("talk/1-late-1.ogg", 0.792),
    ("talk/1-listen-0.ogg", 1.269),
    ("talk/1-listen-1.ogg", 0.957),
    ("talk/1-lose-0.ogg", 0.985),
    ("talk/1-lose-1.ogg", 1.365),
    ("talk/1-moan-0.ogg", 1.018),
    ("talk/1-moan-1.ogg", 1.06),
    ("talk/1-moan-2.ogg", 0.872),
    ("talk/1-open-0.ogg", 1.292),
    ("talk/1-open-1.ogg", 1.227),
    ("talk/1-pong-0.ogg", 0.735),
    ("talk/1-pong-1.ogg", 1.015),
    ("talk/1-pong-2.ogg", 0.77),
    ("talk/1-reply-0.ogg", 0.533),
    ("talk/1-reply-1.ogg", 0.801),
    ("talk/1-safe-0.ogg", 0.588),
    ("talk/1-safe-1.ogg", 1.017),
    ("talk/1-settle-0.ogg", 1.244),
    ("talk/1-settle-1.ogg", 1.322),
    ("talk/1-tic-0.ogg", 0.802),
    ("talk/1-tic-1.ogg", 1.072),
    ("talk/1-tic-2.ogg", 0.82),
    ("talk/1-tic-3.ogg", 0.932),
    ("talk/1-win-0.ogg", 0.684),
    ("talk/1-win-1.ogg", 0.784),
    ("talk/1-zimo-0.ogg", 1.472),
    ("talk/1-zimo-1.ogg", 0.981),
    ("talk/2-bao-0.ogg", 1.51),
    ("talk/2-bao-1.ogg", 1.111),
    ("talk/2-bao-2.ogg", 0.787),
    ("talk/2-brag-0.ogg", 1.044),
    ("talk/2-brag-1.ogg", 1.301),
    ("talk/2-calc-0.ogg", 1.401),
    ("talk/2-calc-1.ogg", 1.029),
    ("talk/2-care-0.ogg", 0.819),
    ("talk/2-care-1.ogg", 0.945),
    ("talk/2-danger-0.ogg", 1.39),
    ("talk/2-danger-1.ogg", 0.949),
    ("talk/2-danger-2.ogg", 0.847),
    ("talk/2-deadwall-0.ogg", 1.253),
    ("talk/2-deadwall-1.ogg", 0.888),
    ("talk/2-declare-0.ogg", 0.764),
    ("talk/2-declare-1.ogg", 1.37),
    ("talk/2-declare-2.ogg", 0.948),
    ("talk/2-hit-0.ogg", 1.126),
    ("talk/2-hit-1.ogg", 1.091),
    ("talk/2-hit-2.ogg", 0.886),
    ("talk/2-kong-0.ogg", 1.612),
    ("talk/2-kong-1.ogg", 0.691),
    ("talk/2-late-0.ogg", 1.15),
    ("talk/2-late-1.ogg", 1.055),
    ("talk/2-listen-0.ogg", 1.26),
    ("talk/2-listen-1.ogg", 1.825),
    ("talk/2-lose-0.ogg", 0.978),
    ("talk/2-lose-1.ogg", 0.756),
    ("talk/2-moan-0.ogg", 0.918),
    ("talk/2-moan-1.ogg", 1.261),
    ("talk/2-moan-2.ogg", 1.465),
    ("talk/2-open-0.ogg", 0.673),
    ("talk/2-open-1.ogg", 1.029),
    ("talk/2-pong-0.ogg", 1.14),
    ("talk/2-pong-1.ogg", 1.063),
    ("talk/2-pong-2.ogg", 1.47),
    ("talk/2-reply-0.ogg", 0.773),
    ("talk/2-reply-1.ogg", 0.87),
    ("talk/2-safe-0.ogg", 0.983),
    ("talk/2-safe-1.ogg", 0.841),
    ("talk/2-settle-0.ogg", 1.427),
    ("talk/2-settle-1.ogg", 1.053),
    ("talk/2-tic-0.ogg", 0.326),
    ("talk/2-tic-1.ogg", 0.756),
    ("talk/2-tic-2.ogg", 0.766),
    ("talk/2-tic-3.ogg", 0.783),
    ("talk/2-win-0.ogg", 0.761),
    ("talk/2-win-1.ogg", 0.484),
    ("talk/2-zimo-0.ogg", 1.257),
    ("talk/2-zimo-1.ogg", 1.622),
    ("talk/3-bao-0.ogg", 0.89),
    ("talk/3-bao-1.ogg", 0.387),
    ("talk/3-bao-2.ogg", 0.406),
    ("talk/3-brag-0.ogg", 0.425),
    ("talk/3-brag-1.ogg", 0.517),
    ("talk/3-calc-0.ogg", 0.915),
    ("talk/3-calc-1.ogg", 0.6),
    ("talk/3-care-0.ogg", 0.597),
    ("talk/3-care-1.ogg", 0.364),
    ("talk/3-danger-0.ogg", 0.758),
    ("talk/3-danger-1.ogg", 0.869),
    ("talk/3-danger-2.ogg", 0.395),
    ("talk/3-deadwall-0.ogg", 0.462),
    ("talk/3-deadwall-1.ogg", 0.308),
    ("talk/3-declare-0.ogg", 0.431),
    ("talk/3-declare-1.ogg", 0.221),
    ("talk/3-declare-2.ogg", 0.294),
    ("talk/3-hit-0.ogg", 0.221),
    ("talk/3-hit-1.ogg", 0.376),
    ("talk/3-hit-2.ogg", 0.381),
    ("talk/3-kong-0.ogg", 0.227),
    ("talk/3-kong-1.ogg", 0.598),
    ("talk/3-kong-2.ogg", 0.358),
    ("talk/3-late-0.ogg", 0.536),
    ("talk/3-late-1.ogg", 0.779),
    ("talk/3-listen-0.ogg", 0.316),
    ("talk/3-listen-1.ogg", 0.474),
    ("talk/3-lose-0.ogg", 0.221),
    ("talk/3-lose-1.ogg", 0.388),
    ("talk/3-open-0.ogg", 0.246),
    ("talk/3-open-1.ogg", 0.36),
    ("talk/3-pong-0.ogg", 0.17),
    ("talk/3-pong-1.ogg", 0.601),
    ("talk/3-pong-2.ogg", 0.221),
    ("talk/3-reply-0.ogg", 0.221),
    ("talk/3-reply-1.ogg", 0.327),
    ("talk/3-safe-0.ogg", 0.383),
    ("talk/3-safe-1.ogg", 0.804),
    ("talk/3-settle-0.ogg", 0.573),
    ("talk/3-settle-1.ogg", 0.308),
    ("talk/3-tic-0.ogg", 0.221),
    ("talk/3-tic-1.ogg", 0.408),
    ("talk/3-tic-2.ogg", 0.493),
    ("talk/3-tic-3.ogg", 0.323),
    ("talk/3-win-0.ogg", 0.427),
    ("talk/3-win-1.ogg", 0.281),
    ("talk/3-zimo-0.ogg", 0.414),
    ("talk/3-zimo-1.ogg", 0.439),
    ("voice/huozhuoshi/hu.ogg", 0.599),
    ("voice/huozhuoshi/kong.ogg", 0.227),
    ("voice/huozhuoshi/pong.ogg", 0.188),
    ("voice/huozhuoshi/t00.ogg", 0.309),
    ("voice/huozhuoshi/t01.ogg", 0.569),
    ("voice/huozhuoshi/t02.ogg", 1.001),
    ("voice/huozhuoshi/t03.ogg", 0.336),
    ("voice/huozhuoshi/t04.ogg", 0.376),
    ("voice/huozhuoshi/t05.ogg", 0.36),
    ("voice/huozhuoshi/t06.ogg", 0.36),
    ("voice/huozhuoshi/t07.ogg", 0.456),
    ("voice/huozhuoshi/t08.ogg", 0.427),
    ("voice/huozhuoshi/t09.ogg", 0.454),
    ("voice/huozhuoshi/t10.ogg", 0.399),
    ("voice/huozhuoshi/t11.ogg", 0.449),
    ("voice/huozhuoshi/t12.ogg", 0.459),
    ("voice/huozhuoshi/t13.ogg", 0.624),
    ("voice/huozhuoshi/t14.ogg", 0.589),
    ("voice/huozhuoshi/t15.ogg", 0.504),
    ("voice/huozhuoshi/t16.ogg", 0.47),
    ("voice/huozhuoshi/t17.ogg", 0.488),
    ("voice/huozhuoshi/t18.ogg", 0.531),
    ("voice/huozhuoshi/t19.ogg", 0.577),
    ("voice/huozhuoshi/t20.ogg", 0.543),
    ("voice/huozhuoshi/t21.ogg", 0.701),
    ("voice/huozhuoshi/t22.ogg", 0.362),
    ("voice/huozhuoshi/t23.ogg", 0.577),
    ("voice/huozhuoshi/t24.ogg", 0.478),
    ("voice/huozhuoshi/t25.ogg", 0.492),
    ("voice/huozhuoshi/t26.ogg", 0.444),
    ("voice/huozhuoshi/t27.ogg", 0.506),
    ("voice/huozhuoshi/t28.ogg", 0.643),
    ("voice/huozhuoshi/t29.ogg", 0.689),
    ("voice/huozhuoshi/t30.ogg", 0.589),
    ("voice/huozhuoshi/t31.ogg", 0.509),
    ("voice/huozhuoshi/t32.ogg", 0.612),
    ("voice/huozhuoshi/t33.ogg", 0.389),
    ("voice/huozhuoshi/ting.ogg", 0.438),
    ("voice/huozhuoshi/zimo.ogg", 0.414),
    ("voice/wenhuaiqing/hu.ogg", 0.452),
    ("voice/wenhuaiqing/kong.ogg", 0.59),
    ("voice/wenhuaiqing/pong.ogg", 0.611),
    ("voice/wenhuaiqing/t00.ogg", 0.559),
    ("voice/wenhuaiqing/t01.ogg", 0.663),
    ("voice/wenhuaiqing/t02.ogg", 0.913),
    ("voice/wenhuaiqing/t03.ogg", 0.893),
    ("voice/wenhuaiqing/t04.ogg", 0.515),
    ("voice/wenhuaiqing/t05.ogg", 0.646),
    ("voice/wenhuaiqing/t06.ogg", 0.42),
    ("voice/wenhuaiqing/t07.ogg", 0.32),
    ("voice/wenhuaiqing/t08.ogg", 0.685),
    ("voice/wenhuaiqing/t09.ogg", 0.642),
    ("voice/wenhuaiqing/t10.ogg", 0.573),
    ("voice/wenhuaiqing/t11.ogg", 0.903),
    ("voice/wenhuaiqing/t12.ogg", 0.668),
    ("voice/wenhuaiqing/t13.ogg", 0.668),
    ("voice/wenhuaiqing/t14.ogg", 0.796),
    ("voice/wenhuaiqing/t15.ogg", 0.429),
    ("voice/wenhuaiqing/t16.ogg", 0.366),
    ("voice/wenhuaiqing/t17.ogg", 0.624),
    ("voice/wenhuaiqing/t18.ogg", 0.341),
    ("voice/wenhuaiqing/t19.ogg", 0.474),
    ("voice/wenhuaiqing/t20.ogg", 0.703),
    ("voice/wenhuaiqing/t21.ogg", 1.0),
    ("voice/wenhuaiqing/t22.ogg", 0.562),
    ("voice/wenhuaiqing/t23.ogg", 0.448),
    ("voice/wenhuaiqing/t24.ogg", 0.467),
    ("voice/wenhuaiqing/t25.ogg", 0.722),
    ("voice/wenhuaiqing/t26.ogg", 0.579),
    ("voice/wenhuaiqing/t27.ogg", 0.586),
    ("voice/wenhuaiqing/t28.ogg", 0.33),
    ("voice/wenhuaiqing/t29.ogg", 0.773),
    ("voice/wenhuaiqing/t30.ogg", 0.516),
    ("voice/wenhuaiqing/t31.ogg", 0.554),
    ("voice/wenhuaiqing/t32.ogg", 0.673),
    ("voice/wenhuaiqing/t33.ogg", 0.405),
    ("voice/wenhuaiqing/ting.ogg", 0.423),
    ("voice/wenhuaiqing/zimo.ogg", 0.371),
    ("voice/xunanchuan/hu.ogg", 0.423),
    ("voice/xunanchuan/kong.ogg", 0.25),
    ("voice/xunanchuan/pong.ogg", 0.229),
    ("voice/xunanchuan/t00.ogg", 0.353),
    ("voice/xunanchuan/t01.ogg", 0.448),
    ("voice/xunanchuan/t02.ogg", 0.661),
    ("voice/xunanchuan/t03.ogg", 0.418),
    ("voice/xunanchuan/t04.ogg", 0.451),
    ("voice/xunanchuan/t05.ogg", 0.519),
    ("voice/xunanchuan/t06.ogg", 0.721),
    ("voice/xunanchuan/t07.ogg", 0.332),
    ("voice/xunanchuan/t08.ogg", 0.45),
    ("voice/xunanchuan/t09.ogg", 0.431),
    ("voice/xunanchuan/t10.ogg", 0.49),
    ("voice/xunanchuan/t11.ogg", 0.424),
    ("voice/xunanchuan/t12.ogg", 0.438),
    ("voice/xunanchuan/t13.ogg", 0.422),
    ("voice/xunanchuan/t14.ogg", 0.5),
    ("voice/xunanchuan/t15.ogg", 0.413),
    ("voice/xunanchuan/t16.ogg", 0.402),
    ("voice/xunanchuan/t17.ogg", 0.465),
    ("voice/xunanchuan/t18.ogg", 0.419),
    ("voice/xunanchuan/t19.ogg", 0.469),
    ("voice/xunanchuan/t20.ogg", 0.455),
    ("voice/xunanchuan/t21.ogg", 0.638),
    ("voice/xunanchuan/t22.ogg", 0.369),
    ("voice/xunanchuan/t23.ogg", 0.426),
    ("voice/xunanchuan/t24.ogg", 0.386),
    ("voice/xunanchuan/t25.ogg", 0.339),
    ("voice/xunanchuan/t26.ogg", 0.459),
    ("voice/xunanchuan/t27.ogg", 0.476),
    ("voice/xunanchuan/t28.ogg", 0.464),
    ("voice/xunanchuan/t29.ogg", 0.594),
    ("voice/xunanchuan/t30.ogg", 0.375),
    ("voice/xunanchuan/t31.ogg", 0.574),
    ("voice/xunanchuan/t32.ogg", 0.506),
    ("voice/xunanchuan/t33.ogg", 0.4),
    ("voice/xunanchuan/ting.ogg", 0.411),
    ("voice/xunanchuan/zimo.ogg", 0.648),
    ("voice/yeqinghe/hu.ogg", 0.832),
    ("voice/yeqinghe/kong.ogg", 0.319),
    ("voice/yeqinghe/pong.ogg", 0.474),
    ("voice/yeqinghe/t00.ogg", 0.933),
    ("voice/yeqinghe/t01.ogg", 0.671),
    ("voice/yeqinghe/t02.ogg", 1.034),
    ("voice/yeqinghe/t03.ogg", 0.914),
    ("voice/yeqinghe/t04.ogg", 0.604),
    ("voice/yeqinghe/t05.ogg", 0.738),
    ("voice/yeqinghe/t06.ogg", 0.82),
    ("voice/yeqinghe/t07.ogg", 1.133),
    ("voice/yeqinghe/t08.ogg", 0.752),
    ("voice/yeqinghe/t09.ogg", 0.752),
    ("voice/yeqinghe/t10.ogg", 0.869),
    ("voice/yeqinghe/t11.ogg", 0.832),
    ("voice/yeqinghe/t12.ogg", 0.801),
    ("voice/yeqinghe/t13.ogg", 0.573),
    ("voice/yeqinghe/t14.ogg", 0.762),
    ("voice/yeqinghe/t15.ogg", 0.8),
    ("voice/yeqinghe/t16.ogg", 0.923),
    ("voice/yeqinghe/t17.ogg", 0.611),
    ("voice/yeqinghe/t18.ogg", 0.623),
    ("voice/yeqinghe/t19.ogg", 0.733),
    ("voice/yeqinghe/t20.ogg", 0.82),
    ("voice/yeqinghe/t21.ogg", 0.855),
    ("voice/yeqinghe/t22.ogg", 0.644),
    ("voice/yeqinghe/t23.ogg", 0.63),
    ("voice/yeqinghe/t24.ogg", 0.721),
    ("voice/yeqinghe/t25.ogg", 0.578),
    ("voice/yeqinghe/t26.ogg", 0.73),
    ("voice/yeqinghe/t27.ogg", 0.609),
    ("voice/yeqinghe/t28.ogg", 1.018),
    ("voice/yeqinghe/t29.ogg", 0.757),
    ("voice/yeqinghe/t30.ogg", 0.743),
    ("voice/yeqinghe/t31.ogg", 0.781),
    ("voice/yeqinghe/t32.ogg", 0.811),
    ("voice/yeqinghe/t33.ogg", 0.562),
    ("voice/yeqinghe/ting.ogg", 0.628),
    ("voice/yeqinghe/zimo.ogg", 0.624),
];

/// 某段音频多长（秒）。查不到返回 `None`（换了素材、表没重跑就会这样）。
pub fn seconds(asset: &str) -> Option<f32> {
    DURATIONS
        .binary_search_by(|(name, _)| (*name).cmp(asset))
        .ok()
        .map(|i| DURATIONS[i].1)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 表是排序的（二分的前提），而且每段都是正数。
    #[test]
    fn 表是排好序的() {
        assert!(DURATIONS.windows(2).all(|w| w[0].0 < w[1].0), "表没排序");
        assert!(DURATIONS.iter().all(|(_, s)| *s > 0.01), "有零时长的音频");
    }

    /// 最常用的几段必须查得到：牌落桌、摸牌、洗牌、念牌音。
    #[test]
    fn 常用音频查得到() {
        for asset in [
            "sfx/tile_01.ogg",
            "sfx/shuffle.ogg",
            "voice/xunanchuan/t00.ogg",
        ] {
            assert!(seconds(asset).is_some(), "查不到 {asset} 的时长");
        }
        assert!(seconds("sfx/没有这个.ogg").is_none());
    }

    /// assets 里的每个音频都得在表里，表里的每一条也得真有文件。
    ///
    /// 换素材时最容易漏的一步是"忘了重跑 `tools/gen-audio-durations.py`"：
    /// 表现上不会报错，只是节奏按旧时长走 —— 念牌还没念完下家就摸牌，或者反过来干等。
    /// 这条测试把它变成"跑测试就红"。
    #[test]
    fn 音频文件和时长表一一对应() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets");
        let mut on_disk: Vec<String> = Vec::new();
        for sub in ["sfx", "voice"] {
            collect_ogg(&root.join(sub), &root, &mut on_disk);
        }
        on_disk.sort();
        assert!(
            !on_disk.is_empty(),
            "assets 里一个音频都没找到：{}",
            root.display()
        );

        let missing: Vec<&str> = on_disk
            .iter()
            .map(String::as_str)
            .filter(|a| seconds(a).is_none())
            .collect();
        assert!(
            missing.is_empty(),
            "这些音频没有时长，重跑 `python3 tools/gen-audio-durations.py`：{missing:?}"
        );

        let stale: Vec<&str> = DURATIONS
            .iter()
            .map(|(name, _)| *name)
            .filter(|name| !root.join(name).exists())
            .collect();
        assert!(stale.is_empty(), "表里这些条目已经没有对应文件：{stale:?}");
    }

    /// 递归收集 `*.ogg`，路径用相对 assets 的 `sfx/...` 形式（跟表里的键一致）。
    fn collect_ogg(dir: &std::path::Path, root: &std::path::Path, out: &mut Vec<String>) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                collect_ogg(&path, root, out);
            } else if path.extension().is_some_and(|e| e == "ogg") {
                let rel = path.strip_prefix(root).expect("在 assets 里");
                out.push(rel.to_string_lossy().replace('\\', "/"));
            }
        }
    }
}
