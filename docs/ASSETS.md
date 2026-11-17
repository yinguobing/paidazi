# 牌面素材

## 结论：用现成的，而且不用自己画

所有麻将游戏看起来一样，是因为**牌面本来就是一套流传下来的固定图案**：
万牌 = 汉字数字 + 朱红「萬」，筒牌 = 同心圆，条牌 = 竹节，字牌 = 东南西北中發白。
大家不是在互相抄，是在描同一套传统。

现成素材里够用且授权干净的：

| 素材 | 授权 | 说明 |
|---|---|---|
| **FluffyStuff/riichi-mahjong-tiles** | **CC0 公共领域** | SVG 矢量 + PNG 导出，34 张齐全，黑白两版。**本项目采用** |
| lietxia/mahjong_graphic | M+ 字体许可（可商用） | 中式风格，白板带边框，比立直版更贴北方牌 |
| amenoasa/mahjong_assets（Codeberg） | 公共领域 | 含 Blender 工程和 3D 牌模型，可参考厚度与材质 |

已下载到 `assets/faces/svg/`（34 个 SVG，共约 750 KB），来源与授权记在 `assets/NOTICE.md`。

## 命名与牌编号的对应

文件名沿用素材的命名，需要在自己的代码里做一次映射：

```
Man1..Man9  → 0..8     一万..九万
Pin1..Pin9  → 9..17    一筒..九筒
Sou1..Sou9  → 18..26   一条..九条
Ton  → 27   南→Nan 28   西→Shaa 29   北→Pei 30
Haku → 31（白）  Hatsu → 32（發）  Chun → 33（中）
```

注意素材里的顺序是「东南西北白发中」，我们引擎的顺序是 `27=东 … 33=白`…**以这张表为准**，
别按文件名排序。（实际映射写死在 `bake` 脚本里，可执行、不靠人记。）

## 烘焙管线

SVG 是矢量、透明背景，直接贴到 3D 牌的正面会缺底色。所以要烘一遍：

1. 每个 SVG 居中放在 `512 × 768` 的画布上，四周留 8% 边距
2. 底色 `#f6f1e3`（象牙白，和旧版一致），图案保持原色
3. 导出 PNG（带 alpha 也可以，但底色不留透明，避免 3D 里透出背板材质的接缝）
4. 34 张分别出图，或打成一张 8×5 的 atlas（`8192×4096` 以下即可）

烘焙用无头 Chrome 跑（不需要额外依赖）：

```bash
node tools/bake-faces.mjs        # 输出 assets/faces/png/<name>.png
```

## 3D 侧怎么用

- **不要**在 3D 里排版中文（字体渲染又慢又糊）
- 牌的几何体：26×36×20 mm 的圆角盒（`TILE_SCALE = 1.2` → 桌上实际 31.2×43.2×24 mm），
  只有正面贴牌面图，侧面象牙色，背面青绿
- 牌面贴图用 `uv_transform` 校正比例：网格 UV 只占 0.905×0.929，直接贴会把图案横向
  拉宽 8%（1 筒的圆变椭圆）；现在横向铺满、纵向按纹素密度裁 2.6%。**不要**改用缩窄
  牌面网格的办法 —— 牌面上会多出两条网格边界线
- 贴图尺寸 512×768 在 1080p、牌占屏幕约 1/10 时足够；近景手牌可以给 1024×1536 的版本（可选）

## 还没决定的一件事

手牌在玩家近处、屏幕占比大，**用 512 还是 1024** 要等 M5 场景出来看实际观感再定。
先用 512 走通流程，看不清再提分辨率 —— 图集张数不变，换尺寸不影响代码。

> **M5 结论**：512 够用。2560×1440 下自己的手牌（占屏幕高度约 1/10）笔画清楚，
> 见 `docs/m5-table.png`；34 张牌面的全览在 `docs/m5-faces.png`。暂不升 1024。

## 一个实际的坑：字牌顺序

素材按立直命名：`31-Haku`（白）、`32-Hatsu`（发）、`33-Chun`（中）。
引擎编码是 `27 东 28 南 29 西 30 北 31 中 32 发 33 白`。
**所以 31 和 33 两张要反着取**，否则中板会显示成白板、白板显示成红中。
映射写死在 `crates/majiang-app/src/scene.rs` 的 `FACE_FILES`，改之前先看那张图。

## 备选：I.Mahjong 广东牌面（已评估，暂不采用）

<https://github.com/SyaoranHinata/I.Mahjong> ——「一點麻雀」**字体**，不是图片素材：

