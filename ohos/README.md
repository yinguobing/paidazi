# 牌搭子 · HarmonyOS 移植（平板 / 手机）

Bevy 0.20 在 OpenHarmony / HarmonyOS 上的原生移植。`harmonyos-tablet` 分支，
**尚未合并进 main**；当前已完成正式游戏接入，平板和手机都可以进主菜单、开局和打牌。

- 目标设备：
  - 平板：MatePad Pro 13.2（PCE-W40，HarmonyOS 7.0 / API 26，Maleoon 910）
  - 手机：nova Flip（PSD-AL00，API 26，Mali-G610，横屏）
- 渲染：Vulkan；XComponent surface 按 33.33% 渲染（平板 960×640、手机 896×378）
  再缩放上采样到全屏；FXAA 开，牌面刻痕/法线/MR 保留。
- 性能现状、所有实验与结论见 **[PERFORMANCE.md](PERFORMANCE.md)**。
- 截图：[`screenshots/`](screenshots/)（菜单、牌局、手机）。

## 目录结构

- `third_party/winit-ohos/`：来自 HRA20K 的 winit 0.30.13 兼容 shim（XComponent
  surface + OHOS 输入事件）。非 OHOS 目标只是官方 winit 0.30 的 facade。
- `third_party/bevy_winit/`、`third_party/accesskit_winit/`：Bevy 0.20.1 的窗口后端，
  `winit` 指向本地 shim；源码与上游一致，仅改依赖。
- `third_party/wgpu-hal/`：wgpu-hal 30.0.2，加入 OHOS Vulkan 的 `VK_OHOS_surface`、
  Maleoon 空 binding layout workaround（仅 OHOS）和上游描述符池恢复补丁（PR #10264）。
- `third_party/bevy_pbr/`：`LEAN_PBR` 精简光照仅在 `target_env = "ohos"` 注入，
  规避 Maleoon 驱动对完整 `apply_pbr_lighting` 的 SIGABRT；桌面走原生光照。
- `third_party/bevy_render/`：OHOS 强制 `GpuPreprocessingMode::None`（CPU 预处理）。
- `third_party/bevy_audio/`：OHOS 用 OHAudio renderer（`src/ohos_audio.rs`），
  桌面仍走 rodio。
- `third_party/bevy_macro_utils/`：derive 宏也扫描 `[target.*.dependencies]`。
- `ohos/rust/paidazi-ohos/`：NAPI + XComponent cdylib（`libpaidazi_ohos.so`），
  启动 Bevy 线程、注入 OHOS 默认环境变量、GamePerformance 上报等。
- `ohos/entry/`：ArkTS 壳（XComponent、资产 rawfile 解压、全屏恒亮、日志镜像）。
- `ohos/deploy-run.sh`：打包 → 签名 → 安装 → 启动 → 抓 hilog。
- `ohos/PERFORMANCE.md`：性能测试记录与结论。

## 构建与部署

```sh
export PATH="$HOME/.cargo/bin:$PATH"
cd ohos/rust && ./build-ohos.sh build -p paidazi-ohos --release
cd ../ && ./deploy-run.sh /tmp/hilog.txt
```

- `build-ohos.sh` 使用 OHOS NDK clang 作为 linker / CC / CXX，目标
  `aarch64-unknown-linux-ohos`。
- 首次签名：
  `DEVECO_CLI_CLT_PATH=~/harmonyos/command-line-tools devecocli signature generate --product default`
  （生成 gitignored 的 `ohos/build-profile.json5`）。
- `deploy-run.sh` 复制 .so → `hvigorw assembleHap` → `hdc install -r` →
  force-stop / 唤醒 / 启动 → 抓 hilog 中 `PaidaziNative|PaidaziArk`。
- 设备锁屏时 `aa start` 报 `Error Code:10106102`；开发者模式不能自动解锁。
- 日志：宿主写 `files/paidazi.log`（`filesDir = /data/storage/el2/base/haps/entry/files`），
  ArkTS 每 300ms 读增量并用 `hilog.error`（tag `PaidaziNative`）镜像。
  本机 hilog 的应用域 INFO 不显示，所以走 error 级镜像。
- 需要符号剖析时：`CARGO_PROFILE_RELEASE_STRIP=false` 构建，并在
  `ohos/entry/build-profile.json5` 加 `buildOption.nativeLib.debugSymbol.strip = false`
  （更详细步骤见 PERFORMANCE.md；profile 完撤掉）。

## 当前功能

- 完整牌局：素材加载（221 件）→ 主菜单 → 开局 → 洗牌发牌 → 摸打/碰杠胡 →
  结算 → 自播下一局（`MJ3D_AUTOPLAY=1`）。
- 触屏/鼠标：XComponent 触摸事件经 winit shim 映射；`TOUCH_UP`/`TOUCH_CANCEL`
  补发 `Hover(false)` 清除悬停；键盘/鼠标事件同样走 shim。
