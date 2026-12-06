# 上 B站 Toy 可行吗：一次试水的记录（2026-12-04）

**结论：技术上成立，产品上还有两个决定要做。**

目标不是"能不能编成网页"，而是"牌搭子这种东西放进 B站 Toy 的容器里，还像不像牌搭子"。
所以这次只做最小验证：一个 188 张牌、带阴影、带贴图的牌桌，跑真机、跑真容器。

## 1. 数字

| 项 | 结果 |
|---|---|
| 场景 | 桌面 + 188 张牌（每张独立 mesh）+ 带阴影主光 + MSAA 4 + 真实台呢/牌面贴图 |
| 桌面 3090（headless Chrome，ANGLE/Vulkan） | 60 fps（上限锁） |
| **华为 nova flip（麒麟）真机，1280×720 物理** | **45 fps** |
| 同上，在 **Toy 预览容器**里 | **45 fps**（一致） |
| wasm 体积 | cargo release 61 MB → wasm-bindgen 73 MB → `wasm-opt -Oz` **24 MB**（gzip 7.7 MB） |
| 平台包体 | 25 MB，`toy_doctor.py` **0 warning**，上传成功 |
| 首帧 | wasm init 约 0.4–0.6 s（本地）；首 0.5 s 有着色器编译毛刺 |

**最关键的一条**：瓶颈是**像素数（devicePixelRatio）**，不是特效。
同一台麒麟机上，`720p×DPR2`（即 2560×1440）+ MSAA + 阴影只有 10 fps；
把渲染分辨率钉在 1280×720 后，MSAA + 阴影 + 贴图全开是 45 fps。

## 2. 踩到的四个坑（只有真跑才会撞到）

1. **`std::time::Instant::now()` 在 wasm 上直接 panic**：`time not implemented on this platform`。
   牌搭子里有 7 处 `Instant::now()` + 5 处 `SystemTime`，必须换成 Bevy 的 `Time` 或 `web_time`。
2. **特性名是 `webgl2`，不是 `webgl`**（写错直接编译失败）。
3. **不开 `tonemapping_luts` 材质会渲染成洋红**；开了它还必须同时开 `zstd_rust`，否则 `bevy_image` 编译报错。
4. **图像格式是特性开关**：不开 `png` / `jpeg`，贴图全部加载失败（`invalid image extension`），画面变黑。

## 3. 平台侧的验证（已跑通）

- 官方 `toy` CLI v0.8.1 已装，`toy login` 走 OAuth；
- 发布是两段式：不带 `--yes` 只上传并给 `preview_url`，带 `--yes` 才提交审核；
- 预览：<https://www.bilibili.com/toy/preview/author_bjQRNXTi/index.html>
  （slug `paidazi-spike`、`link-only`、未提交审核）；
- 真容器里画面正常、帧率与本地一致 → **子路径资源、`.wasm` MIME、canvas 创建都没问题**。

## 4. 还没验证的

- **音频**：468 个 ogg 的解码与 WebAudio（手机上有卡顿风险）
- **egui**：引导/设置/结算全在 egui 上，移动端触摸与 IME 是另一套
- **场景重建**：`sync_scene` 每次状态变化整桌重摆，单线程 wasm 上会被放大
- **殿与壁画**：四面墙 + 4 张 2K 壁画还没上
- **235 张 PNG 的显存**：目前只放了 1 张

## 5. 白名单与合规（改起来小，但必须改）

Toy 只放行固定后缀：

- 页面/代码/数据 `.html .css .js .json .wasm .data .md .csv .tsv`
- 图片 `.png .jpg .gif .svg .webp .ico`；字体 `.woff2 .woff .ttf .eot`；音视频 `.mp3 .wav .ogg .m4a .mp4 .webm`

我们包里有四个不在名单里、会被**静默丢弃**的文件：

