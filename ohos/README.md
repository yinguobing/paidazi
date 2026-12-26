# 牌搭子（Paidazi）HarmonyOS 平板原生 PoC

目标设备：MatePad Pro 13.2（PCE-W40，HarmonyOS 7.0 / API 26，Maleoon 910）。
本目录是 Bevy 0.20 在 OpenHarmony 上的最小可运行宿主与验证工程，**尚未接上
majiang-app 的牌局**，当前只验证了渲染栈与输入链路。

## 目录

- `third_party/winit-ohos/`：来自 HRA20K 的 winit 0.30.13 兼容 shim（XComponent
  surface + OHOS 输入事件），为 Bevy 补齐了键盘枚举、ModifiersKeyState、
  VideoModeHandle、WindowButtons、Window 属性方法、dpi 转换与 WindowEvent: Clone。
- `third_party/bevy_winit/`：bevy_winit 0.20.1 副本，winit / accesskit_winit 改为
  指向本地 path 依赖（非 OHOS 目标仍是官方 winit 的 facade）。
- `third_party/wgpu-hal/`：wgpu-hal 30.0.2 副本，加入 OHOS Vulkan 的
  `VK_OHOS_surface` 创建（`create_surface_ohos`）与 Maleoon 空 descriptor layout
  workaround（从 HRA 的 wgpu-hal 31.0.1 回移）。
- `ohos/rust/paidazi-ohos/`：NAPI + XComponent cdylib，ArkUI 加载
  `libpaidazi_ohos.so` 后把 surface 交给 winit shim，Bevy 跑在独立线程。
- `ohos/entry/...`：最小 ArkTS 壳（XComponent + 把 `paidazi.log` 镜像到 hilog
  以便 hdc 读取）。

## 构建

```sh
cd ohos/rust && ./build-ohos.sh build -p paidazi-ohos --release
cd ../ && ./deploy-run.sh       # 打包、签名、安装、启动，打印日志
```

`build-ohos.sh` 使用 OHOS NDK 的 clang 作 linker 与 CC/CXX。首次签名用
`DEVECO_CLI_CLT_PATH=~/harmonyos/command-line-tools devecocli signature generate
--product default`（生成 gitignored 的 `build-profile.json5`）。HAP 用
`hvigorw assembleHap ... -p buildMode=debug` 构建，`hdc install -r` 安装，
`hdc shell aa start -a EntryAbility -b com.yinguobing.paidazi` 启动。
设备锁屏时 `aa start` 报 10106102。

## 已跑通（2026-12-19）

- 设备上 Bevy 0.20 + wgpu 30（Vulkan，Maleoon 910 B312）稳定渲染，UI 文字、
  清屏和 3D mesh（透视相机 + 自转立方体）都出画面；约 45+ fps。
- XComponent 触摸/鼠标事件经 shim 合成 winit 的 CursorMoved/MouseInput。
- Mesh 管线、GPU clustering、mip generation、SSAO、后处理等 compute/graphics
  pipeline 都能在 Vulkan 上创建成功。

## 关键结论（继续移植前必读）

1. **Android 式 `target_os` 判断**：OHOS 的 `target_os = "linux"`，必须用
   `target_env = "ohos"` 区分，否则 winit/wgpu/Bevy 会走 X11/Wayland。
2. **Native log 读取**：本机 hilog 上应用域 INFO 不显示；同时 hdc 无法直接读应用
   沙箱。宿主日志写 `files/paidazi.log`，ArkTS 每 300ms 读增量并用 `hilog.error`
   镜像（tag `PaidaziNative`），这样 `hdc shell hilog` 才能看到。Rust 端用
   `tracing_subscriber` 把 Bevy/wgpu 日志也写入同一文件；Bevy `LogPlugin` 关闭。
