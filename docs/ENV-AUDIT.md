# 环境变量盘点（2026-12-01，2026-12-02 补了处理结果）

**这份文件是什么**：`MJ3D_*` 的现状 + 对"拍摄那一批"的逐个裁决。文末的全量表由脚本生成，
改代码之后重跑它，别手改表：

```bash
python3 tools/env-audit.py           # 重写文末附录
python3 tools/env-audit.py --check   # 只检查是否过期（可以挂进 CI）
```

为什么需要脚本：11-20 那份 `docs/ENV.md` 数到 155 个，到 12-01 已经是 **215** 个。
11 天加了 60 个，靠人记必然漂 —— 事实上已经漂了（见第 3 节）。

## 1. 数字

| | 2026-11-20 | 2026-12-01 盘点 | 2026-12-02 处理完 |
|---|---|---|---|
| 名字总数 | 155 | 215 | **214** |
| 代码里真的读的 | 155 | 206 | 206 |
| 只在注释里出现 | — | 7 | 6 |
| 动态拼的家族前缀（`MJ3D_L_*` / `MJ3D_K_*`） | — | 2 | 2 |
| 其中拍摄 / 录制相关 | — | 33 | 33 |

那 60 个几乎全是录制宣传片时加的。这就是"临时拼凑场景"的账单：**布景是一次性的，开关不是。**

**结论先说：不删、不合并。** 这 33 个是那支片子的参数记录，删了以后补镜头得重新摸索，
而它们在发货路径上默认全关、代价约等于零。这次只做了三件真有问题的事，见第 4 节。

## 2. 拍摄 / 录制这 33 个，逐个裁决

裁决只有四种：**留**（发货路径上默认关，代价可忽略）、**并**（同类合成一组，收进一个资源）、
**降**（只在 `MJ3D_REC` 下才认）、**删**（只服务已经交付的那支片子）。

### 2.1 出片 / 录制（13）

| 变量 | 干什么 | 裁决 |
|---|---|---|
| `MJ3D_REC` | 录制模式：不弹提示、不显示帧率、藏右上角图标 | 留 |
| `MJ3D_RECORD` | 打完自动把牌谱存到指定文件（平时按 F2） | 留（验收也用） |
| `MJ3D_PIPE` | 把画面直接喂给 ffmpeg | 留 |
| `MJ3D_PIPE_ENCODER` | 编码器，默认 `nvenc` | 留 |
| `MJ3D_PIPE_FPS` | 管道帧率，默认 60 | 留 |
| `MJ3D_PIPE_FRAMES` | 录多少帧就停 | 留 |
| `MJ3D_PIPE_SKIP` | 开头丢多少帧（等窗口真正出图） | 留 |
| `MJ3D_CINE` | HDR + 景深 + 运动模糊一起开 | 留 |
| `MJ3D_SHOT` | 第 N 帧截一张图到路径 | 留（`tools/peek.sh` 靠它） |
| `MJ3D_SHOT_FRAMES` | 截图等多少帧，默认 600 | 留 |
| `MJ3D_SHOT_END` | 截完就退出 | 留 |
| `MJ3D_ANIM_SCALE` | 动画整体倍率，验收放慢用 | 留（**15 处读点**，见第 3 节） |
| `MJ3D_TRACE` | 逐帧日志：重建、动画、响应闸 | 留（排障主力） |

### 2.2 机位 / 跟拍（12）

| 变量 | 干什么 | 裁决 |
|---|---|---|
| `MJ3D_CAM_PATH` | 按关键帧在桌面上走一条脚本镜头 | 降 |
| `MJ3D_CAM_AT` | 把机位钉死在某一秒（出定帧） | 降 |
| `MJ3D_CAM_WAIT` | 开演前先站住几秒，让发牌演完 | 降 |
| `MJ3D_CAM_HEIGHT` | 跟拍机位的高度，默认 1.03 m | 并 |
| `MJ3D_CAM_BACK` | 跟拍机位后退多少，默认 0.32 m | 并 |
| `MJ3D_CAM_FOLLOW` | 跟拍相机总开关 | 降 |
| `MJ3D_FOLLOW_DIST` | 正对牌面时离牌多远，默认 0.30 m | 并 |
| `MJ3D_FOLLOW_FACE` | 始终垂直于牌面 | 并 |
| `MJ3D_FOLLOW_OFF` | 相机相对牌的固定偏移，默认 `0,0.20,0.16` | 并 |
| `MJ3D_FOLLOW_TAU` | 侧面切换的时间常数，默认 0.18 s | 并 |
| `MJ3D_FOLLOW_TAIL` | 落地后再顶住多少秒，默认 1.2 s | 并 |
| `MJ3D_FOLLOW_TRACE` | 跟拍为什么没跟住的诊断，0.4 秒一条 | 降 |

