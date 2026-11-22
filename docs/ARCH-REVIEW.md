# 架构检视（2026-11-17）

先加功能之前的一次体检。结论先说：**骨架是对的，问题集中在 app 层的一处"设计漂移"和一圈
小范围的"配置/状态散落"，没有需要推倒重来的坑。** 下面按"值得保留 / 要修 / 不要动"分开写。

## 0. 一句话结论

| 层 | 判断 | 依据 |
|---|---|---|
| `majiang-core` | 健康 | 纯规则、无 Bevy；`state_hash` + corpus 12 局逐手重演是整套移植最值钱的闸；算番/向听拆成纯函数 |
| `majiang-ai` | 健康 | 只依赖 core，决策函数无副作用；corpus 决策对比 + 自播基线两套测试 |
| `majiang-app` | 能用，但**与 PLAN 写的架构已经不一致** | PLAN 说"引擎只产出事件、界面只消费事件"；实际是"状态变了就整桌重建 + 快照差分补动画"，每加一个动画就多一个快照 |

## 1. 现状数字

| 项 | 数值 |
|---|---|
| 代码量 | 12.5k 行（含测试），app 5.6k、core 2.4k、ai 0.5k |
| 测试 | 117 个，全跑一遍 ~4.7 s |
| 最长函数 | `play::sync_scene` 351 行；`scene::setup_table_scene` 387 行；`TileAssets::load` 209 行 |
| 宽参数（`too_many_arguments`） | 7 处 |
| `MJ3D_*` 开关 | 36 处 `std::env::var`，散在 4 个文件；其中十几处不是启动读一次，而是每次重建、每张牌甚至每帧读 |
| 动画快照 | `ghost_seen` / `meld_seen` / `last_round` 三个 `Local` + 每帧从 ECS 现取的 `prev_hand` |
| 座位名列表 | 9 处手写 `["你","老炮","苏苏","老陈"]` 或 `SeatSpec::new("你", true)` |
| `Table` 构造点 | 3 处（`start_game` + 两个测试 helper），加字段要改 3 个地方 |

## 2. 值得保留的（别动）

1. **单局引擎 + 事件日志 + `state_hash`**：corpus 12 局逐手指纹一致，这是"规则不跑偏"的地基。
2. **决策/文案抽成纯函数**：`score_win`、`advance`、`keep_dealer`、`buttons_for`、`settlement_lines`、
   `slide_k`、`wall_survivors` —— 都能不起窗口直接测，这条纪律要一直守。
3. **一张桌子只有一个几何映射**：`wall_slot` / `wall_survivors` / `hand_pose` / `discard_pose`
   是唯一真源，发牌、摸牌、牌墙渲染共用。之前墙尾悬空就是"另算一套"引起的，修完还立了穷举测试。
4. **重建式渲染**：136 张全拆重摆只要几毫秒，稳定 136 fps。这个规模下**不需要**事件驱动的增量场景，
   省下的复杂度远大于收益。
5. **烘贴图当字、共享材质不新建管线**：同步编译的前提，踩过坑（Text2d 不渲染、新材质卡顿）。

## 3. 问题清单

### P0 · 会咬人的（小修，半天内）

**A1 `circle` 有两份状态。** `Table.circle` 和 `Game.circle` 各存一份，算番读 `Game.circle`、
界面/结算读 `Table.circle`（`play.rs:85` / `engine.rs:324`）。哪天只改一处，界面显示南圈、算番按东圈，
而且不会报错。修法：`Table` 不再持有，全部读 `game.circle`（`advance()` 传参保留）。

**A2 测试里的 `Table` 字面量有两份。** `play.rs:2027`、`ui.rs:544`，这次加 `circle/zhuang_done/match_over`
就得两处一起改。修法：`Table::for_test(game)` 一个构造器，测试都走它。

