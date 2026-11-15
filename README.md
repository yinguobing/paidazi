# 麻将 3D（Bevy）

山西麻将的 3D 重制版：坐在牌桌边，用真人视角打牌。三个 AI 对手保留原来的脾气。

**状态：M0–M4 完成（规则、状态机、算番、AI 全部与 JS 版逐位对齐），M5（场景）刚起步。**
计划见 [`docs/PLAN.md`](docs/PLAN.md)，规则验收表见 [`docs/RULES.md`](docs/RULES.md)。

![M0 场景](docs/m0-scene.png)

> 这是 M0 的空场景：按 PLAN §3 的尺寸摆的桌面、相机（眼高 1200 mm、俯角 18°、FOV 58°）和主光。
> 牌面、牌墙、弃牌区和交互在 M5–M6。

## 现在能跑什么

```bash
cargo run -p majiang-app                                  # 空场景
MJ3D_SHOT=/tmp/x.png cargo run -p majiang-app             # 渲染 90 帧后截屏退出（验收用）
cargo test --workspace                                    # 全部 56 个测试
cargo run -p majiang-ai --example stats -- 400            # 四 AI 自播 400 局的牌力体检
```

## 已验证（全部可复现）

规则不靠人眼比对，靠**可执行的标准答案**。

| 验的是什么 | 命令 | 结果 |
|---|---|---|
| 旧版手牌测试 1:1 移植 | `cargo test -p majiang-core --test hand` | 旧 `hand.test.mjs` 20 例 + 3 例听牌型 |
| 手牌分析与 JS 逐条对照 | `--test hand_golden` | 200 手牌 / 899 次打牌评估 |
| 算番与 JS 逐条对照 | `--test score_golden` | 120 手，底分 + 番种明细 |
| 响应/碰杠/报听/立四/抢杠/杠上开花 | `--test claims` | 13 例手工局面 |
| **corpus 12 局逐手重放** | `--test replay` | **563 手指纹逐字节一致** |
| AI 决策与 JS 逐手对照 | `cargo test -p majiang-ai` | **563 个决策全部相同** |
| 自播 100 局计数基线 | `--test selfplay_baseline` | 荒庄/自摸/番种/事件数逐项相同 |

两条数值基线（PLAN §2）的实测值：

- 自播 400 局（默认山西、四家老陈、seed 序列同旧版 `tools/stats.mjs`）：
  **荒庄率 3.5%（14/400）**，与 JS 版完全一致。
  PLAN 里写的 6.7% 是旧版更早一次测量的数字，现行 JS 代码就是 3.5% —— 以 JS 为准。
- **摸到第 16 张时听牌 42.4%**（67/158 个样本），与 PLAN 的 45% 同量级；
  严格对照以「与 JS 决策一致」为准，百分比只做体检。

## 目录

```
crates/majiang-core/   纯规则：牌、胡牌判定、向听、状态机、算番、指纹。不依赖 Bevy
  tests/               旧版测试移植 + 与 JS 引擎的对照数据（fixtures/）
crates/majiang-ai/     AI：向听 + 有效张 + 危险度，三种性格、两档难度
crates/majiang-app/    Bevy 应用：场景、交互、音频（M5 起）
corpus/                旧引擎导出的 12 局「标准答案」
tools/                 从 JS 引擎生成对照数据的脚本（需要 ../majiang 仓库）
assets/faces/          34 张传统牌面（CC0），见 docs/ASSETS.md
docs/                  计划、规则、素材说明
```

## 从 JS 版移植的两条原则

1. **规则只认指纹。** `corpus/corpus.json` 每一步都带整局 SHA256 前 12 位，重放时逐位比。
   任何一步分叉，测试直接说是第几局第几手、什么动作。
2. **AI 只认决策。** 同种子、同性格、同局面下，Rust 选出的牌必须和 JS 一模一样；
   563 个决策 + 100 局自播的计数都对齐了，才允许说「移植完成」。

对照数据全部由脚本生成，不是手抄：
`tools/gen-hand-golden.mjs`、`tools/gen-score-golden.mjs`、`tools/gen-selfplay-baseline.mjs`。

## 已知缺口（还没做）

- `winEndsRound` 在旧引擎里只是个字段，引擎胡了就结束 —— 跟旧版行为一致，但字段本身没生效
- 轮庄（`dealer = (roundNo - 1) % 4`）在旧版 `server.mjs` 里，还没搬到 Rust（M7）
- 场景只有桌子和灯：牌面图集、牌墙、弃牌区、拾取交互都还没上（M5–M6）
- 音效、结算面板、打包（M7–M8）
