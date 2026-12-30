<#
.SYNOPSIS
    安全、脱离式启动便携版 Harbor Lite（禁止与商店版 Seelen UI 并发冲突）。
.DESCRIPTION
    1. 并发安全检查：检测当前会话是否有商店版或其他路径的 seelen-ui.exe / slu-service.exe
       正在运行。若检测到并发实例，立即拒绝启动并给出清晰提示（绝不擅自强杀商店版进程）。
    2. 配置初始化/刷新：调用 Seed-HarborLiteConfig.ps1（已初始化时默认以 -UpdateOnly 幂等刷新，
       保留 dock_locked.json 与个人偏好；传入 -ReseedConfig 可从商店版重新同步）。
    3. 脱离终端启动：通过交互会话的 explorer.exe 托管启动 %APPDATA%\com.harbor.seelen-lite\Launch-HarborLite.lnk，
       使 Harbor Lite 脱离调用方 Shell / 后台任务的 Windows Job Object，关闭终端后进程依然稳定常驻。
    4. 通过 Win32_Process 精确核验 <DistDir>\seelen-ui.exe 启动存活与 PID。
#>
[CmdletBinding()]
param(
    [string]$DistDir = "",
    [switch]$ReseedConfig
)

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"

function Resolve-DefaultDistDir {
    $parentDir = Split-Path -Parent $PSScriptRoot
    foreach ($candidate in @((Join-Path $parentDir "dist"), $parentDir, $PSScriptRoot)) {
        if ((Test-Path -LiteralPath (Join-Path $candidate "seelen-ui.exe")) -or (Test-Path -LiteralPath (Join-Path $candidate "slu.exe"))) {
            return $candidate
        }
    }
    return (Join-Path $parentDir "dist")
}