"并"的意思是：这 6 个已经是一组（跟拍机位），现实里从来一起调。该收进一个
`CineTune` 资源、只在一个地方读一次 —— 现在它们分散在 `cine.rs` 里各读各的。

### 2.3 特写 / 动效（5）

| 变量 | 干什么 | 裁决 |
|---|---|---|
| `MJ3D_CLOSEUP_DEMO` | 开局第 90 帧强推一次杠特写 | 留（截图验收） |
| `MJ3D_CLOSEUP_HOLD` | 杠特写停留多久（拍片要 2 s，默认 0.8 s） | 留（**现在真的生效**） |
| `MJ3D_NO_CLOSEUP` | 关掉特写（诊断） | 留 |
| `MJ3D_FLIGHT_SCALE` | 弃牌飞行时长倍率（慢放八倍看轨迹） | 并 |
| `MJ3D_DISCARD_HOLD` | 弃牌起飞前先停几秒 | 并 |

后两个在 `cine.rs` 和 `motion.rs` **各读一次**（同一个变量、两处 `std::env::var`），
行为必须一致，改一个忘一个就是"片子对得上、游戏对不上"。这是第 3 节第 2 条。

### 2.4 窗口与画面（3）

| 变量 | 干什么 | 裁决 |
|---|---|---|
| `MJ3D_WINDOW` | 窗口尺寸，录制固定 16:9 / 4:3 用 | 留 |
| `MJ3D_WINDOW_POS` | 窗口位置，钉在左上角方便整屏采集 | 留 |
| `MJ3D_FULLSCREEN` | 无边框全屏，录屏不带进桌面 | 留 |

另有一个 `MJ3D_NO_PROPS`（藏桌面道具，让画面里只剩牌桌）归在诊断那一类，实质也是拍摄用的。

## 3. 盘点出来的问题（2026-12-02 已修①②③，④留着不动）

**① 注释比代码旧，而且已经骗到人了。✅ 已修** 最阴的一个是：

| 注释里写的 | 代码里真正读的 | 后果 |
|---|---|---|
| `MJ3D_WIND_FRAME=0`（`tuning.rs:185`） | `!flag("MJ3D_WIND_FRAME_OFF")` | **名字反、语义也反**。照着注释设 `MJ3D_WIND_FRAME=0` 没有任何效果，你以为验过了 → 注释已改对 |
| `MJ3D_MENU_KEY`（`devhooks.rs`） | `MJ3D_SCRIPT_KEY` | 改过名，注释没跟 → 已改 |
| `MJ3D_BLOOM`（`menu/room.rs`） | 没有任何代码读它 | 早就删了，只剩一句"没开它就现场加" → 已重写 |
| `MJ3D_FACE_TINT`（`scene/mod.rs`） | 注释自己写着"已删掉" | 历史说明，无害 |
| `MJ3D_A_` / `MJ3D_LAMP_Y` / `MJ3D_KEY_X` | 旧拼写 bug 的产物 | 历史说明，无害 |

这类东西的直接后果，就是上次"列一遍光源却花了很久"——**读到的东西和代码不一致**。
光改注释没用（还会漂），所以 `env-audit.py --check` 现在会**报出"注释里提到、代码里
没人读"的名字**，并且挂进了 CI（`.github/workflows/ci.yml` 的 check 那一路）：
以后再写一个不存在（或改过名）的开关，PR 直接红。故意留的历史说明登记在脚本的
`HISTORICAL` 里，每条要写清"为什么留着"。

