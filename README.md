# 牌搭子 · Paidazi

一张能坐下来的三维牌桌。忻州一带的打法，四家、一将、单机。

![牌桌](docs/readme-hero.webp)

> 苏苏：我和国冰对倒一张六万，二姨夫偏了点给了自己——这账算下来，还是我亏

这句话是她自己说的。她看得见牌河、记得住谁点过炮，也有自己的脾气：
输的时候阴阳你，赢的时候装大度。

一个人写的。五万四千行 Rust，五百一十二个测试。

---

## 现在能做什么

**打一局完整的牌。** 洗牌、码墙、掷骰子定开牌位、发牌、摸打，报听之后手牌锁死、
摸什么打什么，胡了把牌推倒给你看。牌墙尾部永远留十六张，摸不动就荒庄。
不能吃，只能碰和杠。

**四个人都坐在桌上。** 老炮见碰就碰、报听最早、放铳也最多；老陈不碰不杠，
坐着不动专等你点炮；苏苏算得最清，还总说自己不行。三份性格是三个参数，
不是三段文案。

**搭子会说话。** 每一手之后，桌上某个人会问自己一句"这值得说吗"，值得就现场写一句
一到三秒的话，不值得就谁也不说话。你按住 `V` 可以直接跟他们聊牌——问刚才那张牌为什么打，
或者单纯损他们两句。

**看得见的牌桌。** 台呢、胡桃木框、四家牌墙、桌心的方位字可翻面成碰杠胡过；
桌子摆在一间四面挂着永乐宫《朝元图》壁画的殿里，牌身和牌背都是实心的。
一局结束时牌匾升起来、成就牌和弃牌可以点着切换。视角按住 Shift 可以抬到顶视，
整桌一览无余。

**打完能拿走一张海报。** 一局结束右下角弹出战绩卡，点开存图，发给谁看都行。

## 现在还不能

- **只有一套打法**（扣点子 / 忻州默认），设置里不开放切换。引擎里另有四套预设
  （忻州番制、太原、榆次、长治），没接到菜单上。
- **没有联机**。四家全在本机。
- **搭子说话要你自己的 API Key**（DeepSeek 写词 + 阿里百炼合成语音）。
  不配也能玩，就是桌上四个人一句话不说。
- **安装包没有代码签名**。跳提示、要右键，都绕不过去——见下面「跑起来」那节。
- **没有 HarmonyOS / 手机版发布包**。鸿蒙移植在 `harmonyos-tablet` 分支上开发中，
  还没合并进主分支；Bevy 官方也还没有 OpenHarmony 后端。

## 跑起来

### 直接玩

