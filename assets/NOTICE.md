# 第三方素材来源与授权

## 牌面（34 张，现行）

- 骨架来源：https://github.com/SyaoranHinata/I.Mahjong ——「一點麻雀」**字体**，取 `I.MahjongCAN.otf`
  （广东牌变体，作者内木一郎，基于 Gutenberg Labo 的 GL-MahjongTile 改作）
- 授权：**M+ 字型授权**（免费、可改、可商用、可再分发，按"现状"提供、无担保）。
  原文与全文见 `assets/fonts/LICENSE-IMahjong.txt`
- 本机保存：`assets/fonts/I.MahjongCAN.otf`（90 KB）；拆出的轮廓在
  `assets/faces/src/can-contours.json`（曲线原样，可重新生成）
- 处理：剔除字体自带的牌框 → 按 even-odd 把每条线配成"墨区" → 按中式（粤/港）规律
  逐条线上色（只用红、绿、墨黑）→ 烘成 `assets/faces/png/*.png`
- 生成脚本：`tools/extract-imahjong.py`（拆轮廓）+ `tools/gen-faces.py`（上色烘焙）

**几何没有改动**：与字体原字形逐像素比对，IoU ≥ 0.990；改的只有颜色。

## 旧牌面（已停用）

- 来源：https://github.com/FluffyStuff/riichi-mahjong-tiles （`Regular/` 目录）
- 授权：**CC0 1.0 公共领域**（仓库 README 原文："All assets are in the public domain."）
- 下载日期：2026-11-15；2026-11-19 换成 I.Mahjong-CAN 上色版
- 素材本体仍留在 `assets/faces/svg/`，`tools/bake-faces.mjs` 也留着做对照

## 备选（未使用）

- https://github.com/lietxia/mahjong_graphic —— 国人做的中式麻将矢量图，
  作者声明可随意商用（M+ 字体许可）。中式白板有边框，比立直版更贴近北方牌。
- https://codeberg.org/amenoasa/mahjong_assets —— 公共领域，含 **Blender 工程与 3D 牌模型**。
  如果以后要更真实的厚度/圆角/材质，可以参考它的模型。

## 字体

牌面已烘成图片，3D 场景里不排中文字。旧 2D 版用的霞鹜文楷（OFL）不随本项目分发；
界面文字用的是下面的 Noto Sans SC。


## 字体

`assets/fonts/NotoSansSC-Medium.ttf` —— Noto Sans SC (Google/Adobe, **OFL 1.1**)。
只用于界面文字（3D 场景里的牌面是烘好的图，不排字）。授权全文在
`assets/fonts/LICENSE-NotoSansSC.txt`。

## 三维牌模型（CC BY 4.0）

`crates/majiang-app/src/tile_mesh.rs` 的牌身/牌面/牌背网格来自
**amenoasa/mahjong_assets**（作者 gondolyr，CC BY 4.0）：
<https://codeberg.org/amenoasa/mahjong_assets>

只使用了其中的圆角牌几何（`production/3d/assets/tiles/riichi_default`），
由 `tools/gen-tile-mesh.py` 按法线拆组、旋转并缩放到 26×36×20 mm；
牌面图案仍用本项目自己的 CC0 素材。

## 桌面材质（CC0）

`assets/textures/felt_{diffuse,normal}.jpg` 与 `wood_{diffuse,normal}.jpg`
截自 **Poly Haven**（CC0 1.0，可商用、可改、不要求署名）：

- 台呢：<https://polyhaven.com/a/polar_fleece> —— Polar Fleece（1k JPG）
- 木料：<https://polyhaven.com/a/american_walnut_veneer> —— American Walnut Veneer（1k JPG）

原始 1k JPG 已重编码为 1024×1024 / quality 88，控制仓库体积（每张 60~170 KB）。
台呢本身是米白色，绿色由材质的 `base_color` 乘上去，所以只留了一份贴身图。

`assets/textures/backdrop.png` 由 `tools/gen-textures.py` 程序化生成（本项目所有）。

## 念牌音（AI 生成，本项目自有）

`assets/voice/{vivian,serena,dylan,eric}/` 下 39 条音频（34 张牌名 + 碰/杠/胡/自摸/报听），
来自 JS 版仓库 `web/player-voices/`：那边用本地 **Qwen3-TTS** 克隆模式批量生成
（`tools/gen-voice.py`），说话人特征固定，声音不会每条都漂。

已经转成单声道 OGG（q4），四套音色一共约 1.3 MB。Rust 版给四个座位各配一套音色，
念牌音量压到 0.55 当背景 —— 跟 JS 版一致。

## 音效（记录在案，CC0）

牌本身的声音（落桌、摸牌、碰、杠、洗牌）来自实录，全部 Freesound **CC0**
（页面明确写 "Creative Commons 0"，无署名义务）。两批都出自同一位录音者，
所以 8 个 take 是同一个房间、同一支麦的声音 —— 混着用不会"串味"。

| Freesound | 作者 | 用在哪 | 下载日期 |
|---|---|---|---|
| https://freesound.org/s/505963/ | jedg | 落桌 take 1–5（`small single plastic impacts`） | 2026-11-16 |
| https://freesound.org/s/505964/ | jedg | 落桌 take 6–8；摸牌（`small plastic object impacts`） | 2026-11-16 |
| https://freesound.org/s/220839/ | RobertWulfman | 洗牌（`Shuffling Dominos`，取最密 2 s） | 2026-11-16 |

