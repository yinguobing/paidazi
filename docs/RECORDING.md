# 录制说明（48 秒竖屏片 / 落地页循环）

配 `paidazi-shooting-script.md` 用。这里只记**命令和坑**，分镜和文案在那个文件里。

## 通用三条

```bash
export PATH="$HOME/.cargo/bin:$PATH"
cargo build --release -p majiang-app      # 先编译，别让 30 秒编译混进 take

# 每一条 take 都用一个全新的配置目录：否则历史设置（音量、提示档位）会污染画面与声音
export XDG_CONFIG_HOME=$(mktemp -d)

# 录制用参数
export MJ3D_REC=1            # 不弹 toast、不显示帧率/调试行
export MJ3D_WINDOW=1920x1440 # 4:3：竖屏裁切能留住牌桌（16:9 裁完只剩中间一条）
export MJ3D_FPS_CAP=60
unset MJ3D_TRACE             # trace 会把规则名和相机参数打到屏幕上（还带"麻将"二字）
```

直接跑 `./target/release/majiang-app`，不要 `cargo run`（每次都会检查一遍编译）。

## 各条命令

| 镜头 | 命令 | 注意 |
|---|---|---|
| 01 加载 | `MJ3D_LOAD_HOLD=8 ./target/release/majiang-app` | 素材齐后**再扣 8 秒**，总长约 9 秒；取最后 4 秒 |
| 02+03 入席发牌 | `MJ3D_MENU_CLICK=start ./target/release/majiang-app` | 一条素材出两个镜头 + 落地页 6 秒循环 |
| 04 桌心机关 | `MJ3D_UI_DEMO=1 MJ3D_AUTOSTART=1 MJ3D_NO_DEAL=1 MJ3D_ANIM_SCALE=0.5 ./target/release/majiang-app` | `UI_DEMO` 钉出四颗按钮，机关**由按钮状态驱动**，所以四块一起翻 |
| 05 报听 | `MJ3D_HAND=tenpai MJ3D_AUTOSTART=1 ./target/release/majiang-app` | 手牌换成"等五筒"的 13 张并标成报听；提示在**左上角** |
| 06 杠近景 | `MJ3D_KONG_AT_START=1 MJ3D_AUTOSTART=1 MJ3D_ANIM_SCALE=0.6 ./target/release/majiang-app` | 近景在**开局的第 1 秒内**就演完（约 1 秒），先开录再启动 |
| 07 胡牌 | 见下 | 先录一局，再无限重放 |
| 08 名牌 | `MJ3D_SHOT=/tmp/plates.png MJ3D_SHOT_FRAMES=600 MJ3D_AUTOSTART=1 ./target/release/majiang-app` | 静态图做推拉 |

**07 胡牌**（胡牌靠运气，不要赌）：

```bash
# 存一局：自播到胡，自动落盘
MJ3D_AUTOSTART=1 MJ3D_AUTOPLAY=1 MJ3D_RECORD=/tmp/win-01.json ./target/release/majiang-app

# 以后每条 take 都重放这一局（实时，不能加速）
MJ3D_REPLAY=/tmp/win-01.json MJ3D_REC=1 MJ3D_WINDOW=1920x1440 ./target/release/majiang-app
```

挑局看 `/tmp/win-01.json` 里的 `self_draw`（自摸）和副露数。

## 4:3 的取景逻辑（别改 FOV）

**4:3 不会让桌面"看得更多"** —— 竖直取景固定按 16:9 设计基准换算，窗口变窄只
**横向裁**。这是故意的：桌面在画面里的上下位置、手牌层跟桌沿的贴合、远处墙根露不露，
全都按 16:9 调过；换成"按实际比例算 FOV"会让竖直视野从 34.6° 涨到 45°，墙根冒出来、
手牌看着浮空（2026-11-21 试过一版，被一眼看出）。

4:3 的真正好处是**同样的构图下竖直像素更多**：1920 高 vs 1440 高，竖屏裁切更清楚。

所以要改构图就动这几个环境变量（录制时写进命令行，每条 take 一致）：

```bash
MJ3D_CAM_BACK=0.40   # 往后退（米）：整桌更全，但墙根更容易露
MJ3D_PITCH=40        # 俯角：越大越像低头看牌
MJ3D_CAM_HEIGHT=1.10 # 眼高
MJ3D_HFOV=62         # 水平视野：越大两侧越多（4:3 下会裁得少一点）
```

## dry-run 参考帧（全部是 4:3、REC=1 的真截图）

录之前先用这些帧确认构图；`MJ3D_SHOT_FRAMES` 就是那一帧的编号（60fps）。

