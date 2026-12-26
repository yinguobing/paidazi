# 牌搭子 · HarmonyOS 性能记录

本文记录 `harmonyos-tablet` 分支的性能测量方法、实验过程、数据和结论。
（原 `ohos/README.md` 中分散的性能章节已整理到这里；README 只保留移植指南。）

## 结论摘要

- 最终配置：平板 960×640 渲染面（XComponent 33.33% + ArkUI scale 3），FXAA 开，
  牌面刻痕/PBR 保留；OHOS 默认关 SSAO/接触阴影/全景/景深，台呢/木框 unlit，
  牌身前后两半合并网格，CPU 预处理 + CPU clustering，Vulkan 后端，精简 PBR 光照。
- 平板牌局典型 **28–33 fps**（窗口瞬时 24–47；菜单约 33–40）；手机 896×378 牌局
  约 27–28 fps、菜单 36–40 fps。手机与平板同像素量（1211×511 ≈ 960×640）对照：
  手机 20 fps vs 平板 24 fps，确认 Mali-G610 比 Maleoon 910 弱，手机的高帧率来自像素更少。
- 瓶颈：GPU 频率贴 750MHz 上限（SP_daemon 均值 747.6MHz），GPU 负载均值约 64%
  （峰值 100%），SoC 约 47.5°C；CPU 仍有固定开销（hiperf：futex/memcpy ≈30%、
  bevy_ecs ≈14%、驱动 ≈12%、wgpu_core ≈7%、bevy_pbr ≈6%，游戏自身系统 <0.3%）。
  属于 **GPU 逐像素开销为主 + 引擎/驱动固定开销为共同瓶颈**。
- 已确认设备支持 XEngine 自适应 VRS（`XEG_adaptive_vrs`）和 Vulkan
  `VK_KHR_fragment_shading_rate`；官方 demo +15% fps，但 wgpu 30.0.2 没有 VRS 支持，
  接入需改 wgpu-hal/core + bevy_render；当前决定 **不投入**，性能优化告一段落。

## 测试方法

- **游戏窗口帧率**：`MJ3D_FPS=1`，每次打印后清零，输出最近 60 帧的窗口 FPS；
  注意早前是累计平均，数字偏高（已修正，见下文）。
- **SP_daemon**（设备预置 `/bin/SP_daemon`，Linux 下经 hdc 即可用）：
  ```sh
  hdc shell "SP_daemon -N 30 -PKG com.yinguobing.paidazi -c -g -f -t -r -OUT /data/local/tmp/perf.csv"
  hdc file recv /data/local/tmp/perf.csv /tmp/perf.csv
  ```
  CSV 含 CPU/GPU 频率与负载、温度、内存、fps 等。本机 Bevy XComponent 上
  `SP_daemon` 的 `fps` 列一直为 0，帧率以游戏日志为准。
- **hiperf**（带符号需 `CARGO_PROFILE_RELEASE_STRIP=false` +
  `entry/build-profile.json5` 的 `nativeLib.debugSymbol.strip=false`）：
  CPU/驱动热点采样；跑完撤掉 strip 设置。
- **卡顿 trace**：`MJ3D_TRACE=1` 会打印 `第 N 帧卡了 X s`（>0.1s 才打印）。
- **自动出牌**：`MJ3D_AUTOSTART=1`、`MJ3D_AUTOPLAY=1`，保证采集在真实对局进行中。
- **XEngine 能力探测**：`canIUse('SystemCapability.Graphic.XEngine')`；Vulkan 扩展和
  XEngine 扩展通过 `wgpu-hal` 初始化时临时探测（已撤回）。
- **官方 demo**：`xengine-samplecode-vulkan-demo-cpp`（Sponza，空域超分+自适应 VRS），
  改包名 `com.yinguobing.paidazi` 复用调试签名后安装运行。
- **截图验证**：每次改动后必须截图确认画面，不能只看 FPS（曾出现“3D 全黑但 FPS 涨”的假象）。

## 演进时间线（数字均为平板）

### 1. 早期 PoC（2026-12-19 前）

