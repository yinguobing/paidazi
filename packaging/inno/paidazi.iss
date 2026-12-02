; Windows 安装包（Inno Setup 6）。由 .github/workflows/release.yml 调用：
;   ISCC.exe /DMyAppVersion=0.2.0 /DMyAppDir=<打包好的目录> /DMyOutDir=<dist> paidazi.iss
;
; 为什么是"每用户安装"（PrivilegesRequired=lowest）：游戏不需要管理员权限，
; 装到 %LOCALAPPDATA%\Programs\Paidazi，不弹 UAC，卸载项也留在同一个地方。
; 想要全机安装的话把 DefaultDirName 改成 {autopf}\Paidazi、PrivilegesRequired=admin。
;
; 界面语言：简体中文（中文 Windows 自动选中），英文留给其他系统。见 [Languages]。
;
; 注意：**没有代码签名**，所以首次运行会有 SmartScreen 的"未知发布者"提示。
; 这一步只能靠证书解决，不是安装器能绕过去的。

#define MyAppName "牌搭子"
#define MyAppNameEn "Paidazi"

; 三个可以在命令行覆盖（ISCC /DName=Value）。**必须带 #ifndef**：
; 重复 #define 同名符号，ISCC 会直接报错退出（第一次就是这么失败的）。
#ifndef MyAppVersion
  #define MyAppVersion "0.0.0"
#endif
#ifndef MyAppDir
  #define MyAppDir "..\..\dist\paidazi"
#endif
#ifndef MyOutDir
  #define MyOutDir "..\..\dist"
#endif

[Setup]
; AppId 决定"同一个程序"的身份：升级时靠它认旧版本，**永远不要改**。
AppId={{6F1B2A8C-77E4-4C1B-9C2F-1D3A5B7E9F01}
AppName={#MyAppName}
AppVerName={#MyAppName} {#MyAppVersion}
AppVersion={#MyAppVersion}
AppPublisher=尹国冰
AppPublisherURL=https://yinguobing.cn
AppSupportURL=https://yinguobing.cn
DefaultDirName={localappdata}\Programs\{#MyAppNameEn}
DefaultGroupName={#MyAppName}
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
; 按系统界面语言自动选中文/英文，不弹语言选择框
LanguageDetectionMethod=uilanguage
OutputDir={#MyOutDir}
OutputBaseFilename=paidazi-{#MyAppVersion}-win64-setup
SetupIconFile=..\..\assets\icons\icon.ico
UninstallDisplayIcon={app}\paidazi.exe
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0

[Languages]
; Inno 官方只带英文（Default.isl），中文是社区维护的语言包，和本文件放在一起提交，
; 这样 CI（choco 现装 Inno）和本机打包都不依赖外网。出处与许可见
; `LICENSE-ChineseSimplified.txt`（MIT，版权是对方的，不适用本仓库的 MIT）。
; 中文排第一：检测不出系统语言时就用它 —— 玩家绝大多数是中文 Windows。
Name: "chinesesimplified"; MessagesFile: "ChineseSimplified.isl"
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[Files]
Source: "{#MyAppDir}\*"; DestDir: "{app}"; Flags: recursesubdirs createallsubdirs ignoreversion

[Icons]
Name: "{autoprograms}\{#MyAppName}"; Filename: "{app}\paidazi.exe"
Name: "{autodesktop}\{#MyAppName}"; Filename: "{app}\paidazi.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\paidazi.exe"; Description: "{cm:LaunchProgram,{#MyAppName}}"; Flags: nowait postinstall skipifsilent
