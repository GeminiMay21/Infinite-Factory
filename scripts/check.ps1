# 质量门禁：每个阶段提交前必须全绿。
#
# 用法：
#   .\scripts\check.ps1              # 全部检查（默认联网，cargo 可拉依赖）
#   .\scripts\check.ps1 -Offline     # 只用本地缓存
#   .\scripts\check.ps1 -SkipRust    # 只查前端
#   .\scripts\check.ps1 -SkipFrontend
#
# 依赖：
#   - MSVC 工具链（默认）或 MSYS2 + GNU 工具链
#   - rustfmt / clippy：rustup component add rustfmt clippy
#   - pnpm（或 corepack）
param(
    [switch]$Offline,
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

function Invoke-Pnpm {
    param([Parameter(ValueFromRemainingArguments = $true)][string[]]$Arguments)
    if (Get-Command pnpm -ErrorAction SilentlyContinue) {
        & pnpm @Arguments
    }
    else {
        & corepack pnpm @Arguments
    }
}

try {
    . (Join-Path $PSScriptRoot "env.ps1")

    $cargoFlags = @()
    if ($Offline) { $cargoFlags += "--offline" }

    if (-not $SkipRust) {
        cargo fmt --version 2>&1 | Out-Null
        if ($LASTEXITCODE -ne 0) {
            throw "rustfmt 未安装：rustup component add rustfmt"
        }
        cargo clippy --version 2>&1 | Out-Null
        if ($LASTEXITCODE -ne 0) {
            throw "clippy 未安装：rustup component add clippy"
        }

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
        if (-not (Get-Command pnpm -ErrorAction SilentlyContinue) -and -not (Get-Command corepack -ErrorAction SilentlyContinue)) {
            throw "缺少 pnpm 与 corepack：请先安装 Node.js 24+。"
        }
        if (-not (Test-Path (Join-Path $root "node_modules"))) {
            throw "缺少 node_modules：先运行 pnpm install。"
        }

        Write-Host "== pnpm typecheck ==" -ForegroundColor Cyan
        Invoke-Pnpm typecheck 2>&1 | Out-Host
        Assert-Exit "pnpm typecheck"

        Write-Host "== pnpm build ==" -ForegroundColor Cyan
        Invoke-Pnpm build 2>&1 | Out-Host
        Assert-Exit "pnpm build"
    }

    Write-Host ""
    Write-Host "全部通过" -ForegroundColor Green
}
finally {
    Pop-Location
}
