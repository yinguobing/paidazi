# 把一个 Bevy 桌面游戏搬进浏览器：原生 vs WASM 的 26 个坑

> 2026-12-05/06，我把一个 25 万行的 Rust + Bevy 0.20 麻将游戏（`majiang-3d`）
> 移植成 WebAssembly，塞进 B站 Toy 的容器里。原生版跑得好好的东西，在浏览器里
> 几乎每一样都要重新验证一遍。
>
> 这篇文章不按"功能"分类，按**踩坑的顺序和类别**写：哪些是 Bevy 的、哪些是
> Web 平台的、哪些是我自己给自己挖的。每一条都有当场的证据（数字、报错原文、
> 代码片段），因为这类问题光靠推理会错得离谱 —— 我错了至少五次。

---

## 0. 先摆结果

| 项 | 原生（Linux/Windows） | 浏览器（wasm + WebGL2） |
|---|---|---|
| 帧率 | 60（vsync） | 30+（**砍掉房间场景之后**，裁之前 14） |
| 包体 | 二进制 72.6 MB | zip **31.2 MB**（wasm 50.1 + 资源 18） |
| 显存 | 不心疼 | 纹理预算从 578 MB 砍到 112 MB |
| 音频 | 直接出声 | 要过一次"用户手势 + cpal 泵"的关 |
| 输入 | 鼠标 | 触摸 → 合成鼠标事件，坐标还要折算 dpr |

一个铺开的事实：**原生能跑不代表浏览器能跑，浏览器能跑不代表手机能跑，
手机能跑不代表不烫。** 这四个台阶我是一级一级摔下去的。

---

## 1. 时间：`Instant::now()` 在 wasm 上直接 panic

第一个坑，最干脆：

```
panicked at library/std/src/sys/time/unsupported.rs:13:
time not implemented on this platform
```

`std::time::Instant::now()` 和 `SystemTime::now()` 在 `wasm32-unknown-unknown`
上没有实现，直接 panic。游戏里有 7 处 `Instant::now()`、5 处 `SystemTime`，
分散在动画计时、音频时钟、缓存里。

**做法**：换成 `web-time` crate —— 在 wasm 上走 `performance.now()`，在其它目标
原样转发 `std`。接口完全兼容，改 `use` 就行。

```toml
# 工作区
web-time = "1"
```

```rust
// 以前
use std::time::Instant;
// 现在（所有目标都这么写，wasm 上自动走 performance.now）
use web_time::Instant;
```

> 教训：`no_std` 的直觉在这里不适用 —— wasm32-unknown-unknown **有 std**，
> 只是不少 syscall 是 `unsupported` 的桩。它们不报编译错，运行时才炸。

---

## 2. WebGL2 的能力边界：三个特效各自把应用整死

### 2.1 深度纹理不能 `textureLoad`（SSAO / ContactShadows）

桌面开着 SSAO 和接触阴影，进浏览器直接黑屏，控制台是一串 wgpu Validation Error，
最后一句是：

```
WGSL textureLoad from depth textures is not supported in GLSL
（pbr_opaque_mesh_pipeline 编译失败）
```

WebGL2 的 GLSL 里不能对深度纹理做 `textureLoad`。Bevy 的 PBR 管线里，
`ScreenSpaceAmbientOcclusion` 和 `ContactShadows` 组件会让这段代码进管线 ——
**只要相机上挂着它们，整个 PBR 管线编译不过，应用退出**。

```rust
// 桌面照旧，web 上这两个组件根本不挂
#[cfg(not(target_arch = "wasm32"))]
if std::env::var("MJ3D_NO_SSAO").is_err() {
    camera_entity.insert(ScreenSpaceAmbientOcclusion { ..default() });
}
```

同类问题还有：`bevy_post_process` 插件（景深/运动模糊）也用深度纹理 —
web 上直接 `disable::<PostProcessPlugin>()`。

### 2.2 阴影贴图的视图维度对不上

关掉 SSAO 之后还有一条：

```
wgpu-hal heuristics assumed ... D2Array rather than D2
```

阴影贴图在 WebGL2 上要走 `D2Array`，而 Bevy 按 `D2` 建视图。结论很直接：
**web 上关阴影**。

```rust
pub(crate) const SHADOWS: bool = !cfg!(target_arch = "wasm32");
// 灯光 spawn 的地方统一读这个常量
shadow_maps_enabled: SHADOWS,
```

