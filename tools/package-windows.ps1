# 在 **Windows 机器**上打 windows 包（安装器 + 便携 zip）。
#
# 2026-11-22 起 Windows 不再走 CI（GitHub Actions 额度换成"只编 macOS"），
# 发版时在 Windows 机器上跑这一条。
#
# 为什么要在 Windows 上打包：exe 图标要靠 MSVC 资源段（build.rs → winresource），
# 安装器是 Inno Setup 的 ISCC.exe —— 两者都只在 Windows 上跑。Linux 上交叉编出来的
# windows-gnu 版本能运行，但不是同一套产物，也不建议混着发。
#
# 用法（PowerShell，仓库根目录）：
#     powershell -ExecutionPolicy Bypass -File tools\package-windows.ps1
#     powershell -ExecutionPolicy Bypass -File tools\package-windows.ps1 -SkipBuild
#
# 需要：Rust（MSVC 工具链）、可选 Inno Setup 6（没有就只出 zip）。
param(
    [switch]$SkipBuild
)

$ErrorActionPreference = "Stop"
$root = Split-Path -Parent (Split-Path -Parent $MyInvocation.MyCommand.Path)
Set-Location $root

$ver = (Select-String -Path Cargo.toml -Pattern '^version = "(.*)"' | Select-Object -First 1).Matches.Groups[1].Value
$name = "paidazi-$ver-windows-x86_64"
$out = "dist\$name"
$rel = "dist"

Write-Host "==> 版本 $ver"

if (-not $SkipBuild) {
    Write-Host "==> 编译（dist profile：薄 LTO，慢一点但小 20%）"
    cargo build --profile dist -p majiang-app
    if ($LASTEXITCODE -ne 0) { throw "编译失败" }
}

Write-Host "==> 组装 $out"
if (Test-Path $out) { Remove-Item -Recurse -Force $out }
New-Item -ItemType Directory -Force -Path "$out\assets" | Out-Null

# 只拷游戏真会读的素材（清单由 tools/asset-manifest.py 生成；这里不跑 python，
# 直接读现成的 assets.manifest，缺失就退回全量拷贝）
if (Test-Path "assets.manifest") {
    # 显式 UTF8：清单里有中文文件名，PS 5.1 默认按 ANSI 读会乱码
    # 循环变量叫 $entry（以前叫 $rel，会把上面的 dist 目录变量覆盖掉，
    # zip 就被写到 assets 的子目录里去，报"路径不存在"）
    Get-Content -Encoding UTF8 "assets.manifest" | ForEach-Object {
        $entry = $_.Trim()
        if (-not $entry) { return }
        # 清单是 tools/asset-manifest.py 生成的，可能比 assets/ 旧（素材改名后就会这样）。
        # 撞上不存在的文件别让整个打包中止：喊一声，跳过这一个。
        if (-not (Test-Path -LiteralPath "assets\$entry")) {
            Write-Warning "清单里的素材不存在：$entry（重跑 tools/asset-manifest.py）"
            return
        }
        $dst = Join-Path "$out\assets" $entry
        New-Item -ItemType Directory -Force -Path (Split-Path -Parent $dst) | Out-Null
        Copy-Item -LiteralPath "assets\$entry" $dst
    }
} else {
    Write-Warning "没有 assets.manifest，全量拷素材（包会大几 MB）"
    Copy-Item -Recurse -Force "assets\*" "$out\assets\"
    Remove-Item -Recurse -Force "$out\assets\faces\svg", "$out\assets\fonts\src" -ErrorAction SilentlyContinue
}

Copy-Item "target\dist\paidazi.exe" "$out\"
Copy-Item "assets\NOTICE.md" "$out\NOTICE.md"
Copy-Item "packaging\user\先看这个.txt" "$out\先看这个.txt"
Copy-Item "packaging\user\安装-Windows.png" "$out\安装-Windows.png"

Write-Host "==> 便携 zip"
Compress-Archive -Path $out -DestinationPath "$rel\$name.zip" -Force
$zipHash = (Get-FileHash "$rel\$name.zip" -Algorithm SHA256).Hash.ToLower()
"$zipHash  $name.zip" | Out-File -Encoding ascii "$rel\$name.zip.sha256"

Write-Host "==> 安装包（Inno Setup）"
$iscc = @(
    "C:\Program Files (x86)\Inno Setup 6\ISCC.exe",
    "C:\Program Files\Inno Setup 6\ISCC.exe",
    # winget 装的 Inno 默认落在用户目录下
    (Join-Path $env:LOCALAPPDATA "Programs\Inno Setup 6\ISCC.exe")
) | Where-Object { Test-Path $_ } | Select-Object -First 1
if ($iscc) {
    & $iscc "/DMyAppVersion=$ver" "/DMyAppDir=$root\$out" "/DMyOutDir=$root\$rel" "packaging\inno\paidazi.iss"
    if ($LASTEXITCODE -ne 0) { throw "ISCC 失败" }
    $setup = "$rel\paidazi-$ver-win64-setup.exe"
    $setupHash = (Get-FileHash $setup -Algorithm SHA256).Hash.ToLower()
    "$setupHash  $(Split-Path -Leaf $setup)" | Out-File -Encoding ascii "$setup.sha256"
} else {
    Write-Warning "没找到 Inno Setup 6，只出了便携 zip（装一个再跑就能出安装包）"
}

Get-ChildItem "$rel\paidazi-$ver-*" | ForEach-Object { "{0,8:N1} MB  {1}" -f ($_.Length/1MB), $_.Name }