**② 同一个开关，几个地方各读一次。✅ 已收口** `MJ3D_FLIGHT_SCALE` 原来有三个读点、
`MJ3D_DISCARD_HOLD` 两个，而且**校验还不一样**：`cine.rs` 那一份漏了 `>0` 的过滤，
写 `MJ3D_DISCARD_HOLD=-1` 时一边当 0、一边算出负数的时间窗。

要注意这两个值**不是同一种单位**：`Appear` 的 `delay` 走的是被 `FLIGHT_SCALE` 拉慢过的
时钟（所以要乘回去），而算镜头停留用的是真实秒（不乘）。所以没有"合成一个值"，而是
合成**一个解析**：`motion::flight_scale()` / `motion::discard_hold_secs()` 各一处，
单位换算留在各自的调用点，注释里写清为什么两边不一样。

`MJ3D_ANIM_SCALE` 那 15 处读点没动：它是 `tuning()` 之外的老路，改它属于"重排动画节奏"，
跟这次盘点无关。

**③ 两套命名体系并存 —— 后来查明不是 bug，是**基数 × 倍率**两层。✅ 已写清**

`MJ3D_LANTERN` / `MJ3D_MOON` / `MJ3D_FILL` / `MJ3D_KEY` / `MJ3D_HAND_LIGHT` 是**绝对基数**
（`LightsTune`，读一次，就是 `spawn_lights` 里那组数）；`MJ3D_L_lamp` / `MJ3D_L_moon` … 是
**倍率**（`LightTuner`，开 `MJ3D_LIGHT_TUNE` 用），`MJ3D_K_lamp` 是色温，`MJ3D_LAMP_Y` /
`MJ3D_KEY_X` 这类是**位置**（动态拼 `MJ3D_{name}`）。`95000 × 1.60 = 152000` 就是基数乘倍率。

先前的判断（"后者覆写前者、谁赢看顺序"）是错的，在这里更正。**名字仍然难读**（同一个灯
四个名字、三种前缀），但改名会让"按当时的命令复现那一镜"失效，所以这次只写清对照表，不动名。

**④ 拍摄开关长在发货路径上。❌ 这次不动。** `REC` / `NO_PROPS` / `CINE` 都是运行时
`std::env::var` 直读，夹在正常渲染的系统里。收进一个资源能得到什么？—— 省掉每帧一次
环境块查找，以及"一处改、处处生效"的整齐。代价是把 33 个开关的读取时机重新排一遍，
而这 33 个开关全都默认关。**结论：不值得**，等哪天真的要重排渲染系统时顺手再说。

## 4. 最后做了什么（2026-12-02）

1. **注释漂移变红灯**：`tools/env-audit.py --check` 挂进 CI。它查两件事 ——
   附录表过期了没有、注释里有没有"代码里没人读"的名字。故意留的历史说明登记在
   `HISTORICAL` 里。
2. **修掉三处骗人的注释**：`MJ3D_WIND_FRAME`（真名 `_OFF`、值还取反）、
   `MJ3D_MENU_KEY`（真名 `SCRIPT_KEY`）、`MJ3D_BLOOM`（变量早没了）。
3. **`FLIGHT_SCALE` / `DISCARD_HOLD` 的解析收成一份**，顺手统一了校验。

**没做、也想清楚了不做的**：删变量、合并那 33 个拍摄开关、给灯改名（见第 3 节 ③④）。
判据只有一条 —— 这批东西的收益是"整齐"，代价是"补拍时参数找不回来"或"静默失效"，
不划算。

## 附录：全量清单（脚本生成，别手改）