**A3 渲染细节在系统里读环境变量。** `spawn_tile` 每张牌读一次 `MJ3D_NO_FACE`（`scene.rs:806`，
一次重建 136 次），`sync_scene` 每次重建读 4 次 `MJ3D_TRACE`，`MJ3D_HAND_LAYER`/`MJ3D_SLIDE_MS` 也读在摆牌循环里。
后果：行为依赖环境、没法用测试覆盖、读的地方越多越容易漏。修法：启动时解析成一个 `Tuning` 资源
（结构体字段），系统只读资源；`MJ3D_NO_FACE` 这类"验证用"开关也收进去。

**A4 `spawn_tile` 的 `layer: u8` 是魔法值。** 7 个位置参数、两个 bool、一个 `u8` 决定图层/材质/阴影
（`scene.rs:741`）。修法：`enum Layer { World, HandOverlay }`，其余参数收进 `TileSpec`。

### P1 · 结构性的（半天到一天，纯搬代码 + 一个收敛）

**B1 与 PLAN 的"事件驱动"设计漂移。** 实际架构是"状态差分 + 整桌重建"，动画连续性靠快照补：
发牌看 `deal` 计划、摸牌看 `ghost_seen`、副露看 `meld_seen`、手牌让位看 `prev_hand`+`last_round`。
每加一条动画就要加一个快照（已经 4 个），这是当前最大的维护成本，也是 `sync_scene` 351 行的根因。

两条路，建议选 **(a)**：
- (a) **承认差分模型，把它显式化**：`sync_scene` 拆成"纯布局 + 差分 + 落地"三段。
  - 纯布局：`fn layout(game: &Game) -> Vec<Placement>`（`Placement { key, tile, pose, layer, face_up, hand }`），
    不碰 ECS、不读环境 → 能直接单测"这副牌该摆成什么样"。
  - 差分：`prev: &[Placement]` + `next: &[Placement]` → `Vec<Transition>`（新增/移动/消失），
    所有快照逻辑收敛到这一个函数里（按 `key` 对齐，天然支持同种牌多张）。
  - 落地：`sync_scene` 只负责 despawn/spawn 和挂组件，~60 行。
  - 顺手更新 PLAN §1：写清"场景 = 状态的纯函数 + 差分动画"，别让文档和代码各说一套。
- (b) 真做事件驱动的动画队列（引擎事件 → 动画），工作量大、收益主要是"和文档一致"，
  在这个规模不划算。

**B2 `sync_scene` 351 行、`setup_table_scene` 387 行、`TileAssets::load` 209 行。**
即使不做 B1，也该按职责切开（手牌/副露/弃牌/牌墙/动画；屋子/桌子/灯/标签）。
纯搬函数、零行为变化，现有 117 个测试兜底。

**B3 `apply_lift` 一个系统干 6 件事，且每帧无条件写 Transform。**
hover、报听提示、`Highlight`、`Drop`、`Fall`、`Appear`、`Slide` 全在一个 9 元素查询里；
最后 `transform.translation = pos + lift` 对**每一张牌每一帧**执行（`play.rs:1741`），
等于每帧把 136 个 Transform 标记为 changed，Bevy 的变更检测形同虚设。
修法：拆成"入场/落位"和"抬牌/高亮"两个系统，没有动画且 lift 没变就不写。

**已做（2026-11-17）**：动画拆成三层，中间加一个 `scene::Pose` 当唯一出口 ——
`animate_entry`（`Appear`/`Slide`/`Fall`）只写 `Pose.pos`/`Pose.rot`，
`animate_lift`（悬停/报听提示/`Drop`/`Highlight`）只写 `Pose.lift`/`Pose.scale`，
`apply_pose` 最后一个写 Transform（`set_if_neq`，值没变就不写、也不标 changed）。
拆开的关键不是省字节，而是**互不覆盖**：弃牌那一下同时有 `Drop`（抬升）和
`Appear`（滑过去），以前挤在一个函数里，现在各写各的字段、合成一次。
测试：`动画位置和抬升合成一次`（纯函数）+ `牌没动就不写_transform`（真起一个 World，
用 `Changed<Transform>` 数出来：静止 0 张、抬起来 1 张、再一帧 0 张）。
顺带修了 `MJ3D_DEMO_SELECT`：它排在 `update_hover` 之前，刚摆好的悬停每帧都被清掉，
所以以前"悬停抬牌"的验收截图其实从来没抬起来过。

