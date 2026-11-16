# 第三方素材来源与授权

## 牌面（34 张）

- 来源：https://github.com/FluffyStuff/riichi-mahjong-tiles （`Regular/` 目录）
- 授权：**CC0 1.0 公共领域**（仓库 README 原文："All assets are in the public domain."）
- 下载日期：2026-11-15
- 用途：作为 3D 牌的正面贴图来源

CC0 不要求署名，但来源记在这里，方便以后追溯和替换。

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
