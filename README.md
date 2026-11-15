# 麻将 3D（Bevy）

山西麻将的 3D 重制版：坐在牌桌边，用真人视角打牌。三个 AI 对手保留原来的脾气。

**状态：尚未开工。** 先读 [`docs/PLAN.md`](docs/PLAN.md)。

- 规则从 `majiang`（Node + 浏览器的 2D 版）移植，**规则不变**
- `corpus/corpus.json` 是从旧引擎导出的"标准答案"：12 局的完整动作序列与每步状态指纹，
  Rust 版必须逐手对上
- 规则清单见 [`docs/RULES.md`](docs/RULES.md)

## 目录（规划）

```
crates/majiang-core   纯规则：牌、胡牌判定、对局状态机、算分（不依赖 Bevy）
crates/majiang-ai     AI 决策：向听、有效张、危险度、三种性格
crates/majiang-app    Bevy 应用：3D 场景、交互、音频
corpus/               重放测试用的标准答案
docs/                 计划与规则
```
