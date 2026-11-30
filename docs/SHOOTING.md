# 宣传片 A：一镜到底的牌桌（竖屏 38 秒）

这一条要证明的是**这张桌子是立体的**：镜头在牌桌空间里连续移动，掠过牌墙、
压到牌背上、绕桌一圈、升到顶视 —— 全程不切。声音是第二层：三个搭子在飞的过程中说话。

- 画幅：1080×1920，画面区 1080×1350（4:5），下方 570 px 字幕区（理由见 §5）；
- 声音：全部来自 `assets/talk/` 的预录台词 + `assets/sfx/`（本项目自有 / CC0）；
- 画面：引擎直出（`MJ3D_PIPE`），**脚本镜头**驱动（`crates/majiang-app/src/cine.rs`）。

## 1. 声音脊柱（已完成）

```bash
python3 tools/promo-spine.py    # → footage/promo/{spine.md,spine.ass,spine.srt,spine.wav,spine-wave.png}
```

- `spine.md` = 拍摄单：每格在几秒、多长、谁说的；
- `spine.ass` = 字幕（名字小字在上、台词大字在下），跟声音同源；
- `spine.wav` = 38 秒整条声音（-14.6 LUFS，峰值 -1.0 dB）。

12 句台词：老炮 6 / 苏苏 3 / 陈老师 3。**全片不出现「麻将」二字**（平台敏感）。

改台词就改 `tools/promo-spine.py` 的 `BEATS` 重跑；画面不用重录，除非时长变了。

## 2. 脚本镜头（已完成）

关键帧文件 `tools/cam/fly.json`，每帧按 Catmull-Rom 采样，`camera_control` 被整个接管。

```bash
# 出定帧（调路线的主力手段，不用等录完整条）
MJ3D_AUTOSTART=1 MJ3D_NO_DEAL=1 MJ3D_HAND_LAYER=0 MJ3D_CINE=1 \
MJ3D_CAM_PATH=tools/cam/fly.json MJ3D_CAM_AT=13 \
MJ3D_WINDOW=1280x960 MJ3D_SHOT=/tmp/f13.png MJ3D_SHOT_FRAMES=200 \
  ./target/release/paidazi

# 录整条（无声画面；声音在脊柱里，所以不用 parec、不用对 A/V 同步）
MJ3D_AUTOSTART=1 MJ3D_NO_DEAL=1 MJ3D_HAND_LAYER=0 MJ3D_CINE=1 \
MJ3D_CAM_PATH=tools/cam/fly.json MJ3D_PIPE=footage/promo/fly.mp4 MJ3D_PIPE_FRAMES=2280 \
  ./target/release/paidazi
```

### 坐标约定（量出来的，不是估的）

桌心 x=z=0，桌面 y=0，桌半宽 0.45。用顶视截图按 900 px/m 换算得到：

| 东西 | 在哪 |
|---|---|
| 牌墙中线 | ±0.315（墙顶 y≈0.048） |
| 四家手牌 | ±0.43 |
| 自己的手牌 | z≈0.40，面朝 +z，后仰 8° |
| 顶视机位 | y=1.72 |

`fov` 写**水平**视野，跟 `MJ3D_HFOV` 一个口径。

### 开关

| 开关 | 作用 |
|---|---|
| `MJ3D_CAM_PATH` | 关键帧文件；不配 = 整套功能关掉 |
| `MJ3D_CAM_AT` | 把时间钉死在这个秒数上（出定帧用） |
| `MJ3D_CAM_WAIT` | 开演前先站住几秒（等发牌演完再起飞） |
| `MJ3D_CINE=1` | HDR + 景深 + 运动模糊，**必须配 `MJ3D_HAND_LAYER=0`** |
| `MJ3D_DOF_STOP` | 光圈，默认 5.6（数字越大越清楚） |
| `MJ3D_MBLUR` | 快门角，默认 0.8（60fps 下胶片等效是 1.25，会拖影） |

## 3. 三个坑（都踩过了）

1. **近裁剪面**：Bevy 默认 `near = 0.1 m`。这条路线要贴到桌面上方 3 厘米 ——
   0.1 m 的 near 会把眼前的一切直接切掉（实测 5 cm 高度那一帧只剩一块被切开的黑面）。
   脚本镜头开演时把 near 压到 0.01、far 收到 200。
2. **景深不能照默认开**：`aperture_f_stops` 默认那档在 0.4 m 的拍摄距离上会整幅糊掉，
   连对焦点都是软的。默认给了 5.6，还要现场调。
3. **低角度时背景是黑的**：房间的灯池是按"坐在桌边往下看"调的，镜头一贴到桌面上方
   几厘米，画面上一半是黑的。要么接受（很戏剧），要么抬高到 12 cm 以上。