### 2.3 方向光只能一盏

控制台原话：

```
The amount of directional lights of 3 is exceeding the supported limit of 1
The number of cascades configured for a directional light exceeds the supported limit of 1
```

于是月光、补光在浏览器里**完全没参与着色**，却照样每帧上传参数。既然够不着，
就别生成：

```rust
#[cfg(not(target_arch = "wasm32"))]
commands.spawn((DirectionalLight { ..default() }, ... /* 月光 */));
```

> 看到"超出上限"这类警告时，先确认**多出来的那几盏到底有没有用**。
> 如果 GPU 根本不采信，那就不是"降级"，而是白付带宽。

---

## 3. 输入：两个看起来无关的现象，同一个原因

### 3.1 Bevy 在 web 上会自己 new 一个 canvas

这是整场最贵的一课。现象：

- PC 浏览器里，牌桌画出来了，但**点什么都没反应**；
- 手机上更玄：能进到加载界面，然后没有然后了。

Bevy 的 `Window::canvas` 默认是 `None`，winit 就自己
`document.createElement("canvas")` 再 append 到 body（默认 300×150，没人给它写 CSS）。
而页面里那个 `<canvas id="bevy" style="position:fixed; inset:0">` 是**另一个**元素、
一块空画布 —— 它盖在最上面，把所有 pointer/touch 事件全吃了。

修法两行：

```rust
// WindowPlugin 的 Window 里
#[cfg(target_arch = "wasm32")]
canvas: Some("#bevy".into()),        // 点名用页面里那个
#[cfg(target_arch = "wasm32")]
fit_canvas_to_parent: true,          // 画布铺满父元素，窗口尺寸跟着 CSS 盒子走
```

`fit_canvas_to_parent` 不能省：不设的话 winit 建窗口时按 1280×720 给 canvas
写了一行 inline `width/height`，跟 viewport 对不上，指针坐标（`offsetX/Y`，
相对 canvas）和相机视口就不是同一套。

### 3.2 指针坐标是 CSS 像素，Bevy 的逻辑尺寸不是

`dpr ≠ 1` 时，winit 报上来的物理尺寸可能就是 canvas 的 CSS 尺寸，Bevy 再除以 dpr：
一块 780 宽的横屏，在 Bevy 眼里只有 284。而触摸事件给的坐标是 CSS 像素。

表现：手机上点牌永远点到别处（或哪都点不到）。修法是按比例折算一次：

```rust
let (css_w, css_h) = web_canvas_css_size();   // 读 DOM 的 clientWidth/Height
let kx = window.width() / css_w;
let ky = window.height() / css_h;
window.set_cursor_position(Some(Vec2::new(p.x * kx, p.y * ky)));
```

这个式子对两种 winit 行为都对：CSS 尺寸直接上报时 k=1，上报 CSS×dpr 时 k=1/dpr。

### 3.3 触摸翻译跑错了时机 → 机关板点不动

把手摸事件翻译成"光标 + 左键"的那段，一开始挂在 `Update` 的队伍里。问题：
`mechanism::plate_interaction`、`ui::handle_clicks` 这些消费者也在 `Update`，
顺序是掷骰子 —— 跑在后面的系统永远看不到那一帧的 `just_pressed`。

表现（用户原话）：**"桌心的机关板点击无响应，无法碰牌"** —— 手牌能点、机关点不动，
因为两者对时序的容忍度不一样。

修法：翻译挪到 `PreUpdate`，排在 Bevy 自己的输入系统之后。

```rust
app.add_systems(
    PreUpdate,
    input::touch_as_pointer.after(bevy::input::InputSystems),
);
```

### 3.4 `set_cursor_position` 每帧都打一条 ERROR

`ButtonInput` 可以合成，光标位置也能写，但 winit web 不支持"设置系统光标"：

```
ERROR bevy_winit: could not set cursor position: the requested operation is not supported by Winit
```

每写一次打一条。手指按住不动的时候，一次触摸翻译 = 一帧一条，14 fps 就是
14 条/秒 —— 控制台刷屏、主线程被拖住，**音频听起来一卡一卡**。

修法两条：位置没变（<0.5px）就别写；DOM 尺寸一秒最多查两次（`getElementById` +
`clientWidth` 在手机上不便宜）。

