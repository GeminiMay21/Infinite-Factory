# 工具链注入（GNU / MinGW-w64）。
#
# 本项目默认使用 `stable-x86_64-pc-windows-gnu`：
#   - gcc / windres / dlltool 由 WinLibs（winget 安装）或 MSYS2 提供；
#   - WebView2 使用动态 `WebView2Loader.dll`（见 assets/）。
#
# 用法：
#   . .\scripts\env.ps1
#   . .\scripts\env.ps1 -MingwBin "C:\msys64\mingw64\bin"
param(
    [string]$MingwBin = $env:IF_MINGW_BIN
)

$ErrorActionPreference = "Stop"

function Find-MingwBin {
    param([string]$Explicit)

    $candidates = New-Object System.Collections.Generic.List[string]
    if ($Explicit) { $candidates.Add($Explicit) }

    $packages = Join-Path $env:LOCALAPPDATA "Microsoft\WinGet\Packages"
    if (Test-Path $packages) {
        Get-ChildItem $packages -Directory -Filter "BrechtSanders.WinLibs*" -ErrorAction SilentlyContinue |
            ForEach-Object { $candidates.Add((Join-Path $_.FullName "mingw64\bin")) }
    }

    foreach ($path in @("C:\msys64\mingw64\bin", "C:\msys2\mingw64\bin", "C:\mingw64\bin", "C:\w64devkit\bin")) {
        $candidates.Add($path)
    }

    foreach ($candidate in $candidates) {
        if ((Test-Path (Join-Path $candidate "gcc.exe")) -and
            (Test-Path (Join-Path $candidate "windres.exe")) -and
            (Test-Path (Join-Path $candidate "dlltool.exe"))) {
            return (Resolve-Path $candidate).Path
        }
    }
    throw "未找到 MinGW-w64（需要 gcc/windres/dlltool）。请先运行：winget install BrechtSanders.WinLibs.POSIX.UCRT"
}

$mingw = Find-MingwBin -Explicit $MingwBin
if (($env:PATH -split ';') -notcontains $mingw) {
    $env:PATH = "$mingw;$env:PATH"
}
$env:IF_MINGW_BIN = $mingw

if (-not (Get-Command gcc -ErrorAction SilentlyContinue)) {
    throw "MinGW 已定位但 gcc 不可用：$mingw"
}

# 校验 rustup 的 GNU 工具链与组件。
$toolchains = ((& rustup toolchain list 2>$null) -join "`n")
if ($toolchains -notmatch "stable-x86_64-pc-windows-gnu") {
    throw "未安装 GNU Rust 工具链。请运行：rustup toolchain install stable-x86_64-pc-windows-gnu"
}

Write-Host "MinGW ready: $mingw" -ForegroundColor DarkGray
Write-Host "Rust toolchain: stable-x86_64-pc-windows-gnu" -ForegroundColor DarkGray
