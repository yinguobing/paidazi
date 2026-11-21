# 分发：本地构建 → OSS（可选 CDN）

**为什么不在 GitHub 上打 release 了**：Bevy 在 GitHub runner 上从零编一次 15 分钟起，
而我们只是要一个 Linux 包；本地 `tools/publish.sh` 两分钟出包。CI（`.github/workflows/ci.yml`）
仍然是"干净机器能编出来"的冒烟闸门，`release.yml` 只在需要 **macOS 包**时才手动跑
（Linux 上交叉编不了 macOS）。

## 一条命令

```bash
# 只出包 + 写清单（不上传）
tools/publish.sh

# 出包并上传到你自己的 bucket
OSS_BUCKET=你的bucket OSS_PREFIX=releases tools/publish.sh

# bucket 是公共读，想直接拿公开链接
OSS_PUBLIC=1 OSS_BUCKET=... tools/publish.sh
```

产物：

```
dist/releases/majiang-3d-0.2.0-linux-x86_64.tar.gz   49 MB
dist/releases/SHA256SUMS.txt
dist/releases/latest.json                            版本 / 大小 / sha256 / 日期
```

包里带 `NOTICE.md`（素材许可要求随二进制走）和 `assets/`，不含仓库里才需要的
`faces/svg`、`fonts/src`。

## Windows：两种产物

Windows 包**必须在 Windows 上打**（exe 图标要用 MSVC 资源段，安装器是 Inno Setup 的
ISCC.exe）。两条路：

- **CI（默认）**：`gh workflow run release` → artifact 里两个文件
  - `majiang-3d-0.2.0-win64-setup.exe`（安装器，开始菜单 + 卸载，每用户安装不弹 UAC）
  - `majiang-3d-0.2.0-windows-x86_64.zip`（便携）
  各自带 `.sha256`。私有仓库的 artifact 只有成员能下。
- **本机 Windows**：`powershell -ExecutionPolicy Bypass -File tools\package-windows.ps1`
  （需要 Rust MSVC 工具链；装了 Inno Setup 6 就出安装器，没装只出 zip）。

**没有代码签名**：无论哪种格式，首次运行都会有 SmartScreen 的"未知发布者"提示，
要点"更多信息 → 仍要运行"。这只能靠证书解决。

## 第一次用要先配 ossutil

```bash
# 装（不需要 sudo）
curl -o ossutil.zip https://gosspublic.alicdn.com/ossutil/v2/2.4.1/ossutil-2.4.1-linux-amd64.zip
unzip ossutil.zip && sudo mv ossutil-2.4.1-linux-amd64/ossutil /usr/local/bin/  # 或放 ~/.local/bin

# 配一个**只够读写这个 bucket** 的 RAM 子账号
ossutil config
```

## 公共读 / 私有：这里有个合规前提

国内公开提供游戏下载属于网络出版，需要版号（棋牌类尤其严）。所以：

- **给朋友试玩**：bucket 保持**私有**，用预签名链接（默认最长 7 天）：
  ```bash
  ossutil presign oss://bucket/releases/latest.json --expires-duration 7d
  ossutil presign oss://bucket/releases/majiang-3d-0.2.0-linux-x86_64.tar.gz --expires-duration 7d
  ```
- **以后真要公开**：先把版号/发行路径理清楚，再考虑 `public-read` 或者前面挂 CDN。

## 缓存策略

| 路径 | Cache-Control | 原因 |
|---|---|---|
| `releases/majiang-3d-<版本>-*.tar.gz` | `max-age=31536000, immutable` | 文件名带版本，永不失效 |
| `releases/latest.json` | `no-cache` | 更新检查/清单必须实时 |
| `SHA256SUMS.txt` | 长缓存 | 跟着版本走 |

传完记得在 CDN 控制台刷新 `releases/` 目录（如果挂了 CDN）。

Windows/macOS 的产物不是本机打的，用通用上传脚本一起发：

```bash
OSS_BUCKET=你的bucket tools/upload-oss.sh dist/releases/*.zip dist/releases/*.exe
```

## 更新检查（以后）

`latest.json` 就是给"检查更新"用的：客户端 GET 一次，比对版本号即可，不需要服务器。
现在暂缓（私有试玩阶段没有"新版要推给谁"）。