```rust
if last_pos.is_none_or(|last| last.distance_squared(target) > 0.25) {
    *last_pos = Some(target);
    window.set_cursor_position(Some(target));
}
```

---

## 4. 贴图：web 上你是拿不到"逐图采样器"的

### 4.1 ClampToEdge 把台呢拉成条纹

台呢的 UV 铺了 4×4。原生那边加载时自己指定 sampler（Repeat + 线性 + 各向异性 16）：

```rust
// 原生：从字节解码，sampler 在加载那一刻定死
let sampler = if repeat { repeat_linear() } else { ImageSampler::linear() };
Image::from_buffer(&bytes, ImageType::Extension("jpg"), ..., sampler, ...)
```

web 上没有 `std::fs`，只能 `asset_server.load(path)` —— 而 Bevy 的 ImageLoader
**不接受逐图 sampler**，于是所有图都是默认的 ClampToEdge。

后果：UV 超过 [0,1] 的部分全被"边缘那一行像素"填满。斜着看过去的台呢，
整片就是一条条横纹（用户原话：**"左侧和上侧有明显的条纹，像是被拉升"**）。

修法是"加载完再补写"：

```rust
// 加载时登记这张图想要什么
web_note_texture_settings(rel, srgb, repeat)?;

// 等图真的加载出来之后补写
fn web_texture_settings(server: Res<AssetServer>, mut images: ResMut<Assets<Image>>) {
    let Some(mut image) = images.get_mut(&handle) else { return }; // 下一帧再来
    image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: ImageAddressMode::Repeat,
        // **一定要显式给**：linear() 里 anisotropy_clamp 是 1
        anisotropy_clamp: 16,
        ..ImageSamplerDescriptor::linear()
    });
    if !srgb { image.texture_descriptor.format = TextureFormat::Rgba8Unorm; }
}
```

### 4.2 法线贴图被当成 sRGB

同一个原因：`srgb` 参数在 web 分支被丢掉，法线贴图按 sRGB 采样 → 光照发亮发灰。
上面那段代码里顺手把格式改成 `Rgba8Unorm` 就修好了。

### 4.3 我自己挖的坑：登记表和读取表是两个静态变量

第一版"补写 sampler"写得很像，但**没效果** —— 因为我在两个函数里各写了一个
`static TABLE: OnceLock<Mutex<...>>`。同名，但它们是**两个不同的静态变量**：
写入的那个没人读，读取的那个永远空。

```rust
// 错：函数内 static，两个函数就是两份
fn web_note(...) { static TABLE: OnceLock<...>; ... }
fn web_texture_settings(...) { static TABLE: OnceLock<...>; ... }  // 另一个！

// 对：提到模块级
static WEB_TEXTURE_SETTINGS: OnceLock<Mutex<Vec<...>>> = OnceLock::new();
```

这一条我浪费了整整一轮 20 分钟的构建 + 一次真机测试。**Rust 不会警告你
"这个静态变量只有写没有读"**，因为它确实"被用"了。

### 4.4 顺带：各向异性 16 不是"打开就完事"

```rust
// linear() 里 anisotropy_clamp 默认为 1
..ImageSamplerDescriptor::linear()   // ← 这里悄悄把各向异性关了
```

只写 `..linear()` 再设 address_mode，等于把斜看表面的过滤关掉，台呢会糊成条纹。
必须显式写 `anisotropy_clamp`。

---

## 5. 内存：桌面 578 MB 显存，手机直接崩

移植时最反直觉的一条。桌面上 257 张贴图、解码后 **578 MB** 毫无压力（24 GB 显存）。
手机上这个数直接把 WebGL 上下文打爆 —— 表现是**加载到一半白屏**，`localStorage`
里只剩一个 `boot`。

出包时按"屏幕上真的看得见的尺寸"重存：

```python
# tools/web-textures.py
RULES = [
    ("faces/", 192),      # 牌面 512×768 → 长边 192（手牌在 720p 下才 60px 宽）
    ("textures/", 512),   # 台呢/木纹都是平铺的
    ("labels/", 1024),    # 上面是字，留着
]
KEEP_FULL = ("felt_", "table_", "wood_", "carpet_")  # 牌桌自己那张脸保 1024
```

**578 MB → 112 MB**，包体 34 MB → 18 MB。白屏消失。

