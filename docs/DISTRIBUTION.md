# 分发：GitHub Release（云端）／ OSS（本地，可选）

**2026-11-28 起主路是云端**：仓库转公开之后，公开仓库的标准 runner 不计分钟数，
所以三平台全在 Actions 里编、直接挂到 GitHub Release —— 一条 tag 推送就发完版，
不需要在本地占着机器。本地 `tools/publish.sh` 走 OSS 那套仍然留着，当备用/自测用
（也适合发给"没有 GitHub 账号"的人）。

```bash
git tag -a v0.15.1 -m "牌搭子 0.15.1" && git push origin v0.15.1
# → .github/workflows/release.yml：Linux / Windows / macOS 三路并行编包，
#   完了建 Release 并把 tar.gz / zip / setup.exe / SHA256SUMS.txt 挂上去
```

两个要点：**Linux 钉在 ubuntu-22.04**（runner 的 glibc 就是产物下限，用 24.04 编的
包在 Ubuntu 22.04 上直接 "GLIBC_2.39 not found"），**tag 必须和 `Cargo.toml` 的
版本号对上**（publish 那步会核，对不上就停）。

---
## 旧的分工：本地构建 → OSS

**2026-11-22 定的**（当时 GitHub Actions 额度快用完了；现在不再是限制）：

| 平台 | 在哪打 | 命令 | 产物 |
|---|---|---|---|
| Linux | **本地** | `tools/package-linux.sh` | `.tar.gz`（便携）+ **`.deb`**（安装包） |
| Windows | **Windows 机器上** | `powershell -File tools\package-windows.ps1` | `paidazi-<版本>-win64-setup.exe` + `.zip` |
| macOS | **云端**（唯一） | `gh workflow run release` | `paidazi-<版本>-macos-{arm64,x86_64}.zip` |

macOS 只能借 runner：Linux 上交叉编不了（要 Apple SDK）。Linux/Windows 在两分钟到十几分钟
之间，本地打完直接上传，不占额度。`ci.yml` 仍然是"干净机器能编出来"的冒烟闸门。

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
dist/releases/paidazi-<版本>-linux-x86_64.tar.gz   47 MB   便携（解压即用）
dist/releases/paidazi-<版本>-linux-amd64.deb       33 MB   安装包（图标 + 应用菜单 + 卸载）
dist/releases/SHA256SUMS.txt
dist/releases/latest.json                           版本 / 大小 / sha256 / 日期
```

## Linux 安装包（.deb）

`tools/package-linux.sh` 打完 tar.gz 会顺手调 `tools/make-deb.sh`，布局是：

```
/opt/paidazi/                       程序 + assets（Bevy 按"exe 同目录下的 assets"找资源）
/usr/bin/paidazi  →  /opt/paidazi/paidazi
/usr/share/applications/paidazi.desktop     ← 应用菜单里那一项
/usr/share/icons/hicolor/*/apps/paidazi.png ← 从 16 到 1024 七档
/usr/share/doc/paidazi/              版权、素材许可、给玩家的说明
```

为什么非要做成包：Linux 的"任务栏图标 + 应用菜单"不是程序自己画的 —— 桌面环境拿窗口的
app_id（`paidazi`）去 `/usr/share/applications` 找同名 `.desktop`，再按 `Icon=` 去 hicolor
图标主题找图。这三样必须装进系统目录才生效，纯 tar.gz 永远做不到。免 sudo 的替代方案是
`tools/install-linux.sh dist/paidazi`（装到 `~/.local`）。

`Depends` 不是手写的：`make-deb.sh` 从二进制的动态符号里读出它要的**最高 GLIBC 版本**
（`objdump -T | grep GLIBC_2.x`），写进 `libc6 (>= …)`。所以：

- 包只能在 **glibc ≥ 构建机** 的系统上装（现在构建机是 Ubuntu 26.04 / glibc 2.43）；
- 想支持更老的发行版，得在老的容器/发行版里编（`docker run ubuntu:22.04 …`），
  这条没做 —— 需要的时候再说，别手改 `Depends` 骗过 dpkg，那是"装上了跑不起来"。

卸载：`sudo apt remove paidazi`（程序和数据在 `/opt`、`/usr`，用户存档在 `~/.config/majiang-3d`
不会被删）。

包里带 `NOTICE.md`（素材许可要求随二进制走）和 `assets/`，不含仓库里才需要的
`faces/svg`、`fonts/src`。

## Windows：两种产物（本地打）

Windows 包**必须在 Windows 上打**（exe 图标要用 MSVC 资源段，安装器是 Inno Setup 的
ISCC.exe）—— 2026-11-22 起不再走 CI，发版时在 Windows 机器上跑一条：

```powershell
powershell -ExecutionPolicy Bypass -File tools\package-windows.ps1
```

产物（`dist/` 下，各自带 `.sha256`）：

- `paidazi-<版本>-win64-setup.exe`（安装器，开始菜单 + 卸载，每用户安装不弹 UAC）
- `paidazi-<版本>-windows-x86_64.zip`（便携）

需要 Rust MSVC 工具链；装了 Inno Setup 6 就出安装器，没装只出 zip。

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
  ossutil presign oss://bucket/releases/paidazi-<版本>-linux-amd64.deb --expires-duration 7d
  ossutil presign oss://bucket/releases/paidazi-<版本>-linux-x86_64.tar.gz --expires-duration 7d
  ```
- **以后真要公开**：先把版号/发行路径理清楚，再考虑 `public-read` 或者前面挂 CDN。

## 缓存策略

| 路径 | Cache-Control | 原因 |
|---|---|---|
| `releases/paidazi-<版本>-*` | `max-age=31536000, immutable` | 文件名带版本，永不失效 |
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
