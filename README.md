# 牌搭子（Paidazi）

山西规则的 3D 麻将：坐在牌桌边，用真人视角打牌。三个 AI 搭子（老炮、老陈、苏苏）各有脾气。

> 产品名 **牌搭子**（Paidazi），规则名挂在下面（现在：山西）。早先叫「山西麻将」，
> 2026-11-20 改名 —— 地名写进产品名，规则一扩展就得跟着改。

**状态：M0–M8 主体完成，3D 能完整打完一局并结算，鼠标单击出牌、可报听；
视觉上做了台呢/木框/全景房间/IBL。规则与 AI 已经和 JS 版脱钩 —— 那边是历史基准，
不再是约束（见文末「与 JS 版的关系」）。**
计划见 [`docs/PLAN.md`](docs/PLAN.md)，规则验收表见 [`docs/RULES.md`](docs/RULES.md)。

![开局局面](docs/m8-visual-pass.webp)

> 坐下视角：牌是真引擎发的（不是摆拍）—— 自己的 14 张看得见，三家的牌背、牌墙、
> 桌面尺寸都按 PLAN §3。
>
> **视觉第一版（2026-11-16 定版）**：写实方向不再往下钻 —— 台呢/牌身/木框/
> 房间/IBL/色温这几项已经成形，剩下的都是"更贵不一定更好"的活（见文末缺口）。
>
> 具体：牌身两段式（前 2/3 象牙清漆、后 1/3 深绿）、台呢绒布铺 4×4、胡桃木桌框，
> 背景是一间实拍房间的 4k 全景（CC0，Poly Haven），光照用从同一张 HDRI 烘出来的
> **IBL 环境光** + 一盏聚光，再加 SSAO / 接触阴影。2560×1440 下实测 150 fps。

34 张牌面的验收图（`MJ3D_SCENE=faces`）：牌面全认得出，字牌顺序也跟引擎编码一致。

![34 张牌面](docs/m5-faces.webp)

## 现在能跑什么

```bash
cargo run --release -p majiang-app             # 正常玩（debug 构建 CPU 高、帧率低）
# 游戏里：Esc 暂停 · [ ] AI 快慢 · - = 音量（Shift 调念牌音）· H 听牌提示 · T 牌搭子闭嘴 · 按住 V 说话 · F11 全屏 · F2 存牌谱
MJ3D_SCENE=faces cargo run -p majiang-app      # 34 张牌面验收墙
MJ3D_SHOT=/tmp/x.png cargo run -p majiang-app  # 渲染 600 帧后截屏退出（验收用）
MJ3D_PITCH=18 MJ3D_FPS=1 cargo run -p majiang-app   # 抬头看三家 + 每秒打帧率
MJ3D_RULE=shanxi cargo run -p majiang-app              # 换规矩：koudian（默认·扣点子）/ shanxi / taiyuan / yuci / changzhi
MJ3D_SEED=42 cargo run -p majiang-app           # 固定洗牌种子（默认按时间随机，启动时会打印种子）
MJ3D_NO_DEAL=1 cargo run -p majiang-app         # 跳过发牌动画，开局立刻能打
MJ3D_DEALER=2 cargo run -p majiang-app          # 第一局的庄家换人（验收"牌墙从庄家那段开牌"）
MJ3D_CIRCLE=1 cargo run -p majiang-app           # 直接从南圈开打（验收圈风刻/圈的字）
MJ3D_CIRCLE_WIND=0 cargo run -p majiang-app      # 关掉圈风刻，对照旧引擎的算番
MJ3D_VOICE_VOL=0.6 MJ3D_SFX_VOL=0.8 cargo run -p majiang-app   # 现场调整念牌音/音效音量
MJ3D_AMB_VOL=0.4 cargo run -p majiang-app                       # 环境声（虫鸣/风叶/溪流）小声点
MJ3D_LOAD_HOLD=4 MJ3D_SHOT=/tmp/x.png cargo run -p majiang-app  # 把加载界面按在屏幕上截图
MJ3D_KONG_AT_START=1 cargo run -p majiang-app    # 开局先暗杠一次（验收杠后补张/墙尾）
MJ3D_SLIDE_MS=400 cargo run -p majiang-app       # 手牌让位/重排滑动时长（默认 260 ms）
cargo test --workspace                         # 全部 380 个测试
tools/package-linux.sh                          # release 打包到 dist/paidazi 与 dist/releases/（自带截屏自检）
cargo run -p majiang-ai --example stats -- 400 # 四 AI 自播 400 局的牌力体检
```

