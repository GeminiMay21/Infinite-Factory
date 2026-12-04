# 质量门禁：P0 起每个阶段提交前必须全绿。
#
# 用法：
#   .\scripts\check.ps1              # 离线跑全部检查（默认）
#   .\scripts\check.ps1 -Online      # 允许访问 crates.io
#   .\scripts\check.ps1 -SkipRust    # 只查前端
#   .\scripts\check.ps1 -SkipFrontend
param(
    [switch]$Online,
    [switch]$SkipRust,
    [switch]$SkipFrontend
)

$root = Split-Path -Parent $PSScriptRoot
Push-Location $root

function Assert-Exit([string]$What) {
    if ($LASTEXITCODE -ne 0) {
        throw "$What 未通过（exit=$LASTEXITCODE）"
    }
}

try {
    . (Join-Path $PSScriptRoot "env.ps1")

    $cargoFlags = @()
    if (-not $Online) { $cargoFlags += "--offline" }

    if (-not $SkipRust) {
        Write-Host "== cargo fmt ==" -ForegroundColor Cyan
        cargo fmt --all -- --check 2>&1 | Out-Host
        Assert-Exit "cargo fmt"

        Write-Host "== cargo clippy ==" -ForegroundColor Cyan
        cargo clippy --workspace --all-targets @cargoFlags -- -D warnings 2>&1 | Out-Host
        Assert-Exit "cargo clippy"

        Write-Host "== cargo test ==" -ForegroundColor Cyan
        cargo test --workspace @cargoFlags 2>&1 | Out-Host
        Assert-Exit "cargo test"
    }

    if (-not $SkipFrontend) {
        Write-Host "== pnpm typecheck ==" -ForegroundColor Cyan
        pnpm typecheck 2>&1 | Out-Host
        Assert-Exit "pnpm typecheck"

        Write-Host "== pnpm build ==" -ForegroundColor Cyan
        pnpm build 2>&1 | Out-Host
        Assert-Exit "pnpm build"
    }

    Write-Host ""
    Write-Host "全部通过" -ForegroundColor Green
}
finally {
    Pop-Location
}