**B4 规则的"本机选择"混进了 `Rules`。** `rules.fan.circle_wind` 由 app 的 `rules_from_env()` 打开，
而 core 预设必须保持 0（跟旧 JS 引擎逐字节对照）。同一个字段背两个含义，半年后没人记得为什么是 0。
修法：core 加 `Rules::with_circle_wind(2)` 之类的显式构造，或在 core 定义"本机规矩"预设；
注释里写清"预设 = 旧引擎照搬，本机规矩 = 预设 + 圈风刻"。

**B5 圈的语义散在 core 和 app 两处。** `score.rs` 用 `HONOR_BASE + circle` 造风牌 id，
app 的 `scene::WIND_NAMES` / `circle_name` 负责文案，两边靠约定对齐。
修法：core 出 `circle_wind_tile(circle) -> Tile`（和 `Wind` 常量），app 只做展示。

**B6 多局状态（庄位/圈/一将）住在 `play.rs` 里，而它是规则。**
`advance`/`keep_dealer` 已经是纯函数，但 `Table` 上的 `zhuang_done`/`round_no`/`carry`/`match_over`
和 `start_round` 的建局逻辑混在 2839 行的 play.rs 里。可选：app 内提一个 `match.rs`
（多局状态 + 推进 + 建局），play.rs 只管单局表现。不急，但 play.rs 再长就该动了。

**已做（2026-11-17）**：拆成 `crates/majiang-app/src/rounds.rs` —— `Series`
（`round_no`/`zhuang_done`/`match_over`/`carry`）+ `Series::finish_round()`（记分、走庄、进圈，
返回 `NextRound` 或 `None`）+ `advance`/`keep_dealer`。`Table` 上只剩 `series` 一个字段，
`play.rs` 只负责"拿到 `NextRound` 去建牌局"。顺带给 `finish_round` 加了幂等保护：
一将打完之后再点"下一局"不会又涨一局、分也不会再加一遍。

### P2 · 清洁度（随手做）

| 项 | 位置 | 说明 |
|---|---|---|
| C1 文案重复 | `ui.rs:746`/`753` | HUD 两段一模一样的格式串；"第 N 局/圈"在结算、日志、HUD 三处各拼一次 → 抽 `round_label(&Table)` |
| C2 手牌布局三份 | `scene.rs:847/1347/1572` | `hand_transform`/`hand_pose` 是包装关系，`hand_overlay_pose` 另算一套；注释里"放大 20%"已过期（`scale = ONE`） |
| C3 开关无清单 | 36 处 | README 列了一部分，`scene.rs` 里的验证开关（`FELT_TEST`/`WOOD`/`DIRTEST`/`SINGLE`/`OVERHEAD`）没写；A3 做 `Tuning` 时一起补表 |
| C4 死代码占位 | `scene.rs` `outline_*` | 卡通描边留着 `#[allow(dead_code)]`，建议挪进 README 的"以后再做" |
| C5 文档编号重了 | `docs/PLAN.md` | 两个 `## 9`；`## 11 下一步（M6）` 已过期（现在 M10 都做完了） |
| C6 结算文案耦合字号 | `ui.rs:470` | `settlement_lines` 返回 `Vec<String>`，UI 用 `i == 0` 决定字号；换成结构体（标题/番种/分数/合计）更稳 |
| C7 点击比动画慢一帧 | `main.rs` 调度 | `apply_lift` 在 `click_select` 之后跑，点滑动中的牌用的是上一帧位置；把 `apply_lift` 提到输入系统之前 |
| C8 座位名 9 份 | app 全局 | 抽 `fn seats() -> Vec<SeatSpec>`，名字改一次就全改（已有 9 处） |

## 4. 建议顺序（每批独立验收）