## 4. 现在这条路线（v4，绕桌一圈再起飞）

| 秒 | 做什么 |
|---|---|
| 0–4 | 站在自己身后，手牌铺满下方 |
| 4–7 | 升起、越过近边牌墙 |
| 7–13 | 斜穿桌面，降到 陈老师 那侧 |
| 13–16 | 牌背微距（双金线、倒角、台呢绒毛全在） |
| 16–19 | 贴着左侧牌墙外侧滑过去 |
| 19–22 | 绕到 苏苏 那侧，从外面俯看手牌 |
| 22–28 | 沿远侧滑到 老炮，再绕回自己这侧 |
| 28–34 | 升起，顶视整张桌子 |
| 34–38 | 拉出房间，落版 |

**还没定的**：0–4 秒和 19–22 秒那两段"看自己/看别人的手牌"，实测发现
手牌后仰只有 8°，从高处俯看只能看见牌顶和牌身，看不见牌面 —— 视角得再低，
或者干脆换成"贴着手牌侧掠"。这一版需要重调。

## 5. 为什么不是满屏 9:16

4:3 的源裁成 9:16 只剩中间 810 px 宽 —— 整桌窄成一条，牌墙两头都没了
（`docs/RECORDING.md` 量过：9:16 只在"手牌 + 桌沿"这种竖长构图上可用）。
所以用上半 4:5 画面 + 下半字幕区：画面几乎不缩（1152→1080），字幕有地方待。

## 6. 自查

1. 前 3 秒有没有让人停下来？
2. **静音看一遍能不能看懂**（声音是第二层，画面自己得站得住）；
3. 全片有没有出现「麻将」两个字？
4. 字幕有没有被底部 20% 的 UI 盖住？
5. 镜头运动有没有一顿一顿（没开运动模糊就会）；
6. 有没有穿模（镜头钻到牌里面去）—— 一镜到底最怕这个。

## 7. 台呢贴图：两档

发货版是 `assets/textures/felt_detail{,_normal}.jpg`（1024，`tools/gen-felt.py` 生成）。
它挡不住 0.16 米的特写：1024 铺 0.225 m 只有 0.22 mm/纹素，放大 6 倍就是糊的；
可把分辨率提上去、对比度照着 0.16 米调，**1.5 米的正常视角又会显得毛**
（用户 2026-11-30："感觉太毛了"）。同一个材质两头兼顾不了。

所以拍摄另开一档：

```bash
# 一次性：从 Poly Haven 取 4k（CC0），重新生成，放进 footage/tex/（不进仓库）
curl -Lo /tmp/fleece.jpg https://dl.polyhaven.org/file/ph-assets/Textures/jpg/4k/polar_fleece/polar_fleece_diff_4k.jpg
python3 tools/gen-felt.py --src /tmp/fleece.jpg --target-std 0.22 --normal 0.8 \
    --out footage/tex/felt_detail.jpg

# 拍摄时指过去
MJ3D_FELT_DIR=$PWD/footage/tex ... ./target/release/paidazi
```

- `--src` 要先裁成正方（源图 4096×4069）。
- `--target-std` 是目标对比度：发货版 0.08，拍摄版 0.15~0.22。**指数由它解出来**，
  别写死 —— 同一张照片在 4k 上按 1k 的参数跑，出来比 1k 还平。
- `MJ3D_FELT_DIR` 只换目录，文件名不变（`felt_detail.jpg` / `felt_detail_normal.jpg`）。

## 8. 先冻结，再录

镜 1、镜 2 拍的是"开局的样子"。只要 AI 还在走，牌墙就会一张张被摸走 ——
录到一半墙就空了。所以这两条默认**把牌局冻住**再来：

```bash
tools/rec.sh footage/cut/act1-wall.mp4 tools/cam/act1-wall.json
tools/rec.sh footage/cut/act1-hand.mp4 tools/cam/act1-hand.json
```

- 冻结的做法是把 `MJ3D_AI_DELAY_MS` 拉到 600000 —— 一局永远停在第一手。
- **发牌动画仍然会演**，所以 `WAIT`（默认 8 秒）要留给它演完，不然录到的是半副牌。
- 反过来，要拍"真的在打"（镜 3、镜 4），用 `LIVE=1`：会加上 `MJ3D_AUTOPLAY=1`
  并按 `AI_DELAY`（默认 900 ms）走。**注意 `MJ3D_AUTOSTART=1` 不等于开打**，
  庄家是玩家时牌局会一直等输入。
