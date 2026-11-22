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
    ("voice/dylan/hu.ogg", 0.55),
    ("voice/dylan/kong.ogg", 0.4),
    ("voice/dylan/pong.ogg", 0.507),
    ("voice/dylan/t00.ogg", 0.4),
    ("voice/dylan/t01.ogg", 0.72),
    ("voice/dylan/t02.ogg", 0.56),
    ("voice/dylan/t03.ogg", 0.64),
    ("voice/dylan/t04.ogg", 0.56),
    ("voice/dylan/t05.ogg", 0.635),
    ("voice/dylan/t06.ogg", 0.667),
    ("voice/dylan/t07.ogg", 0.485),
    ("voice/dylan/t08.ogg", 0.56),
    ("voice/dylan/t09.ogg", 0.709),
    ("voice/dylan/t10.ogg", 0.773),
    ("voice/dylan/t11.ogg", 0.507),
    ("voice/dylan/t12.ogg", 0.8),
    ("voice/dylan/t13.ogg", 0.507),
    ("voice/dylan/t14.ogg", 0.667),
    ("voice/dylan/t15.ogg", 0.795),
    ("voice/dylan/t16.ogg", 0.56),
    ("voice/dylan/t17.ogg", 0.507),
    ("voice/dylan/t18.ogg", 0.4),
    ("voice/dylan/t19.ogg", 0.56),
    ("voice/dylan/t20.ogg", 0.72),
    ("voice/dylan/t21.ogg", 0.667),
    ("voice/dylan/t22.ogg", 0.72),
    ("voice/dylan/t23.ogg", 0.72),
    ("voice/dylan/t24.ogg", 0.731),
    ("voice/dylan/t25.ogg", 0.507),
    ("voice/dylan/t26.ogg", 0.72),
    ("voice/dylan/t27.ogg", 0.507),
    ("voice/dylan/t28.ogg", 0.667),
    ("voice/dylan/t29.ogg", 0.56),
    ("voice/dylan/t30.ogg", 0.603),
    ("voice/dylan/t31.ogg", 0.56),
    ("voice/dylan/t32.ogg", 0.763),
    ("voice/dylan/t33.ogg", 0.72),
    ("voice/dylan/ting.ogg", 0.7),
    ("voice/dylan/zimo.ogg", 0.703),
    ("voice/eric/hu.ogg", 0.741),
    ("voice/eric/kong.ogg", 0.507),
    ("voice/eric/pong.ogg", 0.468),
    ("voice/eric/t00.ogg", 0.581),
    ("voice/eric/t01.ogg", 0.667),
    ("voice/eric/t02.ogg", 0.63),
    ("voice/eric/t03.ogg", 0.709),
    ("voice/eric/t04.ogg", 0.766),
    ("voice/eric/t05.ogg", 0.827),
    ("voice/eric/t06.ogg", 0.656),
    ("voice/eric/t07.ogg", 0.651),
    ("voice/eric/t08.ogg", 0.56),
    ("voice/eric/t09.ogg", 0.72),
    ("voice/eric/t10.ogg", 0.752),
    ("voice/eric/t11.ogg", 0.603),
    ("voice/eric/t12.ogg", 0.752),
    ("voice/eric/t13.ogg", 0.573),
    ("voice/eric/t14.ogg", 0.695),
    ("voice/eric/t15.ogg", 0.753),
    ("voice/eric/t16.ogg", 0.56),
    ("voice/eric/t17.ogg", 0.688),
    ("voice/eric/t18.ogg", 0.56),
    ("voice/eric/t19.ogg", 0.56),
    ("voice/eric/t20.ogg", 0.7),
    ("voice/eric/t21.ogg", 0.848),
    ("voice/eric/t22.ogg", 0.633),
    ("voice/eric/t23.ogg", 0.676),
    ("voice/eric/t24.ogg", 0.714),
    ("voice/eric/t25.ogg", 0.63),
    ("voice/eric/t26.ogg", 0.645),
    ("voice/eric/t27.ogg", 0.72),
    ("voice/eric/t28.ogg", 0.639),
    ("voice/eric/t29.ogg", 0.56),
    ("voice/eric/t30.ogg", 0.72),
    ("voice/eric/t31.ogg", 0.585),
    ("voice/eric/t32.ogg", 0.537),
    ("voice/eric/t33.ogg", 0.651),
    ("voice/eric/ting.ogg", 0.667),
    ("voice/eric/zimo.ogg", 0.72),
    ("voice/serena/hu.ogg", 0.557),
    ("voice/serena/kong.ogg", 0.464),
    ("voice/serena/pong.ogg", 0.528),
    ("voice/serena/t00.ogg", 0.667),
    ("voice/serena/t01.ogg", 0.72),
    ("voice/serena/t02.ogg", 0.741),
    ("voice/serena/t03.ogg", 0.752),
    ("voice/serena/t04.ogg", 0.645),
    ("voice/serena/t05.ogg", 0.827),
    ("voice/serena/t06.ogg", 0.816),
    ("voice/serena/t07.ogg", 0.644),
    ("voice/serena/t08.ogg", 0.72),
    ("voice/serena/t09.ogg", 0.72),
    ("voice/serena/t10.ogg", 0.763),
    ("voice/serena/t11.ogg", 0.827),
    ("voice/serena/t12.ogg", 0.88),
    ("voice/serena/t13.ogg", 0.859),
    ("voice/serena/t14.ogg", 0.976),
    ("voice/serena/t15.ogg", 0.763),
    ("voice/serena/t16.ogg", 0.637),
    ("voice/serena/t17.ogg", 0.72),
    ("voice/serena/t18.ogg", 0.667),
    ("voice/serena/t19.ogg", 0.674),
    ("voice/serena/t20.ogg", 0.88),
    ("voice/serena/t21.ogg", 0.866),
    ("voice/serena/t22.ogg", 0.726),
    ("voice/serena/t23.ogg", 0.747),
    ("voice/serena/t24.ogg", 0.837),
    ("voice/serena/t25.ogg", 0.763),
    ("voice/serena/t26.ogg", 0.827),
    ("voice/serena/t27.ogg", 0.645),
    ("voice/serena/t28.ogg", 0.732),
    ("voice/serena/t29.ogg", 0.805),
    ("voice/serena/t30.ogg", 0.55),
    ("voice/serena/t31.ogg", 0.64),
    ("voice/serena/t32.ogg", 0.638),
    ("voice/serena/t33.ogg", 0.782),
    ("voice/serena/ting.ogg", 0.773),
    ("voice/serena/zimo.ogg", 0.891),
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
        for asset in ["sfx/tile_01.ogg", "sfx/shuffle.ogg", "voice/serena/t00.ogg"] {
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
