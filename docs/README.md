# docs/ 里的图

> 全部文档索引见 [INDEX.md](INDEX.md)。

这里 77 张不是宣传图，是**过程证据**：一个月里改一版拍一版，用来对照"改之前长什么样、改之后长什么样"。很多图在正文里没有被引用，是因为它们是判断依据，不是插图。

命名规则：`mN-说明.webp`。`N` 对应 `PLAN.md` 里的里程碑（M0–M8），M8 之后按当天批次继续编号。名字里带 `ab` / `before` / `after` / `vs` / `crop` 的，都是对照图。

---

## m0 — 场景雏形

第一版桌面：台呢、木框、四段牌墙，别的都还没有。

```
m0-scene.webp
```

## m5 — 牌面上桌

牌面按中式三色上色之后第一次上桌，以及 34 张牌面的全览验收墙。

```
m5-table.webp      m5-faces.webp
```

## m6 — 机关按钮

桌心的方位字翻面成筹码按钮，第一版。

```
m6-button.webp     m6-play.webp
```

## m7 — 手牌层与 HUD

手牌单独一层相机之后，布局调了三轮；顺带 HUD、副露、结算、轮次提示的第一版。

```
m7-layout.webp  m7-layout2.webp  m7-layout3.webp   ← 布局三轮
m7-handlayer.webp  m7-hud.webp  m7-status.webp
m7-melds.webp  m7-result.webp  m7-turn.webp
```

## m8 — 视觉第一版（19 张，最多的一批）

写实方向定版前的所有对照：相机姿态、牌身比例、圆角、木纹、阴影、曝光、材质。
带 `ab` 的是同一场景两版对照。

```
m8-camera-final.webp   m8-topdown.webp         ← 视角
m8-tile-scale.webp     m8-tile-scale-ab.webp   ← 牌身物理尺寸
m8-rounded-tiles.webp  m8-hand-aspect.webp     ← 圆角与手牌比例
m8-hand-ortho.webp     m8-face-lines.webp      ← 正交手牌、牌面边线
m8-wood-compare.webp   m8-wood-grain.webp      ← 木纹
m8-shadows.webp        m8-wall-near.webp       ← 影子、近处牌墙
m8-texture-pass.webp   m8-tile-gap.webp
m8-visual-ab.webp      m8-visual-exposure.webp m8-visual-mid.webp
m8-visual-pass.webp    m8-visual-settle.webp   ← 定版（pass）与结算态
```

## m9 — 发牌、牌墙、座位

开牌点跟着真实轨迹走、牌墙消耗顺序、墙尾留牌、四家名牌、圈风字、发牌与胡牌。

```
m9-deal.webp       m9-wall-order.webp   m9-wall-dealer.webp
m9-wall-tail.webp  m9-meld.webp         m9-winds.webp
m9-seatplates.webp m9-win.webp          m9-loading.webp
```

## m10 — 手牌动画与圈风

悬停抬牌、摸牌时手牌让位、跳跃轨迹、圈风分层、结算。

```
m10-hover.webp      m10-hand-slide.webp  m10-hand-hop.webp
m10-slide-curve.webp m10-hud.webp        m10-result.webp
m10-circle.webp     m10-wind-tiers.webp
```

## m11 — 灯光

吊灯的光池，以及那套实时调光模式。

```
m11-lantern-pool.webp  m11-light-tuner.webp
```

## m12 — 环境声

这两张不是截图，是量出来的数据：三层环境声的包络和频谱。混音就是照这个调的。

```
m12-ambience-envelope.webp  m12-ambience-spectrum.webp
```

## m13 — 主菜单

菜单那盏灯被"碰"了一下之前和之后。

```
m13-menu-key-before.webp  m13-menu-key-after.webp
```

## m15 — 存档

菜单在没有存档 / 从磁盘继续两种状态下的样子。

```
m15-menu-nosave.webp  m15-resume-from-disk.webp
```

## m17 — 菜单预载

进菜单之前先把桌面和灯准备好，不再"闪一下"。

```
m17-menu-preload.webp
```

## m18 — 加载界面

```
m18-loading.webp
```

## m19 — 牌面上色（11 张）

从 I.Mahjong 那套字体里拆轮廓、按中式规律上色、烘成贴图的全过程，外加浮雕原型、
加载界面那块牌、桌面阴影和色调扫描。

```
m19-faces-font-vs-ours.webp   ← 字体原字形 vs 我们的上色结果
m19-faces-can-sheet.webp      ← 34 张牌面总览
m19-faces-cn-bird.webp        ← 一条的雀（复色限制）
m19-hand-faces.webp           m19-hand-faces-crop.webp   ← 手牌上的实际观感
m19-loading-normal.webp       m19-loading-carve.webp     ← 加载牌两种做法
m19-relief-proto.webp         m19-tint-sweep.webp        ← 浮雕原型、色调扫描
m19-table-shadow.webp         m19-closeup-kong.webp      ← 桌面阴影、杠的近景
```

## m20 — 收桌

一局结束到下一局之间的三段：牌沉下去、牌墙升起来、结算牌落位。

```
m20-retire-settle.webp  m20-retire-sunk.webp  m20-retire-wall.webp
```

## 其它

```
ui-plaques.webp              ← 结算牌匾的第一版
dice-before-after.webp       ← 骰子改动前后
dice-break-9-vs-10.webp      ← 九点与十点切牌位置的对照
```

---

## 想自己复现

大部分图都能用 `MJ3D_SHOT` 重新渲出来，开关表在仓库根的 `README.md`；每条视觉参数
的来历在 `PLAN.md` 里按日期分节，搜对应的 `mN-` 前缀就能找到那天为什么改。