- Bevy 0.20 + wgpu 30（Vulkan，Maleoon 910）跑通 XComponent 渲染、输入、PBR。
- 完整 `apply_pbr_lighting` 使 Maleoon 驱动 shader 编译器线程 SIGABRT；改为
  `lean_apply_pbr_lighting`，并保留 IBL/exposure/emissive/clearcoat/unlit 分支。
- GLES 后端不可行（缺 `VERTEX_STORAGE`、mip compute 与 Naga 限制）。

### 2. 接入牌局与控制 CPU 预处理/clustering

- 接入正式游戏（221 件素材解压到 `filesDir/assets`、主菜单、开局、AI 出牌）。
- OHAudio 接上：48kHz 双声道 f32 renderer。
- 发现 `PbrPlugin { use_gpu_instance_buffer_builder: false }` 会导致 3D 全黑（FPS 假涨），
  改为在 vendored `bevy_render` 的 OHOS 上强制 `GpuPreprocessingMode::None` + CPU
  clustering；1440×960 下菜单约 17–21、牌局 16–17（当时测法；窗口帧率修正后为
  菜单 23、牌局 13–14）。
- 关闭 SSAO/接触阴影/全景/菜单景深后：菜单约 24、牌局 20–23（后经窗口口径修正）。

### 3. 窗口帧率修正 + 降分辨率（关键转折）

- `FpsMeter` 从累计平均改为最近 60 帧窗口平均；旧数字（20–23 等）偏高，不可信。
- 窗口帧率实测：1440×960 菜单 23、牌局 13–14 fps。
- XComponent 改为 **33.33%（960×640）+ scale 3**：菜单约 33、牌局约 25 fps。
- 确认真正杠杆是渲染像素；分辨率不能再降（用户：960×640 是下限，牌面会糊）。

### 4. 效果与材质取舍

- 关 FXAA：+1~2 fps 但牌边锯齿明显 → 恢复 FXAA（`MJ3D_NO_FXAA` 仅在调试用）。
- 关 IBL/色调映射：约 +3 fps，但壁画变黑/颜色发白 → 不默认。
- `MJ3D_IVORY_CC=0`、`MJ3D_BODY_SURFACE=0`：无明显视觉损失 → OHOS 默认。
- **台呢/木框 unlit（`MJ3D_LITE_TABLE=1`）**：约 24 → 25–27 fps；
  牌身/牌面必须保持 PBR（用户要求），撤销过牌身 unlit 方案。
- **牌身合并网格（`MJ3D_MERGE_TILES=1`）**：象牙+墨绿两半合并（8×8 颜色/粗糙度图集），
  面朝下牌不生成不可见牌面；子网格 4→约 2；牌局 **29–36 fps**（活跃约 30），
  牌背/牌面细节保留；仅损失绿面 0.12 清漆和 0.05 自发光（本机清漆已关）。

### 5. 手机（nova Flip）与 wgpu 修复

- Mali-G610 首次启动在 `wgpu-hal` `descriptor.rs:208` panic
  （`VK_ERROR_OUT_OF_POOL_MEMORY`/`VK_ERROR_FRAGMENTED_POOL` 的 `unreachable!()`）。
  回移上游 wgpu PR #10264：Pool 增加 `fragmented` 标记，失败时 reset/退休并换池重试。
- 手机 `deviceTypes` 加 phone、EntryAbility 横屏；同一签名可安装。
- 帧率：手机 896×378 菜单 36–40、牌局 27–28；与平板同像素量（1211×511）时手机 20
  vs 平板 24，说明手机 GPU 更弱。

## 最终实测（2026-12-26 数据）

### 平板 SP_daemon（自动出牌 30s，960×640，FXAA 开）

| 指标 | 结果 |
|---|---|
| 游戏窗口 FPS（33 个窗口） | 平均 33.2，最小 27，最大 47 |
| GPU 频率 | 平均 747.6MHz（最高 750MHz） |
| GPU 负载 | 平均 64.4%（最高 100%） |
| GPU 温度 | 平均 41.6°C |
| SoC 温度 | 平均 47.5°C（最高 48.5°C） |
| 整机 CPU | 平均 35.9%（最高 44.4%） |
| 本应用 CPU | 平均 19.4% |
| 应用 PSS | 约 1.69GB |
| 屏幕刷新率 | 120Hz |