去 [Releases](https://github.com/yinguobing/paidazi/releases) 下对应平台的包：

- **Windows** —— `setup.exe`，一路「下一步」。会跳一次「Windows 已保护你的电脑」，
  点「更多信息」→「仍要运行」。没买代码签名证书，这是正常提示。
- **macOS** —— `.app`，Apple 芯片和 Intel 芯片各一个包，下错了打不开。
  第一次要右键「打开」，不是双击。
- **Linux** —— 解压直接跑。

包里都附了安装说明图（`安装-Windows.png` / `安装-Mac.png`），
卡住的话照着点。Windows 和 macOS 的包都没有签名，这一步绕不过去。

### 从源码

需要 GPU 支持 Vulkan / Metal / DX12。Rust 1.89 以上，edition 2024。

```bash
# Linux（Ubuntu / Debian 系）
sudo apt install -y libasound2-dev libudev-dev pkg-config \
                    libxkbcommon-dev libwayland-dev libx11-dev
cargo run --release -p majiang-app

# macOS / Windows 直接编
cargo run --release -p majiang-app
```

第一次跑会编译 Bevy，耐心等。之后改代码重编是几十秒。

```bash
cargo test --workspace      # 512 个测试，约 20 秒
```

要自己出包的话：Windows 走 Inno，Linux 走 `.desktop`，macOS 打成 `.app`。
配置在 `packaging/` 和 `tools/`，随包发的说明图在 `packaging/user/`。

## 让搭子说话

需要两个 Key，都只是读权限的普通 Key，填在首次启动的引导里，或者
`~/.config/paidazi/{deepseek,dashscope}.key`：

- **DeepSeek** —— 写那一句话。怎么拿 Key：<https://yinguobing.cn/help/deepseek-api-key.html>
- **阿里百炼** —— 把话念出来。怎么拿 Key：<https://yinguobing.cn/help/bailian-api-key.html>

两篇都是写给第一次碰 API 的人看的：实名认证、充值/开通、在哪儿复制、
报错怎么对。游戏内怎么填、配没配上怎么看、常见报错怎么查，写在
`docs/TALK-KEYS.md`。

两个都不填：桌上静音，牌照打。
只填 DeepSeek：有字幕，没声音。
只填百炼：没词可念。

链路的约束只有一条：**牌局一秒都不等人**。判断、写词、合成都扔到后台线程，
晚了就干脆不说。主线程只做 `try_recv`。

## 仓库里有什么

```
crates/majiang-core/   纯规则：牌、胡牌判定、向听、状态机、算番、指纹。不依赖 Bevy
crates/majiang-ai/     AI 打牌：向听 + 有效张 + 危险度，三种性格
crates/majiang-talk/   说话：判断该不该说、写词、合成、播放队列
crates/majiang-app/    Bevy 应用：场景、交互、音频、菜单、结算
corpus/                12 局「标准答案」，逐手指纹比对用
packaging/             三平台打包与安装器
tools/                 素材烘焙、对照数据生成、验收脚本
docs/                  计划、规则、素材、说话链路、代码检视，以及 77 张过程截图
```

文档从这几份开始看：

- [`docs/INDEX.md`](docs/INDEX.md) —— 全部文档索引与现状（现行参考 / 历史快照 / 旧版说明）
- [`docs/PLAN.md`](docs/PLAN.md) —— 计划与全部决策记录（按日期分节，很长）
- [`docs/RULES.md`](docs/RULES.md) —— 规则清单，每条都对应一个测试
- [`docs/TALK.md`](docs/TALK.md) —— 说话链路的设计与实测
- [`docs/TALK-KEYS.md`](docs/TALK-KEYS.md) —— 两个 Key 怎么拿、怎么填、出错怎么查
- [`docs/CHARACTERS.md`](docs/CHARACTERS.md) —— 三个搭子的人设
- [`docs/README.md`](docs/README.md) —— 那 77 张截图分别是什么
- [`docs/DISTRIBUTION.md`](docs/DISTRIBUTION.md) —— 怎么打包、发到哪

## 怎么验收的

这个项目不靠人眼比对规则。

| 验的是什么 | 命令 | 结果 |
|---|---|---|
| 12 局牌逐手重放 | `cargo test -p majiang-core --test replay` | 563 手指纹逐字节一致 |
| 手牌与判定 | `--test hand_golden` | 200 手 / 899 次打牌评估 |
| 算番 | `--test score_golden` | 120 手，底分与番种明细 |
| 响应、碰杠、报听、立四、抢杠、杠上开花 | `--test claims` | 18 例手工局面 |
| AI 决策基线 | `cargo test -p majiang-ai --test corpus_decisions` | 563 个局面逐个钉住 |
| 一步一动作 | `--test step_size` | 40 局 / 1932 步，单步最多 3 条事件 |

规则改了要同时改 `docs/RULES.md`，测试会当场抓住漏改的地方。

## 踩过的坑

（这段留着给以后接手的人，也是这个项目最贵的部分。）

- **`Plane3d` 本来就是平躺的**：想让它躺在桌面上什么都别加，再叠一个 `-90°` 的
  X 轴旋转就把它立起来当牌子插在桌上了。平躺的面片要换朝向，只绕 Y 转。
- **3D 视图里 `Text2d` 不显示**：Bevy 的 2D 渲染图只跑 2D 相机。桌面上的字只能烘成
  贴图贴在面片上。顺带：桌心也别摆实体牌——任何立得起来的牌都会被当成"能拿的牌"。
- **飞牌要连朝向一起插值**：牌墙上是躺着的、手牌是立着的。只插值位置，整批发牌时
  牌墙上方会"站起来一排牌"。另外还没轮到出发的牌要先藏起来。
- **牌墙两个口子都在拆墩**：队头和队尾（杠后补张）都是"先上层后下层"。渲染曾用
  "队头取走的张数"当偏移，队尾补走的格子没算进去，上层那张就挂在墙尾。
- **开局别急着发牌**：黑屏不是素材没加载完，是 3D 还要 1.9~3.0 s 才开始画东西。
  判据只能问画面本身：渲到 16×16 小图、把像素读回来，读到非黑才算真出图。
- **退出 SIGSEGV 是 NVIDIA 驱动的收尾竞态**：驱动先卸 `libnvidia-glvkspirv.so`，
  异步编译着色器的线程还在里面跑。解法是 `synchronous_pipeline_compilation: true`，
  副作用是加载时间反而从 2.5 s 掉到 0.9 s。
- **中文换行的 ICU4X 警告**：parley 默认不认 CJK 分词，每次排版都往裸 stderr 打一条，
  `RUST_LOG=off` 也压不住。打开 bevy 的 `complex_script_segmentation` 特性才行。
- **手牌层是独立的"拟真 UI 面板"**：正交相机 + 独立图层，不遵循场景透视。
  牌面材质一度直接 `unlit` 出原图（怕高光把墨迹从 0 抬到 63）；2026-11-19 又改回
  受光的 PBR 材质（牌面/牌身/桌面同一套，用 normal + MR 贴图区分墨迹和象牙），
  法线/MR 贴图要按线性空间加载，"雕刻"才有厚度。
- **素材里图案本身不居中**：34 张牌面的墨迹留白各不相同，按画布中心铺就是歪的。
  `tools/gen-face-offsets.py` 算出每张的包围盒偏移，运行时挪采样窗口。
- **灯的方位决定影子看不看得见**：主光原来在玩家正后方，牌影朝镜头方向落，
  全被牌自己挡住，整桌看着像悬浮。判断"有没有影子"要看远离镜头的方向。
- **Bevy 0.20 的聚光灯不投影**：同样的 `SpotLight` 在最小场景里连一个 15 cm 方块
  都没有影子，`DirectionalLight` 正常。所以主光用方向光，光池衰减交给 IBL。
- **影子偏置要按厘米尺度给**：默认值是按米级物体调的，24 mm 高的牌会被推走一圈影子。

## 与旧版的关系

这个项目一开始是另一个 JS 实现（未公开）的逐字节移植：每一步都比状态指纹，
每个决策都比 AI 的选择。现在规则和 AI 已经和那边脱钩了——那边是历史基准，
不再是约束。旧数据仍然留在 `corpus/` 里当回归网，防止"顺手改一个数把别的弄坏"。

`tools/legacy/` 里三个脚本是从旧仓库导出对照数据用的，公开版跑不了，也不需要跑。

## 素材与授权

牌面几何取自「一點麻雀」I.Mahjong（M+ 字型授权）；牌身模型来自
amenoasa 的 mahjong_assets（CC BY 4.0）；台呢、木料、房间全景来自 Poly Haven（CC0）；
环境声来自 elevenlabs.io；背景壁画为元《朝元图》（公有领域）；界面字体
Noto Sans SC、朱雀仿宋（SIL OFL 1.1，分发的是子集）。

完整清单见 [`assets/NOTICE.md`](assets/NOTICE.md)，再分发时请一并保留。

## 关于

一个人做的，不是公司产品。**不提供技术支持，不接收功能请求**——
有问题可以提 issue，我不保证回。代码是 MIT，随意取用。

「牌搭子 / Paidazi」这个名字和应用图标不在授权范围内，修改版请改名换图标。
