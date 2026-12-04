# 验证「关闭窗口后引擎继续运行」（P0 验收项）。
#
# 做法：启动应用 → 等待首个心跳 → 向主窗口发送 WM_CLOSE（等价于点关闭按钮）
#      → 等待若干秒 → 断言进程仍存活、窗口已隐藏、心跳日志继续增长。
#
# 用法：.\scripts\verify-background.ps1
param(
    [string]$ExePath = "target\debug\infinite-factory.exe",
    [int]$BeforeCloseSeconds = 7,
    [int]$AfterCloseSeconds = 9
)

$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
Push-Location $root

$WM_CLOSE = 0x0010

Add-Type @"
using System;
using System.Runtime.InteropServices;
public static class IfWin32 {
    [DllImport("user32.dll", SetLastError = true)]
    public static extern bool PostMessage(IntPtr hWnd, uint Msg, IntPtr wParam, IntPtr lParam);
}
"@

function Write-Step([string]$text) {
    Write-Host "· $text" -ForegroundColor Cyan
}

$exe = (Resolve-Path -LiteralPath $ExePath).Path
$stamp = Get-Date -Format "yyyyMMdd-HHmmss"
$log = Join-Path $env:TEMP "if-verify-$stamp.err.log"

Write-Step "启动：$exe"
$proc = Start-Process -FilePath $exe -PassThru -RedirectStandardError $log -RedirectStandardOutput "$log.out"
Start-Sleep -Seconds $BeforeCloseSeconds

if ($proc.HasExited) {
    throw "进程已退出（exit=$($proc.ExitCode)），日志：$log"
}

$proc.Refresh()
$hwnd = $proc.MainWindowHandle
if ($hwnd -eq [IntPtr]::Zero) {
    throw "未找到主窗口句柄，无法模拟关闭按钮"
}

$linesBefore = @(Get-Content -LiteralPath $log -Encoding UTF8 -ErrorAction SilentlyContinue).Count
Write-Step "窗口句柄 $hwnd，发送 WM_CLOSE（$linesBefore 行日志）"
[void][IfWin32]::PostMessage($hwnd, $WM_CLOSE, [IntPtr]::Zero, [IntPtr]::Zero)

Start-Sleep -Seconds $AfterCloseSeconds

$alive = -not $proc.HasExited
$allLines = @(Get-Content -LiteralPath $log -Encoding UTF8 -ErrorAction SilentlyContinue)
$newLines = @($allLines | Select-Object -Skip $linesBefore)

$hidden = @($newLines | Where-Object { $_ -match "窗口已隐藏到托盘" }).Count -gt 0
$beats = @($newLines | Where-Object { $_ -match "心跳 rev=(\d+)" })
$beatsAfterClose = $beats.Count

$result = [pscustomobject]@{
    进程存活     = $alive
    窗口已隐藏   = $hidden
    关窗后心跳数 = $beatsAfterClose
    日志文件     = $log
}

Write-Host ""
$result | Format-List

$failed = @()
if (-not $alive) { $failed += "进程在关闭窗口后退出了" }
if (-not $hidden) { $failed += "未捕获到隐藏日志" }
if ($beatsAfterClose -lt 1) { $failed += "关窗后没有新的心跳日志" }

if (-not $proc.HasExited) {
    Stop-Process -Id $proc.Id -Force -ErrorAction SilentlyContinue
    Write-Step "已结束测试进程"
}

Pop-Location

if ($failed.Count -gt 0) {
    Write-Host "验证失败：" -ForegroundColor Red
    $failed | ForEach-Object { Write-Host "  - $_" -ForegroundColor Red }
    exit 1
}

Write-Host "验证通过：关窗后引擎仍在运行" -ForegroundColor Green
