# 工具链注入。
#
# 默认走 MSVC：需要 Visual Studio Build Tools（含 MSVC v143+ 与 Windows SDK）。
# 只有在显式切换到 GNU 工具链时才需要 MSYS2 的 mingw64（gcc / windres / dlltool）。
#
# 用法：
#   . .\scripts\env.ps1            # 按当前 rustup 工具链自动选择
#   . .\scripts\env.ps1 -Gnu       # 强制注入 MSYS2（使用 gnu 工具链时）
param(
    [switch]$Gnu,
    [string]$MingwBin = $(if ($env:IF_MINGW_BIN) { $env:IF_MINGW_BIN } else { "C:\msys64\mingw64\bin" })
)

$active = (& rustup show active-toolchain 2>$null) -split '\s+' | Select-Object -First 1
$useMingw = $Gnu -or ($active -like "*windows-gnu*")

# 把 npm 全局 bin 注入 PATH，让 pnpm / tauri CLI 可直接调用。
$npmPrefix = (& npm config get prefix 2>$null)
if ($npmPrefix -and (Test-Path (Join-Path $npmPrefix "pnpm.cmd")) -and (($env:PATH -split ';') -notcontains $npmPrefix)) {
    $env:PATH = "$npmPrefix;$env:PATH"
}

if (-not $useMingw) {
    # MSVC：rustc 会自动通过注册表/vswhere 找 link.exe，这里只做可读性检查。
    $vswhere = Join-Path ${env:ProgramFiles(x86)} "Microsoft Visual Studio\Installer\vswhere.exe"
    $vsPath = $null
    if (Test-Path $vswhere) {
        $vsPath = & $vswhere -latest -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath 2>$null
    }
    if (-not $vsPath) {
        throw "未检测到 MSVC 生成工具。请安装 Visual Studio Build Tools 2022+，勾选「使用 C++ 的桌面开发」（MSVC 与 Windows SDK）。"
    }

    $link = Get-ChildItem (Join-Path $vsPath "VC\Tools\MSVC") -Recurse -Filter "link.exe" -ErrorAction SilentlyContinue |
        Select-Object -First 1
    if (-not $link) {
        throw "找到 Visual Studio 但缺少链接器 link.exe：$vsPath"
    }
    Write-Verbose "MSVC ready: $vsPath (link: $($link.FullName))"
    return
}

if (-not (Test-Path (Join-Path $MingwBin "gcc.exe"))) {
    throw "使用 GNU 工具链需要 MSYS2 mingw64（$MingwBin\gcc.exe）。请安装 MSYS2，或用 IF_MINGW_BIN 指定路径。"
}

if (($env:PATH -split ';') -notcontains $MingwBin) {
    $env:PATH = "$MingwBin;$env:PATH"
}

$gcc = & (Join-Path $MingwBin "gcc.exe") -dumpversion
Write-Verbose "MSYS2 mingw64 ready (gcc $gcc): $MingwBin"