| 文件 | 后果 | 处理 |
|---|---|---|
| `assets/fonts/I.MahjongCAN.otf` | 牌面字全没 | 转 ttf/woff2 |
| `assets/ibl/{diffuse,specular}.bin` | 环境光塌 | 改 `.js` 内嵌或运行时算 |
| `assets/icons/icon-128.rgba` | 只影响图标 | 转 png |
| `assets/fonts/LICENSE-*.txt` | 许可文本丢失 | 改 `.md` |

另有三条规则和现在的实现冲突：

1. **不允许玩家自建昵称** —— 引导第一步（填名字）得改成预置候选；
2. **不允许跳转站外链接** —— 0.16.1 刚加的 `yinguobing.cn/help/...` 必须删；
3. **AI 对话要玩家自备 Key** —— 浏览器里存 Key 等于公开，且是站外引导；Toy 版应当**整块砍掉**（牌力不依赖它：`majiang-ai` 是纯 Rust，编进 wasm 就在本地跑）。

## 6. 路线

| 切片 | 目标 |
|---|---|
| 2a | `Cargo.toml` 按目标拆特性；`std::fs` / 线程 / `Instant` 打 cfg 桩；`cargo check --target wasm32` 编过 |
| 2b | 真实牌桌上屏（136 张牌 + 殿 + 桌布），真机 container 里能发牌 |
| 2c | 触屏操作 + 画面比例（letterbox / 按屏比定相机） |
| 2d | 瘦身（字体子集、纹理 webp）到 20 MB 内；合规改造；`toy create --yes` 提交审核 |

产品侧还有一个决定没做：**一局麻将 10 分钟，Toy 的用户是"点开即玩"**。要么做快局（打到第一胡就结算 / 每日一局），要么接受留存低。这不是技术问题，但决定这个版本值不值得做。

## 6. 真机之后踩到的两个大坑（2026-12-05）

### 6.1 Bevy 在 web 上会自己 new 一个 canvas —— 页面里那个 `#bevy` 是废的

Bevy 的 `Window::canvas` 默认是 `None`，winit 就 `document.createElement("canvas")` 再
append 到 body（默认 300×150，谁也没给它写 CSS）。而我们页面里那个
`<canvas id="bevy" style="position:fixed; inset:0">` 是个**空画布**：`position: fixed`
让它排在正常流元素之上，于是把所有鼠标/手指事件都吃掉了。

表现：PC 上"点牌没反应"，手机上"点什么都没反应"、外加画面怪（真在渲染的是那张
300×150 的小画布）。排查时在页面上打一行状态就一眼看穿：

```
gate=0 stage=Dealing hov=None          ← 输入根本没进来
```

修法两行：

```rust
// WindowPlugin 的 Window 里
canvas: Some("#bevy".into()),   // 点名用页面里那个
fit_canvas_to_parent: true,     // 画布铺满父元素，窗口尺寸跟着 canvas 的 CSS 盒子走
```

`fit_canvas_to_parent` 是必须的：不设的话 winit 建窗口时按 1280×720 逻辑尺寸给 canvas
写了一行 inline `width/height`，跟 viewport 对不上，指针坐标（`offsetX/Y`，相对 canvas）
和相机视口就不是同一套。

### 6.2 没有控制台，只能让页面自己说话

手机上崩了只有一片白，用户也贴不了日志。所以 web 构建里常驻两条通道：

- `#dbg` 状态条：`?dbg=1` 或预览路径（`/toy/preview/...`）才建这个 DOM 元素，Rust 每
  250 ms 往里写一行 `状态/帧率/窗口尺寸/光标/门禁/阶段/手牌数/拾取命中数`；
- `localStorage['paidazi.progress']`：记 `boot`、每次 `st=...` 切换和 `PANIC ...`，
  下次打开页面第一行就是"上次跑到哪"——渲染进程直接崩掉时这是唯一线索。

### 6.3 平台侧的小账

- 预览草稿**不在 `toy mylist` 里**，`toy update` 又必须要数字 id —— 也就是说预览链接
  拿到之后基本回不去了，只能 `toy create` 再开一个草稿（当前预览：
  <https://www.bilibili.com/toy/preview/author_1iql7eiR/index.html>）。要正式提交就
  直接 `toy create dist.zip --yes`，别指望回头改。