- 四款：`I.MahjongCAN.otf`（广东）、HK / JP / TW；牌面就是 Unicode 麻将字符（U+1F000–1F02B）
- **单色轮廓**：OTF 里没有 COLR/CPAL/SVG 彩色表，所以字形没有颜色 —— 这就是"看起来没颜色"的原因
- 授权：M+ 字型授权（免费、可改、可商用、无担保），署名即可
- 上色只有两条路：① 保持墨线单色；② 按花色整张染色（万红/筒蓝/索绿）；**逐元素上色**（万字红、数字黑）
  需要给 34 张牌手做遮罩，工作量不划算

结论：**先不动**。现在的牌面是 FluffyStuff（CC0）彩色版；等美术方向定了再回来做，
渲染脚本大致是"字体 → 1024×1536 PNG → 按花色着色"，`FACE_FILES` 映射不用改。

## 桌面材质（3D 场景）

| 用途 | 素材 | 授权 |
|---|---|---|
| 台呢（颜色 + 法线） | Poly Haven `polar_fleece` 1k | CC0 |
| 桌框/桌身（颜色 + 法线） | Poly Haven `american_walnut_veneer` 1k | CC0 |
| 房间全景背景 | Poly Haven `wooden_lounge` HDRI 4k | CC0 |
| 木地板 | `tools/gen-textures.py` 生成 | 本项目 |

- 台呢原图是米白的绒布，绿色由材质 `base_color` 乘上去 —— 所以只留一份贴身图，
  换颜色只改一个常量。
- 贴图重编码成 1024² quality 88，四张一共约 0.5 MB；JPG 需要 Bevy 的 `jpeg` 特性
  （`Cargo.toml` 里已开）。
- **别把贴图 UV 拉到 >1**：默认采样器是 ClampToEdge，铺分会变成边缘拉伸。
  现在每张贴图正好覆盖它所在的整块面。

### 房间背景怎么做出来的

- 下载 Poly Haven 的 **4k** HDRI（`wooden_lounge_4k.hdr`）。1k 放大到 3k 会糊 —— 这是
  第一次尝试失败的原因。
- `tools/gen-hdri-backdrop.py` 自己解 Radiance RGBE（ffmpeg 解这个文件直接报错），
  Reinhard 压到 0~1、gamma 转 sRGB，输出 4096×2048 的等距柱状图（`textures/room_pano.jpg`）。
- 贴在一个半径 40 m、从内侧看的球上（unlit + 双面），球心在地面高度。
- 姿态（yaw / pitch / roll）在游戏里实时调：`J`/`L`、`I`/`K`、`U`/`O`，Shift 慢速，
  顶部 HUD 显示角度。当前定版：`-66° / 90° / 0°` —— pitch 90° 让照片的地平线压在桌子远端。

### IBL（环境光贴图）

`assets/ibl/{diffuse,specular}.bin` 是 `tools/gen-ibl.py` 从同一张 4k HDRI 烘出来的：

- `diffuse.bin`：32² × 6 面，球谐（SH L=2）投影 + 重建 —— 漫反射辐照度，天然无接缝
- `specular.bin`：64² × 6 面，等距柱状图上先糊到"中等粗糙度"再投到六面。
  Bevy 理论上要 6 级 mip 按粗糙度选层，但未压缩贴图的多 mip 上传在 0.20 里没走通，
  这里直接给一张糊过的贴图 —— 房间很暗，要的就是柔和整体反光，不是镜面倒影

两个文件都是**原始 RGBA8**（face 顺序 +X -X +Y -Y +Z -Z），Rust 侧用
`Image::new(..., 6 层, ...)` + `TextureViewDescriptor { dimension: Cube }` 装成
立方体贴图，不需要 KTX2 工具链。挂在主相机的 `EnvironmentMapLight` 上，`intensity` 4200。
环境光（`GlobalAmbientLight`）相应压到 140，主要光照交给 IBL + 聚光灯。

## 牌的材质

- **两段式牌身**：真实麻将是两层，前面 2/3 象牙、后面 1/3 深绿。牌身网格（只有侧身）
  在加载时按 z 平面 `-T/6` 用 Sutherland–Hodgman 切成两段，配两套材质 —— 侧看能
  看到分界线，跟真牌一致。断言在 `scene::mesh_tests::牌身前后两段切得对`。
- **象牙**：`base_color 0.88/0.85/0.77`、`roughness 0.22`、`clearcoat 0.45`。
  清漆这一层就是"抛光骨"的高光来源，没有它牌面会像粉笔。