| 批次 | 内容 | 预估 | 验收 |
|---|---|---|---|
| 第 1 批 | A1 A2 A4 C7 C8 | 半天 | 117 测试 + 一局实机截图；`cargo clippy -D warnings` |
| 第 2 批 | B1（A5 快照收敛一并做）+ B2 | 一天 | 同上；重点看发牌/摸牌/碰杠/摊牌四条动画，`MJ3D_ANIM_SCALE` 慢放截图 |
| 第 3 批 | A3 + C3 | 半天 | `MJ3D_TRACE` 打一张"生效的开关"清单，对照 README |
| 第 4 批（可选） | B3 B4 B5 B6 C1 C2 C5 C6 | 一天 | 同上 |

**不做**（想清楚了的）：core 的 `pub` 字段封装（这是游戏，不是库，测试和调试都要直接改状态）；
重建式渲染改增量（实测 136 fps，收益不抵风险）；把 Bevy 拆进独立 crate（现在只有 app 用）。

## 5. 一个需要拍板的判断

B1 的 (a) 还是 (b)，其实取决于你怎么看这个项目：

- **当作品**（要长期维护、可能给别人看代码）→ 做 (a)，把"差分动画"写成明确的一层。
- **当玩具**（自己玩、随时可能停）→ 只做 P0 + B3，其余不管也活得下去。

我的建议是 (a)：`sync_scene` 再长下去，下一次改动画就得先在 351 行里找位置，成本会指数上升。
但不急着现在做 —— 先把 P0 那五个洞堵上。

## 6. 进度

| 批次 | 状态 | 提交 |
|---|---|---|
| 第 1 批 P0（A1 A2 A4 C7 C8） | ✅ 2026-11-17 | `重构第 1 批：圈单源、Table 一个构造器、TileSpec/Layer、拾取用静止位、座位名单源` |
| 第 2 批 B1（布局/差分/落地三段） | ✅ 2026-11-17 | `重构第 2 批 B1：桌上摆什么交给纯函数 layout()` |
| 第 3 批 A3 + C3（Tuning 资源 + 开关清单） | ✅ 2026-11-17 | `重构第 3 批 A3：运行时开关收进 Tuning` |
| 第 4 批 C 组（C1 C2 C5 C6） | ✅ 2026-11-17 | `第 4 批 C 组：结算换结构体、HUD 只留玩家要看的、手牌排法合成一份` |
| 第 4 批 B4 B5（本机规矩分离、风语义进 core） | ✅ 2026-11-17 | `第 4 批 B4 B5：本机规矩跟 JS 预设分家，风牌语义收回 core` |
| 第 4 批 B6（多局状态独立成模块） | ✅ 2026-11-17 | `第 4 批 B6：多局状态独立成 rounds.rs` |
| 第 4 批 B3（拆入场/抬牌/落地三个系统） | ✅ 2026-11-17 | `第 4 批 B3：动画拆成入场/抬牌/落地三层` |
| 第 5 批（B7 引擎不再替报听的人出牌） | ✅ 2026-11-17 | `第 5 批 B7：报听的人一步一张，引擎不再替人出牌` |
| 第 6 批 G（拆 play.rs、清死东西、补三条测试） | ✅ 2026-11-17 | `G3：play.rs 拆成六块，setup_table_scene 拆成五步` |

第 4 批 8 项（B3 B4 B5 B6 C1 C2 C5 C6）全部完成。测试 117 → 136。第 5 批之后 167。

C7 的结论要修正：**不是系统顺序问题**。拾取用的是 `GlobalTransform`，而它在 Update 阶段
永远是上一帧传播的值，把 `apply_lift` 提到 `click_select` 前面也改不了什么。
真正的解法是拾取用**静止位**（`TileView::base`）：动画中的牌位置一直在变，点哪儿都追不上，
按静止格判定反而稳定 —— 顺手把"点滑动中的牌点不中"一起解决了。已实现（`settled_transform`）。

### B1 落地后的结构

