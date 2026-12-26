> **历史文档（2026-11-20）**：这份清单已被 `docs/ENV-AUDIT.md` +
> `tools/env-audit.py`（可自动生成、`--check` 挂 CI）取代。当前变量数量、
> 读取位置与注释漂移以 ENV-AUDIT.md 为准；本文保留作为早期整理记录。

# 环境变量清单与"该不该进设置"

**原则**：环境变量只服务**开发和验收**；玩家真正会调的东西走游戏内设置（`设置` 页或
`-`/`=` 热键），存到用户配置目录（`~/.config/majiang-3d/settings`）。

为什么不让玩家看到这些：美术调参（灯、雾、壁画、牌面反光）是我们一起定下来的**作品决定**，
把旋钮交给玩家等于承认"这东西没定"；验收钩子（截图、脚本按键、强制种子）更是只对开发有意义。
设置页每多一行，玩家就多一次"我要不要动它"的分神 —— 现在的 4 行（牌声/念牌/环境声/
节奏/提示）已经够了。

统计（2026-11-20，代码里 `MJ3D_*` 共 **155** 个）：

| 类 | 数量 | 一句话 |
|---|---|---|
| 验收 / 自动化 | 55 | 截图、连拍、脚本按键、强制种子、自动开局… |
| 诊断开关 | 12 | `MJ3D_NO_*`：关掉某样东西二分问题 |
| 美术 / 手感调参 | 75 | 灯、雾、壁画、牌面、手牌层、相机 |
| 玩家可能想调 | 13 | 音量、节奏、提示、帧率、动画倍率… |

## 玩家可能想调的 13 个：逐个裁决

| 变量 | 裁决 |
|---|---|
| `MJ3D_SFX_VOL` | ✅ 设置「牌声」（已有） |
| `MJ3D_VOICE_VOL` | ✅ 设置「念牌」（已有） |
| `MJ3D_AMB_VOL` | ✅ 设置「环境声」（2026-11-20 新增；以前只有 `Alt`+`=` 热键能调） |
| `MJ3D_AI_DELAY_MS` | ✅ 设置「节奏」（已有） |
| `MJ3D_HINT` | ✅ 设置「听牌提示」（已有） |
| `MJ3D_FPS_CAP` | ✅ 设置「帧率上限」（2026-11-20 新增，60 / 120 / 不限制，存盘） |
| `MJ3D_DIFFICULTY` | ✅ 设置「电脑难度」（2026-11-23 新增，`rabbit` / `fox` / `eagle`；设置页里切的会存盘并盖过它） |
| `MJ3D_ANIM_SCALE` | ❌ 留 env。代码里就写着"验收用的"：动画倍率一改，牌声和动画就错拍 |
| `MJ3D_AMB_LAYERS` | ❌ 留 env。这是美术层的点单（`insects` / `leaves` / `stream`），玩家要的是一个音量 |
| `MJ3D_DRAW_PAUSE_MS` | ❌ 留 env。摸牌前的停顿属于节奏的一部分，已经被「节奏」间接覆盖 |
| `MJ3D_DEALER` | ❌ 留 env。发牌次序的调试开关 |
| `MJ3D_GATHER` | ❌ 留 env。收牌动画的调试开关 |
| `MJ3D_CIRCLE` | ❌ 留 env。桌心方位字的布局常量 |
| `MJ3D_DISCARD_COLS` | ❌ 留 env。弃牌堆列数，属于牌桌样式 |

**规则**这一问题永远不进设置：这一版只提供一套（忻州默认），`Rules::preset` 只有一条路，
"选项"会变成我们没法负责的矩阵。

## 验收 / 自动化那 55 个（不要当玩家功能）

`SHOT` `SHOT_FRAMES` `SHOT_END` `SEQ_DIR` `SEQ_FROM` `SEQ_N` `SCRIPT_KEY` `MENU_CLICK`
`MENU_BACK` `MENU_RESUME` `MENU_PAGE` `MENU_RULE` `AUTOSTART` `AUTOPLAY` `SEED` `RULE`
`REPLAY` `RECORD` `ASSETS` `LOAD_HOLD` `LOAD_STILL` `DEMO_SELECT` `DECLARE` `KONG_AT_START`
`DRAW_DEMO` `CLOSEUP_DEMO` `UI_DEMO` `QUIT_AT` `CLOSE_AT` `FAST` `SINGLE` `SCENE`
`LAYOUT_STRESS` `STRESS_SEAT` `LAYOUT_DEBUG` `PLATE_DEBUG` `FPS` `TRACE` `UI_2D` `LAMP_SWEEP`
`PROBE_ANGLE` `PROBE_SPOT` `PROBE_SHADOW` `PROBE_RANGE` `PROBE_POINT` `PROBE_PLSM`
`PROBE_OVERLAY` `PROBE_MSAA_OFF` `PROBE_INT` `PEEK` `PEEK_AT` `PEEK_AFTER` `SETTLE_VIEW`
`SLIDE_MS` `ROUND`

## 诊断开关那 12 个

`NO_VOICE` `NO_SSAO` `NO_KEY_SHADOW` `NO_HAND` `NO_FACE` `NO_DOF` `NO_DEAL` `NO_CONTACT`
`NO_CLOSEUP` `NO_CHIPS` `NO_AMBIENCE` `NO_PANO`

## 美术 / 手感那 75 个（举例，全部见代码注释）

灯：`LAMP_I` `LAMP_INNER` `LAMP_OUTER` `LAMP_DX` `LAMP_DZ` `LAMP_SHADOW` `LAMP_BIAS`
`LAMP_CONTACT` `LAMP_NORMAL` `LANTERN` `LANTERN_KELVIN` `LANTERN_RANGE` `LANTORN`
环境：`KELVIN` `AMBIENT` `IBL` `KEY` `FILL` `MOON` `PANO_YAW` `PANO_PITCH` `PANO_ROLL`
`MURAL_SHIFT` `MURAL_GAIN` `FIREFLY_FORCE` `WIND_FRAME_OFF`
材质：`FELT_UV` `FELT_TEST` `WOOD` `RUG_BRIGHT` `FLOOR_CARPET` `IVORY_CC` `IVORY_CCR`
`BODY_SURFACE` `CHIP_W` `CHIP_R` `CHIP_SLIDE` `CHIPS` `PLATE_P` `PLATE_FLIP` `PLATE_RAISE`
`PLATE_NO_HOLE` `CIRCLE_WIND`
屏幕空间：`SSAO_R` `SSAO_T` `CONTACT_THICK` `CONTACT_LEN` `SHADOW_BIAS` `SHADOW_NORMAL`
手牌层 / 相机：`HAND_X` `HAND_Y` `HAND_Z` `HAND_TILT` `HAND_ROW_COMP` `HAND_PERSP`
`HAND_KELVIN` `HAND_IBL` `HAND_AMBIENT` `HAND_LIGHT` `HAND_LAYER` `CAM_HEIGHT` `CAM_BACK`
`HFOV` `PITCH` `OVERHEAD` `LIGHT_TUNE`
菜单：`MENU_EYE` `MENU_LOOK` `MENU_FOCAL` `MENU_FSTOP` `MENU_COC` `MENU_BLOOM`
`MENU_LAMP_I` `MENU_LAMP_IN` `MENU_LAMP_OUT`
