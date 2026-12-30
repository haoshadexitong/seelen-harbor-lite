<#
.SYNOPSIS
    一键无损回滚至原版 Microsoft Store MSIX / 官方安装版 Seelen UI。
.DESCRIPTION
    1. 调用 Quit-HarborLite.ps1（底层执行便携版 slu.exe quit）优雅退出 Harbor Lite。
    2. 严格校验 0 个 Harbor Lite 进程残留，防止两套桌面壳层冲突。
    3. 按优先级自动恢复原版 Seelen UI：
       - 若显式传入 -StoreShortcutPath 且存在，优先通过该快捷方式启动；
       - 否则自动探测已安装的 Microsoft Store MSIX 包（Seelen.SeelenUI），经 shell:AppsFolder\<PFN>!App 拉起；
       - 若未安装 Store 版，再自动尝试标准开始菜单或桌面快捷方式（Seelen UI.lnk）。
#>
[CmdletBinding()]
param(
    [string]$DistDir = "",
    [string]$StoreShortcutPath = "",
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

function Get-SeelenProcessesByOrigin {
    param([Parameter(Mandatory)][string]$NormalizedDistDir)
    $prefix = "$NormalizedDistDir\"
    $procs = @(Get-CimInstance -ClassName Win32_Process -Filter "Name='seelen-ui.exe' OR Name='slu-service.exe'" -ErrorAction SilentlyContinue)
    $harbor = @()
    $store = @()
    foreach ($p in $procs) {
        if (-not [string]::IsNullOrWhiteSpace($p.ExecutablePath) -and $p.ExecutablePath.StartsWith($prefix, [System.StringComparison]::OrdinalIgnoreCase)) {
            $harbor += $p
        } else {
            $store += $p
        }
    }
    return [PSCustomObject]@{
        Harbor = $harbor
        Store  = $store
    }
}

if ([string]::IsNullOrWhiteSpace($DistDir)) {
    $DistDir = Resolve-DefaultDistDir
}

$distFull = Get-CanonicalPath -Path $DistDir
$quitScript = Join-Path $PSScriptRoot "Quit-HarborLite.ps1"

if (-not (Test-Path -LiteralPath $quitScript)) {
    throw "未找到退出脚本：$quitScript"
}

Write-Host "[回滚] 步骤 1/3：正在优雅退出 Harbor Lite..." -ForegroundColor Cyan
$global:LASTEXITCODE = 0
& $quitScript -DistDir $distFull -TimeoutSeconds $TimeoutSeconds
if ($LASTEXITCODE -ne 0) {
    Write-Host "[回滚中止] Harbor Lite 未能干净退出（退出码：$LASTEXITCODE），为避免冲突暂不启动原版 Seelen UI。" -ForegroundColor Red
    exit 1
}

# 步骤 2/3：二次校验确认 0 个 Harbor Lite 进程残留
$state = Get-SeelenProcessesByOrigin -NormalizedDistDir $distFull
if ($state.Harbor.Count -gt 0) {
    Write-Host "[回滚中止] 仍检测到 $($state.Harbor.Count) 个 Harbor Lite 残留进程，已停止回滚。" -ForegroundColor Red
    exit 1
}
Write-Host "[回滚] 步骤 2/3：已确认 0 个 Harbor Lite 进程残留。" -ForegroundColor Green

$runningStoreMain = @($state.Store | Where-Object { $_.Name -ieq "seelen-ui.exe" })
if ($runningStoreMain.Count -gt 0) {
    Write-Host "[回滚] 原版 Seelen UI 已在运行（PID: $(($runningStoreMain.ProcessId) -join ', ')）。" -ForegroundColor Green
    exit 0
}

# 步骤 3/3：解析并启动原版 Seelen UI（支持显式快捷方式 / Store MSIX AppId / 标准开始菜单快捷方式）
$launched = $false

if (-not [string]::IsNullOrWhiteSpace($StoreShortcutPath)) {
    if (-not (Test-Path -LiteralPath $StoreShortcutPath)) {
        Write-Host "[错误] 指定的原版快捷方式不存在：$StoreShortcutPath" -ForegroundColor Red
        exit 1
    }
    Write-Host "[回滚] 步骤 3/3：正在通过指定快捷方式启动原版 Seelen UI：$StoreShortcutPath" -ForegroundColor Cyan
    Start-Process -FilePath $StoreShortcutPath | Out-Null
    $launched = $true
}

if (-not $launched) {
    $storePkg = $null
    try {
        $storePkg = Get-AppxPackage -Name "Seelen.SeelenUI" -ErrorAction SilentlyContinue | Select-Object -First 1
    } catch {}

    if ($null -ne $storePkg -and -not [string]::IsNullOrWhiteSpace($storePkg.PackageFamilyName)) {
        $aumid = "$($storePkg.PackageFamilyName)!App"
        Write-Host "[回滚] 步骤 3/3：正在通过 Microsoft Store MSIX 启动原版 Seelen UI（$aumid）..." -ForegroundColor Cyan
        Start-Process -FilePath "explorer.exe" -ArgumentList "shell:AppsFolder\$aumid" | Out-Null
        $launched = $true
    }
}

if (-not $launched) {
    $shortcutCandidates = @(
        (Join-Path $env:APPDATA "Microsoft\Windows\Start Menu\Programs\Seelen UI.lnk"),
        (Join-Path $env:ProgramData "Microsoft\Windows\Start Menu\Programs\Seelen UI.lnk"),
        (Join-Path $env:USERPROFILE "Desktop\Seelen UI.lnk")
    )
    foreach ($candidate in $shortcutCandidates) {
        if (-not [string]::IsNullOrWhiteSpace($candidate) -and (Test-Path -LiteralPath $candidate)) {
            Write-Host "[回滚] 步骤 3/3：正在通过快捷方式启动原版 Seelen UI：$candidate" -ForegroundColor Cyan
            Start-Process -FilePath $candidate | Out-Null
            $launched = $true
            break
        }
    }
}

if (-not $launched) {
    Write-Host "[错误] 未检测到已安装的 Microsoft Store 版 Seelen UI（Seelen.SeelenUI），也未找到标准 Seelen UI.lnk 快捷方式。" -ForegroundColor Red
    Write-Host "提示：请通过 -StoreShortcutPath 传入自定义快捷方式路径，或直接从 Windows 开始菜单启动 Seelen UI。" -ForegroundColor Yellow
    exit 1
}

# 轮询确认原版 Seelen UI 成功拉起
$deadline = (Get-Date).AddSeconds(8)
$storeStarted = $false
while ((Get-Date) -lt $deadline) {
    Start-Sleep -Milliseconds 350
    $check = Get-SeelenProcessesByOrigin -NormalizedDistDir $distFull
    $storeMain = @($check.Store | Where-Object { $_.Name -ieq "seelen-ui.exe" })
    if ($storeMain.Count -gt 0) {
        $storeStarted = $true
        Write-Host "[回滚完成] 原版 Seelen UI 已恢复运行！PID: $(($storeMain.ProcessId) -join ', ')" -ForegroundColor Green
        break
    }
}

if (-not $storeStarted) {
    Write-Host "[提示] 已触发启动原版 Seelen UI，但 8 秒内未观测到进程（商店版冷启动可能稍慢，请检查屏幕顶栏）。" -ForegroundColor Yellow
}

exit 0