- 音频：OHAudio 48kHz 双声道 f32 renderer（牌声/念牌/环境声正常）；失败时静音消费。
- 手机适配：`module.json5` 增加 `phone`，EntryAbility 横屏；
  Mali-G610 的 wgpu-hal 描述符池恢复补丁；同一签名可直接安装。
- 全屏恒亮：ArkTS `setWindowLayoutFullScreen(true)` + 隐藏系统栏 + keepScreenOn。
- GamePerformance（游戏场景感知）默认开启：通过 `dlopen("libgame_performance.z.so")`
  调用 C API，上报包/配置/场景（60fps、CPU/GPU/DDR=high、importance=4、
  key thread `paidazi-loop`）；库缺失或失败只写日志。`MJ3D_NO_GAMEPERF=1` 可关。
- AGC 游戏类应用已建好：项目「我在这里」`101653523863957466`，应用「牌搭子」
  `com.yinguobing.paidazi`，appId `6917625475117241892`，parentType=2（游戏）。
- 桌面隔离：OHOS 侧跳过 egui 引导/改名、AI 语音、系统剪贴板/IME；桌面保持原功能。
  合并前桌面闸门（fmt / env-audit / check --all-targets / clippy -D warnings /
  cargo test）在 0.16.2 基线上已跑过。

## OHOS 默认环境变量（宿主 `paidazi-ohos/src/engine.rs` 设置）

`MJ3D_NO_SSAO=1`、`MJ3D_NO_CONTACT=1`、`MJ3D_NO_PANO=1`、`MJ3D_NO_DOF=1`、
`MJ3D_IVORY_CC=0`、`MJ3D_BODY_SURFACE=0`、`MJ3D_LITE_TABLE=1`、`MJ3D_MERGE_TILES=1`。
不设 `MJ3D_NO_FXAA`（FXAA 开）、不设 `MJ3D_NO_IBL`、不设 `MJ3D_NO_TONEMAP`。
GamePerformance 默认开（`MJ3D_NO_GAMEPERF=1` 关）。

## 移植关键约定 / 踩坑

1. **OHOS 用 `target_env = "ohos"`**：`target_os` 仍是 `linux`，不能按 Android 判断。
2. **日志必须镜像**：hilog 应用域 INFO 不显示，宿主文件日志 + ArkTS 镜像才看得到。
3. **Maleoon PBR 编译崩溃**：完整 `apply_pbr_lighting` 会让驱动 shader 编译器线程
   SIGABRT；vendor `bevy_pbr` 加精简光照并在 `cfg(target_env="ohos")` 注入
   `LEAN_PBR`。桌面仍用原生 PBR。
4. **GLES 后端不可行**（wgpu 30 + Bevy 0.20 原生）：缺 `VERTEX_STORAGE`、
   mip compute 撞 Naga GLSL 限制；Vulkan 是正确路线。
5. **窗口/尺寸**：ArkTS 侧全屏后 surface 为 2880×1920；渲染用 XComponent
   `width/height=33.33%` + `scale=3`；Bevy 窗口逻辑尺寸 960×640。
6. **触摸坐标**：XComponent 缩放到 33% 后 ArkUI 把屏幕点击换算到 surface 像素；
   菜单「开局」中心约在屏幕 (1440, 1162)（UI scale 下限 0.75）。
7. **语音/引导**：OHOS 没有 egui 软键盘，跳过引导与改名；`voice_in` 用 stub；
   `talk` 强制 `Mode::Off`。桌面不受影响。
8. **精简 PBR 要补 exposure/emissive/ambient occlusion**，否则画面曝白或发灰。
9. **合并前桌面隔离**：`LEAN_PBR`、Maleoon workaround 仅 OHOS；桌面走原版路径；
   wgpu-hal 描述符池恢复补丁是通用修复。详见 PERFORMANCE.md 与桌面闸门说明。

## 已知限制 / 未做

- 平板牌局约 28–33fps（960×640，FXAA 开），未到 60fps；瓶颈见 PERFORMANCE.md。
- 首局发牌/收桌重建有约 0.25s 的帧卡顿（未做管线预热/发牌预热，暂缓）。
- XEngine 自适应 VRS 已确认设备支持、官方 demo 实测 +15%，但 wgpu 30.0.2 无 VRS
  支持，接入需改 wgpu-hal/core + bevy_render；决定暂不投入，见 PERFORMANCE.md。
- 合盖外屏小屏模式未测；`AppExit` 未回传 ArkUI；AI 说话/联网/改名引导未接。
- 手机（Mali-G610）不支持 XEngine，只能走引擎侧优化；性能数据见 PERFORMANCE.md。

## 文档与截图

- **[PERFORMANCE.md](PERFORMANCE.md)** —— 性能测试方法、完整实验记录、数据、结论。
- `screenshots/`：`main-menu.jpg`、`table-play.jpg`、`phone-menu.jpg`、
  `phone-play.jpg`、以及早期 PoC 图（`lit-cube.jpg`、`ui-text.jpg`、
  `main-menu-ibl.jpg`）。
- 上游仓库文档：`docs/PLAN.md`、`docs/RULES.md`、`docs/TALK.md` 等（不在此分支重复）。