## 已验证（全部可复现）

规则不靠人眼比对，靠**可执行的标准答案**。

| 验的是什么 | 命令 | 结果 |
|---|---|---|
| 手牌与判定 | `cargo test -p majiang-core --test hand` | 30 例（含旧版 `hand.test.mjs` 那 20 例） |
| 手牌分析对照数据 | `--test hand_golden` | 200 手牌 / 899 次打牌评估 |
| 算番对照数据 | `--test score_golden` | 120 手，底分 + 番种明细 |
| 响应/碰杠/报听/立四/抢杠/杠上开花 | `--test claims` | 15 例手工局面 |
| **corpus 12 局逐手重放** | `--test replay` | **563 手指纹逐字节一致**（移植期留下的对照） |
| AI 决策基线 | `cargo test -p majiang-ai --test corpus_decisions` | **563 个局面，逐个钉住**（改 AI 就重跑 `examples/record_decisions.rs`） |
| 自播 100 局计数基线 | `--test selfplay_baseline` | 荒庄/自摸/番种/事件数逐项相同 |
| 打满一整将 / 牌谱重放 | `cargo test -p majiang-app` | 16 局起，每局四家分数**零和**；录一局再重放，指纹一致 |
| 音频时长表 | `cargo test -p majiang-app` | assets 里每个 ogg 都有时长，表里每条都有文件 |
| **一步一动作**（动画不会挤成一团） | `--test step_size` | 40 局 / 1956 步，单步最多 3 条事件 |
| 3D 场景 | `MJ3D_SHOT=... cargo run -p majiang-app` | 开局局面 + 34 种牌面各一张截图 |
| 拾取与玩家路径 | `cargo test -p majiang-app` | 命中盒 5 例 + 玩家路径打完一整局 |
| 自播一整局 | `MJ3D_AUTOPLAY=1 MJ3D_AI_DELAY_MS=5 cargo run -p majiang-app` | 跑到胡牌，130+ fps |

### 调试开关（`MJ3D_*`）

**运行时开关**全部收在 `crates/majiang-app/src/tuning.rs`：启动时读一次，之后系统只读
`tuning()`，不在系统里散着 `std::env::var`（以前 `spawn_tile` 一张牌读一次 `MJ3D_NO_FACE`）。