| 镜头 | 抓帧命令补的参数 | 参考帧看到什么 |
|---|---|---|
| 01 加载 | `MJ3D_LOAD_HOLD=8` + `MJ3D_SHOT_FRAMES=300` | 一张牌在暗里翻滚（这一帧是**五萬的正面**，金色团花背面在其他相位） |
| 02 入席 | `MJ3D_MENU_CLICK=start` + `MJ3D_SHOT_FRAMES=280` | 牌墙已立、手牌还没飞过来 |
| 03 发牌 | `MJ3D_MENU_CLICK=start` + `MJ3D_SHOT_FRAMES=420` | 手牌摊在下方，牌墙整齐 |
| 04 机关 | `... MJ3D_SHOT_FRAMES=300` | 碰/胡/杠/过 四块同时翻起（中间是东） |
| 05 报听 | `... MJ3D_SHOT_FRAMES=260` | 左上角"等 五筒（余 3 张）"，手牌 13 张 |
| 06 杠近景 | `... MJ3D_SHOT_FRAMES=90` | 四张一萬推到眼前（**90 帧就到最近**，之后 1 秒内拉回） |
| 07 胡牌 | `MJ3D_REPLAY=footage/win.json MJ3D_AUTOSTART=1` + `MJ3D_SHOT_FRAMES=560` | 结算机位：三家摊牌、中间是"扣/继续/添"按钮 |
| 08 名牌 | `MJ3D_AUTOSTART=1 MJ3D_SHOT_FRAMES=600` | 常规坐姿，三家名牌都在 |

两个坑：

- **07 必须带 `MJ3D_AUTOSTART=1`**：只给 `MJ3D_REPLAY` 会停在主菜单（重放在 `start_game` 里）；
- 07 用的牌谱要**先录出来**：`tools/find-win.sh` 会试若干种子、挑一局自摸存到
  `footage/win-<seed>.json`（自摸比点炮上镜）；找不到就多加次数；
- 07 的结算画面正中是"扣4 / 继续 / 添4"三颗按钮，拍宣传片时要么取按钮出现**之前**的翻牌瞬间，
  要么构图时把中间裁掉（只留摊开的牌）。

## 竖屏裁切（每段单独裁，别统一缩放）

4:3 的源素材裁成竖屏，三种取法：

```bash
# 桌面全景：取中心 4:5（小红书/视频号都吃），保留大半个桌面
ffmpeg -i 02-entry.mkv -vf "crop=1440:1800:560:60,scale=1080:1350" ...

# 带提示的镜头（05 报听）：**左对齐**裁，否则左上角那行"等 X（余 N 张）"会被切掉
ffmpeg -i 05-declare.mkv -vf "crop=1200:1500:0:0,scale=1080:1350" ...

# 特写（06 杠 / 08 名牌）：中心 1:1
ffmpeg -i 06-kong.mkv -vf "crop=1400:1400:580:260,scale=1080:1080" ...

# 9:16 只在"竖长构图"时用（手牌 + 桌沿），整桌会太窄
ffmpeg -i 05-declare.mkv -vf "crop=1080:1920:0:0,scale=1080:1920" ...
```

字幕区在画面下方；**最底部留 20%**（手势条和账号信息会盖住）。

## 一条命令拍一个镜头

```bash
sudo apt install wf-recorder        # 只装一次
tools/shoot.sh all                  # 挨个拍：起录 → 启动对应镜头 → 到点停机
tools/shoot.sh 06                   # 只补拍 06
```

为什么用 `wf-recorder` 而不是 OBS：它录的是**屏幕区域**，游戏每次重启都不影响录制；
OBS 的窗口抓取在窗口关掉后要重新选一次窗口。它**能录声音**，但必须显式给 monitor
源（`-a "$(pactl get-default-sink).monitor"`），否则文件是哑的 —— 脚本已经带上了。

窗口固定在左上角（`MJ3D_WINDOW_POS=0,0`），抓取区域就是 `1920x1440`（逻辑 1440x1080
× 1.333 缩放），正好铺满 2560x1440 的屏幕。

## 两个现成的脚本

```bash
# 录完先验一遍：分辨率/帧率/时长/有没有声音/有没有闪黑
tools/check-footage.sh footage/*.mkv
tools/check-footage.sh --allow-silent footage/out/loop-6s.mp4   # 落地页循环是故意静音的

# 剪成 48 秒母片（1080x1920，画面区 4:5，字幕烧在下方，声音自动对齐混进来）
tools/assemble-video.sh footage/
```

`assemble-video.sh` 的目录约定和每条时间线都写在脚本开头；字幕文本在
`footage/out/subtitles.srt`，**改文字不用重剪画面**，重跑脚本就行。素材不够长
（比如 07 只录了 10 秒）会当场警告并缩短那一段，不会闷声剪错。

## 声音

- OBS：「桌面音频」勾上；`wf-recorder` 必须自己加 `-a "$(pactl get-default-sink).monitor"`，默认不录；
- 用了 `XDG_CONFIG_HOME=$(mktemp -d)` 就是干净的音量（牌声/念牌/环境声都是默认 100/100/62%）；
- 想单独放大念牌音再录，可以在设置里调，但**一条 take 里别改**，剪辑时对不上。

## 拍完自查（在原文基础上补两条）

1. 前 3 秒有没有让人停下来？
2. 静音看一遍能不能看懂？
3. 全片有没有出现「麻将」两个字？（`MJ3D_TRACE` 会带出来，别设）
4. 念牌音留住了吗？
5. 有没有一帧闪白/闪黑？
6. **HUD 是不是被裁掉了**：提示/侧板都在画面左上角，裁切时先看一遍这一角
7. **每段的比例是不是同一个**：4:3 的源，混着 4:5 和 1:1 输出没问题，但成片里别一会儿竖一会儿横