<!-- BEGIN:env-table -->
| 变量 | 默认 | 读的地方（前两处） | 标记 |
|---|---|---|---|
| `MJ3D_AI_DELAY_MS` | — | tuning.rs:421 |  |
| `MJ3D_AMBIENT` | 见代码 | lib.rs:212 |  |
| `MJ3D_AMB_LAYERS` | — | ambience.rs:86, tuning.rs:408 |  |
| `MJ3D_AMB_VOL` | — | tuning.rs:417 |  |
| `MJ3D_ANIM_SCALE` | 见代码 | play.rs:283, tuning.rs:413 +1 |  |
| `MJ3D_ASR_FILE` | 见代码 | talk/mod.rs:1217 |  |
| `MJ3D_ASSETS` | — | tuning.rs:412 |  |
| `MJ3D_AUTOPLAY` | — | tuning.rs:368 |  |
| `MJ3D_AUTOSTART` | — | pick-reel.rs:180, tuning.rs:345 |  |
| `MJ3D_A_` | — | （只有注释）scene/mod.rs:1605 | ⚠ 死变量 |
| `MJ3D_BLOOM` | — | （只有注释）menu/room.rs:133 | ⚠ 死变量 |
| `MJ3D_BODY_SURFACE` | 1.0 | scene/mod.rs:323 |  |
| `MJ3D_CAM_AT` | — | cine.rs:93 |  |
| `MJ3D_CAM_BACK` | 0.32 | scene/mod.rs:2385 |  |
| `MJ3D_CAM_FOLLOW` | 见代码 | cine.rs:308 |  |
| `MJ3D_CAM_HEIGHT` | 1.03 | scene/mod.rs:2384 |  |
| `MJ3D_CAM_PATH` | 见代码 | cine.rs:81 |  |
| `MJ3D_CAM_WAIT` | — | cine.rs:94 |  |
| `MJ3D_CHIPS` | — | chips.rs:252 |  |
| `MJ3D_CHIP_R` | 见代码 | chips.rs:69 |  |
| `MJ3D_CHIP_SLIDE` | 见代码 | chips.rs:60 |  |
| `MJ3D_CHIP_W` | 见代码 | chips.rs:26 |  |
| `MJ3D_CINE` | false | scene/camera.rs:122 |  |
| `MJ3D_CIRCLE` | 见代码 | tuning.rs:330 |  |
| `MJ3D_CIRCLE_WIND` | — | tuning.rs:318 |  |
| `MJ3D_CLOSEUP_DEMO` | 见代码 | closeup.rs:128 |  |
| `MJ3D_CLOSEUP_HOLD` | 见代码 | closeup.rs:174 |  |
| `MJ3D_CLOSE_AT` | 见代码 | tuning.rs:357 |  |
| `MJ3D_CONTACT_LEN` | 0.06 | scene/camera.rs:105 |  |
| `MJ3D_CONTACT_THICK` | 0.018 | scene/camera.rs:104 |  |
| `MJ3D_DEALER` | 见代码 | tuning.rs:325 |  |
| `MJ3D_DECLARE` | — | tuning.rs:38, tuning.rs:372 |  |
| `MJ3D_DEMO_SELECT` | — | tuning.rs:373 |  |
| `MJ3D_DICE` | 见代码 | play.rs:291 |  |
| `MJ3D_DICE_FILL` | 220.0 | dice_scene.rs:535 |  |
| `MJ3D_DIFFICULTY` | 见代码 | tuning.rs:341 |  |
| `MJ3D_DISCARD_COLS` | 见代码 | scene/mod.rs:1830 |  |
| `MJ3D_DISCARD_HOLD` | 见代码 | motion.rs:42 |  |
| `MJ3D_DOF_STOP` | 5.6 | scene/camera.rs:128 |  |
| `MJ3D_DRAW_DEMO` | — | tuning.rs:339 |  |
| `MJ3D_DRAW_PAUSE_MS` | — | tuning.rs:422 |  |
| `MJ3D_FACE_TINT` | — | （只有注释）scene/mod.rs:463 | ⚠ 死变量 |
| `MJ3D_FAST` | — | tuning.rs:423 |  |
| `MJ3D_FELT_DIR` | — | scene/mod.rs:1117 |  |
| `MJ3D_FELT_MAPS` | — | scene/mod.rs:1105 |  |
| `MJ3D_FELT_TEST` | 见代码 | scene/mod.rs:1129 |  |
| `MJ3D_FELT_UV` | FELT_UV_SCALE | scene/mesh.rs:45 |  |
| `MJ3D_FILL` | t.fill | scene/light.rs:311 |  |
| `MJ3D_FIREFLY_FORCE` | — | tuning.rs:401 |  |
| `MJ3D_FLIGHT_SCALE` | 见代码 | motion.rs:29 |  |
| `MJ3D_FLOOR_CARPET` | 见代码 | tuning.rs:409 |  |
| `MJ3D_FOLLOW_DIST` | 见代码 | cine.rs:515 |  |
| `MJ3D_FOLLOW_FACE` | 见代码 | cine.rs:499, cine.rs:526 |  |
| `MJ3D_FOLLOW_OFF` | 见代码 | cine.rs:359 |  |
| `MJ3D_FOLLOW_TAIL` | 见代码 | cine.rs:404, cine.rs:568 |  |
| `MJ3D_FOLLOW_TAU` | 见代码 | cine.rs:541 |  |
| `MJ3D_FOLLOW_TRACE` | 见代码 | cine.rs:432 |  |
| `MJ3D_FPS` | — | tuning.rs:405 |  |
| `MJ3D_FPS_CAP` | 见代码 | tuning.rs:378 |  |
| `MJ3D_FULLSCREEN` | — | tuning.rs:396 |  |
| `MJ3D_GATHER` | 见代码 | layout.rs:1133 |  |
| `MJ3D_HALL_LAMP` | 1.0 | scene/hall.rs:186 |  |
| `MJ3D_HALL_MOON` | 0.0 | scene/hall.rs:169 |  |
| `MJ3D_HAND` | 见代码 | tuning.rs:397 |  |
| `MJ3D_HAND_AMBIENT` | 25.0 | scene/camera.rs:192 |  |
| `MJ3D_HAND_IBL` | 260.0 | scene/camera.rs:204 |  |
| `MJ3D_HAND_KELVIN` | 4000.0 | scene/camera.rs:191 |  |
| `MJ3D_HAND_LAYER` | 见代码 | tuning.rs:374 |  |
| `MJ3D_HAND_LIGHT` | t.hand_light | scene/light.rs:294 |  |
| `MJ3D_HAND_PERSP` | 1.0 | scene/camera.rs:271 |  |
| `MJ3D_HAND_ROW_COMP` | 1.0 | scene/camera.rs:311 |  |
| `MJ3D_HAND_TILT` | 12.0 | scene/camera.rs:304 |  |
| `MJ3D_HAND_X` | t.hand_pos.x | scene/light.rs:296, scene/light.rs:460 |  |
| `MJ3D_HAND_Y` | t.hand_pos.y | scene/light.rs:297 |  |
| `MJ3D_HAND_Z` | t.hand_pos.z | scene/light.rs:298 |  |
| `MJ3D_HFOV` | 58.0 | scene/camera.rs:34 |  |
| `MJ3D_HINT` | — | tuning.rs:377 |  |
| `MJ3D_IBL` | 220.0 | scene/camera.rs:78 |  |
| `MJ3D_IVORY_CC` | 0.45 | scene/mod.rs:319 |  |
| `MJ3D_IVORY_CCR` | 0.18 | scene/mod.rs:320 |  |
| `MJ3D_KELVIN` | 6000.0 | scene/mesh.rs:10 |  |
| `MJ3D_KEY` | t.key | scene/light.rs:307, scene/light.rs:459 |  |
| `MJ3D_KEY_X` | — | （只有注释）scene/mod.rs:1605 | ⚠ 死变量 |
| `MJ3D_KONG_AT` | 见代码 | play.rs:414 |  |
| `MJ3D_KONG_AT_START` | — | tuning.rs:371 |  |
| `MJ3D_K_` | — | 家族前缀，动态拼接：scene/mod.rs:1614 | 家族 |
| `MJ3D_LAMP_BIAS` | t.lamp_bias | scene/light.rs:305 |  |
| `MJ3D_LAMP_CONTACT` | 见代码 | scene/light.rs:372 |  |
| `MJ3D_LAMP_DX` | 0.0 | menu/room.rs:403 |  |
| `MJ3D_LAMP_DZ` | 0.0 | menu/room.rs:404 |  |
| `MJ3D_LAMP_I` | 1.0 | menu/room.rs:405 |  |
| `MJ3D_LAMP_INNER` | t.lamp_inner | scene/light.rs:303 |  |
| `MJ3D_LAMP_NORMAL` | t.lamp_normal | scene/light.rs:306 |  |
| `MJ3D_LAMP_OUTER` | t.lamp_outer | scene/light.rs:304 |  |
| `MJ3D_LAMP_SHADOW` | 见代码 | scene/light.rs:365 |  |
| `MJ3D_LAMP_SWEEP` | — | menu/lamp.rs:124 |  |
| `MJ3D_LAMP_Y` | — | （只有注释）scene/mod.rs:1605 | ⚠ 死变量 |
| `MJ3D_LANTERN` | t.lantern | scene/light.rs:300, scene/light.rs:458 |  |
| `MJ3D_LANTERN_KELVIN` | t.lantern_kelvin | scene/light.rs:301 |  |
| `MJ3D_LANTERN_RANGE` | t.lantern_range | scene/light.rs:302 |  |
| `MJ3D_LANTORN` | — | scene/light.rs:472 | 测试夹具 |
| `MJ3D_LAYOUT_DEBUG` | 见代码 | debug_layout.rs:124, debug_layout.rs:225 |  |
| `MJ3D_LAYOUT_STRESS` | 见代码 | debug_layout.rs:24 |  |
| `MJ3D_LIGHT_TUNE` | — | scene/mod.rs:1591 |  |
| `MJ3D_LITE_TABLE` | — | scene/mod.rs:1437 |  |
| `MJ3D_LOAD_HOLD` | — | tuning.rs:419 |  |
| `MJ3D_LOAD_STILL` | 见代码 | tuning.rs:420 |  |
| `MJ3D_L_` | — | 家族前缀，动态拼接：scene/mod.rs:1599 | 家族 |
| `MJ3D_MBLUR` | 1.25 | scene/camera.rs:141 |  |
| `MJ3D_MENU_BACK` | 见代码 | tuning.rs:351 |  |
| `MJ3D_MENU_BLOOM` | 0.14 | menu/mod.rs:365 |  |
| `MJ3D_MENU_CLICK` | — | tuning.rs:350 |  |
| `MJ3D_MENU_COC` | 20.0 | menu/mod.rs:364 |  |
| `MJ3D_MENU_EYE` | Vec3::new(0.00, 1.26, 2.45 | menu/mod.rs:345 |  |
| `MJ3D_MENU_FOCAL` | default_focal | menu/mod.rs:362 |  |
| `MJ3D_MENU_FSTOP` | 3.11 | menu/mod.rs:363 |  |
| `MJ3D_MENU_LAMP_I` | 220_000.0 | menu/room.rs:474 |  |
| `MJ3D_MENU_LAMP_IN` | 0.30 | menu/room.rs:483 |  |
| `MJ3D_MENU_LAMP_OUT` | 0.62 | menu/room.rs:484 |  |
| `MJ3D_MENU_LOOK` | Vec3::new(0.00, 0.74, -0.30 | menu/mod.rs:346 |  |
| `MJ3D_MENU_PAGE` | — | tuning.rs:346 |  |
| `MJ3D_MENU_RESUME` | 见代码 | tuning.rs:354 |  |
| `MJ3D_MENU_RULE` | 见代码 | tuning.rs:347 |  |
| `MJ3D_MERGE_TILES` | — | scene/mod.rs:866 |  |
| `MJ3D_MOON` | t.moon | scene/light.rs:310 |  |
| `MJ3D_MURAL_GAIN` | 0.72 | menu/room.rs:160 |  |
| `MJ3D_MURAL_SHIFT` | 0.10 | menu/room.rs:161 |  |
| `MJ3D_NO_AMBIENCE` | — | tuning.rs:407 |  |
| `MJ3D_NO_CHIPS` | — | chips.rs:252 |  |
| `MJ3D_NO_CLOSEUP` | 见代码 | closeup.rs:79 |  |
| `MJ3D_NO_CONTACT` | 见代码 | scene/camera.rs:101 |  |
| `MJ3D_NO_DEAL` | — | tuning.rs:369 |  |
| `MJ3D_NO_DOF` | — | menu/room.rs:111, menu/room.rs:112 |  |
| `MJ3D_NO_FACE` | — | tuning.rs:370 |  |
| `MJ3D_NO_FXAA` | 见代码 | scene/camera.rs:108 |  |
| `MJ3D_NO_HAND` | — | scene/camera.rs:150 |  |
| `MJ3D_NO_IBL` | 见代码 | scene/camera.rs:72, scene/camera.rs:198 |  |
| `MJ3D_NO_KEY_SHADOW` | 见代码 | scene/light.rs:398 |  |
| `MJ3D_NO_PANO` | 见代码 | scene/mod.rs:1356 |  |
| `MJ3D_NO_PROPS` | — | tuning.rs:399 |  |
| `MJ3D_NO_SSAO` | 见代码 | scene/camera.rs:94 |  |
| `MJ3D_NO_TONEMAP` | — | scene/camera.rs:83 |  |
| `MJ3D_NO_VOICE` | — | tuning.rs:406 |  |
| `MJ3D_OVERHEAD` | — | scene/mod.rs:2386 |  |
| `MJ3D_PANO_PITCH` | 0.0 | scene/mod.rs:2359 |  |
| `MJ3D_PANO_ROLL` | 0.0 | scene/mod.rs:2360 |  |
| `MJ3D_PANO_YAW` | 0.0 | scene/mod.rs:2358 |  |
| `MJ3D_PEEK` | — | scene/mod.rs:2392, tuning.rs:340 |  |
| `MJ3D_PEEK_AFTER` | 见代码 | tuning.rs:365 |  |
| `MJ3D_PEEK_AT` | 见代码 | scene/mod.rs:2387, tuning.rs:364 |  |
| `MJ3D_PIPE` | — | video.rs:53 |  |
| `MJ3D_PIPE_ENCODER` | 见代码 | video.rs:97 |  |
| `MJ3D_PIPE_FPS` | 见代码 | video.rs:94 |  |
| `MJ3D_PIPE_FRAMES` | 见代码 | video.rs:54, video.rs:68 |  |
| `MJ3D_PIPE_SKIP` | 见代码 | video.rs:58, video.rs:68 |  |
| `MJ3D_PITCH` | 55.0 | scene/mod.rs:2383 |  |
| `MJ3D_PLATE_DEBUG` | 见代码 | mechanism.rs:967, mechanism.rs:994 |  |
| `MJ3D_PLATE_FLIP` | 见代码 | mechanism.rs:45 |  |
| `MJ3D_PLATE_NO_HOLE` | — | mechanism.rs:480 |  |
| `MJ3D_PLATE_P` | 见代码 | mechanism.rs:928 |  |
| `MJ3D_PLATE_RAISE` | 见代码 | mechanism.rs:54 |  |
| `MJ3D_POSTER_SWAP` | 见代码 | share_ui.rs:150 |  |
| `MJ3D_PROBE_ANGLE` | 见代码 | shadow_probe.rs:97, shadow_probe.rs:101 |  |
| `MJ3D_PROBE_INT` | 见代码 | shadow_probe.rs:85 |  |
| `MJ3D_PROBE_MSAA_OFF` | — | shadow_probe.rs:46 |  |
| `MJ3D_PROBE_OVERLAY` | — | shadow_probe.rs:132 |  |
| `MJ3D_PROBE_PLSM` | — | shadow_probe.rs:24 |  |
| `MJ3D_PROBE_POINT` | — | shadow_probe.rs:70 |  |
| `MJ3D_PROBE_RANGE` | 见代码 | shadow_probe.rs:90 |  |
| `MJ3D_PROBE_SHADOW` | 见代码 | shadow_probe.rs:94 |  |
| `MJ3D_PROBE_SPOT` | — | shadow_probe.rs:81 |  |
| `MJ3D_QUEMEN` | 见代码 | tuning.rs:319 |  |
| `MJ3D_QUIT_AT` | 见代码 | tuning.rs:360 |  |
| `MJ3D_REC` | — | tuning.rs:398 |  |
| `MJ3D_RECORD` | — | tuning.rs:403 |  |
| `MJ3D_RENAME_TEST` | 见代码 | devhooks.rs:22 |  |
| `MJ3D_REPLAY` | — | pick-reel.rs:180, tuning.rs:402 |  |
| `MJ3D_ROUND` | 见代码 | tuning.rs:335 |  |
| `MJ3D_RUG_BRIGHT` | 0.62 | scene/mod.rs:1243, scene/mod.rs:1244 +1 |  |
| `MJ3D_RULE` | 见代码 | tuning.rs:317 |  |
| `MJ3D_SAY` | 见代码 | talk/mod.rs:1210 |  |
| `MJ3D_SCENE` | 见代码 | lib.rs:774 |  |
| `MJ3D_SCRIPT_KEY` | — | tuning.rs:363 |  |
| `MJ3D_SEED` | 见代码 | play.rs:261, play.rs:592 +1 |  |
| `MJ3D_SEQ_DIR` | 见代码 | lib.rs:1064 |  |
| `MJ3D_SEQ_FROM` | 见代码 | lib.rs:1067 |  |
| `MJ3D_SEQ_N` | 见代码 | lib.rs:1071 |  |
| `MJ3D_SETTLE_VIEW` | 见代码 | settle.rs:729 |  |
| `MJ3D_SFX_VOL` | — | tuning.rs:416 |  |
| `MJ3D_SHADOW_BIAS` | t.shadow_bias | scene/light.rs:308 |  |
| `MJ3D_SHADOW_NORMAL` | t.shadow_normal | scene/light.rs:309 |  |
| `MJ3D_SHARE_FAKE` | — | share_ui.rs:100 |  |
| `MJ3D_SHARE_OPEN` | 见代码 | share_ui.rs:648 |  |
| `MJ3D_SHOT` | 见代码 | shadow_probe.rs:156, lib.rs:873 |  |
| `MJ3D_SHOT_END` | 见代码 | lib.rs:882 |  |
| `MJ3D_SHOT_FRAMES` | 见代码 | lib.rs:874 |  |
| `MJ3D_SINGLE` | — | scene/mod.rs:1722 |  |
| `MJ3D_SLIDE_MS` | — | tuning.rs:414 |  |
| `MJ3D_SSAO_R` | 0.075 | scene/camera.rs:96 |  |
| `MJ3D_SSAO_T` | 0.012 | scene/camera.rs:97 |  |
| `MJ3D_STATUS_TEST` | 见代码 | ui.rs:725 |  |
| `MJ3D_STRESS_SEAT` | 见代码 | debug_layout.rs:29 |  |
| `MJ3D_SUB_TEST` | 见代码 | talk/mod.rs:399 |  |
| `MJ3D_TALK` | — | menu/mod.rs:1059, talk/mod.rs:287 |  |
| `MJ3D_TALK_DENSITY` | — | menu/mod.rs:1068, talk/mod.rs:291 |  |
| `MJ3D_TALK_DUMP` | — | talk/mod.rs:123 |  |
| `MJ3D_TALK_LOG` | — | talk/mod.rs:383 |  |
| `MJ3D_TALK_SEAT` | — | talk/mod.rs:335 |  |
| `MJ3D_TALK_VOL` | — | tuning.rs:418 |  |
| `MJ3D_TRACE` | — | icon.rs:21, tuning.rs:404 |  |
| `MJ3D_UI_2D` | — | ui.rs:642 |  |
| `MJ3D_UI_DEBUG` | — | ui.rs:754 |  |
| `MJ3D_UI_DEMO` | — | tuning.rs:382 |  |
| `MJ3D_VOICE_VOL` | — | tuning.rs:415 |  |
| `MJ3D_WINDOW` | 见代码 | tuning.rs:383, tuning.rs:391 |  |
| `MJ3D_WINDOW_POS` | — | tuning.rs:392 |  |
| `MJ3D_WIND_FRAME` | — | （只有注释）tuning.rs:189 | ⚠ 死变量 |
| `MJ3D_WIND_FRAME_OFF` | — | tuning.rs:400 |  |
| `MJ3D_WOOD` | 见代码 | scene/mod.rs:1142 |  |

共 **219** 个：代码里真的读的 211 个，只在注释里出现的 6 个，另有 “家族” 与 “测试夹具” 各若干（不是能设的旋钮）。“默认”一栏取自 `env_*(...)` 的第二参数；写 `见代码` 的是手写 `std::env::var`、默认值在下一行。
<!-- END:env-table -->