3. **Bevy 的 StandardMaterial PBR 片段着色器会让 Maleoon 驱动 shader 编译器线程
   (`OS_BiShengGPU`) SIGABRT**：崩溃发生在 `vkCreateGraphicsPipelines` 编译
   `pbr_opaque_mesh_pipeline` 时，触发点在 `apply_pbr_lighting` 内。已二分确认
   `pbr_input_from_standard_material`、`lighting::{directional_light, point_light,
   spot_light}`、`ambient_light`、`main_pass_post_lighting_processing` 单独使用都能编译；
   完整 `apply_pbr_lighting` 会崩（疑似阴影采样/环境贴图/rect light 或组合复杂度）。
   PoC 先用 `LiteMaterial` 复用 StandardMaterial 的 bind group 与 specialization，
   写了一个不含阴影的精简 PBR 灯光 shader，稳定运行。随后 vendor 了 `bevy_pbr`，
   把 `render/pbr.wesl` 里的 `apply_pbr_lighting(pbr_input)` 换成同文件的
   `lean_apply_pbr_lighting`（保留 Bevy 的 `pbr_input_from_standard_material`、
   `lighting::{directional_light, point_light, spot_light}`、`ambient_light`、
   `main_pass_post_lighting_processing`、clearcoat 与 unlit 分支，去掉阴影 /
   环境探针 / rect light）。**现在直接 spawn `StandardMaterial` 即可在平板上渲染**
   （带 clearcoat 的立方体已实测通过），游戏代码里的 130 处 StandardMaterial 不用改。
4. **GLES 后端不可行（至少 wgpu 30 + Bevy 0.20 原生）**：EGL 能拿到 OpenGL ES 3.2
   并渲染，但 wgpu-hal GLES 未报 `DownlevelFlags::VERTEX_STORAGE`，Bevy PBR 的
   layout 校验失败；mip generation 的 compute shader 还会撞上 Naga GLSL writer 对
   `texture_storage_2d` 访问限定符的报错；且 Bevy 的 WebGL2 降级路径是
   `cfg(target_arch = "wasm32")` 专属。Vulkan 是正确路线。
5. **窗口**：本机 ArkTS `mainWindow.maximize(...immersive...)` 报
   `The device is not supported`（平板模式），所以状态栏和底部 dock 还露着；
   需要改 ArkTS 侧 `setWindowLayoutFullScreen(true)` / 系统栏控制来实现沉浸全屏。
   Aspect：XComponent surface 实测 2880×1786（扣除状态栏），scale factor 为 1。
6. `Camera` 的 `warn_on_no_render_graph` 警告是 on_add hook 在 required component
   插入顺序上的误报，显式给相机加 `CameraRenderGraph::new(Core3d)` 后行为正常。
7. `DefaultPlugins` 里 `bevy_pbr::PbrPlugin` 默认会创建大量 pipeline（clustering、
   mip generation、SSAO 等），Vulkan 上都没问题；只有 StandardMaterial 的
   forward PBR fragment 会崩。
8. 触摸坐标：shim 的物理像素坐标与 Bevy 的窗口逻辑尺寸目前一致（scale factor=1）。
   接入正式游戏后要再验证 `UiScale` 与逻辑/物理尺寸（wasm 版踩过 dpr 坑）。

## 验证脚本

`ohos/deploy-run.sh`：strip/copy `.so` → `hvigorw assembleHap` → `hdc install -r`
→ 唤醒/启动 → 流式抓 hilog 并过滤 `PaidaziNative`。截图用
`hdc shell snapshot_display -f /data/local/tmp/x.jpeg` 再 `hdc file recv`。

## 接上正式游戏（2026-12-19 下午）

- `majiang-app` 现已编进 `paidazi-ohos` 并直接调用 `majiang_app::run()`。平板上的
  已验证路径：资产首次解压（`ohos/entry/src/main/resources/rawfile/assets` →
  `filesDir/assets`，ArkTS 逐文件读 rawfile）→ 加载 221 件素材 → 主菜单 →
  点「开局」→ 建手牌层相机、洗牌、发牌 → 点手牌打出 → 三家 AI 继续行动。
- 截图：`screenshots/main-menu.jpg`、`screenshots/table-play.jpg`。
- 全屏：ArkTS 侧 `setWindowLayoutFullScreen(true)` + `setWindowSystemBarEnable([])`
  + `setWindowKeepScreenOn(true)`；窗口面 2880×1920。
