# 质量门禁：每个阶段提交前必须全绿。
#
# 用法：
#   .\scripts\check.ps1              # 离线跑全部检查（默认）
#   .\scripts\check.ps1 -Online      # 允许访问 crates.io
#   .\scripts\check.ps1 -SkipRust    # 只查前端
#   .\scripts\check.ps1 -SkipFrontend
#
# 依赖的 Rust 组件（缺一不可）：
#   rustup component add rustfmt clippy --toolchain stable-x86_64-pc-windows-gnu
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

function Assert-Command([string]$Command, [string]$Hint) {
    if (-not (Get-Command $Command -ErrorAction SilentlyContinue)) {
        throw "缺少命令 $Command。$Hint"
    }
}

try {
    . (Join-Path $PSScriptRoot "env.ps1")

    $cargoFlags = @()
    if (-not $Online) { $cargoFlags += "--offline" }

    if (-not $SkipRust) {
        # 组件缺失时给出一行可执行的修复命令，而不是让 cargo 抛一段难懂的错。
        cargo fmt --version 2>&1 | Out-Null
        if ($LASTEXITCODE -ne 0) {
            throw "rustfmt 未安装：rustup component add rustfmt --toolchain stable-x86_64-pc-windows-gnu"
        }
        cargo clippy --version 2>&1 | Out-Null
        if ($LASTEXITCODE -ne 0) {
            throw "clippy 未安装：rustup component add clippy --toolchain stable-x86_64-pc-windows-gnu"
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
        Assert-Command "pnpm" "请安装 pnpm 10+（corepack enable pnpm），并确认 pnpm install 已完成。"
        if (-not (Test-Path (Join-Path $root "node_modules"))) {
            throw "缺少 node_modules：先运行 pnpm install（离线环境无法安装，需联网）。"
        }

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