- 新模块 `layout.rs`：`layout(game, round_no, deal, mem, cfg) -> Vec<Placement>`，
  纯函数（不碰 ECS、不读环境变量）。手牌/副露/弃牌/牌墙/发牌覆盖各自一个 `layout_*`，
  副露的差分（`plan_meld_flights`）也搬过来了。
- `SceneMemory` 收口：上一局的轮次、上一手每张手牌的位置、已经演过的摸牌、副露快照 ——
  以前是 3 个 `Local` + 每帧从 ECS 现取的 `prev_hand`，现在只有一份。
- `play::sync_scene` 从 351 行降到 **95 行**：收旧牌 + 按布局落地 + trace。
  动画的"怎么落"集中在 `apply_anim`（93 行），时间在这里才乘 `MJ3D_ANIM_SCALE`。
- 新增 4 条纯布局测试：整桌张数/身份唯一、摸进来的排最右、发牌 53 张留在墙上、
  打一张后整排重排 + 弃牌飞过去。总测试 117 → 120。

**行为保持的证据**（四条动画逐条过）：

| 动画 | 验收方式 | 结果 |
|---|---|---|
| 发牌 | `MJ3D_SEED=11 MJ3D_ANIM_SCALE=5` 截中途（帧 340） | 牌在飞、墙上还留着已发的 53 张、状态栏"发牌中…"，与 `docs/m9-deal.webp` 同形态 |
| 摸牌/让位 | `MJ3D_TRACE` 数每次重建挂了几张滑动 + 纯布局测试（打一张后整排重排） | 每次摸打 `手牌滑动` 13~14 张；`打一张以后整排重排` 断言 Slide 与 DiscardDrop 都会挂 |
| 碰杠 | `MJ3D_KONG_AT_START=1` 截副露（帧 180/260） | 4 张暗杠摆在手牌前，trace 打出"副露飞行 4 张" |
| 摊牌 | 自播到胡牌（`MJ3D_SEED=7`，帧 900） | 三家手牌倒下翻面、胡牌抬起、结算面板"东圈 · 第 1 局" |

**静止画面**：同一副牌、同一相机（`MJ3D_NO_DEAL=1 MJ3D_SEED=11`）的截图与重构前
**逐像素相同**（差异 0 像素）。

### 第 4 批进度

- ✅ **B3（一半）**：`apply_lift` 不再每帧无脑写 Transform —— 位置/缩放跟当前值一样就跳过。
  以前 136 个 Transform 每帧都被标成"改过"，Bevy 的变更检测形同虚设；现在静止的牌一个字节都不写。
  剩下"拆成入场/抬牌两个系统"没做：抬牌要在入场位置之上叠偏移，拆开得先给动画位置找个落脚点
  （组件或第二遍查询），改动面比收益大，先记着。
- ✅ **C1 C2 C5 C6**（2026-11-17）：`play::Settlement` 结构体（标题/说明分开，字号按语义）；
  `play::score_line` / `play::round_label` 各留一份（结算里的座位名不再写死）；
  HUD 只留"圈·局·牌墙 / 状态 / 本局（局末换累计）分数"，规则名与相机姿态收进 `MJ3D_TRACE`；
  `scene::hand_row_offset` 让桌面立牌和正交手牌层共用一条排法；PLAN 的重复 `## 9` 编成 `## 12`，
  过期的"下一步（M6）"换成现在真正要做的事。截图 `docs/m10-hud.webp` / `docs/m10-result.webp`。
- ✅ **B4 B5**（2026-11-17）：`Rules.house`（`HouseRules`）装旧引擎没有的本机选择，
  圈风刻搬进去（`with_circle_wind(points)`）；`fan` 只留 JS 那几项，四个预设逐项对齐，
  新测试钉住"预设不许动 house"。风牌编号/字面收回 core（`tile::wind_tile` / `WIND_NAMES`），
  app 的算番、方位字、"东圈"共用一份。
- ✅ **B6**（2026-11-17）：多局状态（庄位/圈/一将/累计分）搬进 `rounds.rs`，
  推进只走 `Series::finish_round()`；`play.rs` 少 70 行、只剩"拿结果建牌局"。