- `crates/majiang-app` 的平台差异：
  - `bevy` 用 target-specific 依赖：OHOS 去掉 x11/wayland/system_clipboard；
    `tracing` 日志由宿主 `tracing_subscriber` 接管（Bevy `LogPlugin` 会报一句
    “already set”，无碍）；
  - **bevy_macro_utils 已 vendor 并修改**：derive 宏查找 `bevy` 只在 `[dependencies]`
    里找，target-specific 表里找不到就生成 `::bevy_ecs` 路径导致编译器找不到；
    补丁让它也扫描 `[target.*.dependencies]`；
  - OHOS 去掉 `bevy_egui` / `cpal` / 直接 `winit`：引导名字面板跳过
    （`onboard::maybe_begin` 和 `menu_input` 里的 `begin_name` 门都跳过），
    `voice_in` 换成 `voice_in_stub.rs`（`Recorder` 永远 `ready=false`）；
  - `talk` 强制 `Mode::Off`（菜单读数与 `Speech::new` 都强制），但 `majiang-talk`
    依赖仍编译进去（ureq/rustls/ring 在 OHOS 目标上能编过）；
  - `bevy_audio` vendor 后 OHOS 目标不启用 rodio 的 `playback`（不拉 cpal），
    `AudioOutput` 为空、`audio_output_available` 恒 false —— **当前无声音**，
    OHAudio 渲染器后续接；
  - `paths.rs` 的 config/data 指向 `/data/storage/el2/base/haps/entry/files`；
    `asset_root()` 指向其中的 `assets/`；`display::begin()` 在 OHOS 恒全屏、
    不自动 fit 窗口；
  - `render_plugin()` 在 OHOS 固定 `Backends::VULKAN` + 同步管线编译。
- 精简 PBR 灯光漏了 `view.exposure` 会把牌桌整体曝白（第一次进牌局就是全白）；
  已在 `lean_apply_pbr_lighting` 里按原函数补上 exposure 与 emissive 缩放，
  并把 `diffuse_occlusion` 传给 ambient。
- 触摸坐标：surface 像素与 Bevy 逻辑像素在 scale_factor=1 下一致；菜单命中框
  实测 `Start 中心 (1440, 1162) 大小 630×69`，`uitest uiInput click 1440 1162`
  能命中。
- 已知待办：无声音（OHAudio 输出）、无 AI 说话、无软键盘/改名引导、
  `AppExit` 未回传 ArkUI（退出应用后停在空 XComponent）、帧率/发热待测
  （启动时首帧 shader 编译慢，菜单进入牌局有约 1–2 秒停顿）。
- 性能实测（2026-12-19，`MJ3D_FPS=1` 临时打开）：
  - 全分辨率 2880×1920：6–8 fps；
  - ArkTS 侧把 XComponent 缩到 50% 再 `.scale({x:2,y:2})`（surface 1440×960）：
    11–12 fps；
  - 再降到 33.33%（surface 960×640）：仍是 11–13 fps。
  - 此时进程 CPU 约 190%（`top`），说明已经 **CPU 瓶颈**，继续降分辨率无效，
    暂时保留 50%（1440×960）的画面清晰度。下一步要定位 CPU 热点（建议先用
    Bevy trace / 逐系统计时），再考虑 lite 场景、关闭景深/辉光/SSAO。
  - 触摸坐标：XComponent 缩到 50% 并 scale 后，ArkUI 把屏幕点击换算到 surface
    像素（surface 1440×960、Bevy 窗口逻辑 1440×960），`uitest click 1440 1162`
    （屏幕坐标）仍命中 Start 中心 (720, 581)。
- 视觉：`lean_apply_pbr_lighting` 已补回 ENVIRONMENT_MAP 间接光
  （`environment_map::environment_map_light`，注意 `ranges` 必须是 `var` 才能取
  指针 `&ranges`）；主菜单壁画恢复可见，且不触发 Maleoon 驱动崩溃。说明此前
  `apply_pbr_lighting` 的崩溃点不在环境贴图、也不在直接光/ambient/后处理，
  更可能在阴影/rect light 或这些分支的组合。

## CPU 剖析（2026-12-19 下午，hiperf）

- 设备上有 `/system/bin/hiperf`。`hiperf record -p <pid> -e sw-cpu-clock:u -s dwarf -d 5 -f 200 -o /data/local/tmp/x.perf`，再 `hiperf report -i ... -s` 能拿到带 DWARF 调用栈的采样。
- **关键前提**：hvigor 打包时 `DoNativeStrip` 会把 `.so` 的符号剥掉（HAP 里只有 88 MB），采样只剩地址。要解析函数名，需在 `entry/build-profile.json5` 的 `buildOption` 里加
  `"nativeLib": { "debugSymbol": { "strip": false } }`，并让 Rust 产物也带符号（`CARGO_PROFILE_RELEASE_STRIP=false` 重新构建，得到 ~166 MB 的 `.so`）。profile 完记得把两者撤掉。