function Get-CanonicalPath {
    param([Parameter(Mandatory)][string]$Path)
    return [System.IO.Path]::GetFullPath($Path).TrimEnd('\')
}

function Get-HarborMainProcesses {
    param([Parameter(Mandatory)][string]$ExeFullPath)
    $procs = @(Get-CimInstance -ClassName Win32_Process -Filter "Name='seelen-ui.exe'" -ErrorAction SilentlyContinue)
    return @($procs | Where-Object {
        -not [string]::IsNullOrWhiteSpace($_.ExecutablePath) -and
        $_.ExecutablePath -ieq $ExeFullPath
    })
}

if ([string]::IsNullOrWhiteSpace($DistDir)) {
    $DistDir = Resolve-DefaultDistDir
}

$distFull = Get-CanonicalPath -Path $DistDir
$distPrefix = "$distFull\"
$exePath = Join-Path $distFull "seelen-ui.exe"
$targetConfigDir = Join-Path $env:APPDATA "com.harbor.seelen-lite"
$launchLnkPath = Join-Path $targetConfigDir "Launch-HarborLite.lnk"

# 1. 并发安全检查：绝不允许商店版 Seelen UI 与 Harbor Lite 同时运行
$allSeelenProcs = @(Get-CimInstance -ClassName Win32_Process -Filter "Name='seelen-ui.exe' OR Name='slu-service.exe'" -ErrorAction SilentlyContinue)
$harborLiteProcs = @()
$otherSeelenProcs = @()

foreach ($proc in $allSeelenProcs) {
    $procPath = $proc.ExecutablePath
    if (-not [string]::IsNullOrWhiteSpace($procPath) -and $procPath.StartsWith($distPrefix, [System.StringComparison]::OrdinalIgnoreCase)) {
        $harborLiteProcs += $proc
    } else {
        $otherSeelenProcs += $proc
    }
}

if ($otherSeelenProcs.Count -gt 0) {
    Write-Host ""
    Write-Host "[安全拦截] 检测到商店版或其他来源的 Seelen UI 正在运行，已拒绝启动 Harbor Lite！" -ForegroundColor Red
    Write-Host "原因：同时运行两套桌面壳层会导致顶栏 AppBar 占位与任务栏接管冲突。" -ForegroundColor Yellow
    foreach ($p in $otherSeelenProcs) {
        $displayPath = if ([string]::IsNullOrWhiteSpace($p.ExecutablePath)) { "<受保护/商店版路径>" } else { $p.ExecutablePath }
        Write-Host ("  - PID {0} | {1} | {2}" -f $p.ProcessId, $p.Name, $displayPath) -ForegroundColor Yellow
    }
    Write-Host "请先通过商店版顶栏退出按钮（或 slu quit）正常退出商店版 Seelen UI，再运行本脚本。" -ForegroundColor Cyan
    exit 1
}

$runningHarborMain = @($harborLiteProcs | Where-Object { $_.Name -ieq "seelen-ui.exe" })
if ($runningHarborMain.Count -gt 0) {
    $pids = ($runningHarborMain | ForEach-Object { $_.ProcessId }) -join ", "
    Write-Host "[Harbor Lite] 便携版 Harbor Lite 已在运行（PID: $pids），无需重复启动。" -ForegroundColor Yellow
    exit 0
}

# 2. 检查便携版主程序是否存在
if (-not (Test-Path -LiteralPath $exePath)) {
    Write-Host "[错误] 未找到便携版主程序：$exePath" -ForegroundColor Red
    Write-Host "请先完成 Release 编译或解压便携发布包至：$distFull" -ForegroundColor Yellow
    exit 1
}

# 3. 确保独立配置目录已初始化并刷新便携快捷方式（已存在时保留 dock_locked.json 与用户配置）
$seedScript = Join-Path $PSScriptRoot "Seed-HarborLiteConfig.ps1"
if (-not (Test-Path -LiteralPath $seedScript)) {
    throw "未找到配置初始化脚本：$seedScript"
}

$seedArgs = @{
    DistDir = $distFull
}
if (-not $ReseedConfig -and (Test-Path -LiteralPath (Join-Path $targetConfigDir "settings.json"))) {
    $seedArgs["UpdateOnly"] = $true
}

$global:LASTEXITCODE = 0
& $seedScript @seedArgs
if ($LASTEXITCODE -ne 0) {
    Write-Host "[错误] 配置初始化失败（退出码：$LASTEXITCODE），已中止启动。" -ForegroundColor Red
    exit $LASTEXITCODE
}

# 4. 脱离终端 Job Object 启动便携版 Harbor Lite（优先交由交互会话 explorer.exe 托管拉起 Launch-HarborLite.lnk）
$currentSessionId = [System.Diagnostics.Process]::GetCurrentProcess().SessionId
$hasExplorer = @(Get-Process -Name "explorer" -ErrorAction SilentlyContinue | Where-Object { $_.SessionId -eq $currentSessionId }).Count -gt 0

if ($hasExplorer -and (Test-Path -LiteralPath $launchLnkPath)) {
    Write-Host "[Harbor Lite] 正在通过 explorer.exe 脱离式启动：$launchLnkPath -> $exePath" -ForegroundColor Cyan
    Start-Process -FilePath "explorer.exe" -ArgumentList ('"' + $launchLnkPath + '"') | Out-Null
} else {
    Write-Host "[Harbor Lite] 正在直接启动便携版主程序：$exePath" -ForegroundColor Cyan
    Start-Process -FilePath $exePath -WorkingDirectory $distFull | Out-Null
}

# 5. 通过 Win32_Process 轮询确认便携版 seelen-ui.exe 启动并稳定存活至少 1.5 秒
$appearDeadline = (Get-Date).AddSeconds(8)
$detectedProc = $null
while ((Get-Date) -lt $appearDeadline) {
    Start-Sleep -Milliseconds 250
    $matches = @(Get-HarborMainProcesses -ExeFullPath $exePath)
    if ($matches.Count -gt 0) {
        $detectedProc = $matches[0]
        break
    }
}

if ($null -eq $detectedProc) {
    Write-Host "[警告] 等待 8 秒后仍未观测到 $exePath 进程，请检查日志：$env:LOCALAPPDATA\com.harbor.seelen-lite\logs\Harbor Lite.log" -ForegroundColor Yellow
    exit 1
}

Start-Sleep -Milliseconds 1500
$stillAlive = @(Get-HarborMainProcesses -ExeFullPath $exePath | Where-Object { $_.ProcessId -eq $detectedProc.ProcessId })
if ($stillAlive.Count -eq 0) {
    Write-Host "[警告] Harbor Lite 进程（PID: $($detectedProc.ProcessId)）启动后很快退出，请检查日志：$env:LOCALAPPDATA\com.harbor.seelen-lite\logs\Harbor Lite.log" -ForegroundColor Yellow
    exit 1
}

$parentInfo = ""
if ($detectedProc.ParentProcessId) {
    $parentProc = Get-Process -Id $detectedProc.ParentProcessId -ErrorAction SilentlyContinue
    if ($parentProc) {
        $parentInfo = " | 父进程: $($parentProc.ProcessName) ($($detectedProc.ParentProcessId))"
    }
}

Write-Host "[Harbor Lite] 脱离式启动成功！PID: $($detectedProc.ProcessId)$parentInfo | 独立配置目录: $targetConfigDir" -ForegroundColor Green
exit 0