> 教训：`Image` 的显存账单跟"磁盘上的 PNG 大小"没有关系，只跟
> `宽 × 高 × 4 × (1 + mipmap)` 有关。一张 0.9 MB 的 4096×2048 全景图，
> 解码后是 32 MB。

---

## 6. 音频：cpal 的泵会被"挂起的上下文"焊死

现象：能玩、有画面、`AudioContext` 状态是 `running`、音频实体也都在，
但**一点声音都没有**，连牌摔在桌上也没有。

根因在 cpal 0.17 的 webaudio 后端（`src/host/webaudio/mod.rs`）：

1. `Stream::play()` 先 `ctx.resume()`，再用两个 `setTimeout` 把回调排上；
2. 之后每个缓冲都靠**上一个缓冲的 `ended` 事件**接力。

页面还没收到用户手势时，浏览器把 `AudioContext` 建出来就是 `suspended`：
什么都不会播，也就不会有 `ended` —— **泵在两块之后永久停住**。之后再 `resume()`
只是把状态改成 `running`，泵不会重启，而 Bevy 的 `AudioOutput` 只建一次、不重试。

修法是把 wasm 的 `import` 推迟到第一次用户手势之后：

```js
document.getElementById('start').addEventListener('click', async () => {
  unlockNow();                       // 同一任务里同步建一个 context、resume、播一帧静音
  const { default: init } = await import('./paidazi.js');
  init();
}, { once: true });
```

（"页面先起 wasm、点完再 defer `init()`"不行：winit 报 `RefCell already borrowed`。
推迟的必须是模块导入本身。）

### 6.1 iOS：静音开关会吃掉全部 Web Audio

iPhone 上一切正常、`AudioContext` 是 `running`、页面里插的分析节点读到的电平
也有数（0.039），就是没声音 —— 因为**侧边静音开关拨到了静音**。
iOS 给网页的音频类别跟随铃声开关，网页读不到这个状态，也没法绕。

### 6.2 音频卡顿 = 帧率低

cpal 的缓冲是 2048 帧（约 43 ms）。手机上一帧 55 ms（18 fps）时，音频泵必然被
主线程打断，听起来就是"一卡一卡"。**治卡顿就是治帧率**，不是音频单独的问题。

---

## 7. 性能：我一度往错误的方向砍了两刀

### 7.1 第一刀：砍 draw call（207 → 145，几乎没用）

页面上数了一次 Play 帧的 draw call：**207** 次、626 个 mesh。两个"白给"的开销：

- 每张牌面一张贴图 = 一个材质 = 一次 draw，而牌墙上、别人手里的牌面**朝里看不到**。
  改成"面朝下的牌挂牌背材质"（几何不变、不露空腔），整批并进 instanced draw；
- WebGL2 只吃 1 盏方向光，另外两盏白白上传。

draw call 掉到 145，**帧率几乎没动**（18 → 20，噪声级别）。

### 7.2 第二刀：砍整屏背景（这才是热源）

真正的诊断是把三个数同时打到屏幕上：

| 指标 | 数值 | 含义 |
|---|---|---|
| `wasm`（rAF 回调耗时） | 3–6 ms | 一帧的主线程工作（含渲染提交） |
| `gpu`（`gl.finish()` 计时） | 0.0 ms | 显卡画完就不管了 |
| `rAF` 频率 | 20 /s | 浏览器每 55 ms 才叫我们一次 |
| 症状 | 越玩越卡、镜头附近发烫 | SoC 热降频 |

结论：**代码不慢，是机器被烤了**。烤它的是整屏背景（房间、壁画、地面、全景球）
过几遍带贴图的 PBR —— 填充率，不是 draw call。

最后按"干净牌桌"裁掉房间（只留牌桌和牌），帧率回到稳定 30+。

### 7.3 检查清单：先量，再改

1. **一帧的主线程时间**：给 `requestAnimationFrame` 的回调计时（Bevy 的 web 主循环
   就跑在一次 rAF 回调里）；
2. **GPU 时间**：帧末 `gl.finish()`，它接近帧间隔 = 真慢；接近 0 = 在别处等；
3. **rAF 频率**：如果它 ~20/s 而你的工作量只有 6 ms，那就是浏览器/系统在节流，
   继续优化代码没有意义；
4. **被节流的常见原因**：热降频、低电量模式、iOS 静音开关（音频）、
   WebView 的合成节流。