- 白名单之外的东西会被**静默丢掉**：`assets/fonts/LICENSE-*.txt` 出包时改名为 `.md`
  一起带走（授权原文得在包里）；`ibl/*.bin` 已经 `include_bytes!` 进 wasm，不用再拷。

### 6.4 所有声音都没有：cpal 的泵被挂起的上下文焊死了

现象：游戏能玩，`vb=4`（念牌库建起来了）、`sk=6`（六条音频挂上了 sink）、
`ctx: running 采样率 44100`，但**一点声音都没有**，连牌摔在桌上也没有。

原因是 cpal 0.17 的 webaudio 后端（`src/host/webaudio/mod.rs`）：

- `Stream::play()` 先 `ctx.resume()`，再用两个 `setTimeout` 把回调排上；
- 之后每个 buffer 都靠**上一个 buffer 的 `ended` 事件**接力。

页面还没收到用户手势时，浏览器把 `AudioContext` 建成 `suspended`：什么都不会播，
于是也不会有 `ended` —— 泵在两块之后**永久停住**。之后再 `resume()` 只是把状态改成
`running`，泵不会自己重启，而 Bevy 的 `AudioOutput` 只建一次、不重试。

**修法：把 wasm 的 `import` 推到用户第一次点击之后。** 那时页面已经有 sticky
activation，cpal 新建的 `AudioContext` 一出生就是 `running`，泵能起来。
（顺带说明为什么"页面先起 wasm、点完再 defer `init()`"不行：winit 会报
`RefCell already borrowed`；推迟的必须是模块导入本身。）

页面上另外保留了这两手，作为兜底：包一层 `AudioContext` 构造函数把所有上下文收起来，
每次触碰 `resume()` + 播一帧静音，`?tone=1` 还能手动放一声 440 Hz 验证"页面能不能出声"。

工程上的教训：**这个坑本地验不出来**。headless Chrome 的音频输出进 PulseAudio 后
录出来是数字静音（连它自己播的振荡器都录不到），所以"本地听不到"不能当证据；
一条可信的证据是在 HUD 上把 `vb/ap/sk/gv` 和 `ctx` 状态报出来，让真机截图。

## 7. 现在的状态（2026-12-05 晚，真机跑通）

用户原话："白屏消失了，我玩了两局，和 PC 版本的体验有九成相似。"

| 项 | 数值 / 结论 |
|---|---|
| 包体 | zip **28.6 MB**（wasm 50.1 MB + 资源 15 MB），白名单全过 |
| 手机帧率 | **iPhone SE / 麒麟：稳定 30+ fps**（裁成"干净牌桌"之后）。裁之前是"开局 40+ → 几分钟热降频到 14" |
| 显存 | 纹理预算 112 MB（原始 578 MB，`tools/web-textures.py` 出包时缩） |
| 声音 | iPad/iPhone 上**必须先关掉侧边静音开关**（iOS 的 Web Audio 跟随铃声开关，`AudioContext` 照样 running、电平照样有数，就是没声） |
| 声音卡顿 | cpal 的 web 播放靠主线程 JS 定时器 + 每块 `ended` 接力，缓冲 2048 帧（43 ms）；一帧 55 ms（18 fps）就必然打断。**声音卡 = 帧率低**，不是音频单独的问题 |

下一步（按收益排序）：

1. **帧率**：现在 255 个独立 mesh 各自一次 draw call。要做实例化（同材质的牌合成一批）
   或砍灯光（WebGL 上方向光本来只吃 1 盏，另外两盏还在着shader里算）。
2. **清晰度**：现在渲染的是 CSS 尺寸（780×360）再放大到整屏，偏软。帧率上来之后
   再谈提高分辨率（试过用 CSS transform 缩画布，跟 winit 抢尺寸，行不通）。
3. **提交审核**：`toy create dist.zip --yes`。之后所有更新都要数字 id（预览上传不生成
   作品记录，所以预览链接每次都变 —— 见 §6.3）。
