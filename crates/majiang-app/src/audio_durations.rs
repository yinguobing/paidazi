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
    ("talk/1-bao-0.ogg", 1.496),
    ("talk/1-bao-1.ogg", 1.821),
    ("talk/1-bao-2.ogg", 1.181),
    ("talk/1-brag-0.ogg", 1.626),
    ("talk/1-brag-1.ogg", 0.57),
    ("talk/1-calc-0.ogg", 1.283),
    ("talk/1-calc-1.ogg", 0.554),
    ("talk/1-care-0.ogg", 1.074),
    ("talk/1-care-1.ogg", 0.681),
    ("talk/1-danger-0.ogg", 1.239),
    ("talk/1-danger-1.ogg", 0.769),
    ("talk/1-danger-2.ogg", 1.405),
    ("talk/1-deadwall-0.ogg", 1.341),
    ("talk/1-deadwall-1.ogg", 0.891),
    ("talk/1-declare-0.ogg", 0.432),
    ("talk/1-declare-1.ogg", 0.906),
    ("talk/1-declare-2.ogg", 0.736),
    ("talk/1-hit-0.ogg", 0.746),
    ("talk/1-hit-1.ogg", 1.233),
    ("talk/1-hit-2.ogg", 0.869),
    ("talk/1-kong-0.ogg", 0.397),
    ("talk/1-kong-1.ogg", 0.84),
    ("talk/1-kong-2.ogg", 0.893),
    ("talk/1-late-0.ogg", 1.243),
    ("talk/1-late-1.ogg", 0.755),
    ("talk/1-listen-0.ogg", 1.582),
    ("talk/1-listen-1.ogg", 0.985),
    ("talk/1-lose-0.ogg", 1.29),
    ("talk/1-lose-1.ogg", 0.795),
    ("talk/1-moan-0.ogg", 1.002),
    ("talk/1-moan-1.ogg", 1.389),
    ("talk/1-moan-2.ogg", 1.182),
    ("talk/1-open-0.ogg", 1.317),
    ("talk/1-open-1.ogg", 1.099),
    ("talk/1-pong-0.ogg", 0.915),
    ("talk/1-pong-1.ogg", 1.068),
    ("talk/1-pong-2.ogg", 0.533),
    ("talk/1-reply-0.ogg", 0.479),
    ("talk/1-reply-1.ogg", 0.496),
    ("talk/1-safe-0.ogg", 0.919),
    ("talk/1-safe-1.ogg", 1.015),
    ("talk/1-settle-0.ogg", 1.297),
    ("talk/1-settle-1.ogg", 0.899),
    ("talk/1-tic-0.ogg", 0.737),
    ("talk/1-tic-1.ogg", 1.077),
    ("talk/1-tic-2.ogg", 0.859),
    ("talk/1-tic-3.ogg", 1.099),
    ("talk/1-win-0.ogg", 0.395),
    ("talk/1-win-1.ogg", 1.009),
    ("talk/1-zimo-0.ogg", 1.253),
    ("talk/1-zimo-1.ogg", 1.102),
    ("talk/2-bao-0.ogg", 0.95),
    ("talk/2-bao-1.ogg", 0.968),
    ("talk/2-bao-2.ogg", 0.597),
    ("talk/2-brag-0.ogg", 0.856),
    ("talk/2-brag-1.ogg", 1.052),
    ("talk/2-calc-0.ogg", 1.113),
    ("talk/2-calc-1.ogg", 0.792),
    ("talk/2-care-0.ogg", 0.672),
    ("talk/2-care-1.ogg", 0.595),
    ("talk/2-danger-0.ogg", 1.071),
    ("talk/2-danger-1.ogg", 0.901),
    ("talk/2-danger-2.ogg", 0.697),
    ("talk/2-deadwall-0.ogg", 0.835),
    ("talk/2-deadwall-1.ogg", 0.702),
    ("talk/2-declare-0.ogg", 0.776),
    ("talk/2-declare-1.ogg", 1.089),
    ("talk/2-declare-2.ogg", 0.696),
    ("talk/2-hit-0.ogg", 1.431),
    ("talk/2-hit-1.ogg", 1.024),
    ("talk/2-hit-2.ogg", 0.525),
    ("talk/2-kong-0.ogg", 0.932),
    ("talk/2-kong-1.ogg", 0.689),
    ("talk/2-late-0.ogg", 0.932),
    ("talk/2-late-1.ogg", 0.955),
    ("talk/2-listen-0.ogg", 1.109),
    ("talk/2-listen-1.ogg", 1.02),
    ("talk/2-lose-0.ogg", 0.622),
    ("talk/2-lose-1.ogg", 0.493),
    ("talk/2-moan-0.ogg", 0.687),
    ("talk/2-moan-1.ogg", 1.1),
    ("talk/2-moan-2.ogg", 1.057),
    ("talk/2-open-0.ogg", 0.597),
    ("talk/2-open-1.ogg", 1.317),
    ("talk/2-pong-0.ogg", 1.081),
    ("talk/2-pong-1.ogg", 0.932),
    ("talk/2-pong-2.ogg", 1.212),
    ("talk/2-reply-0.ogg", 0.589),
    ("talk/2-reply-1.ogg", 0.895),
    ("talk/2-safe-0.ogg", 0.87),
    ("talk/2-safe-1.ogg", 0.819),
    ("talk/2-settle-0.ogg", 0.774),
    ("talk/2-settle-1.ogg", 0.808),
    ("talk/2-tic-0.ogg", 0.531),
    ("talk/2-tic-1.ogg", 0.574),
    ("talk/2-tic-2.ogg", 0.501),
    ("talk/2-tic-3.ogg", 0.42),
    ("talk/2-win-0.ogg", 0.705),
    ("talk/2-win-1.ogg", 0.459),
    ("talk/2-zimo-0.ogg", 0.75),
    ("talk/2-zimo-1.ogg", 0.989),
    ("talk/3-bao-0.ogg", 0.508),
    ("talk/3-bao-1.ogg", 0.452),
    ("talk/3-bao-2.ogg", 0.419),
    ("talk/3-brag-0.ogg", 0.535),
    ("talk/3-brag-1.ogg", 0.463),
    ("talk/3-calc-0.ogg", 0.951),
    ("talk/3-calc-1.ogg", 0.558),
    ("talk/3-care-0.ogg", 0.728),
    ("talk/3-care-1.ogg", 0.425),
    ("talk/3-danger-0.ogg", 0.572),
    ("talk/3-danger-1.ogg", 0.812),
    ("talk/3-danger-2.ogg", 0.318),
    ("talk/3-deadwall-0.ogg", 0.613),
    ("talk/3-deadwall-1.ogg", 0.432),
    ("talk/3-declare-0.ogg", 0.343),
    ("talk/3-declare-1.ogg", 0.212),
    ("talk/3-declare-2.ogg", 0.246),
    ("talk/3-hit-0.ogg", 0.198),
    ("talk/3-hit-1.ogg", 0.291),
    ("talk/3-hit-2.ogg", 0.458),
    ("talk/3-kong-0.ogg", 0.262),
    ("talk/3-kong-1.ogg", 1.341),
    ("talk/3-kong-2.ogg", 0.372),
    ("talk/3-late-0.ogg", 0.697),
    ("talk/3-late-1.ogg", 0.749),
    ("talk/3-listen-0.ogg", 0.38),
    ("talk/3-listen-1.ogg", 0.613),
    ("talk/3-lose-0.ogg", 0.182),
    ("talk/3-lose-1.ogg", 0.478),
    ("talk/3-open-0.ogg", 0.312),
    ("talk/3-open-1.ogg", 0.433),
    ("talk/3-pong-0.ogg", 0.273),
    ("talk/3-pong-1.ogg", 0.431),
    ("talk/3-pong-2.ogg", 0.179),
    ("talk/3-reply-0.ogg", 0.218),
    ("talk/3-reply-1.ogg", 0.362),
    ("talk/3-safe-0.ogg", 0.329),
    ("talk/3-safe-1.ogg", 0.794),
    ("talk/3-settle-0.ogg", 1.019),
    ("talk/3-settle-1.ogg", 0.438),
    ("talk/3-tic-0.ogg", 0.189),
    ("talk/3-tic-1.ogg", 0.413),
    ("talk/3-tic-2.ogg", 0.535),
    ("talk/3-tic-3.ogg", 0.306),
    ("talk/3-win-0.ogg", 0.445),
    ("talk/3-win-1.ogg", 0.345),
    ("talk/3-zimo-0.ogg", 0.432),
    ("talk/3-zimo-1.ogg", 0.476),
    ("voice/stella/hu.ogg", 0.327),
    ("voice/stella/kong.ogg", 0.336),
    ("voice/stella/pong.ogg", 0.287),
    ("voice/stella/t00.ogg", 0.315),
    ("voice/stella/t01.ogg", 0.386),
    ("voice/stella/t02.ogg", 0.55),
    ("voice/stella/t03.ogg", 0.475),
    ("voice/stella/t04.ogg", 0.373),
    ("voice/stella/t05.ogg", 0.368),
    ("voice/stella/t06.ogg", 0.506),
    ("voice/stella/t07.ogg", 0.353),
    ("voice/stella/t08.ogg", 0.401),
    ("voice/stella/t09.ogg", 0.411),
    ("voice/stella/t10.ogg", 0.563),
    ("voice/stella/t11.ogg", 0.489),
    ("voice/stella/t12.ogg", 0.495),
    ("voice/stella/t13.ogg", 0.369),
    ("voice/stella/t14.ogg", 0.47),
    ("voice/stella/t15.ogg", 0.586),
    ("voice/stella/t16.ogg", 0.369),
    ("voice/stella/t17.ogg", 0.411),
    ("voice/stella/t18.ogg", 0.364),
    ("voice/stella/t19.ogg", 0.421),
    ("voice/stella/t20.ogg", 0.435),
    ("voice/stella/t21.ogg", 0.521),
    ("voice/stella/t22.ogg", 0.41),
    ("voice/stella/t23.ogg", 0.458),
    ("voice/stella/t24.ogg", 0.411),
    ("voice/stella/t25.ogg", 0.526),
    ("voice/stella/t26.ogg", 0.441),
    ("voice/stella/t27.ogg", 0.363),
    ("voice/stella/t28.ogg", 0.417),
    ("voice/stella/t29.ogg", 0.382),
    ("voice/stella/t30.ogg", 0.457),
    ("voice/stella/t31.ogg", 0.418),
    ("voice/stella/t32.ogg", 0.522),
    ("voice/stella/t33.ogg", 0.438),
    ("voice/stella/ting.ogg", 0.445),
    ("voice/stella/zimo.ogg", 0.389),
    ("voice/tide-low/hu.ogg", 0.225),
    ("voice/tide-low/kong.ogg", 0.257),
    ("voice/tide-low/pong.ogg", 0.341),
    ("voice/tide-low/t00.ogg", 0.397),
    ("voice/tide-low/t01.ogg", 0.471),
    ("voice/tide-low/t02.ogg", 0.621),
    ("voice/tide-low/t03.ogg", 0.484),
    ("voice/tide-low/t04.ogg", 0.375),
    ("voice/tide-low/t05.ogg", 0.438),
    ("voice/tide-low/t06.ogg", 0.517),
    ("voice/tide-low/t07.ogg", 0.44),
    ("voice/tide-low/t08.ogg", 0.509),
    ("voice/tide-low/t09.ogg", 0.531),
    ("voice/tide-low/t10.ogg", 0.492),
    ("voice/tide-low/t11.ogg", 0.446),
    ("voice/tide-low/t12.ogg", 0.483),
    ("voice/tide-low/t13.ogg", 0.328),
    ("voice/tide-low/t14.ogg", 0.462),
    ("voice/tide-low/t15.ogg", 0.49),
    ("voice/tide-low/t16.ogg", 0.41),
    ("voice/tide-low/t17.ogg", 0.471),
    ("voice/tide-low/t18.ogg", 0.432),
    ("voice/tide-low/t19.ogg", 0.454),
    ("voice/tide-low/t20.ogg", 0.549),
    ("voice/tide-low/t21.ogg", 0.483),
    ("voice/tide-low/t22.ogg", 0.443),
    ("voice/tide-low/t23.ogg", 0.503),
    ("voice/tide-low/t24.ogg", 0.517),
    ("voice/tide-low/t25.ogg", 0.447),
    ("voice/tide-low/t26.ogg", 0.489),
    ("voice/tide-low/t27.ogg", 0.403),
    ("voice/tide-low/t28.ogg", 0.387),
    ("voice/tide-low/t29.ogg", 0.585),
    ("voice/tide-low/t30.ogg", 0.329),
    ("voice/tide-low/t31.ogg", 0.466),
    ("voice/tide-low/t32.ogg", 0.437),
    ("voice/tide-low/t33.ogg", 0.428),
    ("voice/tide-low/ting.ogg", 0.399),
    ("voice/tide-low/zimo.ogg", 0.445),
    ("voice/tide/hu.ogg", 0.218),
    ("voice/tide/kong.ogg", 0.189),
    ("voice/tide/pong.ogg", 0.259),
    ("voice/tide/t00.ogg", 0.347),
    ("voice/tide/t01.ogg", 0.48),
    ("voice/tide/t02.ogg", 0.402),
    ("voice/tide/t03.ogg", 0.42),
    ("voice/tide/t04.ogg", 0.305),
    ("voice/tide/t05.ogg", 0.393),
    ("voice/tide/t06.ogg", 0.513),
    ("voice/tide/t07.ogg", 0.424),
    ("voice/tide/t08.ogg", 0.453),
    ("voice/tide/t09.ogg", 0.513),
    ("voice/tide/t10.ogg", 0.428),
    ("voice/tide/t11.ogg", 0.435),
    ("voice/tide/t12.ogg", 0.497),
    ("voice/tide/t13.ogg", 0.384),
    ("voice/tide/t14.ogg", 0.281),
    ("voice/tide/t15.ogg", 0.419),
    ("voice/tide/t16.ogg", 0.432),
    ("voice/tide/t17.ogg", 0.39),
    ("voice/tide/t18.ogg", 0.386),
    ("voice/tide/t19.ogg", 0.45),
    ("voice/tide/t20.ogg", 0.439),
    ("voice/tide/t21.ogg", 0.398),
    ("voice/tide/t22.ogg", 0.442),
    ("voice/tide/t23.ogg", 0.429),
    ("voice/tide/t24.ogg", 0.466),
    ("voice/tide/t25.ogg", 0.422),
    ("voice/tide/t26.ogg", 0.433),
    ("voice/tide/t27.ogg", 0.419),
    ("voice/tide/t28.ogg", 0.341),
    ("voice/tide/t29.ogg", 0.423),
    ("voice/tide/t30.ogg", 0.323),
    ("voice/tide/t31.ogg", 0.439),
    ("voice/tide/t32.ogg", 0.398),
    ("voice/tide/t33.ogg", 0.464),
    ("voice/tide/ting.ogg", 0.361),
    ("voice/tide/zimo.ogg", 0.35),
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