| 开关 | 默认 | 作用 |
|---|---|---|
| `MJ3D_RULE` | `koudian` | 规矩预设：`koudian`（**默认：扣点子（忻州）**，点数制）/ `shanxi`（番制忻州）/ `taiyuan` / `yuci` / `changzhi` |
| `MJ3D_TALK` | `templates` | 牌搭子说话：`off` 关 / `templates` 只用随包预录台词 / `llm` 联网（LLM 写词 + TTS 念）。设置文件里也能写 `talk=` |
| `MJ3D_TALK_DENSITY` | `low` | 说话密度：`low` 3 句/局 · `mid` 8 句 · `high` 16 句（间隔 15/6/3 秒） |
| `MJ3D_TALK_VOL` | 0.9 | 牌搭子那一路的音量（跟牌声/念牌分开） |
| `MJ3D_SAY` | — | 验收用：直接当成"玩家说的一句话"，跳过录音和 ASR（验接话链路） |
| `MJ3D_ASR_FILE` | — | 验收用：把这段 WAV 丢给真 ASR（验上传格式与识别） |
| `MJ3D_TALK_LOG` | 关 | `1` = 每个节拍打一行：预告、说了什么、落地后几秒就绪、从哪一层来 |
| `DEEPSEEK_API_KEY` | — | 联网说话**写词**用的 key（也可以放 `~/.config/majiang-3d/deepseek.key`）。**不写进 `settings.conf`** |
| `MJ3D_JUDGE` | — | `1` = 判定器**只读观测**：每件事问一次"值不值得说"，回答只写日志（需要 `DEEPSEEK_API_KEY`） |
| `MJ3D_GATE` | `throttle` | 说话方式：`throttle` 事件触发 + 节流（老）/ `judge` **判定驱动**（每件事问一次"值不值得说"，说就现场写现场合成，不说就静着；需要 key）。见 `docs/TALK.md` §4.4 |
| `MJ3D_REMARKS` | — | `off` = 关掉出牌短评（生张/安全牌/见底），测试用；也可在设置页切 |
| `MJ3D_SUB_TEST` | — | `1` = 开局挂一条假字幕，用来截图验收排版 |
| `DASHSCOPE_API_KEY` | — | 联网说话**念**用的阿里云 key（`~/.config/majiang-3d/dashscope.key`）。两把都要有，「联网」档才出声 |
| `MJ3D_QUEMEN` | 预设自己的 | 缺门这一项：`off`（不挑门，扣点子默认）/ `hard`（必须缺一门）/ `bonus`（缺门加分）。设置文件里也能写 `quemen=` |
| `MJ3D_SEED` | 时间 | 固定洗牌种子（启动日志会打印） |
| `MJ3D_DEALER` | 0 | 第一局庄家 |
| `MJ3D_CIRCLE` | 0 | 从哪一圈开打（0 东 / 1 南 / 2 西 / 3 北） |
| `MJ3D_ROUND` | 0 | 从第几局开打，0 起（`12` = 侧板读「第 13 局」，验收两位数） |
| `MJ3D_SHOT_END` | — | 截图改成「等一局真打完再截」（回合制靠帧数卡不准） |
| `MJ3D_PEEK` | — | 开局就停在顶视（等价于一直按住 Shift，看全桌） |
| `MJ3D_PEEK_AT` | 0~1 | 把顶视进度钉死在这个值上（截过渡里的某一帧用） |
| `MJ3D_PEEK_AFTER` | 帧号 | 从第 N 帧起当作一直按住 Shift（走真实的按住→松开那一趟） |
| `MJ3D_FAST` | — | 调试快进：不等念牌音、思考 0 s、动画 5%（一局 47 s → 11 s） |
| `MJ3D_DRAW_DEMO` | — | 开局就摆成荒庄（验收荒庄牌；真荒庄要摸穿牌墙） |
| `MJ3D_CIRCLE_WIND` | 2 | 圈风刻值；0 = 关（跟旧 JS 引擎一致） |
| `MJ3D_AUTOPLAY` | 关 | 四个座位都交给 AI；一局打完停 2.5 秒自动开下一局（跨局的账要打多局才看得见） |
| `MJ3D_AUTOSTART` | 关 | 跳过主菜单直接开局（`MJ3D_FAST` 隐含这一条；验收脚本都要） |
| `MJ3D_MENU_PAGE` | 0 | 主菜单直接停在哪一页（1 = 设置页，截验收图用） |
| `MJ3D_MENU_RULE` | 0 | 主菜单默认选中第几套规矩（0 山西 / 1 太原 / 2 榆次 / 3 长治） |
| `MJ3D_MENU_CLICK` | — | 进菜单第 5 帧替玩家点一下：`start` / `settings` / `quit` / `rule<N>` / `vol±` / `pace±` |
| `MJ3D_MENU_BACK` | — | 进牌局第 N 帧自动回主菜单（验"回菜单以后桌子是空的"） |
| `MJ3D_MENU_RESUME` | — | 进主菜单第 N 帧替玩家点「开始 / 继续对局」（跟 `MJ3D_MENU_BACK` 拼成闭环） |
| `MJ3D_QUIT_AT` | — | 牌局第 N 帧直接退出程序（等于点窗口的 X，验"关程序也写盘"） |
| `MJ3D_SCRIPT_KEY` | — | 替玩家按键：`菜单:60-160:down`（状态:帧号或起-止:键）。Wayland 下 `xdotool` 注不进去，验收靠它 |
| `MJ3D_DRAW_PAUSE_MS` | 430 | 摸牌前先停多久（毫秒）：上家的牌落地 → 停一下 → 下家才摸。`0` = 立刻摸 |
| `MJ3D_AI_DELAY_MS` | 1000 | AI 出牌的**基准**思考时长（毫秒）。实际每手按动作类型 × 性格手速 × 抖动 × 偶尔长考变化；`0` = 瞬发（验收用）。游戏里按 `[` `]`（或 `-` `=`）能现场调，调完记住 |
| `MJ3D_NO_DEAL` | 关 | 跳过发牌动画 |
| `MJ3D_NO_GHOST` | 关 | 不画"从牌墙飞过来"的幽灵 |
| `MJ3D_NO_FACE` | 关 | 不贴牌面（只看形状/牌背） |
| `MJ3D_HAND_LAYER` | 开 | 0 = 手牌退回桌面透视（不用手牌层） |
| `MJ3D_SLIDE_MS` | 260 | 手牌让位/重排滑动时长 |
| `MJ3D_ANIM_SCALE` | 1 | 动画倍率（截图时放慢） |
| `MJ3D_KONG_AT_START` | 关 | 开局先暗杠一次（验收杠后补张/墙尾） |
| `MJ3D_DECLARE` | 关 | 开局让谁报听：`me` / `right`（=旧的 `1`）/ `opp` / `left` / `all`。`all` 直接复现"四个人都听牌"那种局面（验收扣倒的手牌、报听自动出牌、一步一张的节奏） |
| `MJ3D_DEMO_SELECT` | 关 | 不用鼠标也能截到"悬停抬牌/报听提示"：每帧把光标"放"在一张手牌上 |
| `F2`（游戏里） | — | 存一份牌谱到 `~/.local/share/majiang-3d/牌谱-<时间>.json`。种子 + 动作序列，重放能还原同一局 |
| `MJ3D_REPLAY` | — | 指定牌谱文件，直接重放那一局（验收/复现；指纹对不上会打警告） |
| `MJ3D_RECORD` | — | 一局打完自动存牌谱到这个路径（自播验收用） |
| `MJ3D_FPS_CAP` | 60 | 帧率上限。Wayland+NVIDIA 上 vsync 不生效，不封顶会跑到 157 fps、150% CPU；`0` = 不封顶 |
| `MJ3D_PAUSED` | 关 | 开局就是暂停（截暂停界面用） |
| `MJ3D_UI_DEMO` | 关 | 不管牌局状态，动作栏固定显示 碰/杠/胡/过（UI 打磨截图用） |
| `MJ3D_DIFFICULTY` | `fox` | 电脑难度：`rabbit`（守株待兔，会喂牌）/ `fox`（谨慎多疑）/ `eagle`（高瞻远瞩，更紧）。设置页里切过的以设置文件为准 |
| `MJ3D_HINT` | `tenpai` | 听牌提示档位：`off` 全关 / `tenpai` 报听之后说清在等哪几张、还剩几张 / `full` 悬停任意一张就给"打这张能听什么" |
| `MJ3D_LIGHT_TUNE` | 关 | **实时调光**（用户手动调灯用）：1..4 选灯、`,`/`.` 减/加强度、`/` 开关当前这盏、`Z`/`X` 冷/暖、`Z`/`X` 冷/暖、**位置** `Shift+←/→` 左右、`Shift+↑/↓` 前后、`PageUp`/`PageDown` 升降、`0` 全关、`M` 全开、`P` 把当前值打到日志里。左上角有读数（含相机和全景） |
| `MJ3D_L_lamp` / `_key` / `_moon` / `_fill` | 1.0 | 四盏灯的初始倍率（调光模式下会被按键改掉；不开调光模式时直接就是最终倍率） |
| `MJ3D_K_lamp` / `_key` / `_moon` / `_fill` | 4000/6000/12000/9000 | 四盏灯的色温（K） |
| `MJ3D_KEY_X` / `_Y` / `_Z` | -1.34 / 2.52 / 0.94 | 主光的物理位置（米，世界坐标；方向光只看朝向） |
| `MJ3D_MOON_X` / `_Y` / `_Z` | 1.91 / 1.72 / -1.55 | 月光的位置 |
| `MJ3D_FILL_X` / `_Y` / `_Z` | 0.31 / 1.59 / 2.53 | 补光的位置 |
| `MJ3D_LAMP_Y` | 1.23 | 吊灯离地高度（米）。吊灯锁在桌心正上方，x/z 不可调 |
| `MJ3D_FACE_TINT` | 0.85 | **手牌面亮度**（不是灯，是直接乘贴图）。牌面是 unlit 的，只有它能改牌面明暗 |
| `MJ3D_HAND_LIGHT` | 900 | **手牌那盏灯**的强度（layer 1 专属）。只管牌身边框/倒角，照不到牌面 |
| `MJ3D_HAND_PERSP` | 1.0 | **手牌相机的投影**：>0 用透视，值是"眼到牌的距离"（米），有近大远小；`0` 退回正交（前后一样宽） |
| `MJ3D_HAND_ROW_COMP` | 1.0 | 透视会把整排牌往上推，这个系数微调补回来的量（1.0 = 拟合值 2.9+2.9/d 毫米） |
| `MJ3D_HAND_TILT` | 12 | **手牌相机的俯视角（度）**。0° = 水平正视（牌像一张纸，只看得到正面），12° 就能看到牌顶的倒角和厚度 |
| `MJ3D_HAND_KELVIN` | 4700 | 手牌灯的色温和手牌相机环境光的色温 |
| `MJ3D_HAND_AMBIENT` | 25 | **手牌相机自己的环境光**：挂在相机上的 `AmbientLight` 会覆盖全局值，手牌底色不跟场景环境光走 |
| `MJ3D_HAND_X` / `_Y` / `_Z` | -0.20 / 3.25 / 3.20 | 手牌灯的位置（它看向手牌，不是桌心） |
| `MJ3D_LAMP_SHADOW` | **开** | 吊灯（向下的聚光灯）是否投影。`=0` 关掉做对照 |
| `MJ3D_LAMP_BIAS` / `_NORMAL` | 0.005 / 0.05 | 吊灯的阴影偏置。**别用 `PointLight` 的默认值**（0.08 / 0.6），对 2 cm 的牌来说会把影子整个推没 |
| `MJ3D_LAMP_INNER` / `_OUTER` | 0.55 / 0.95 | 吊灯光锥的内角 / 外角（弧度）：内角决定池心多平，外角决定边缘多软 |
| `MJ3D_LANTERN_KELVIN` | 4000 | 桌上那盏吊灯的色温（`MJ3D_K_lamp` 的别名，历史包袱，两者取后者） |
| `MJ3D_NO_KEY_SHADOW` / `MJ3D_NO_CONTACT` / `MJ3D_NO_SSAO` | 关 | **诊断开关**：分别关掉主光的投影贴图 / 屏幕空间接触阴影 / SSAO。查"影子不对"时逐个关，就知道是哪一环画的 |
| `MJ3D_FIREFLY_FORCE` | 关 | 萤火虫常亮。默认九成时间是暗的，调"光点多大"必须开这个，否则截十张图未必抓到一只亮着的 |
| `MJ3D_TRACE` | 关 | 打重建/滑动/副露/牌墙/庆祝/**每个音效**的 trace 行；顺带把规则名和相机姿态（俯角/高/距/全景）加在左上角 HUD 后面 |
| `MJ3D_FPS` | 关 | 每秒打一次帧率 |
| `MJ3D_VOICE_VOL` / `MJ3D_SFX_VOL` | 1.0 / 1.0 | 念牌音 / 音效总音量（素材已按响度对齐，1.0 就是设计电平） |
| `MJ3D_AMB_VOL` | 0.62 | 环境声总音量（三层叠起来约 -31.6 LUFS，比念牌音低 11 dB）。游戏里按 `Alt` + `-`/`=` 也能调 |
| `MJ3D_AMB_LAYERS` | 三层全开 | `=insects,stream` 只铺这几层（层名：insects / leaves / stream）。游戏里 `Alt` + `L` 可以当场开关风叶 |
| `MJ3D_NO_AMBIENCE` | 关 | 不铺环境声（A/B 验收用） |
| `MJ3D_NO_VOICE` | 关 | 不加载念牌音 |
| `MJ3D_FLOOR_CARPET` | **开** | 桌下那块团花地毯。`=0` 关掉（A/B 截图用） |
| `MJ3D_RUG_BRIGHT` | 0.62 | 地毯材质的 base_color 亮度：1.0 是原图亮度（比桌面还抢眼），默认压到 0.62 |
| `MJ3D_LOAD_HOLD` | 0 | 加载界面多停几秒（截加载界面） |
| `MJ3D_ASSETS` | 自动 | 素材根目录（release 版默认找可执行文件旁边的 `assets/`） |
| `MJ3D_SHOT` / `MJ3D_SHOT_FRAMES` | — | 截图路径 / 第几帧截 |
| `MJ3D_WINDOW` | 按屏幕算 | `1920x1440` 这种钉死窗口尺寸（**物理像素**）。录屏要固定比例时用它；不写就按屏幕算一份 **4:3**，之后记住玩家拖过的大小 |
| `MJ3D_WINDOW_POS` | — | 窗口位置（物理像素，`0,0` 这种）。录屏时钉在固定位置，抓取区域才稳定 |
| `MJ3D_FULLSCREEN` | 关 | 启动就无边框全屏（录屏用）。游戏里 `F11` / `Alt+Enter` 随便切，选择存进 `settings.conf` |

**启动期一次性读取的视觉参数**（读一次就定死，留在 `scene.rs`，不参与运行时逻辑）：
`MJ3D_SCENE`（table/faces/shadow）、`MJ3D_PITCH`、`MJ3D_CAM_HEIGHT`、`MJ3D_CAM_BACK`、
`MJ3D_HFOV`、`MJ3D_PANO_YAW/PITCH/ROLL`、`MJ3D_KEY`、`MJ3D_KELVIN`、`MJ3D_AMBIENT`、
`MJ3D_IBL`、`MJ3D_LANTERN`、`MJ3D_LANTERN_RANGE`、`MJ3D_MOON`、`MJ3D_WOOD`、`MJ3D_FELT_TEST`、
`MJ3D_FELT_UV`、`MJ3D_NO_PANO`、`MJ3D_SSAO_R`、`MJ3D_SSAO_T`、`MJ3D_SHADOW_BIAS`、
`MJ3D_SHADOW_NORMAL`、`MJ3D_CONTACT_LEN`、`MJ3D_CONTACT_THICK`、`MJ3D_FILL`、
`MJ3D_DIRTEST`、`MJ3D_SINGLE`、`MJ3D_OVERHEAD`、`MJ3D_DEMO_SELECT`。
| Linux 打包 | `tools/package-linux.sh` | release 产物离开仓库能跑、能截图 |

两条牌力体检（PLAN §2）的现行值：

- 自播 400 局（默认山西、四家老陈，`examples/stats.rs`）：
  **荒庄率 5.5%（22/400）**、**报听后放铳 22.0%**（曾经 32.4%，见 PLAN §16）、
  摸到第 16 张时听牌 46.0%。`tests/selfplay_baseline.rs` 把 100 局的整数计数钉住，
  少一局荒庄、少一次自摸都算回归。

这两条是体检，不是标准答案：AI 策略想改就改，改了之后重新量、把新数字写在这里。

## 开发：构建目录会越攒越大

`majiang-app` 的 build script 每次构建都往 `target/*/build/majiang-app/` 里写一套
字体子集和素材清单，cargo 不会删旧的。跑几十次之后它就是十几 G
（2026-11-24 实测：debug 28 G + release 12 G，把盘撑满过一次）。

    tools/clean.sh          # 清 target/debug、target/dist、旧的 build/majiang-app
    tools/clean.sh --all    # 连 target 一起删（下次全量编译）

## 目录

```
crates/majiang-core/   纯规则：牌、胡牌判定、向听、状态机、算番、指纹。不依赖 Bevy
  tests/               旧版测试移植 + 与 JS 引擎的对照数据（fixtures/）