- **牌背深绿**：`0.05/0.26/0.17`，清漆只给 0.12 —— 给多了会被环境光洗成灰绿。
- **台呢贴图铺 4×4**（`FELT_UV_SCALE`）：一张 1k 绒布铺满 0.9 m 会糊；铺开以后纤维
  才看得见。为此贴图改成同步加载并设成 Repeat 采样（`asset_server.load` 默认是
  ClampToEdge，铺分会拉出条纹）。

## 念牌音

`assets/voice/<voice>/t00..t33.ogg` + `pong/kong/hu/zimo/ting.ogg`，四套音色
分别给四个座位。素材来自 JS 仓库的 Qwen3-TTS 生成结果，转单声道 OGG 后每套约 330 KB。
Bevy 侧只开了 `vorbis` 解码，所以统一用 OGG：换 mp3 要么开 `mp3` 特性、
要么就得多一套解码器。

座位和音色的对应（`audio.rs::VOICE_BY_SEAT`，顺序跟 `play::SEAT_NAMES` 一致）：

| 座位 | 音色 | 标签 |
|---|---|---|
| 0 你 | vivian | 女声 · 标准 |
| 1 老炮 | dylan | 男声 · 北京话 |
| 2 苏苏 | serena | 女声 · 轻柔 |
| 3 老陈 | eric | 男声 · 四川话 |

标签来自 JS 仓库 `/api/voices` 那五个音色的说明（`ryan` 没生成齐，没用）。
2026-11-18 用户要求把老炮和苏苏对调 —— 原来老炮配的是轻柔女声、苏苏配的是北京话男声，
跟两个角色的性格是反的。`MJ3D_TRACE=1` 打一行 `念牌音色：你 vivian · 老炮 dylan · …`
就能确认改到位了。

播放逻辑在 `play::play_event_sounds`：跟音效共用一条事件流，
弃牌念牌名、碰/杠/报听念动词、自摸念"自摸"、别人点炮念"胡"。

**响度**：这批音是逐条 TTS 生成的，实测 156 条的**平均电平从 -34.7 到 -19.9 dB**（差 15 dB），
而落桌音效是 -18 dB。光调总音量解决不了 —— 大声的那几条越吵、小声的照样听不见。
所以用 `tools/normalize-voice.sh` 逐条补到同一电平（目标 -16 dB，峰值限 -1.5 dB，
两遍：先补平均、再压超标的峰值）。跑完分布是 -23.8/-17.8/-15.9（min/median/max）。

混音：念牌音 `1.0`（音频本身已经归一化，再乘系数就听不清了），
牌碰撞音 `0.8` —— 报牌要压过碰撞声。现场可调：`MJ3D_VOICE_VOL` / `MJ3D_SFX_VOL`。

## 环境声

`assets/sfx/ambience/{insects,leaves,stream}.ogg` —— 虫鸣 / 风叶 / 溪流三层，
素材来自 ElevenLabs 自然页（署名要求见 `assets/NOTICE.md`）。

原始素材每条只有 10.06 s，且电平差 30 dB，所以不能直接循环：
`tools/ambience-build.py` 削掉 40 Hz 以下、把尾巴交叉淡化叠回开头接成无缝循环
（淡化长度每层单独搜，让淡化区的电平和主体一致），再按 EBU R128 统一到 -26 LUFS。
产物是 6.8~8.8 s 的循环，量解码后的文件而不是编码前那份（vorbis 有 2.9 ms 编码延迟）。

混音和运行时分层（两份微变调 + 三条互不通约的慢包络 + 淡入 + 念牌让路）在
`crates/majiang-app/src/ambience.rs`，细节和量出来的数字见 `docs/PLAN.md` §28。

## 桌面标签（桌心光点 + 座位名牌）

`assets/textures/labels/{dot,seat1,seat2,seat3}.png`，由 `tools/gen-table-labels.py`
用仓库里的思源黑体渲染：

- `dot.png`：软边圆点，光晕烘进 alpha，运行时只染 `base_color`（"轮到谁谁亮"就是颜色动画）
- `seat{1,2,3}.png`：座位名牌，**深色圆角底板 + 象牙字**。底板必须有 ——
  台呢深绿带绒布纹理，字直接压上去远看就是一片浅色糊影

座位名跟 `play.rs` 的 `SeatSpec` 一致（老炮 / 苏苏 / 老陈），改名要重跑脚本。

## 桌沿木料

`assets/textures/table_wood.jpg` 是 `tools/gen-textures.py` 程序化生成的：
Poly Haven 那张 veneer 对比度太低，铺到 1 m 长的桌沿上被光照一压就成一块塑料棕。
自己画"低频扰动的年轮 + 细纤维 + 深色筋"，缩到桌沿尺度也看得出是木头。