- ✅ **B3**（2026-11-17）：入场/抬牌/落地拆成三个系统，中间用 `Pose` 落点；
  `apply_pose` 用 `set_if_neq` 写（静止的牌不写、不标 changed）。
  第 4 批 8 项全部完成。

### 第 5 批：与 JS 脱钩（2026-11-17）

> 结论：第 1 节的"判断"里有一条该翻案 —— **`majiang-core` 的"健康"是拿"和 JS 逐位一致"
> 当标准的**。那个标准现在撤了（PLAN §15），于是 `set_turn` 里"替报听的人摸打"就从
> "不能碰的地基"变成了"最该改的一处"。

**B7：引擎只推进一个动作，不再替任何人做决定。**

- `TurnOptions::forced`：报听的人到了自己回合，选项被锁到"刚摸的那张"（或自摸）
- `set_turn` / `kong_replacement` / 碰后出牌 三处统一走 `begin_turn`；
  `act_turn` 校验 `forced`（打别的直接报错），报听的人也不再出现在"能杠/能报听"选项里
- 应用层：`pacing::Kind::DeclaredAuto`；玩家报听后也自动走；状态栏/按钮跟着改
- 验收开关 `MJ3D_DECLARE=all`：一条命令直接复现"四个人都听牌"（以前要看几十局）
- 动画与声音里两处"猜摸打是否同时发生"改成按日志帧判断（`SceneMemory::seen_log`、
  `play_event_sounds` 的 `first_new`）—— 分开了各演各的，挤在同一次重建才补幽灵摸牌

**为什么这不是"推倒地基"**：拆开的是**节奏**，不是状态序列。corpus 12 局 563 步的指纹
照样逐字节一致（`replay.rs` 替报听的人补上那几步白给的动作再比）。新加的
`step_size.rs` 把"一次 `act()` 最多 3 条事件"钉死，40 局 1956 步实测上限就是 3。

**顺带**：`act_turn` 的 `Action::Win` 原来把 `after_kong` 写死 `false`，非报听玩家
"杠后补牌自摸"拿不到「杠上开花」；现在从 `Pending::Turn.after_kong` 读（旧引擎也有这个 bug，
corpus 没踩到，所以这次才敢直接修）。

**剩下的教训**：`fast_forward`（日志涨 >3 就跳过逐张动画）留作掉帧保险，但已经不是主路径 ——
真正的修法是让引擎少干活，不是让表现层多猜。

### 第 6 批：工程收口（G，2026-11-17）

用户的原话："磨刀不误砍柴工"。

- **`play.rs` 3383 行 → 六块**：audio（声音）、motion（动作）、input（鼠标键盘）、
  driver（AI 节奏）、plate（名牌）、play（牌局本身 421 行）；测试留在 `play/tests.rs` ——
  多数用例要同时摆牌局、声音时钟、动画组件，拆散只会到处重复搭桌子
- **`setup_table_scene` 391 行 → EnvMaps / TableMaps / spawn_room / spawn_table /
  spawn_cameras / spawn_lights**，最长的一段 97 行
- **死东西清掉**：`TurnOptions.draw`（永远是 false）、`seen_by(_seat)` 的假参数、
  `Player.human` / `SeatSpec.human`（写了没人读）、`declared_tile`（弃牌堆里已经有了）
- **`too_many_arguments` 从 9 处降到 3 处**：`spawn_sound` 收成 `SoundSpec`；
  剩下三处是 Bevy 系统，每个 `Res` 都是一份要读的状态，留着并写明理由
- **三条一直没人守的测试**：打满一整将（16 局起，每局四家分数**零和**）、
  音频文件与时长表一一对应（换素材忘重跑脚本会静默错）、牌谱只记决定不记白给的一步

代价与收益：这次改动本身不带任何功能，但之后加菜单/牌谱/提示时，
每处改动都只落在一个 400 行以内的文件里。