### 7.1 手机为什么热：不是 draw call，是填充率

这一轮量到最后才想明白，记下来免得再走一遍：

| 指标 | 数值 | 说明 |
|---|---|---|
| `wasm`（一帧主线程） | 5.8 ms | 逻辑 + 渲染提交，一点都不重 |
| `gpu`（`gl.finish()` 计时） | 0.0 ms | 显卡画完就不管了 |
| `rAF` 频率 | 20 /s（间隔 55ms） | 浏览器每 55ms 才叫我们一次 |
| 症状 | 越玩越卡，镜头附近发烫 | iPhone SE 热降频 |

也就是说：**代码不慢，是机器被烤了**。而烤它的是"整屏背景要过几遍带贴图的 PBR"
（房间、壁画、地面、全景球），不是那 150 次 draw call —— 砍 draw call 那一刀
（207→145）几乎没让帧率动。

最后按"干净牌桌"裁掉房间（`tuning().lite`，wasm 默认开，`?full=1` 还原），
帧率稳定 30+。**顺带一条教训**：`gl.finish()`、draw call 计数、音频分析节点这些
探针本身就会拖慢机器，量出来的数不干净 —— 现在统一 `?probe=1` 才开。

## 8. 正式提交（2026-12-06）

| 项 | 值 |
|---|---|
| Toy id | **62797992164352** |
| 标题 / slug | 扣点子 / `koudianzi` |
| 分类 / 可见性 | GAME / public（审核中：`auditing`） |
| 包体 | zip 31.2 MB |
| 预览（审核前） | <https://www.bilibili.com/toy/preview/author_WSbxcVVr/index.html> |

**从这里开始，更新走 id，不再换链接**：

```bash
bash tools/build-web.sh --release
toy update 62797992164352 dist.zip            # 只传草稿、给预览
toy update 62797992164352 dist.zip --yes      # 提交审核
```

（之前每次 `toy create` 都是新作品：预览上传不生成作品记录、拿不到 id，所以链接
每次都变 —— 见 §6.3。）

### 上线文案（审过的口径）

- 标题「扣点子」，副标题「一副牌，四家。摸、打、碰、杠，先把手里这副牌做成。」
- **不出现**"麻将 / 山西 / 忻州 / 钱 / 账 / 赔 / 赌"，页面已全量扫过。
- 结算界面保持原样（点数合计），不改。

## 9. App 内黑屏：`canvas { width: auto }` 会自己喂自己

安全区适配时为了让开顶部胶囊和底部互动条，一度写成：

```css
#bevy { inset: var(--safe-top) var(--safe-right) var(--safe-bottom) var(--safe-left);
        width: auto !important; height: auto !important; }
```

**canvas 是替换元素，`width: auto` 取的是它的固有尺寸**（`canvas.width/height`，
也就是 backing store）。于是每帧滚一圈：

```
CSS 尺寸 → winit 的 ResizeObserver 把 backing 设成 CSS×dpr
        → auto 又把 backing 当 CSS 尺寸 → 更大的 backing → …
```

本地模拟 App 的安全区，几秒内画布从 780×360 涨到 **3520×1980**，游戏黑屏
（2026-12-06 用户报"点开始后一直黑屏"）。

正确写法是显式算式，不让 `auto` 参与：

```css
#bevy {
  top: var(--safe-top, 0px) !important;
  left: var(--safe-left, 0px) !important;
  width: calc(100vw - var(--safe-left, 0px) - var(--safe-right, 0px)) !important;
  height: calc(100vh - var(--safe-top, 0px) - var(--safe-bottom, 0px)) !important;
}
```

顺带一条：`AudioContext.resume()` 对 **closed** 的上下文会抛 `InvalidStateError`，
而这行挂在触摸事件上 —— 用户每点一下屏幕就弹一条。解锁循环里要跳过 closed。

本地验收：模拟安全区（top 88 / bottom 34）画布 780×238，画面完整落在安全区内；
普通浏览器 1280×720 不变。
