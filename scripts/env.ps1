# 将 MSYS2 的 mingw64 工具链加入当前会话 PATH。
# Rust 的 x86_64-pc-windows-gnu 目标需要 gcc / windres / dlltool：
#   - gcc     : 编译 rusqlite 等 bundled C 依赖
#   - windres : 编译 tauri-build 的图标资源（Windows .rc）
# 注意：必须用 mingw64（MSVCRT），不能用 ucrt64 —— Rust gnu 目标链接的是 msvcrt.dll。
param(
    [string]$MingwBin = $(if ($env:IF_MINGW_BIN) { $env:IF_MINGW_BIN } else { "C:\msys64\mingw64\bin" })
)

if (-not (Test-Path (Join-Path $MingwBin "gcc.exe"))) {
    throw "找不到 MSYS2 mingw64 工具链：$MingwBin\gcc.exe。请确认 MSYS2 已安装，或用 IF_MINGW_BIN 指定路径。"
}

if (($env:PATH -split ';') -notcontains $MingwBin) {
    $env:PATH = "$MingwBin;$env:PATH"
}

$gcc = & (Join-Path $MingwBin "gcc.exe") -dumpversion
Write-Verbose "MSYS2 mingw64 ready (gcc $gcc): $MingwBin"
