<#
.SYNOPSIS
    通过便携版 slu.exe quit 优雅退出 Harbor Lite 并确认所有进程已完全退出。
.DESCRIPTION
    仅调用 <DistDir>\slu.exe quit（走独立管道 harbor-lite），
    并仅检测位于便携目录下的 Harbor Lite 进程（seelen-ui.exe、slu-service.exe），
    绝不触碰或影响商店版 Seelen UI。
#>
[CmdletBinding()]
param(
    [string]$DistDir = "",
    [int]$TimeoutSeconds = 10
)

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"

function Resolve-DefaultDistDir {
    $parentDir = Split-Path -Parent $PSScriptRoot
    foreach ($candidate in @((Join-Path $parentDir "dist"), $parentDir, $PSScriptRoot)) {
        if ((Test-Path -LiteralPath (Join-Path $candidate "slu.exe")) -or (Test-Path -LiteralPath (Join-Path $candidate "seelen-ui.exe"))) {
            return $candidate
        }
    }
    return (Join-Path $parentDir "dist")
}

function Get-CanonicalPath {
    param([Parameter(Mandatory)][string]$Path)
    return [System.IO.Path]::GetFullPath($Path).TrimEnd('\')
}

function Get-HarborLiteProcesses {
    param([Parameter(Mandatory)][string]$NormalizedDistDir)
    $prefix = "$NormalizedDistDir\"
    $procs = @(Get-CimInstance -ClassName Win32_Process -Filter "Name='seelen-ui.exe' OR Name='slu-service.exe'" -ErrorAction SilentlyContinue)
    return @($procs | Where-Object {
        -not [string]::IsNullOrWhiteSpace($_.ExecutablePath) -and
        $_.ExecutablePath.StartsWith($prefix, [System.StringComparison]::OrdinalIgnoreCase)
    })
}

if ([string]::IsNullOrWhiteSpace($DistDir)) {
    $DistDir = Resolve-DefaultDistDir
}

$distFull = Get-CanonicalPath -Path $DistDir
$sluExe = Join-Path $distFull "slu.exe"

$running = @(Get-HarborLiteProcesses -NormalizedDistDir $distFull)
if ($running.Count -eq 0) {
    Write-Host "[Harbor Lite] 当前没有运行中的 Harbor Lite 进程（0 个残留）。" -ForegroundColor Green
    exit 0
}

if (-not (Test-Path -LiteralPath $sluExe)) {
    Write-Host "[错误] 未找到便携版 CLI：$sluExe，无法发送优雅退出指令。" -ForegroundColor Red
    exit 1
}

Write-Host "[Harbor Lite] 正在调用便携版 CLI 优雅退出：$sluExe quit" -ForegroundColor Cyan
$cliOutput = & $sluExe quit 2>&1
$cliExitCode = $LASTEXITCODE
if ($cliOutput) {
    $cliOutput | ForEach-Object { Write-Host "  [slu] $_" -ForegroundColor DarkGray }
}
if ($cliExitCode -ne 0) {
    Write-Host "[警告] slu.exe quit 返回非零退出码（$cliExitCode），将继续确认进程退出状态..." -ForegroundColor Yellow
}

# 轮询等待 Harbor Lite 主程序与后台服务完全退出
$deadline = (Get-Date).AddSeconds([Math]::Max(1, $TimeoutSeconds))
$remaining = @(Get-HarborLiteProcesses -NormalizedDistDir $distFull)
while ($remaining.Count -gt 0 -and (Get-Date) -lt $deadline) {
    Start-Sleep -Milliseconds 250
    $remaining = @(Get-HarborLiteProcesses -NormalizedDistDir $distFull)
}

if ($remaining.Count -gt 0) {
    Write-Host "[错误] 等待 ${TimeoutSeconds} 秒后仍有 $($remaining.Count) 个 Harbor Lite 进程未退出：" -ForegroundColor Red
    foreach ($p in $remaining) {
        Write-Host ("  - PID {0} | {1} | {2}" -f $p.ProcessId, $p.Name, $p.ExecutablePath) -ForegroundColor Red
    }
    exit 1
}

Write-Host "[Harbor Lite] 优雅退出完成！已确认 0 个 Harbor Lite 进程残留。" -ForegroundColor Green
exit 0
