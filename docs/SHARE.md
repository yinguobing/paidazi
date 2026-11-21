# 战绩海报（分享）

一局打完自动生成一张 1080×1440 的竖版海报，右下角弹一张小卡片；
点卡片放大，放大后可以「保存到…」（系统文件对话框）。

## 为什么不"一键分享到微信"

桌面端没有官方通道：微信开放平台的分享能力只给移动 App / 网站 / 小程序，
都要企业主体审核；Linux 上也没有能调起微信分享的协议。所以做的是**海报**——
玩家自己发，海报会留在聊天记录里，二次传播的寿命比一条链接长得多。

## 海报长什么样

- 上面 1080×1080：这一局的结算画面（引擎自己渲染、中心裁成方图，不含桌面/HUD 之外的东西）；
- 下面 1080×360（墨色条）：`牌搭子`（朱雀仿宋）+ 一行结果（`苏苏 · 自摸 · 3 番`）；
- 右下角二维码，指向 <https://yinguobing.cn/tools/paidazi/>。

文案里只有产品名和二维码（用户 2026-11-21 的要求），不写介绍、不出现「麻将」二字。

## 文件落在哪

`$XDG_DATA_HOME/paidazi/share/战绩-<时间戳>.png`（默认 `~/.local/share/paidazi/share/`）。
点「保存到…」时用 `zenity --file-selection --save` 让玩家自己挑位置（没装 zenity 就保留默认那份）。

## 代码在哪

- `crates/majiang-app/src/share.rs`：拼图（裁方图、信息条、字体、二维码）+ 落盘 + 另存对话框；
- `crates/majiang-app/src/share_ui.rs`：一局结束→倒计时 1.2 秒→截图→右下角卡片→放大层→保存；
- 点命中的矩形来自 `ComputedNode`（bevy 算好的布局），不手推坐标。

## 验收

- 单测：`cargo test --release -p majiang-app --lib share`（海报尺寸、二维码、结果行、目录）；
- 冒烟：`MJ3D_AUTOSTART=1 MJ3D_AUTOPLAY=1 MJ3D_AI_DELAY_MS=0` 跑到一局结束，
  日志出现「战绩海报：…png」并在 `$XDG_DATA_HOME/paidazi/share/` 找到文件；
- 手工再生一张看效果：`cargo run --release -p majiang-app --example poster -- 输入.png 输出.png`。