另一次静止轮次采集：FPS 平均 31.6（24–48），GPU 负载平均 54.6%（峰值 100%），
GPU 频率 739MHz，SoC 47.0°C，CPU 整机 40.6% / 应用 18.6%。

### 卡顿 trace（`MJ3D_TRACE=1`，自动出牌约 100s）

9 次 >0.1s 卡顿：
- 启动第 2–5 帧：0.14 / 0.25 / 0.25 / 0.25 秒（首次管线编译/资源上传）；
- 第一局发牌（开局后 2/4/9 秒）：第 30、95、207 帧各卡 0.25 秒；
- 结算/收桌重建：第 1831、1835 帧卡 0.15 / 0.25 秒；
- 中间稳定打牌约 55 秒没有 >0.1s 卡顿。

“发牌卡 0.25 秒”与 PC 观感一致；原因是首次使用到新的着色器管线变体（同步编译阻塞）、
首次创建/上传整桌牌资源，以及整桌重建。后续对局资源复用后明显减少。
**预热管线/发牌预热**是候选改动（暂缓）。

## 试过并撤回/无收益的方案

- 关闭 GPU clustering / GPU preprocessing：无收益，后者还导致 3D 全黑（假 FPS）。
- lite tiles（合并牌身、跳过背面牌面）：1440×960 下无收益且改变牌外观，撤回。
- 牌身 unlit（`MJ3D_LITE_TILE_BODY`）：有收益但用户要求保留牌身 PBR，撤回。
- 牌背并入牌身 + 1024 图集（albedo/normal/MR）：视觉可接受但帧率无进一步收益
  （合并省下的子网格被全牌身 normal/MR 采样抵消），撤回。
- 壁画墙 unlit + 删除墙边装饰/壁灯：无收益（墙不是瓶颈），撤回。
- 关手牌相机（`MJ3D_NO_HAND`/`MJ3D_HAND_LAYER=0`）：无收益且触屏手牌变小，撤回。
- 关 IBL/色调映射：+3 fps 左右但画面明显变差，不默认。
- PresentMode 对照：AutoVsync/Fifo 平均 28.5（27–32），Mailbox 平均 28.7（26–31），
  噪声内；Immediate 不可用回退 Fifo；保持默认 Fifo。
- 系统性能模式（`power-shell setmode 602`，测完恢复 600）：菜单 33→46 fps，
  牌局 25→24 fps（说明牌局主要不是 CPU 时钟瓶颈）。
- XEngine 自适应 VRS：设备支持，官方 demo +15%（见下），但 wgpu 无支持，未接入。

## 官方建议评估 / 系统侧实验

### gamePerformance（游戏场景感知）

- AGC 游戏类应用已创建：项目「我在这里」`101653523863957466`，应用「牌搭子」
  `com.yinguobing.paidazi`，appId `6917625475117241892`，`parentType=2`。
  用 `hmos-connect-api-cli-skill`（内置 `connect-api-cli.js` v1.1.4 + Service Account）
  查询/创建。
- `paidazi-ohos/src/game_performance.rs`：`dlopen("libgame_performance.z.so")`，
  `HMS_GamePerformance_Init` / `UpdatePackageInfo` / `UpdateConfigInfo` /
  `UpdateSceneInfo`；上报 60fps、CPU/GPU/DDR=high、importance=4、
  key thread `paidazi-loop`；失败只写日志。默认开启，`MJ3D_NO_GAMEPERF=1` 可关。
- 实测：init/report 成功（`GamePerformance: init ok`）；A/B 短测启用 27–29 fps
  vs 禁用 26–33 fps，**没有可测的帧率提升**。与 GPU 频率已贴上限的判断一致，
  保留作系统调度/温控上报。

### XEngine 自适应 VRS（设备探测 + 官方 demo）

- Syscap：`SystemCapability.Graphic.XEngine = true`。
- wgpu-hal 临时探测（已撤回）：
  `VK_KHR_fragment_shading_rate=true`（68 个设备扩展）；
  `HMS_XEG_EnumerateDeviceExtensionProperties` 返回 2 个扩展：
  `XEG_spatial_upscale v1`、`XEG_adaptive_vrs v1`。