- 手牌的牌面朝桌心，所以镜 2 的相机要放在桌子**对面外侧**（对家是 z ≈ -0.585）
  往回看。牌面现在**永远画**（见 `scene/mod.rs` 的注释），不再需要开关。

## 9. 镜 3：跟着一张牌飞

```bash
LIVE=1 AI_DELAY=1500 tools/rec.sh footage/cut/act2-follow.mp4 "" "MJ3D_CAM_PATH=/dev/null"
# 实际用法（跟拍不吃关键帧，只要几个开关）：
dir=$(mktemp -d); env XDG_CONFIG_HOME=$dir MJ3D_REC=1 MJ3D_AUTOSTART=1 MJ3D_AUTOPLAY=1 \
  MJ3D_SEED=128 MJ3D_DICE=2,3 MJ3D_AI_DELAY_MS=1500 \
  MJ3D_FLIGHT_SCALE=0.12 MJ3D_CAM_FOLLOW=1 MJ3D_FOLLOW_OFF=0,0.26,0.30 \
  MJ3D_WINDOW=1920x1080 MJ3D_PIPE=$PWD/out.mp4 MJ3D_PIPE_FRAMES=1500 \
  ./target/release/paidazi
```

三个开关各管一件事：

- `MJ3D_CAM_FOLLOW=1`：相机跟着**刚打出去的那张牌**（引擎的 `last_discard`，
  不是"任何一张在动的牌"——那样会把发牌、摸牌、副露全跟一遍，画面乱跳）。
- `MJ3D_FLIGHT_SCALE=0.12`：**只放慢入场动画的时钟**，把零点几秒的飞行拉成两秒多。
  它不动 AI 的节奏、也不动发牌步长 —— 那些归 `MJ3D_ANIM_SCALE`。
- `MJ3D_FOLLOW_OFF=0,0.26,0.30`：相机相对牌的偏移。太近（0.2 米）牌会占满画面、
  背景乱甩；0.3 米左右才看得清"它从哪儿飞出来、落在哪儿"。

这个系统必须排在 `motion::apply_pose` **之后**读牌的位置。挂在前面读的是上一帧的
位置 —— 60fps 下一张飞牌每帧走几厘米，拍出来牌会一直偏在画面一边。

### 镜 3 的两个变体：跟随牌转 / 稳定正对牌面

`MJ3D_CAM_FOLLOW=1` 只跟位置；`MJ3D_FOLLOW_FACE=...` 让相机**始终垂直于牌面**：

| 值 | 效果 | 什么时候用 |
|---|---|---|
| `1` | 相机跟着牌的坐标系走 —— 牌怎么翻，画面怎么翻 | 想要"翻滚"的动感 |
| `stable` | 同样正对牌面，但把世界的"上"投影到牌面平面上当画面竖直 | **默认推荐**：牌面正对观众，地平线不滚 |

距离 `MJ3D_FOLLOW_DIST`（默认 0.30 m）。贴太近牌会占满画面、背景甩得人晕。

注意 `stable` 在牌翻成"面朝天"的那一刻会退化（世界上下方向与牌面垂直），
这时退回牌自己的上沿 —— 落地那一下会有一点点视角变化，是正常的。

### 起飞前先停两秒

```bash
MJ3D_DISCARD_HOLD=2 MJ3D_FLIGHT_SCALE=0.12 MJ3D_CAM_FOLLOW=1 MJ3D_FOLLOW_FACE=stable ...
```

- `MJ3D_DISCARD_HOLD=<真实秒>`：弃牌**先在手牌位子上停住**再飞，这期间它是**可见**的
  （`Appear.hold_visible`），看上去就是那张牌还静静躺在手里。跟拍相机在这两秒里
  就锁上去，然后跟着它飞出去、落下。
- 为什么要延迟而不是"提前知道要打哪张"：弃牌实体是引擎决定出牌之后才诞生的，
  在那之前那张牌还是手牌行里的一员 —— 没有"将要飞的那张牌"这个对象可以跟。
- 注意 `HOLD` 是**真实秒**，代码里会乘上 `FLIGHT_SCALE` 换算成动画时钟，
  不然 `HOLD=2` 配 `FLIGHT_SCALE=0.12` 会变成真停 16 秒。

### 坑：`MJ3D_CAM_AT` 会把镜头钉死在某一帧

`MJ3D_CAM_AT=<秒>` 的语义是"把路径时间钉在这里出定帧"。拍**运动**镜头时千万
不要带它 —— 带了就是一帧静止的画面，而且在缩略图上看着还像"动了"（因为牌局
本身在变，墙在短、牌河在长），很容易被骗过去（2026-11-30 就这么交了两次废片）。

`tools/rec.sh` 不带它，所以用 rec.sh 录是安全的；手写命令时要自己确认没带。
