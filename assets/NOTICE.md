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

## 字体（都做过子集化）

界面文字用两个 OFL 1.1 字体，**都随产物分发的是子集**（只保留游戏用到的 1135 个
字符，19.4 MB → 0.95 MB）：

| 文件 | 上游 | 版权/授权 | 说明 |
|---|---|---|---|
| `fonts/NotoSansSC-Medium.ttf` | https://github.com/notofonts/noto-cjk | SIL OFL 1.1（全文 `LICENSE-NotoSansSC.txt`） | 牌局 HUD、提示、日志 |
| `fonts/ZhuqueFangsong-Regular.ttf` | 朱雀仿宋（技术预览版，JadeFoci） | SIL OFL 1.1（全文 `LICENSE-OFL-1.1.txt`） | 主菜单文字 |

- **子集也是修改版**：OFL 要求修改版不得继续使用上游的保留字体名（RFN），
  所以子集的内部字体名改成了 `Paidazi UI` / `Paidazi Menu`（运行时按文件路径加载，
  改名不影响任何显示）。许可证全文随字体一起分发。
- 生成脚本：`tools/subset-fonts.py`（扫源码里的字符串字面量算出用到的字，裁完
  用 cmap 逐个校验覆盖，缺一个字就报错）。
- **原始字库不进仓库、不进安装包**：放在 `assets/fonts/src/`（gitignore），换字库
  或加字时重新下载上游原件后重跑脚本。
- 牌面已烘成图片（见上），3D 场景里不排中文字；旧 2D 版用的霞鹜文楷不随本项目分发。
- `assets/labels/` 里的界面贴图是烘好的 PNG，不含字体。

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

> **2026-11-24 改过一次**：三个 AI 座位的念牌音换成 **DeepSeek TTS** 重新烘
> （`tools/bake-callouts.py`），因为 AI 的念牌音和台词必须是同一个人 ——
> 以前念牌是 Qwen3 克隆、台词是云端 `tide`/`stella`，同一个老炮两副嗓子。
>
> | 座位 | 目录 | 声源（2026-11-24 起） |
> |---|---|---|
> | 你 | `longshu` | 阿里云 `qwen-audio-3.1-tts-flash` |
> | 老炮 | `xunanchuan` | 同上，**太原话 `zh-shan`** |
> | 苏苏 | `yeqinghe` | 同上 |
> | 陈老师 | `huozhuoshi` | 同上 |
>
> 生成脚本 `tools/bake-qwen31.py`（短词 3 遍取中位），打包 `tools/pack-qwen31.sh`。
> 下面这段 Qwen3-TTS 的历史说明保留，`{dylan,serena,eric,vivian}` 目录已不在包里。
>
> Qwen3 那五套音色是给**人类玩家**选音色用的，不参与 AI 这边。



`assets/voice/{vivian,serena,dylan,eric}/` 下 39 条音频（34 张牌名 + 碰/杠/胡/自摸/报听），
来自 JS 版仓库 `web/player-voices/`：那边用本地 **Qwen3-TTS** 克隆模式批量生成
（`tools/gen-voice.py`），说话人特征固定，声音不会每条都漂。

已经转成单声道 OGG（q4），四套音色一共约 1.3 MB。Rust 版给四个座位各配一套音色，
念牌音量压到 0.55 当背景 —— 跟 JS 版一致。

## 牌搭子的台词（AI 生成，本项目自有）

`assets/talk/` 下 45 条预录台词（三个角色 × 碰/杠/报听/自摸/胡/点炮/荒庄），
由 **DeepSeek TTS**（`/v1/tools/tts`，音色 `tide` / `stella`）生成，
生成脚本是 `tools/bake-talk.sh` + `crates/majiang-talk/examples/bake.rs`。

台词文本在 `crates/majiang-talk/src/persona.rs` 的 `SEATS[*].lines` 里（本项目自有），
联网时同一个角色用同一个音色再说新的话 —— 所以离线跟在线听起来是一个人。
老陈的 0.9 倍语速是播放时压的，素材本身是原速。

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