- 采样结果（1440×960、主菜单）：
  - Render thread ~32% 采样：其中 82% 在 `wgpu::Queue::submit`，66% 落在
    `wgpu_core::Device::maintain` → 释放 `EncoderInFlight` →
    `CommandEncoder::reset_all` → `vulkan.hvgr_v200.so+0x200230` 的 `ioctl`；
  - 4 个 Compute Task Pool 线程合计 ~52%：主要是 Bevy ECS 调度器、
    `async_executor`、task pool 的 pop/sleep/steal 等睡眠与调度开销，没有单个游戏系统热点；
  - musl `ioctl` 16%、`0xb8b3c`（futex 等待）8%、memcpy/pthread_mutex 若干；
  - 采样中没有任何一个游戏系统函数超过 1%。结论：不是某个系统慢，而是
    **每帧的引擎/驱动固定开销**（wgpu 提交后回收 command encoder 的驱动 ioctl
    + Bevy 多线程调度 + 主世界系统）把帧压到 ~12 fps。
- 对照实验（未改代码，只加环境变量）：
  - `MJ3D_NO_DOF=1`（菜单跳过景深/辉光）+ `MJ3D_NO_PANO=1`（牌局跳过全景背景）：
    菜单 13 fps、牌局 12–13 fps，和不开差不多；
  - 分辨率 2880×1920 → 1440×960 → 960×640：6–8 → 12 → 12–13 fps；
  - 这说明降低画面负载不解决问题，固定开销在驱动/引擎每帧路径上。下一步可以
    试着减少每帧的渲染 pass/command encoder 轮次（例如对比一个只挂
    `DefaultPlugins` + 空场景的 Bevy 应用与游戏在平板上每帧的 submit 次数），
    或研究 Maleoon 驱动上 wgpu 的 command pool 回收/呈现路径。

## 性能尝试 1（已回退）：关闭 GPU clustering / GPU 预处理

hiperf 采样里 Compute Task Pool 的热点有
`prepare_preprocess_bind_groups`（每帧 `create_bin_unpacking_bind_group`）和
`prepare_clusters_for_gpu_clustering`（每帧 `create_buffer_with_data` 写
cluster storage buffer），于是尝试关掉这两项：

- `third_party/bevy_pbr/src/cluster/mod.rs`：`target_env = "ohos"` 下强制 CPU
  clustering。画面正常，但主菜单仍 ~13 fps，**没有收益**，已回退；
- `majiang-app` 的 `DefaultPlugins` 在 OHOS 上 `.set(PbrPlugin { use_gpu_instance_buffer_builder: false, .. })`：
  **3D 网格完全不画**（牌桌黑成一片，只剩 UI 文字、玩家名、东南西北），这时
  测到的 20–28 fps 只是空场景的假提升，已回退。

结论：这两项改动都不能用。教训是优化后必须同时截图确认画面，不能只看 FPS 日志。
当前基线仍是：2880×1920 约 6–8 fps、1440×960 约 12–13 fps，画面正常。

## 性能优化（有效）：OHOS 走 Bevy 的 CPU 预处理 / CPU clustering

上次 `PbrPlugin { use_gpu_instance_buffer_builder: false }` 会把 3D 画黑，是因为
Bevy 的 `GpuPreprocessingSupport` 仍报告支持 GPU 预处理（见
`bevy_render/src/batching/gpu_preprocessing.rs`）。正确做法是 vendor `bevy_render`
并在 OHOS 上把 `GpuPreprocessingMode` 强制为 `None`，让 Bevy 完整走 CPU 预处理路径；
同时 `bevy_pbr` 在 OHOS 上回退到 CPU clustering。两处都要截图验证画面：

- 新增 `third_party/bevy_render`（0.20.1），`from_world` 里 `|| cfg!(target_env = "ohos")`
  时返回 `GpuPreprocessingMode::None`；根与 `ohos/rust` 的 `[patch.crates-io]` 都加上。
- `third_party/bevy_pbr/src/cluster/mod.rs`：OHOS 强制 CPU clustering。
- 实测（1440×960，`MJ3D_FPS=1` 临时打开）：主菜单 12–13 → **~17–21 fps**，
  牌局 12–13 → **~16–17 fps**；主菜单与牌局截图确认画面与之前一致。