> 我一度试着"用 CSS 把画布缩小、再 transform 放大"来降分辨率。失败得很彻底：
> winit 的 ResizeObserver 把"物理尺寸"报成没乘 dpr 的 CSS 尺寸，Bevy 窗口直接变成
> 191×88、光标全废。**不要跟 winit 抢 canvas 的尺寸。**

---

## 8. UI：两处"按桌面写死"的东西

### 8.1 UiScale 的地板把面板撑出画面

界面临界按 1920 宽设计，缩放公式 `clamp(0.75, 2.0)`。桌面上窗口不会比 1440 窄，
0.75 是保险。但手机的逻辑宽度只有 667：`667/1920 = 0.35` 被托到 0.75 →
结算面板按 1.4 倍画出来（用户原话：**"结算图尺寸特别大，超出窗口范围"**）。

```rust
let floor = if cfg!(target_arch = "wasm32") { 0.35 } else { 0.75 };
let want = (window.resolution.width() / UI_BASE_W).clamp(floor, 2.0);
```

### 8.2 安全区：`canvas { width: auto }` 会自己喂自己

B站 App 里是全屏展示，顶部胶囊和底部互动条会压住页面边缘，要按 SDK 给的
`safeArea` 让开。我第一版写成：

```css
#bevy {
  inset: var(--safe-top) var(--safe-right) var(--safe-bottom) var(--safe-left);
  width: auto !important;
  height: auto !important;
}
```

**canvas 是替换元素，`width: auto` 取的是它的固有尺寸**（`canvas.width/height`，
也就是 backing store）。于是每帧滚一圈：

```
CSS 尺寸 → winit 的 ResizeObserver 把 backing 设成 CSS×dpr
        → auto 又把 backing 当 CSS 尺寸 → 更大的 backing → …
```

本地模拟 App 的安全区，画布几秒内从 780×360 涨到 **3520×1980**，游戏黑屏。
（用户报的是"点开始后一直黑屏"。）

正确写法是显式算式，不让 `auto` 参与：

```css
#bevy {
  top: var(--safe-top, 0px) !important;
  left: var(--safe-left, 0px) !important;
  width: calc(100vw - var(--safe-left, 0px) - var(--safe-right, 0px)) !important;
  height: calc(100vh - var(--safe-top, 0px) - var(--safe-bottom, 0px)) !important;
}
```

---

## 9. 平台容器：B站 Toy 的几个规矩

跟 Bevy 无关，但同样会让线上出事：

| 规矩 | 后果 |
|---|---|
| 入口 `index.html` 解压后 ≤ 1 MB | 我们的页面 6 KB，没压力 |
| 包内只放行固定后缀 | `.otf` / `.bin` / `.txt` 会被**静默丢弃**。授权文件改名 `.md`，IBL 用 `include_bytes!` 编进 wasm |
| 上传前有两道预检 | 超限本地就拒，不会传完才失败 |
| **预览上传不生成作品记录** | 所以预览链接每次都变；正式建作品才有 id，之后更新走 `toy update <id>` |
| 排行榜限流是**整个 Toy 共享**的额度 | 超出报 `307044`，不能轮询、不能每帧提交 |
| `toy.share` 仅 App 内可用（`env: { app: true, web: false }`） | 浏览器里调用 reject |
| **`toy.isSupport('share')` 在 web 上也返回 true** | 能力探测不能当环境探测用；我用 `getContainerState()` 的成败来判断 |
| 新版详情页强制安全区 | 12/14 起顶部胶囊会压住页面，必须按 `safeArea` 留白 |

---

## 10. 方法论：把"看不见的运行时"变成可观测的

浏览器和手机 WebView 里**没有终端**，用户也不是开发者。整个移植过程里，
最有用的代码不是任何一行修复，而是那行把状态打到屏幕上的字：

```
st=Play fps=30 win=667x375 sf=2 css=667x375 gate=1 stage=Idle h0=13
vb=4 sk=6 cpu=3.0ms  draw/帧 145  wasm 5.8ms  gpu 0.0ms  raf 20/s
```

以及 `localStorage` 里的一串进度标记：

```
boot → load 13/52 → st=Boot → st=Play → PANIC <第一句话>
```

它解决的是同一个问题：**这个进程崩掉之后，我没有地方可以问它"你走到哪了"。**
手机上白屏就是白屏，重开页面第一行写着 `上次: boot load 13/52`，
一眼就知道是加载到四分之一崩的。

