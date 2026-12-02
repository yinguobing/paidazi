# 让搭子说话：两个 Key

牌桌上的三个人默认是哑的。要他们开口需要两个 Key：**DeepSeek 写台词**，
**阿里百炼把台词念出来**。

- 都不配 —— 牌照打，牌名照念（预生成音频），只是没人跟你说话
- 只配 DeepSeek —— 有字幕，没声音
- 两个都配 —— 有字幕也有声音

## 平台那一步：去站上看

怎么注册、怎么实名、在哪儿复制、报错怎么对，写在两篇独立文档里（对任何调这两个
平台的项目都适用，不限本作）：

- DeepSeek：<https://yinguobing.cn/help/deepseek-api-key.html>
- 阿里云百炼：<https://yinguobing.cn/help/bailian-api-key.html>

## 游戏里这一步

三种填法，任选：

1. **首次启动的引导** —— 第 2 步填 DeepSeek，第 3 步填百炼
2. **设置 →「接口 Key」** —— 跳过引导之后从第 2 步补配，右栏会直接写「缺 DeepSeek」
   或「缺百炼」
3. **直接放文件**（权限建议 600）：

   ```
   ~/.config/paidazi/deepseek.key     # sk-...
   ~/.config/paidazi/dashscope.key    # sk-...
   ```

   Windows 上是 `%APPDATA%\paidazi\`。环境变量 `DEEPSEEK_API_KEY` /
   `DASHSCOPE_API_KEY` 优先级更高。

## 怎么知道配没配上

右上角两个小图标：气泡是 DeepSeek，声波是百炼，亮着就是通。设置页那一行也能看到
「已配置 / 未配置 / 缺 DeepSeek / 缺百炼」。

## 排查

| 现象 | 原因 |
|---|---|
| 设置里写「API Key 无效」 | Key 抄错或已删除；重新建一个 |
| 有字幕没声音 | 只配了 DeepSeek，百炼没配 |
| 一句都不说 | 设置里「牌搭子说话」被关了，或两个 Key 都缺 |
| 声音断断续续 | 网络抖，合成超时的那句会被丢掉 |

## 花钱

台词很短（14 字以内），DeepSeek 那侧几乎不花钱，主要开销在合成语音。
Key 等于账户，别发群里、别打进安装包；要给别人用就单独建一个，出事吊销它。