### 骰子

- `assets/sfx/dice.ogg`：骰子落桌，来自 Freesound 的 "rolling dice 2.wav"（作者 nettimato），
  **CC0 1.0**（公共领域，无需署名）；为配合动画做了裁剪、单声道化与响度对齐。
- `assets/sfx/wall_rise.ogg`：牌墙从台呢下面升起来那一声，来自 Freesound 的
  "Cloth Passes.wav"（作者 Shamewap，<https://freesound.org/s/389681/>），**CC0 1.0**；
  截了其中一段"布擦过桌面"的起伏，低通 3.5 kHz 去掉嘶声、加了 0.12 s 起音 / 0.3 s 收尾的
  包络，单声道化并把整体响度压到 -26 dB（比洗牌轻一档，不抢牌声）。

## 难度图标（CC BY 3.0）

设置页「电脑难度」那三个动物剪影：`assets/textures/difficulty/{rabbit,fox,eagle}.png`，
来自 <https://game-icons.net>，由 `tools/gen-difficulty-icons.py` 下载、单色化、
染成象牙色（512×512，透明底）。原图为**黑底白形**，脚本按亮度取遮罩。

| 图标 | 作者 | 原图 |
|---|---|---|
| 兔子 | Delapouite | <https://game-icons.net/1x1/delapouite/rabbit.html> |
| 狐狸 | Lorc | <https://game-icons.net/1x1/lorc/fox-head.html> |
| 鹰 | Delapouite | <https://game-icons.net/1x1/delapouite/eagle-head.html> |

**CC BY 3.0**（署名即可商用）——作者与出处如上，就是署名要的那一笔。
游戏里不出现这些文件名，署名放在「关于 → 素材」那一页。

## 状态图标（ISC）

右上角那两枚状态图标：`assets/textures/status/chat.png`（气泡 = DeepSeek 台词）、
`assets/textures/status/wave.png`（声波 = 百炼语音），来自 **Lucide**
（<https://lucide.dev>，**ISC** 许可证），由 `tools/gen-status-icons.py` 转成
纯白 + alpha 的 PNG（96×96），运行时用 `ImageNode.color` 染色（正常象牙白、失效压暗）。

原 SVG 留在 `tools/icons/`（`chat.svg` = message-square、`wave.svg` = audio-lines），
重新烘一遍就能改颜色/尺寸。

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

## 背景墙：永乐宫《朝元图》壁画（公有领域）

`textures/mural_shanxi.jpg` —— 元 马君祥等《朝元图》（山西芮城永乐宫三清殿壁画，1325 年）

- 来源：Wikimedia Commons，`File:元 马君祥等 朝元图（永乐宫三清殿壁画）分段2.tif`
- 授权：**Public domain**（14 世纪作品；扫描件按 PD-Art 处理）
- 处理：`tools/fetch-mural.py` 取 3840 宽缩略图，裁一条横幅、压一档亮度与饱和、
  略加暖，存成 2048 宽的贴图

`textures/mural_wall1..4.jpg` —— 同一套壁画的**另外几个分段**，给牌局的四壁用：

- 来源：Commons 上编号 2 / 4 / 5 / 6 的四段（`分段1`、`分段3` 不存在，不是漏下）
- 处理：`python3 tools/fetch-mural.py <分段> <输出> 2.67` —— 裁成 2048×766 的横条，
  比例正好是墙面（10 × 3.75 m），贴上去 1:1 铺一次，不拉伸也不重复
- 授权同上：**Public domain**

## 座位上的三组私人物品（本项目自绘）

`textures/props/{book_cover,phone_screen,taxi_tag}.png` 由 `tools/gen-seat-props.py`
用 Pillow 画出：陈老师的《古文观止》书封、苏苏的手机聊天屏、老炮的出租车牌挂坠。
物件本体的几何形状是 `seat_props.rs` 里用 Bevy 基本体拼的，没有引入外部模型或图片。
图上文字用的是仓库里已有的 OFL 字体（朱雀仿宋 / 思源黑体），授权见上面的「字体」一节。