## 性能剖析 2（1440×960，CPU 预处理/clustering 之后）

- 对照：`MJ3D_SCENE=faces`（34 张牌面墙，无桌子/房间/UI）能跑到 **58 fps**
  （CPU 仍 ~200%），而主菜单/牌局只有 16–21 fps。说明 Bevy/wgpu 基本盘不慢，
  开销随场景/系统规模增长，不是固定驱动开销。
- 960×640 与 1440×960 的牌局帧率一样（16–17），仍不是分辨率瓶颈。
- `MJ3D_NO_HAND`、`MJ3D_NO_PROPS`、`MJ3D_NO_CHIPS` 均无明显收益。
- 关闭 SSAO / 接触阴影 / 全景 / 菜单景深辉光（`MJ3D_NO_SSAO`、`MJ3D_NO_CONTACT`、
  `MJ3D_NO_PANO`、`MJ3D_NO_DOF`）后：主菜单 ~24 fps、牌局 ~20–23 fps，
  截图对比画面差别很小。这四项现作为 OHOS 默认在宿主 `engine.rs` 里设好。
- 重新用带符号的 unstripped 构建 + hiperf 采样：CPU clustering
  （`extract_clusters_for_cpu_clustering`/`prepare_clusters_for_cpu_clustering`/
  `assign_objects_to_clusters`，合计 ~7–9%）、`Frustum::intersects_obb`、
  wgpu 资源跟踪、taffy 布局等分散出现，最高单项是 musl futex 等待（~13%），
  没有单一大热点。把 GPU clustering 重新打开也没提升（菜单 16–17 fps），仍用
  CPU clustering。
- 再次提醒 profiling 需要：`CARGO_PROFILE_RELEASE_STRIP=false` 构建 +
  `entry/build-profile.json5` 里 `nativeLib.debugSymbol.strip=false`，跑完撤掉。

## 触控悬停修复（2026-12-19）

触屏点完手牌后，合成指针停在最后触点，`Window::cursor_position()` 一直有值，
`update_hover` 会把该屏幕位置下的牌持续算作悬停、抬着不放。修法在宿主
`xcomponent.rs`：`TOUCH_UP` / `TOUCH_CANCEL` 在松手后补发 `OhosEvent::Hover(false)`，
winit 侧映射成 `WindowEvent::CursorLeft`，Bevy 清空光标位置，悬停随之消失；
下一次按下仍会先发 `CursorMoved`，点牌/按钮不受影响。真鼠标悬停路径不动。

## 音频（2026-12-19）：OHAudio 输出

- `third_party/bevy_audio` 新增 `src/ohos_audio.rs`（移植自 HRA20K 的
  `src/audio/ohos_output.rs`）：用 OHAudio renderer（48 kHz、双声道 f32、GAME 用途）
  写回调从 rodio `Mixer` 拉数据；renderer 用不了时退回一个实时消费 mixer 的哑线程，
  保证音频实体照常结束。
- rodio 在 OHOS 目标只编 mixer/decoder 核心（不拉 cpal）；`AudioOutput` 在 OHOS
  持有 `OhosAudioSink`，打开成功 `audio_output_available()` 才放行播放系统。
- `AudioPlugin` 其余逻辑不变：`Player`/`SpatialPlayer` 照常从 mixer 播放。
- 需要 `libohaudio.so`（NDK sysroot 自带），Rust 侧 `#[link(name = "ohaudio")]`。
- 平板实测日志：`OHAudio renderer started: 48000 Hz stereo f32`、
  `OHAudio first callback: 8916 samples per block`；进入牌局后系统日志出现
  `slient ... change to not slient`，用户确认能听到声音（环境声/牌声）。

## 帧率修正（2026-12-19 晚）：窗口帧率与 33% 分辨率

- 发现 `FpsMeter::steady_fps` 之前是"启动以来累计平均"，切场景后打印的数字被前段
  快帧抬高；已改 `fps_log`：每次打印后清零，下一行是最近 60 帧的真实窗口帧率。
- 窗口帧率复测（1440×960 表面）：主菜单 **23 fps**、牌局 **13–14 fps**。
  之前记录的 20–23 fps 是累计平均，偏高。CPU 预处理/clustering、SSAO/接触阴影/
  全景/景深、lite tiles 等改动的收益在窗口帧率下大多不明显。
