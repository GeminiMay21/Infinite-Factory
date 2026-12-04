# 启动开发环境：注入 MSYS2 工具链 → 交给 Tauri CLI。
# 首次运行前请确认：rustup toolchain list 里有 stable-x86_64-pc-windows-gnu
. (Join-Path $PSScriptRoot "env.ps1")

Push-Location (Split-Path -Parent $PSScriptRoot)
try {
    pnpm tauri dev
}
finally {
    Pop-Location
}
