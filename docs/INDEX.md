# 文档索引

这里盘点仓库里的全部文档：哪些是现行参考、哪些是历史快照、哪些已被取代。
文件自身仍是权威内容；本页只说明“去哪看什么、哪些别当现状”。

## 入口

| 文档 | 说明 |
|---|---|
| [`../README.md`](../README.md) | 项目总览、上手、验收数据、踩坑 |
| [`../CHANGELOG.md`](../CHANGELOG.md) | 发版记录（按版本追加） |
| [`../CONTRIBUTING.md`](../CONTRIBUTING.md) | 贡献约定 |
| [`../assets/NOTICE.md`](../assets/NOTICE.md) | 素材来源与授权（再分发必看） |
| [`../corpus/README.md`](../corpus/README.md) | 12 局回归语料说明 |

## 现行参考

| 文档 | 内容 |
|---|---|
| [`RULES.md`](RULES.md) | 规则清单，每条对应测试；改规则要同步改这里 |
| [`TALK.md`](TALK.md) | 牌搭子说话链路的设计与实测 |
| [`TALK-KEYS.md`](TALK-KEYS.md) | 两个 API Key 怎么拿、怎么填、报错怎么查 |
| [`TALK-CONTENT.md`](TALK-CONTENT.md) | 话术库：何时说、谁来说、说什么 |
| [`CHARACTERS.md`](CHARACTERS.md) | 三个牌搭子的人设 |
| [`ASSETS.md`](ASSETS.md) | 素材烘焙与目录约定 |
| [`DISTRIBUTION.md`](DISTRIBUTION.md) | 三平台打包、发布与安装说明 |
| [`SHARE.md`](SHARE.md) | 战绩海报/分享流程 |
| [`CLIPS.md`](CLIPS.md) | 高光片段：设计预留，当前版本不做 |
| [`ENV-AUDIT.md`](ENV-AUDIT.md) | `MJ3D_*` 环境变量盘点（**自动生成**：`python3 tools/env-audit.py`，CI 用 `--check`） |
| [`README.md`](README.md) | `docs/` 过程截图索引（77 张） |
| [`RECORDING.md`](RECORDING.md) | 宣传片录制命令与坑（配 `paidazi-shooting-script.md`） |
| [`SHOOTING.md`](SHOOTING.md) | 宣传片分镜与拍摄方案 |
| [`PLAN.md`](PLAN.md) | 按日期分节的决策记录（非常长；历史细节以它为准，数字/现状以 README/RULES/测试为准） |

## 历史快照（不要当现状）

| 文档 | 时间 | 说明 |
|---|---|---|
| [`ARCH-REVIEW.md`](ARCH-REVIEW.md) | 2026-11-17 | 架构检视快照 |
| [`REVIEW-2026-11-19.md`](REVIEW-2026-11-19.md) | 2026-11-19 | 代码检视快照 |
| [`REVIEW-2026-11-20.md`](REVIEW-2026-11-20.md) | 2026-11-20 | 代码检视快照 |
| [`REVIEW-2026-11-26.md`](REVIEW-2026-11-26.md) | 2026-11-26 | 代码检视快照（0.13.0 之后） |
| [`ENV.md`](ENV.md) | 2026-11-20 | **旧版**环境变量清单，已被 `ENV-AUDIT.md` + `tools/env-audit.py` 取代（文首已注明） |

这些快照里的问题清单/数量是当时的结论，修没修要看代码与当前测试，不要直接引用为现状。

## 鸿蒙移植（`harmonyos-tablet` 分支，尚未合并 main）

| 文档 | 内容 |
|---|---|
| [`../ohos/README.md`](../ohos/README.md) | 移植现状、目录结构、构建/部署、已实现功能、已知限制、移植踩坑 |
| [`../ohos/PERFORMANCE.md`](../ohos/PERFORMANCE.md) | 性能测试方法、完整实验记录、瓶颈数据与结论（含 tablet/phone、gamePerformance、PresentMode、XEngine VRS 探测） |
| [`../ohos/screenshots/`](../ohos/screenshots/) | 平板/手机菜单与牌局截图 |

## 第三方文档（不要改）

- `third_party/*/README.md`、`CHANGELOG.md` 等是随 vendored Bevy/wgpu/winit 上游带入的
  文档，随上游版本走，不属于本项目维护范围。
- `docs/` 下的 `.webp` 是过程截图证据，索引见 [`README.md`](README.md)。
