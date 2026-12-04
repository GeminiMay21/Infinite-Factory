# 构建并启动游戏。
#
# 为什么不在工作区里直接运行 exe：
#   本仓库所在目录的 ACL 没有授予 AppContainer（WebView2 渲染进程）读取权限，
#   直接从 target\debug 启动会出现 WebView2 0x80070005/0x80000003。
#   安装包会装到 %LOCALAPPDATA%，不受影响；开发时用本脚本把 exe 复制到
#   %LOCALAPPDATA%\InfiniteFactory\run 再启动。
#
# 用法：
#   .\scripts\run.ps1              # debug 构建
#   .\scripts\run.ps1 -Release     # release 构建
#   .\scripts\run.ps1 -DataDir E:\if-data
param(
    [switch]$Release,
    [string]$DataDir
)

$ErrorActionPreference = "Stop"
$root = Split-Path $PSScriptRoot -Parent
. (Join-Path $PSScriptRoot "env.ps1")

Push-Location $root
try {
    $profile = if ($Release) { "release" } else { "debug" }
    $cargoArgs = @("build", "-p", "infinite-factory", "--features", "custom-protocol")
    if ($Release) { $cargoArgs += "--release" }
    & cargo @cargoArgs
    if ($LASTEXITCODE -ne 0) { throw "cargo build 失败（exit $LASTEXITCODE）" }

    $runDir = Join-Path $env:LOCALAPPDATA "InfiniteFactory\run"
    New-Item -ItemType Directory -Path $runDir -Force | Out-Null

    $exe = Join-Path $root "target\$profile\infinite-factory.exe"
    Copy-Item $exe $runDir -Force

    $loader = Join-Path $root "assets\WebView2Loader.dll"
    if (-not (Test-Path $loader)) { throw "缺少 assets\WebView2Loader.dll" }
    Copy-Item $loader $runDir -Force

    if ($DataDir) {
        $env:IF_DATA_DIR = $DataDir
    }

    $target = Join-Path $runDir "infinite-factory.exe"
    Write-Host "启动：$target" -ForegroundColor Cyan
    Start-Process -FilePath $target -WorkingDirectory $runDir
} finally {
    Pop-Location
}
