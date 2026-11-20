//! 环境声清单 —— **由 `tools/ambience-build.py` 生成，别手改**。
//!
//! 每条都是已经接成无缝循环、并按 EBU R128 归一化过积分响度的 ogg。
//! 这里的 `lufs` / `loop_secs` 是量出来的，不是设想的：换素材就重跑工具。

/// 一层做好的环境声。
pub struct Built {
    /// 层名：`MJ3D_AMB_LAYERS=insects,stream` 用这个点单
    pub id: &'static str,
    /// 相对 `assets/` 的路径
    pub path: &'static str,
    /// 循环一次多长（交叉淡化之后）
    pub loop_secs: f32,
    /// 积分响度（LUFS）
    pub lufs: f32,
    /// 相对第一层的增益（dB）
    pub gain_db: f32,
}

pub const LAYERS: &[Built] = &[
    Built {
        id: "insects",
        path: "sfx/ambience/insects.ogg",
        loop_secs: 8.807,
        lufs: -25.9,
        gain_db: 0.0,
    },
    Built {
        id: "leaves",
        path: "sfx/ambience/leaves.ogg",
        loop_secs: 7.557,
        lufs: -26.0,
        gain_db: -5.0,
    },
    Built {
        id: "stream",
        path: "sfx/ambience/stream.ogg",
        loop_secs: 6.807,
        lufs: -26.0,
        gain_db: -11.0,
    },
];