- 官方 demo（`xengine-samplecode-vulkan-demo-cpp`，Sponza，SP_daemon 12s）：
  - VRS 关：22.8 fps（22–24），GPU 负载 86.6%，GPU 频率 742MHz；
  - VRS 开：26.2 fps（25–27，+15%），GPU 负载 96.2%，GPU 频率 742MHz。
- 结论：设备/驱动支持，但 wgpu 30.0.2 无 VRS 接口；接入需改 wgpu-hal/core
  （着色率附件、pipeline、render graph）与 bevy_render（XEngine dispatch 节点）。
  demo 是重 GPU 场景；本游戏台呢/木框/背景已 unlit，收益预计更小。**暂不投入。**

### 其他官方能力

- 超分：定位是“降分辨率的画质补偿”，不直接提帧；本机 XEngine 有
  `xeg_vulkan_spatial_upscale` / `neural_upscale`（API 26）等；若要试可把 800×533
  渲染 + 空域超分到 960×640，但需离屏渲染 + 超分 pass，且要重新评估画质；时域 AI 超分
  需运动矢量/深度/jitter，优先级最低。
- 超帧：目标帧率 <60 时有拖影风险，当前 28–33fps 不满足前提，不接入；
  等真实渲染到 55–60fps 附近再评估。
- ABR：只支持 OpenGL ES（当前 Vulkan），不适用。
- OpenGTX：需要 LTPO 屏，MatePad Pro 13.2 不是 LTPO，不适用。
- ASTC/LOD/ECS 调度：当前 LOD 对 136 张小平牌无意义；ASTC 可减内存/带宽但未见
  其为主瓶颈（且需资产管线）；ECS 调度优化收益有限（游戏系统 <0.3%）。
- CPU 固定开销（futex/memcpy ~30%）仍可继续查：减少每帧资源上传、不可变缓冲等，
  但优先级低于已确认的机器上限判断。

## 后续可选（当前决定暂停）

1. 发牌/收桌管线预热（消除首局 0.25s 卡顿，改善手感，不提稳态帧率）。
2. 若坚持 60fps：wgpu VRS PoC（只改主相机 pass）或更低分辨率 + XEngine 超分；
   两者都需要较大改造。

## 附：历史剖析细节（存档）

- 早期 hiperf 采样（1440×960，主菜单）：Render thread ~32%，其中 82% 在
  `wgpu::Queue::submit`、66% 落在 `wgpu_core::Device::maintain` → 释放
  `EncoderInFlight` → `CommandEncoder::reset_all` → `vulkan.hvgr_v200.so+0x200230`
  的 ioctl；4 个 Compute Task Pool 线程合计 ~52%，主要是 Bevy ECS 调度器、
  `async_executor`、task pool 的 pop/sleep/steal；musl ioctl 16%、futex 8%；
  没有任何单个游戏系统函数超过 1%。结论：不是某个系统慢，而是每帧引擎/驱动的
  固定开销。
- 早期 `MJ3D_SCENE=faces`（34 张牌面墙，无桌子/房间/UI）能到 58fps（CPU ~200%），
  而主菜单/牌局只有 16–21fps（当时测法）；`MJ3D_NO_HAND`、`MJ3D_NO_PROPS`、
  `MJ3D_NO_CHIPS` 均无明显收益。
- 之后带符号（`CARGO_PROFILE_RELEASE_STRIP=false` + `nativeLib.debugSymbol.strip=false`）
  hiperf 采样：CPU clustering（`extract_clusters_for_cpu_clustering` /
  `prepare_clusters_for_cpu_clustering` / `assign_objects_to_clusters`，合计 ~7–9%）、
  `Frustum::intersects_obb`、wgpu 资源跟踪、taffy 布局等分散出现，最高单项是
  musl futex 等待（~13%），没有单一大热点。
- `power-shell setmode 602` 是系统性能模式（600 正常）；测试后恢复 600。
- 早期“1440×960 下牌局 13–14fps、菜单 23fps”是用修正后的窗口 FPS 测的；
  更早的 20–23 等是累计平均，不要再引用。
