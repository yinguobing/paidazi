# 标准答案

`corpus.json` 由旧引擎导出，用来保证 Rust 版**规则一模一样**。

- 12 局，四个规则预设各 3 局
- 每局记录：`actions`（谁做了什么）+ `steps`（每一步之后的牌局 SHA256 前 12 位）
- 重放方式：按 `actions` 顺序施加动作，每步之后算同样的指纹，逐位比对

指纹覆盖：牌墙张数、四家的手牌计数、副露、弃牌、报听状态，加上最近 8 个事件。

生成脚本在旧仓库：`node tools/export-corpus.mjs 12 corpus`

> 注意：生成脚本里 `Game.start()` 只调一次。旧版的 `autoPlay` 会看 log 是否为空
> 决定要不要再起一局 —— 顺手调了 `start()` 又交给 `autoPlay`，会重发一遍牌。