- 真正的杠杆是渲染分辨率：ArkTS 把 XComponent 缩到 **33.33%（960×640）**再
  `scale(3)` 上采样到 2880×1920 后，主菜单 **~33 fps**、牌局 **~25 fps**。
- lite tiles（合并牌身、跳过背面牌面）实测无收益且改变牌外观，已撤回；
  四个效果开关（SSAO/接触阴影/全景/菜单景深）保留为 OHOS 默认。
- 注意：`sync_ui_scale` 下限是 0.75，960×640 时界面物理尺寸变为 1.5 倍，
  主菜单「开局」中心约在屏幕 (1438, 1052)（之前 1440×960 是 (1440, 1162)）。

## 系统性能模式测试（2026-12-19 晚）

- `power-shell setmode 602` 是系统性能模式（600 为正常模式），出自华为文档
  [power-shell 工具](https://developer.huawei.com/consumer/en/doc/doccenter-capabilities/power-shell)。
  已临时切到 602 做测试；恢复用 `power-shell setmode 600`。
- 在 33% 分辨率（960×640）下的窗口帧率对比：
  - 主菜单：正常模式 ~33 fps → 性能模式 **46 fps**（CPU 侧提升明显）；
  - 牌局：正常模式 ~25 fps → 性能模式 **24 fps**（基本不变）。
- 说明牌局在 960×640 下已不是 CPU 时钟瓶颈，而更像 GPU 填充/渲染负载瓶颈；
  性能模式只提升 CPU 调度（或至少没帮到这条 GPU 路径）。系统性能模式入口
  （设置→电池→性能模式 / 游戏助手高性能开关）属于系统侧；普通三方应用不能直接
  调 `power.setPowerMode`（系统接口）。可以试的下一档是继续减少牌局的全屏 GPU
  工作（FXAA/色调映射/IBL、进一步降分辨率或简化牌局 PBR 着色器）。

## 牌局 GPU 轻量开关（2026-12-19 晚，第二波）

33% 分辨率下窗口帧率基线：牌局 24–25 fps、菜单 ~33 fps。逐项测试（每次改
宿主默认 env + 重新部署，窗口帧率）：

- 关 FXAA：牌局 25–26 fps；画面在 960×640 上几乎看不出差别 → 默认关；
- 牌面/牌身 clearcoat 与牌身法线贴图关闭（`MJ3D_IVORY_CC=0`、
  `MJ3D_BODY_SURFACE=0`）：无明显视觉差别 → 默认关；
- 关 IBL（`MJ3D_NO_IBL`）：牌局 ~29 fps 但主菜单壁画失去光照变黑 → 不默认；
- 关色调映射（`MJ3D_NO_TONEMAP`）：牌局 ~28–29 fps 但颜色发白 → 不默认；
- 四项目前默认：牌局 **~26 fps**、菜单 ~33 fps，画面正常。
  代码里仍保留 `MJ3D_NO_IBL` / `MJ3D_NO_TONEMAP` / `MJ3D_NO_FXAA` 开关，
  方便以后按取舍再调。

## FXAA 重新开启（2026-12-19 晚）

960×640 上采样后关 FXAA 肉眼可见牌边和桌沿锯齿，属于不可接受的画质劣化。
恢复 FXAA（`MJ3D_NO_FXAA` 不再默认设置）：牌局窗口帧率从 ~26 降到 **~24 fps**
（约 -2），但边缘明显平滑；分辨率保持 33% 不再降。`MJ3D_NO_FXAA` 开关仍保留，
以后需要换帧率时可用。

## 手机测试：nova Flip（2026-12-19）

- 设备：HUAWEI nova Flip（PSD-AL00），OpenHarmony 7.0.0.111，API 26，屏幕 2690×1136（内屏横屏）。
  GPU 为 **Mali-G610**（驱动 v1.r54p2），和平板的 Maleoon 910 不同。
- 适配：`module.json5` 的 `deviceTypes` 加 `"phone"`；EntryAbility 加 `"orientation": "landscape"`
  （游戏横屏）。同一签名/profile 可直接装到手机。
- 首次运行在 `wgpu-hal/src/vulkan/descriptor.rs:208` 直接 panic：
  `unreachable!()`（vkAllocateDescriptorSets 返回 `VK_ERROR_OUT_OF_POOL_MEMORY` /
  `VK_ERROR_FRAGMENTED_POOL`，Mali 驱动的已知问题）。已把上游 wgpu PR #10264
  （Recover from VK_ERROR_FRAGMENTED_POOL / VK_ERROR_OUT_OF_POOL_MEMORY，
  https://github.com/gfx-rs/wgpu/pull/10264）的补丁回移到 vendored wgpu-hal 30.0.2：
  Pool 增加 `fragmented` 标记，失败时 reset 空闲池或退休该池、换下一个池重试。
  补丁后手机正常进主菜单、开局、打牌、声音正常。
- 帧率（窗口帧率，33% surface = 896×378）：主菜单 ~36–40 fps、牌局 ~27–28 fps
  （平板 Maleoon 910 同配置：菜单 ~33、牌局 ~24）。手机像素更少但 GPU 更弱，
  持续性能还要再打几局观察温控。
- 截图：`screenshots/phone-menu.jpg`、`screenshots/phone-play.jpg`。
- 说明：mobile 的界面缩放沿用 0.75 下限，手机上菜单/牌局可用；合上翻盖的外屏
  小屏模式未测试。

## 牌桌/牌身简化着色（2026-12-19 晚）

按"减少逐像素 PBR 着色"的方向试验：
- `MJ3D_LITE_TABLE=1`：台呢、木框/桌沿材质改 unlit（去掉台呢法线贴图和木料清漆）；
- `MJ3D_LITE_TILE_BODY=1`：牌身（象牙/墨绿/牌背）材质改 unlit，**牌面仍保持 PBR + 贴图**；
- 单独关牌身（台呢木框仍 PBR）：22–25 fps，无收益；只关台呢木框：25–27 fps。
  两者一起开：牌局稳定 **~28 fps**（基线 ~24），画面台呢/木框偏平，牌面清晰度不变。
- 后续按用户要求收敛：**台呢/木框可以用 unlit（`MJ3D_LITE_TABLE=1` 保留），
  牌身必须保留 PBR**（撤销 `MJ3D_LITE_TILE_BODY`）；牌局约 25–27 fps，牌身/牌面
  保持原来的材质质感。

## 合批第一步：牌身合并网格（2026-12-19 晚）

- 每张牌原来是 4 个子网格：象牙前半、深绿后半、牌背、牌面。新增 `MJ3D_MERGE_TILES`
  （OHOS 默认开启）：
  - 象牙前半 + 深绿后半合并成一个网格（硬边界不变），用一个极小 8×8
    颜色/粗糙度图集（左半象牙、右半墨绿）驱动一个 PBR 材质，保持象牙/墨绿
    分界与粗糙度差异，去掉的只有 0.12 的绿面清漆和 0.05 自发光（本机本来
    清漆已关）；
  - 牌背仍独立（保留贴图 + 法线 + MR）；牌面仍独立（保留 PBR + 篆刻贴图）；
  - 面朝下的牌不再生成那张朝桌子/朝别家的牌面子网格（不可见）；
  - 子网格数：面朝下 4→2、面朝上 4→3。
- 平板 960×640 窗口帧率：25–27 → **29–36 fps**（活跃时约 30），画面与之前
  基本无差别（象牙/墨绿分界保留、牌背/牌面细节都在）。
- 诊断对照：把每张牌硬砍到只剩 1 个子网格可到 32–49 fps，说明合批/减网格确实
  有效；下一步可继续合并牌背和牌面（图集）或静态牌墙。

## 合并到主线前的桌面隔离（2026-12-19）

OHOS 的取舍全部限制在 OHOS 路径，桌面默认行为不变：

- `LEAN_PBR` 着色器开关只在 `cfg(target_env = "ohos")` 的 StandardMaterial 特化里注入；
  桌面仍走 stock `apply_pbr_lighting`（阴影 / rect light / 环境探针都保留）。
- `MJ3D_LITE_TABLE` / `MJ3D_MERGE_TILES` 等优化开关只由 OHOS 宿主
  （`ohos/rust/paidazi-ohos/src/engine.rs`）默认设置；桌面不设就走原材质/原网格路径。
- egui 引导/改名、AI 语音、窗口设置/图标、剪贴板、IME 等桌面功能保持原样；
  OHOS 侧用 `cfg(target_env = "ohos")` 跳过或禁用。
- wgpu-hal 的 Mali 空 binding layout workaround 仅 OHOS；描述符池恢复回移自上游
  wgpu PR #10264（通用修复，桌面同样受益）。
- winit-ohos 在非 OHOS 目标只是官方 winit 0.30 的外壳，桌面用回原版 winit。

本地合并前闸门（0.16.2 基线）已跑过：`cargo fmt --all -- --check`、
`python3 tools/env-audit.py --check`、`cargo check --workspace --all-targets`、
`cargo clippy --workspace --lib --bins --tests -- -D warnings`、`cargo test --workspace`
均通过；OHOS 构建通过且平板真机验证主菜单/牌局正常。

## AGC 游戏类应用与 GamePerformance（2026-12-26）

- AGC 项目「我在这里」（projectId `101653523863957466`）下已创建应用「牌搭子」：
  packageName `com.yinguobing.paidazi`，appId `6917625475117241892`，**parentType=2（游戏）**。
  用 `hmos-connect-api-cli-skill` 的内置 `connect-api-cli.js` + Service Account 查询/创建。
- `paidazi-ohos` 新增 `game_performance.rs`：运行时 `dlopen` `libgame_performance(.z).so`，
  调用 Game Service Kit 的 `HMS_GamePerformance_Init` / `UpdatePackageInfo` /
  `UpdateConfigInfo` / `UpdateSceneInfo`，上报 60fps、CPU/GPU/DDR=high、importance=4、
  key thread `paidazi-loop`；库不可用或返回错误只打日志，不阻塞游戏。
  host 默认开启，`MJ3D_NO_GAMEPERF=1` 可关。
- 实测（平板 960×640，gamePerformance init/report 成功）：
  A/B 短测 fps 27–29（启用）对 26–33（禁用），**没有可测的帧率提升**；保留为系统调度/温控上报。
- `AppScope/app.json5` 的 versionName 更新为 `0.16.2`。

## PresentMode 对照（2026-12-26）

- 临时加 `MJ3D_PRESENT_MODE` 做对照，测完已撤回（默认仍是 AutoVsync → Fifo）。
- OHOS Vulkan surface 的实际支持：Fifo 默认可用；Mailbox 可用（请求时无回退日志）；
  Immediate 不可用（`PresentMode Immediate requested but not available. Falling back to Fifo`）；
  driver 日志另有 `VulkanSwapchainLayer: NativeWindow Not Support Shared Mode`（共享呈现模式不支持，不影响运行）。
- 自动出牌同条件 A/B（45 秒采集窗口帧率）：
  - AutoVsync/Fifo：平均 28.5（27–32）
  - Mailbox：平均 28.7（26–31）
  差异在噪声内。PresentMode 不是当前瓶颈，保持默认 Fifo。

## XEngine 自适应 VRS 探测（2026-12-26）

- 设备 Syscap：`SystemCapability.Graphic.XEngine = true`（平板上用 `canIUse` 探测）。
- 在 wgpu-hal 的 Vulkan adapter 初始化处临时探测（已撤回）：
  - `VK_KHR_fragment_shading_rate = true`（68 个设备扩展）；
  - `HMS_XEG_EnumerateDeviceExtensionProperties` 返回 2 个 XEngine 扩展：
    `XEG_spatial_upscale v1`、`XEG_adaptive_vrs v1`。
- 官方 demo（`xengine-samplecode-vulkan-demo-cpp`，Sponza 场景，包名临时改为
  `com.yinguobing.paidazi` 复用调试签名）在平板实测（SP_daemon 12s）：
  - VRS 关：fps 平均 22.8（22–24），GPU 负载 86.6%，GPU 频率 742MHz；
  - VRS 开：fps 平均 26.2（25–27，+15%），GPU 负载 96.2%，GPU 频率 742MHz。
- 结论：设备和驱动支持 XEngine 自适应 VRS；但 wgpu 30.0.2 没有任何 VRS 支持，
  要接进游戏需改 wgpu-hal/core 与 bevy_render（着色率附件、pipeline、render graph、
  XEngine dispatch）。demo 是重 GPU 场景，我们台呢/木框/背景已 unlit，实际收益预计更小，
  是否投入需再评估。演示与探测代码均已撤回，平板恢复游戏构建。