处理链见 `tools/sfx-import.py`（切片 → 按响度对齐 → 补低频体 → 转 ogg），
生成清单在 `assets/sfx/manifest.json`。原始 mp3 不进仓库，按上表链接可重新下载。

## 音效（合成）

`assets/sfx/{win,ting,deadwall}.ogg` 由 `tools/gen-sfx.mjs` 算出来，无外部素材。
合成放在"非叙事"的提示音上（胡牌、报听、荒庄）—— 这三件事牌桌上没有对应实物，
要的是可控和可复现；牌和桌是实物，用实录。

## 地面地毯（本项目自有，AI 生成）

`assets/textures/carpet_diffuse.jpg` —— 红底团花地毯，2026-11-18 由**用户用 AI 图像生成
工具生成**并提供（原文件 `carpet.png` 2304×1728），`tools/gen-carpet.py` 缩到 1600×1200
的 jpg 后用在地面。

不是第三方素材，没有署名义务；生成工具的使用条款以用户自己的账户为准（商用/再分发
按该工具的服务条款走）。

## 环境声（ElevenLabs 音效库）

夜里院子那层氛围声（虫鸣、风过草木、远处水声）用的是
<https://elevenlabs.io/zh/sound-effects/nature> 的音效，11 条里选了 3 条：

| 资产 | 页面原名 | 用在哪 |
|---|---|---|
| `assets/sfx/ambience/insects.ogg` | Insects buzzing in a lush garden | 虫鸣（主） |
| `assets/sfx/ambience/leaves.ogg` | Rustling leaves in a soft breeze | 风叶（底） |
| `assets/sfx/ambience/stream.ogg` | Mountain stream tumbling over rocks | 远处水声 |

下载日期 2026-11-17，经 `tools/ambience-build.py` 交叉淡化接成无缝循环、按 EBU R128
归一化到 -26 LUFS 之后转 ogg（原始 mp3 不进仓库，逐条评估记在 `sfx-audition/` 的 README）。

**授权与署名**：页面原文 —— 免费方案下**需注明来源 `elevenlabs.io`**；付费方案无需署名。
音效本身**免版税、可用于商业项目**，但不得转售或再授权其工具、不得用生成内容做竞品。
本项目按免费方案处理，所以发行说明里要保留下面这一行；买了付费方案才可以删。

> Sound effects by [elevenlabs.io](https://elevenlabs.io/zh/sound-effects/nature).

## 音效（记录在案，CC0）

牌本身的声音（落桌、摸牌、碰、杠、洗牌）来自实录，全部 Freesound **CC0**
（页面明确写 "Creative Commons 0"，无署名义务）。两批都出自同一位录音者，
所以 8 个 take 是同一个房间、同一支麦的声音 —— 混着用不会"串味"。

| Freesound | 作者 | 用在哪 | 下载日期 |
|---|---|---|---|
| https://freesound.org/s/505963/ | jedg | 落桌 take 1–5（`small single plastic impacts`） | 2026-11-16 |
| https://freesound.org/s/505964/ | jedg | 落桌 take 6–8；摸牌（`small plastic object impacts`） | 2026-11-16 |
| https://freesound.org/s/220839/ | RobertWulfman | 洗牌（`Shuffling Dominos`，取最密 2 s） | 2026-11-16 |

处理链见 `tools/sfx-import.py`（切片 → 按响度对齐 → 补低频体 → 转 ogg），
生成清单在 `assets/sfx/manifest.json`。原始 mp3 不进仓库，按上表链接可重新下载。

## 音效（合成）

`assets/sfx/{win,ting,deadwall}.ogg` 由 `tools/gen-sfx.mjs` 算出来，无外部素材。
合成放在"非叙事"的提示音上（胡牌、报听、荒庄）—— 这三件事牌桌上没有对应实物，
要的是可控和可复现；牌和桌是实物，用实录。

## 主菜单字体（OFL 1.1）

`fonts/ZhuqueFangsong-Regular.ttf` —— **朱雀仿宋（预览测试版）**

- 版权：Copyright 2023 JadeFoci
- 许可：SIL Open Font License 1.1（`http://scripts.sil.org/OFL`）
- 用途：主菜单那一层文字（"传统菜单"的字面）。牌局里的字仍用 Noto Sans SC。
- 体积 8.6 MB；菜单是封闭词汇，以后子集化能压到几 KB（还没做，见 PLAN §44）

## 背景墙：永乐宫《朝元图》壁画（公有领域）

`textures/mural_shanxi.jpg` —— 元 马君祥等《朝元图》（山西芮城永乐宫三清殿壁画，1325 年）

- 来源：Wikimedia Commons，`File:元 马君祥等 朝元图（永乐宫三清殿壁画）分段2.tif`
- 授权：**Public domain**（14 世纪作品；扫描件按 PD-Art 处理）
- 处理：`tools/fetch-mural.py` 取 3840 宽缩略图，裁一条横幅、压一档亮度与饱和、
  略加暖，存成 2048 宽的贴图