### 10.1 但探针本身会污染测量

这一条我吃了两次亏：

- 为了量 GPU 时间，我每帧调 `gl.finish()` —— 强制同步，公认的性能杀手。用户是
  **带着这个探针**在玩，然后告诉我"声音一卡一卡"；
- 为了量音频电平，我给每个连到 destination 的节点插一个分析器。cpal 每 10 ms
  新建一个音频源，20 秒就是 400 多个分析器 —— 内存涨、主线程每 700 ms 挨个读采样。
  用户看到的"十几秒后白屏"，**是我自己的诊断代码造成的**。

后来把所有重探针收到 `?probe=1` 后面，默认关闭。

### 10.2 顺序：先分清"谁在慢"

```
一帧 55 ms
├─ wasm 5.8 ms   → 逻辑与渲染提交都不忙，不是 CPU
├─ gpu  0.0 ms   → 显卡画完就不管了，不是 GPU
└─ rAF  20 /s    → 浏览器 55 ms 才叫一次 → 它在节流（热降频/系统限制）
```

这三行一摆，"继续砍 draw call" 这种方向就自动出局了。
**没有这三个数，我大概会把 draw call 从 145 砍到 80，然后帧率一动不动。**

---

## 11. 一份移植检查清单

给未来的自己（也给要踩同样坑的人）：

**运行时**
- [ ] `Instant` / `SystemTime` → `web-time`
- [ ] 所有 `std::env::var` 的地方在 web 上要有等价物（URL query / 默认值）
- [ ] `std::thread::sleep` 在 wasm 上是 panic，帧率限制要另想办法

**渲染**
- [ ] 深度纹理相关特效（SSAO / 接触阴影 / 景深 / 运动模糊）在 web 上关掉
- [ ] 阴影贴图、IBL 的视图维度对不上 → 关
- [ ] 方向光数量确认在 WebGL2 上限内，多余的别生成
- [ ] `Msaa::Off`、FXAA 可留
- [ ] 检查 `GPU preprocessing is not supported` 之类的回退提示

**输入**
- [ ] `Window::canvas = Some("#canvas-id")` + `fit_canvas_to_parent`
- [ ] 触摸 → 指针翻译放到 `PreUpdate`，排在 `InputSystems` 之后
- [ ] 指针坐标按 `window 逻辑尺寸 / canvas CSS 尺寸` 折算
- [ ] `set_cursor_position` 去重（位置没变就别写），否则每帧一条 ERROR

**资源**
- [ ] 贴图按屏幕可见尺寸重新编码：**显存 = 宽×高×4×1.33**
- [ ] web 上加载完补写 `Image::sampler`（Repeat / 各向异性 / sRGB）
- [ ] 平台白名单之外的文件（字体、`.bin`、`.txt`）要么改名、要么编进 wasm

**音频**
- [ ] wasm 的 `import` 推迟到用户手势之后（cpal 的泵只在 play 那一刻能起来）
- [ ] iOS 静音开关会让 Web Audio 完全静音，文档里写清楚
- [ ] 音频卡顿先看帧率

**UI / 平台**
- [ ] `UiScale` 的地板要按手机宽度重算
- [ ] 安全区用显式 `calc()`，**不要** `width: auto`
- [ ] 平台 SDK 的"能力探测"不能当"环境探测"

---

## 12. 最后：三类坑的比例

回头看这一天的 26 个坑，大致是：

- **Bevy / wgpu 的坑（约 8 个）**：canvas 归属、深度纹理、阴影维度、采样器拿不到、
  方向光上限、`RefCell already borrowed`。它们大多有清晰的报错，**读日志就能定位**。
- **Web 平台 / 设备行为的坑（约 10 个）**：dpr 与逻辑尺寸、rAF 节流、热降频、
  iOS 静音开关、音频自动播放、填充率。它们**没有报错**，只有现象，必须自己造仪表。
- **我自己的坑（约 8 个）**：静态变量写重、探针污染测量、`width: auto` 的自我放大、
  每帧写材质、把 `isSupport` 当环境判断。它们最贵 —— 因为它们伪装成"平台问题"，
  会把你带进错误的方向，而且**没有任何工具会提醒你**。

所以我给这个项目留了一句话，也送给看这篇文章的人：

> **先让它说话，再让它跑快。**
> 浏览器里没有终端，那就把终端画在屏幕上。
