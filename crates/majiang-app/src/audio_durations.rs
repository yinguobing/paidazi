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
    ("talk/1-bao-0.ogg", 1.375),
    ("talk/1-bao-1.ogg", 1.754),
    ("talk/1-bao-2.ogg", 0.856),
    ("talk/1-brag-0.ogg", 0.927),
    ("talk/1-brag-1.ogg", 0.515),
    ("talk/1-calc-0.ogg", 1.57),
    ("talk/1-calc-1.ogg", 0.504),
    ("talk/1-care-0.ogg", 1.065),
    ("talk/1-care-1.ogg", 0.751),
    ("talk/1-danger-0.ogg", 1.174),
    ("talk/1-danger-1.ogg", 0.938),
    ("talk/1-danger-2.ogg", 1.271),
    ("talk/1-deadwall-0.ogg", 1.266),
    ("talk/1-deadwall-1.ogg", 1.06),
    ("talk/1-declare-0.ogg", 0.453),
    ("talk/1-declare-1.ogg", 0.8),
    ("talk/1-declare-2.ogg", 0.678),
    ("talk/1-hit-0.ogg", 0.986),
    ("talk/1-hit-1.ogg", 1.135),
    ("talk/1-hit-2.ogg", 0.969),
    ("talk/1-kong-0.ogg", 0.514),
    ("talk/1-kong-1.ogg", 0.707),
    ("talk/1-kong-2.ogg", 0.9),
    ("talk/1-late-0.ogg", 1.3),
    ("talk/1-late-1.ogg", 0.52),
    ("talk/1-listen-0.ogg", 1.628),
    ("talk/1-listen-1.ogg", 1.037),
    ("talk/1-lose-0.ogg", 0.73),
    ("talk/1-lose-1.ogg", 0.636),
    ("talk/1-moan-0.ogg", 0.875),
    ("talk/1-moan-1.ogg", 1.395),
    ("talk/1-moan-2.ogg", 1.045),
    ("talk/1-open-0.ogg", 1.622),
    ("talk/1-open-1.ogg", 1.518),
    ("talk/1-pong-0.ogg", 0.738),
    ("talk/1-pong-1.ogg", 0.862),
    ("talk/1-pong-2.ogg", 0.592),
    ("talk/1-reply-0.ogg", 0.468),
    ("talk/1-reply-1.ogg", 0.485),
    ("talk/1-safe-0.ogg", 0.641),
    ("talk/1-safe-1.ogg", 0.698),
    ("talk/1-settle-0.ogg", 1.351),
    ("talk/1-settle-1.ogg", 1.066),
    ("talk/1-tic-0.ogg", 0.72),
    ("talk/1-tic-1.ogg", 1.215),
    ("talk/1-tic-2.ogg", 0.876),
    ("talk/1-tic-3.ogg", 1.099),
    ("talk/1-win-0.ogg", 0.519),
    ("talk/1-win-1.ogg", 1.146),
    ("talk/1-zimo-0.ogg", 1.328),
    ("talk/1-zimo-1.ogg", 0.895),
    ("talk/2-bao-0.ogg", 0.878),
    ("talk/2-bao-1.ogg", 0.852),
    ("talk/2-bao-2.ogg", 0.613),
    ("talk/2-brag-0.ogg", 0.866),
    ("talk/2-brag-1.ogg", 1.046),
    ("talk/2-calc-0.ogg", 1.099),
    ("talk/2-calc-1.ogg", 0.778),
    ("talk/2-care-0.ogg", 0.705),
    ("talk/2-care-1.ogg", 0.611),
    ("talk/2-danger-0.ogg", 1.083),
    ("talk/2-danger-1.ogg", 0.756),
    ("talk/2-danger-2.ogg", 0.797),
    ("talk/2-deadwall-0.ogg", 0.74),
    ("talk/2-deadwall-1.ogg", 0.71),
    ("talk/2-declare-0.ogg", 0.73),
    ("talk/2-declare-1.ogg", 0.915),
    ("talk/2-declare-2.ogg", 0.729),
    ("talk/2-hit-0.ogg", 1.194),
    ("talk/2-hit-1.ogg", 1.038),
    ("talk/2-hit-2.ogg", 0.628),
    ("talk/2-kong-0.ogg", 1.055),
    ("talk/2-kong-1.ogg", 0.656),
    ("talk/2-late-0.ogg", 0.944),
    ("talk/2-late-1.ogg", 0.731),
    ("talk/2-listen-0.ogg", 1.054),
    ("talk/2-listen-1.ogg", 0.829),
    ("talk/2-lose-0.ogg", 0.599),
    ("talk/2-lose-1.ogg", 0.732),
    ("talk/2-moan-0.ogg", 0.661),
    ("talk/2-moan-1.ogg", 1.107),
    ("talk/2-moan-2.ogg", 1.102),
    ("talk/2-open-0.ogg", 0.593),
    ("talk/2-open-1.ogg", 1.144),
    ("talk/2-pong-0.ogg", 0.994),
    ("talk/2-pong-1.ogg", 1.039),
    ("talk/2-pong-2.ogg", 1.205),
    ("talk/2-reply-0.ogg", 0.629),
    ("talk/2-reply-1.ogg", 0.698),
    ("talk/2-safe-0.ogg", 0.744),
    ("talk/2-safe-1.ogg", 0.721),
    ("talk/2-settle-0.ogg", 0.676),
    ("talk/2-settle-1.ogg", 0.659),
    ("talk/2-tic-0.ogg", 0.494),
    ("talk/2-tic-1.ogg", 0.698),
    ("talk/2-tic-2.ogg", 0.544),
    ("talk/2-tic-3.ogg", 0.558),
    ("talk/2-win-0.ogg", 0.723),
    ("talk/2-win-1.ogg", 0.548),
    ("talk/2-zimo-0.ogg", 0.882),
    ("talk/2-zimo-1.ogg", 1.095),
    ("talk/3-danger-0.ogg", 0.491),
    ("talk/3-danger-1.ogg", 0.757),
    ("talk/3-danger-2.ogg", 0.51),
    ("talk/3-hit-0.ogg", 0.256),
    ("talk/3-hit-1.ogg", 0.44),
    ("talk/3-hit-2.ogg", 0.395),
    ("talk/3-late-0.ogg", 0.734),
    ("talk/3-late-1.ogg", 0.621),
    ("talk/3-listen-0.ogg", 0.259),
    ("talk/3-listen-1.ogg", 0.56),
    ("talk/3-safe-0.ogg", 0.217),
    ("talk/3-safe-1.ogg", 0.904),
    ("voice/eric/hu.ogg", 0.714),
    ("voice/eric/kong.ogg", 0.476),
    ("voice/eric/pong.ogg", 0.468),
    ("voice/eric/t00.ogg", 0.558),
    ("voice/eric/t01.ogg", 0.64),
    ("voice/eric/t02.ogg", 0.63),
    ("voice/eric/t03.ogg", 0.688),
    ("voice/eric/t04.ogg", 0.766),
    ("voice/eric/t05.ogg", 0.803),
    ("voice/eric/t06.ogg", 0.632),
    ("voice/eric/t07.ogg", 0.651),
    ("voice/eric/t08.ogg", 0.56),
    ("voice/eric/t09.ogg", 0.72),
    ("voice/eric/t10.ogg", 0.724),
    ("voice/eric/t11.ogg", 0.575),
    ("voice/eric/t12.ogg", 0.726),
    ("voice/eric/t13.ogg", 0.573),
    ("voice/eric/t14.ogg", 0.695),
    ("voice/eric/t15.ogg", 0.753),
    ("voice/eric/t16.ogg", 0.56),
    ("voice/eric/t17.ogg", 0.663),
    ("voice/eric/t18.ogg", 0.56),
    ("voice/eric/t19.ogg", 0.56),
    ("voice/eric/t20.ogg", 0.7),
    ("voice/eric/t21.ogg", 0.827),
    ("voice/eric/t22.ogg", 0.633),
    ("voice/eric/t23.ogg", 0.676),
    ("voice/eric/t24.ogg", 0.714),
    ("voice/eric/t25.ogg", 0.63),
    ("voice/eric/t26.ogg", 0.623),
    ("voice/eric/t27.ogg", 0.693),
    ("voice/eric/t28.ogg", 0.639),
    ("voice/eric/t29.ogg", 0.56),
    ("voice/eric/t30.ogg", 0.72),
    ("voice/eric/t31.ogg", 0.585),
    ("voice/eric/t32.ogg", 0.537),
    ("voice/eric/t33.ogg", 0.651),
    ("voice/eric/ting.ogg", 0.64),
    ("voice/eric/zimo.ogg", 0.694),
    ("voice/stella/hu.ogg", 0.284),
    ("voice/stella/kong.ogg", 0.242),
    ("voice/stella/pong.ogg", 0.329),
    ("voice/stella/t00.ogg", 0.345),
    ("voice/stella/t01.ogg", 0.556),
    ("voice/stella/t02.ogg", 0.556),
    ("voice/stella/t03.ogg", 0.497),
    ("voice/stella/t04.ogg", 0.489),
    ("voice/stella/t05.ogg", 0.404),
    ("voice/stella/t06.ogg", 0.434),
    ("voice/stella/t07.ogg", 0.436),
    ("voice/stella/t08.ogg", 0.476),
    ("voice/stella/t09.ogg", 0.353),
    ("voice/stella/t10.ogg", 0.544),
    ("voice/stella/t11.ogg", 0.526),
    ("voice/stella/t12.ogg", 0.498),
    ("voice/stella/t13.ogg", 0.443),
    ("voice/stella/t14.ogg", 0.432),
    ("voice/stella/t15.ogg", 0.562),
    ("voice/stella/t16.ogg", 0.609),
    ("voice/stella/t17.ogg", 0.4),
    ("voice/stella/t18.ogg", 0.348),
    ("voice/stella/t19.ogg", 0.462),
    ("voice/stella/t20.ogg", 0.508),
    ("voice/stella/t21.ogg", 0.468),
    ("voice/stella/t22.ogg", 0.437),
    ("voice/stella/t23.ogg", 0.486),
    ("voice/stella/t24.ogg", 0.475),
    ("voice/stella/t25.ogg", 0.445),
    ("voice/stella/t26.ogg", 0.455),
    ("voice/stella/t27.ogg", 0.371),
    ("voice/stella/t28.ogg", 0.447),
    ("voice/stella/t29.ogg", 0.457),
    ("voice/stella/t30.ogg", 0.373),
    ("voice/stella/t31.ogg", 0.396),
    ("voice/stella/t32.ogg", 0.473),
    ("voice/stella/t33.ogg", 0.283),
    ("voice/stella/ting.ogg", 0.546),
    ("voice/stella/zimo.ogg", 0.495),
    ("voice/tide-slow/hu.ogg", 0.289),
    ("voice/tide-slow/kong.ogg", 0.234),
    ("voice/tide-slow/pong.ogg", 0.374),
    ("voice/tide-slow/t00.ogg", 0.316),
    ("voice/tide-slow/t01.ogg", 0.764),
    ("voice/tide-slow/t02.ogg", 0.463),
    ("voice/tide-slow/t03.ogg", 0.391),
    ("voice/tide-slow/t04.ogg", 0.302),
    ("voice/tide-slow/t05.ogg", 0.465),
    ("voice/tide-slow/t06.ogg", 0.393),
    ("voice/tide-slow/t07.ogg", 0.343),
    ("voice/tide-slow/t08.ogg", 0.427),
    ("voice/tide-slow/t09.ogg", 0.409),
    ("voice/tide-slow/t10.ogg", 0.419),
    ("voice/tide-slow/t11.ogg", 0.437),
    ("voice/tide-slow/t12.ogg", 0.46),
    ("voice/tide-slow/t13.ogg", 0.359),
    ("voice/tide-slow/t14.ogg", 0.368),
    ("voice/tide-slow/t15.ogg", 0.417),
    ("voice/tide-slow/t16.ogg", 0.404),
    ("voice/tide-slow/t17.ogg", 0.429),
    ("voice/tide-slow/t18.ogg", 0.333),
    ("voice/tide-slow/t19.ogg", 0.545),
    ("voice/tide-slow/t20.ogg", 0.578),
    ("voice/tide-slow/t21.ogg", 0.496),
    ("voice/tide-slow/t22.ogg", 0.436),
    ("voice/tide-slow/t23.ogg", 0.496),
    ("voice/tide-slow/t24.ogg", 0.451),
    ("voice/tide-slow/t25.ogg", 0.4),
    ("voice/tide-slow/t26.ogg", 0.394),
    ("voice/tide-slow/t27.ogg", 0.482),
    ("voice/tide-slow/t28.ogg", 0.413),
    ("voice/tide-slow/t29.ogg", 0.416),
    ("voice/tide-slow/t30.ogg", 0.32),
    ("voice/tide-slow/t31.ogg", 0.448),
    ("voice/tide-slow/t32.ogg", 0.465),
    ("voice/tide-slow/t33.ogg", 0.433),
    ("voice/tide-slow/ting.ogg", 0.395),
    ("voice/tide-slow/zimo.ogg", 0.382),
    ("voice/tide/hu.ogg", 0.354),
    ("voice/tide/kong.ogg", 0.267),
    ("voice/tide/pong.ogg", 0.42),
    ("voice/tide/t00.ogg", 0.316),
    ("voice/tide/t01.ogg", 0.434),
    ("voice/tide/t02.ogg", 0.398),
    ("voice/tide/t03.ogg", 0.38),
    ("voice/tide/t04.ogg", 0.273),
    ("voice/tide/t05.ogg", 0.348),
    ("voice/tide/t06.ogg", 0.496),
    ("voice/tide/t07.ogg", 0.423),
    ("voice/tide/t08.ogg", 0.389),
    ("voice/tide/t09.ogg", 0.345),
    ("voice/tide/t10.ogg", 0.333),
    ("voice/tide/t11.ogg", 0.419),
    ("voice/tide/t12.ogg", 0.352),
    ("voice/tide/t13.ogg", 0.374),
    ("voice/tide/t14.ogg", 0.329),
    ("voice/tide/t15.ogg", 0.39),
    ("voice/tide/t16.ogg", 0.357),
    ("voice/tide/t17.ogg", 0.384),
    ("voice/tide/t18.ogg", 0.334),
    ("voice/tide/t19.ogg", 0.497),
    ("voice/tide/t20.ogg", 0.418),
    ("voice/tide/t21.ogg", 0.492),
    ("voice/tide/t22.ogg", 0.36),
    ("voice/tide/t23.ogg", 0.417),
    ("voice/tide/t24.ogg", 0.448),
    ("voice/tide/t25.ogg", 0.36),
    ("voice/tide/t26.ogg", 0.389),
    ("voice/tide/t27.ogg", 0.341),
    ("voice/tide/t28.ogg", 0.349),
    ("voice/tide/t29.ogg", 0.347),
    ("voice/tide/t30.ogg", 0.29),
    ("voice/tide/t31.ogg", 0.419),
    ("voice/tide/t32.ogg", 0.352),
    ("voice/tide/t33.ogg", 0.338),
    ("voice/tide/ting.ogg", 0.339),
    ("voice/tide/zimo.ogg", 0.371),
    ("voice/vivian/hu.ogg", 0.603),
    ("voice/vivian/kong.ogg", 0.412),
    ("voice/vivian/pong.ogg", 0.56),
    ("voice/vivian/t00.ogg", 0.626),
    ("voice/vivian/t01.ogg", 0.699),
    ("voice/vivian/t02.ogg", 0.866),
    ("voice/vivian/t03.ogg", 0.795),
    ("voice/vivian/t04.ogg", 0.56),
    ("voice/vivian/t05.ogg", 0.699),
    ("voice/vivian/t06.ogg", 0.763),
    ("voice/vivian/t07.ogg", 0.636),
    ("voice/vivian/t08.ogg", 0.795),
    ("voice/vivian/t09.ogg", 0.72),
    ("voice/vivian/t10.ogg", 0.816),
    ("voice/vivian/t11.ogg", 0.859),
    ("voice/vivian/t12.ogg", 0.8),
    ("voice/vivian/t13.ogg", 0.667),
    ("voice/vivian/t14.ogg", 0.759),
    ("voice/vivian/t15.ogg", 0.736),
    ("voice/vivian/t16.ogg", 0.731),
    ("voice/vivian/t17.ogg", 0.741),
    ("voice/vivian/t18.ogg", 0.613),
    ("voice/vivian/t19.ogg", 0.699),
    ("voice/vivian/t20.ogg", 0.859),
    ("voice/vivian/t21.ogg", 0.72),
    ("voice/vivian/t22.ogg", 0.731),
    ("voice/vivian/t23.ogg", 0.72),
    ("voice/vivian/t24.ogg", 0.763),
    ("voice/vivian/t25.ogg", 0.795),
    ("voice/vivian/t26.ogg", 0.881),
    ("voice/vivian/t27.ogg", 0.64),
    ("voice/vivian/t28.ogg", 0.763),
    ("voice/vivian/t29.ogg", 0.714),
    ("voice/vivian/t30.ogg", 0.656),
    ("voice/vivian/t31.ogg", 0.741),
    ("voice/vivian/t32.ogg", 0.699),
    ("voice/vivian/t33.ogg", 0.656),
    ("voice/vivian/ting.ogg", 0.687),
    ("voice/vivian/zimo.ogg", 0.741),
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
        for asset in ["sfx/tile_01.ogg", "sfx/shuffle.ogg", "voice/tide/t00.ogg"] {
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