crates/majiang-ai/     AI：向听 + 有效张 + 危险度，三种性格、两档难度
crates/majiang-app/    Bevy 应用：场景、交互、音频（M5 起）
corpus/                旧引擎导出的 12 局「标准答案」
tools/                 从 JS 引擎生成对照数据的脚本（需要 ../majiang 仓库）
assets/faces/          34 张传统牌面（CC0），见 docs/ASSETS.md
docs/                  计划、规则、素材说明
```

## 与 JS 版的关系（2026-11-17 起）

这个项目一开始是 JS 版（`../majiang`）的逐字节移植：每一步都比状态指纹、每个决策都比
AI 的选择。那是一道很好的起跑线，但它**不该管到体验**。

搬去 Bevy 的理由是灵活性和手感，不是给旧实现当复读机。所以从 2026-11-17 那一版起：

- **规则和 AI 不再受旧实现约束。** 旧仓库只作历史参考；哪件事怎么做更顺，
  就按更顺的做，不必先问"JS 是不是也这样"。
- **旧对照数据保留下来当回归网。** `corpus/corpus.json`、AI 决策、自播计数都还在跑，
  只是身份从「旧引擎标准答案」变成「我们自己的回归基线」—— 它们仍然会抓住
  "顺手改一个数把别的弄坏"这类事故。`tools/` 里从 JS 生成数据的脚本留着，仅供追溯。
- **凡是故意跟旧版不一样的地方，都得在 `docs/PLAN.md` 里写清楚为什么。**

第一个吃螃蟹的是"报听之后自动出牌"：旧引擎在 `set_turn` 里替报听的人摸打，一次动作
能把小半局跑完，界面只能一顿然后跳到终局。现在引擎把这一步交回来
（`Pending::Turn.forced`：只能打刚摸的那张），上层一张一张演，牌局状态序列没变 ——
corpus 那 563 个指纹照样全部对得上。拆掉的是节奏，不是规则。

> 验收标准也换了说法：不是"和 JS 一致"，而是"**有可复现的证据 + 玩起来对**"。

## 已知缺口（还没做）

- 报听之后的那一步是自动走的（手牌锁死，没有选择）：**念牌音决定节奏**，
  念完才轮到下一家。要是嫌慢，得从声音侧解决（缩短念牌），不是把动作挤在一起
- 打包还停在 v0.1.0，没打 tag、没发 Release（`dist/` 是旧的）
- 杠的三种形态共用同一个 take；一将结束没有收尾音；混音还没用人耳整体过一遍
- 发牌动画期间点牌/AI 都被挡住（1.5 秒），这段时间看着比能点更长
- 桌心风向块；牌面图案要不要再留一圈象牙边
- 音效：录制素材（CC0）已接好、电平按响度对齐；**混音还需要人耳过一遍**——
  现在只验证了哪个音在什么时候响、响多少 dB，没有验证"好不好听"
- 环境声三层（虫鸣/风叶/溪流）已经接好，素材是 ElevenLabs（署名见 `assets/NOTICE.md`），
  循环和电平都是量过的（`docs/PLAN.md` §28）；同样差人耳过一遍
- Windows / macOS 打包（Linux 的 `tools/package-linux.sh` 可用）
- IBL 的镜面贴图只有一层糊图（物理正确的 mip 链要 KTX2 工具链）
- 房间背景是全景照片，不是能走动的 3D 房间

## 踩过的坑

- **`Plane3d` 本来就是平躺的**：想让它躺在桌面上什么都别加，再叠一个 `-90°` 的
  X 轴旋转就把它立起来当牌子插在桌上了（名牌"竖着站着"踩过一次）。平躺的面片要换朝向，
  只绕 Y 转。
- **3D 视图里 `Text2d` 不显示**：Bevy 的 2D 渲染图只跑 2D 相机，把 `Text2d` 摆在 3D 场景里
  （位置朝向都对）是一行字都画不出来的。桌面上的字只能烘成贴图贴在面片上
  （`tools/gen-wind-glyphs.py`）。顺带：桌心也别摆实体牌 —— 任何立得起来的牌都会被
  当成"能拿的牌"。
- **飞牌要连朝向一起插值**：牌墙上是躺着的、手牌是立着的。只插值位置的话，
  整批发牌时牌墙上方会"站起来一排牌"（一次 53 张，特别明显）。`Appear` 里存了
  出发朝向，位置和朝向用同一条缓出曲线一起走。另外**还没轮到出发的牌要先藏起来**，
  不然那 53 张会先摆在牌墙的原位上排队 —— 看着就像牌墙里长出一排歪牌。
- **牌墙两个口子都在拆墩**：队头（发牌、摸牌）和队尾（杠后补张）都是"先上层后下层"，
  上层先走才不会悬空。渲染曾用"队头取走的张数"直接当偏移，队尾补走的格子没算进去 ——
  补走的是下层，上层那张就挂在墙尾（一局里杠过一次就出现）。现在
  `scene::wall_survivors(front, back)` 统一算，测试穷举了所有 `(front, back)` 组合。
- **开局别急着发牌**：这里踩了两层。第一层是素材（34 张牌面、10 MB 字体、
  156 条念牌音）异步加载，`Startup` 那一刻还没落地；第二层更坑 —— 素材齐了、
  牌局也建好了，3D 还要 **1.9~3.0 s** 才开始真的画东西（着色器 + 渲染资源准备）。
  这段时间 UI 正常、声音正常、帧率 120+，只有 3D 是清屏色，从外面看就是"黑屏"。
  所以判据不能是"素材加载完"，只能问画面本身：`boot.rs` 用第二台相机渲到
  16×16 小图、`ReadbackOnce` 把像素读回来，读到非黑像素才算真出图，然后再开局。
  另外：黑屏期间牌局已经建好了，必须 `Table::hold` 把 AI 和点击按住，
  否则等发牌时牌已经被打出去了。加载界面自己也不能用正在等的那套素材
  （Bevy 内嵌字体 + ASCII 起步，Noto 到了换中文）。
- **退出 SIGSEGV 是 NVIDIA 驱动的收尾竞态**：`gdb` 栈显示主线程在
  `dlclose(libnvidia-glvkspirv.so)`，而 "Async Compute Task Pool" 的线程还在那个库里
  （Bevy 默认异步编译着色器）。驱动先卸编译器库、线程还在里面跑 → 段错误。
  牌桌管线多、启动后几秒都在编，所以最容易中；`faces`/`shadow` 从来不会崩。
  解法：`RenderPlugin { synchronous_pipeline_compilation: true }`。副作用是加载时间从
  2.5~3.8 s 掉到 0.9 s（编译停顿全落在加载界面后面）。配套：新动画不要凭空新建材质，
  否则同步编译下每次都是一次卡顿。
- **别在删相机的同时让它渲的图失去引用**：加载探针相机渲到一张 16×16 的 `Image`，
  原来"出图后"直接 `despawn` 相机、顺手把资源里的句柄也丢了 —— 退出时 SIGSEGV。
  改成只 `camera.is_active = false`（不渲染了，代价为零），退出交给 Bevy 统一拆。
  这个崩溃只在窗口模式下出现，而且和"素材没加载"的报错缠在一起，很难认。
- **资源根目录是编译期写死的**：`asset_root()` 用 `env!("CARGO_MANIFEST_DIR")`，
  所以拿 `--target-dir` 共享给临时 worktree 编出来的可执行文件，会去
  `/tmp/xxx/crates/majiang-app/../../assets` 找素材（worktree 一删就 panic）。
  调试要换目录编译，就别共用 target 目录，或者完事 `cargo clean -p majiang-app`。
- **中文换行的 ICU4X 警告**：parley 默认走 `new_for_non_complex_scripts`，中文每次
  排版都往 stderr 打一条 `ICU4X data error: No segmentation model ...`。它写的是裸
  stderr，改 tracing / `RUST_LOG` 过滤压不住（实测 `RUST_LOG=off` 也照打）。
  正解是在工作区的 `Cargo.toml` 里打开 bevy 官方特性
  `bevy = { features = ["complex_script_segmentation"] }`（→ `bevy_text` → `parley/complex-scripts`），
  中文改走词典分词，警告自然没了。
- **色温要放在一处**：场景主光、手牌层灯、手牌面的 unlit 提亮三者必须用同一个值
  （`key_color()` + `MJ3D_KELVIN`，默认 5000K）。分开写就会出现"手牌看着没被这盏灯照到"。
- **手牌层是独立的"拟真 UI 面板"**：它挂在正交相机 + 独立图层上（`RenderLayers::layer(1)`），
  本来就不遵循场景透视。所以场景灯一律限定 `layer(0)`、手牌灯限定 `layer(1)`,
  主光怎么挪都不影响手牌亮度。牌面材质直接 `unlit` 出原图 —— 只要让它吃光照，
  正对光的高光就会把墨迹从 0 抬到 63，图案立刻发灰（自发光也一样：线性 0.18 ≈ sRGB 0.47）。
- **素材里图案本身不居中**：每张牌面 PNG 的墨迹留白不一样（一萬上留 168 px、下留 129 px），
  直接按画布中心铺会偏。`tools/gen-face-offsets.py` 算出 34 张的墨迹包围盒偏移，
  生成 `face_offsets.rs`，运行时把采样窗口挪过去。
- **灯的方位决定影子看不看得见**：主光原来放在玩家正后方，牌影朝镜头方向落，
  全被牌自己挡住 —— 整桌牌看着像悬浮。把主光挪到左前上方（`-1.15, 2.15, 0.75`）
  以后影子才朝右后方铺开。判断"有没有影子"要看**远离镜头的方向**，别只看牌根。
- **Bevy 0.20 的聚光灯不投影**：同样的 `SpotLight`（`shadow_maps_enabled: true`）
  在最小场景里连一个 15 cm 方块都没有影子，`DirectionalLight` 正常。所以主光用方向光，
  光池衰减交给 IBL + 环境色。复现脚本：`MJ3D_SCENE=shadow cargo run -p majiang-app`
  或 `cargo run -p majiang-app --example shadow_probe`。
- **影子偏置要按厘米尺度给**：Bevy 默认 `shadow_normal_bias = 1.8` 个 texel 是按米级
  物体调的，24 mm 高的牌会被推走一圈影子。这里用 `0.02` / `shadow_depth_bias 0.0003`。
- **牌的物理尺寸**：`TILE_SCALE = 1.2`，改它要同时看牌墙角的约束和副露那一行的位置。
- **牌面比例**：比例靠 `uv_transform` 校正，**不要**缩窄牌面网格（牌面上会多两条边线）。
