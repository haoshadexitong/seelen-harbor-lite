<#
.SYNOPSIS
    从商店版 Seelen UI 配置目录只读迁移或独立初始化/幂等维护 Harbor Lite 配置目录。
.DESCRIPTION
    本脚本维护完全隔离的 %APPDATA%\com.harbor.seelen-lite\ 目录：
    - 若本机已存在 %APPDATA%\com.seelen.seelen-ui\，以严格只读方式迁移必要配置
      （settings.json、themes\harbor\、data\seelen-fancy-toolbar\、data\seelen-weg\、
      plugins\、favorites.json），绝不修改、删除或覆盖商店版源目录内的任何文件。
    - 若本机未安装商店版 Seelen UI，则自动初始化干净的 Harbor Lite 独立默认配置。
    - 强制跳过 clipboard_history.bin（Harbor Lite 已硬裁剪剪贴板模块）。
    - 始终保留已存在的 dock_locked.json 与 harbor-lite.json（绝不覆盖用户状态与声明式配置）。
    - 支持 -UpdateOnly 幂等刷新模式：保留用户在 Harbor Lite 中已做的个性化设置，
      仅补齐缺失文件、重新强制性能/裁剪基线并刷新便携快捷方式（Quit/Launch .lnk）与 harbor-exit 改写。
#>
[CmdletBinding()]
param(
    [string]$SourceDir = (Join-Path $env:APPDATA "com.seelen.seelen-ui"),
    [string]$TargetDir = (Join-Path $env:APPDATA "com.harbor.seelen-lite"),
    [string]$DistDir = "",
    [switch]$SkipIfSeeded,
    [switch]$UpdateOnly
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

function Write-Utf8NoBom {
    param(
        [Parameter(Mandatory)][string]$Path,
        [Parameter(Mandatory)][string]$Content
    )
    $parent = Split-Path -Parent $Path
    if ($parent -and -not (Test-Path -LiteralPath $parent)) {
        New-Item -ItemType Directory -Path $parent -Force | Out-Null
    }
    $utf8NoBom = [System.Text.UTF8Encoding]::new($false)
    [System.IO.File]::WriteAllText($Path, $Content, $utf8NoBom)
}

function Set-JsonProperty {
    param(
        [Parameter(Mandatory)][PSCustomObject]$Object,
        [Parameter(Mandatory)][string]$Name,
        [AllowNull()]$Value
    )
    $existing = $Object.PSObject.Properties[$Name]
    if ($null -ne $existing) {
        $existing.Value = $Value
    } else {
        $Object | Add-Member -NotePropertyName $Name -NotePropertyValue $Value
    }
}

function Copy-DirectoryFiltered {
    param(
        [Parameter(Mandatory)][string]$SourcePath,
        [Parameter(Mandatory)][string]$DestPath,
        [switch]$OnlyMissing
    )
    if (-not (Test-Path -LiteralPath $SourcePath)) {
        return $false
    }
    if (-not (Test-Path -LiteralPath $DestPath)) {
        New-Item -ItemType Directory -Path $DestPath -Force | Out-Null
    }

    Get-ChildItem -LiteralPath $SourcePath -Force | ForEach-Object {
        # 严格跳过剪贴板历史文件
        if (-not $_.PSIsContainer -and $_.Name -ieq "clipboard_history.bin") {
            Write-Host "  [跳过] $($_.FullName)（Harbor Lite 不迁移剪贴板历史）" -ForegroundColor DarkGray
            return
        }

        $targetItem = Join-Path $DestPath $_.Name
        if ($_.PSIsContainer) {
            Copy-DirectoryFiltered -SourcePath $_.FullName -DestPath $targetItem -OnlyMissing:$OnlyMissing | Out-Null
        } else {
            if ($OnlyMissing -and (Test-Path -LiteralPath $targetItem)) {
                return
            }
            Copy-Item -LiteralPath $_.FullName -Destination $targetItem -Force
        }
    }
    return $true
}

if ([string]::IsNullOrWhiteSpace($DistDir)) {
    $DistDir = Resolve-DefaultDistDir
}

$sourceFull = Get-CanonicalPath -Path $SourceDir
$targetFull = Get-CanonicalPath -Path $TargetDir
$distFull = Get-CanonicalPath -Path $DistDir

# 安全隔离门禁：严禁目标目录指向商店版配置目录或其子目录
if ($targetFull -ieq $sourceFull -or $targetFull.StartsWith("$sourceFull\", [System.StringComparison]::OrdinalIgnoreCase)) {
    throw "安全拦截：目标目录 ($targetFull) 不得与商店版源目录 ($sourceFull) 重叠！"
}

$targetSettingsPath = Join-Path $targetFull "settings.json"
if ($SkipIfSeeded -and -not $UpdateOnly -and (Test-Path -LiteralPath $targetSettingsPath)) {
    Write-Host "[Harbor Lite] 独立配置已存在，跳过重复初始化：$targetFull" -ForegroundColor Cyan
    exit 0
}

$hasSourceStoreConfig = Test-Path -LiteralPath $sourceFull
$isUpdateMode = $UpdateOnly -and (Test-Path -LiteralPath $targetSettingsPath)

if ($isUpdateMode) {
    Write-Host "[Harbor Lite] 正在执行幂等配置刷新（-UpdateOnly，保留个人偏好与 dock_locked.json）..." -ForegroundColor Cyan
} elseif ($hasSourceStoreConfig) {
    Write-Host "[Harbor Lite] 开始从商店版配置只读迁移到独立目录..." -ForegroundColor Cyan
} else {
    Write-Host "[Harbor Lite] 未检测到商店版 Seelen UI 配置，开始初始化独立默认配置目录..." -ForegroundColor Cyan
}
if ($hasSourceStoreConfig) {
    Write-Host "  源目录（只读）: $sourceFull"
}
Write-Host "  目标目录（独立）: $targetFull"

if (-not (Test-Path -LiteralPath $targetFull)) {
    New-Item -ItemType Directory -Path $targetFull -Force | Out-Null
}

# 显式确认保留已有 dock_locked.json（绝不覆盖用户 Dock 锁定状态）
$dockLockedPath = Join-Path $targetFull "dock_locked.json"
if (Test-Path -LiteralPath $dockLockedPath) {
    $dockLockedRaw = ([System.IO.File]::ReadAllText($dockLockedPath, [System.Text.Encoding]::UTF8)).Trim() -replace '\s+', ' '
    Write-Host "  [保留] dock_locked.json（原生多屏 Dock 锁定持久化状态：$dockLockedRaw）" -ForegroundColor Cyan
}

# 1. 若存在商店版源目录，只读复制主题、顶栏、Dock、插件目录（-UpdateOnly 仅补齐缺失文件）
if ($hasSourceStoreConfig) {
    $dirsToCopy = @(
        @{ Rel = "themes\harbor"; Label = "Harbor 主题" },
        @{ Rel = "data\seelen-fancy-toolbar"; Label = "顶栏布局配置" },
        @{ Rel = "data\seelen-weg"; Label = "底部 Dock 配置" },
        @{ Rel = "plugins"; Label = "自定义插件" }
    )

    foreach ($entry in $dirsToCopy) {
        $src = Join-Path $sourceFull $entry.Rel
        $dst = Join-Path $targetFull $entry.Rel
        if ($isUpdateMode -and (Test-Path -LiteralPath $dst)) {
            if (Test-Path -LiteralPath $src) {
                [void](Copy-DirectoryFiltered -SourcePath $src -DestPath $dst -OnlyMissing)
            }
            Write-Host "  [保留/补齐] $($entry.Label): $($entry.Rel)" -ForegroundColor DarkCyan
        } elseif (Copy-DirectoryFiltered -SourcePath $src -DestPath $dst) {
            Write-Host "  [已复制] $($entry.Label): $($entry.Rel)" -ForegroundColor Green
        } else {
            Write-Host "  [未找到] $($entry.Label): $($entry.Rel)（已忽略）" -ForegroundColor Yellow
        }
    }

    # 2. 复制 favorites.json（同时兼容 data\seelen-apps-menu\favorites.json 与根目录 favorites.json）
    $favoriteRelPaths = @(
        "data\seelen-apps-menu\favorites.json",
        "favorites.json"
    )
    $copiedFavorites = $false
    foreach ($favRel in $favoriteRelPaths) {
        $srcFav = Join-Path $sourceFull $favRel
        $dstFav = Join-Path $targetFull $favRel
        if ($isUpdateMode -and (Test-Path -LiteralPath $dstFav)) {
            Write-Host "  [保留] 应用收藏: $favRel" -ForegroundColor DarkCyan
            $copiedFavorites = $true
            continue
        }
        if (Test-Path -LiteralPath $srcFav) {
            $dstFavParent = Split-Path -Parent $dstFav
            if (-not (Test-Path -LiteralPath $dstFavParent)) {
                New-Item -ItemType Directory -Path $dstFavParent -Force | Out-Null
            }
            Copy-Item -LiteralPath $srcFav -Destination $dstFav -Force
            Write-Host "  [已复制] 应用收藏: $favRel" -ForegroundColor Green
            $copiedFavorites = $true
        }
    }
    if (-not $copiedFavorites) {
        Write-Host "  [未找到] favorites.json（已忽略）" -ForegroundColor Yellow
    }

    # 3. 明确确认跳过 clipboard_history.bin
    $srcClipboard = Join-Path $sourceFull "clipboard_history.bin"
    if (Test-Path -LiteralPath $srcClipboard) {
        Write-Host "  [已跳过] clipboard_history.bin（剪贴板模块已裁剪）" -ForegroundColor DarkGray
    }
}

# 4. 读取并写入加固后的独立 settings.json（-UpdateOnly 保留现有目标设置并重申不变量）
$srcSettingsPath = Join-Path $sourceFull "settings.json"
if ($isUpdateMode) {
    $rawSettings = [System.IO.File]::ReadAllText($targetSettingsPath, [System.Text.Encoding]::UTF8)
    $settingsObj = $rawSettings | ConvertFrom-Json
} elseif ($hasSourceStoreConfig -and (Test-Path -LiteralPath $srcSettingsPath)) {
    $rawSettings = [System.IO.File]::ReadAllText($srcSettingsPath, [System.Text.Encoding]::UTF8)
    $settingsObj = $rawSettings | ConvertFrom-Json
} else {
    Write-Host "  [提示] 生成 Harbor Lite 独立默认 settings.json。" -ForegroundColor Yellow
    $settingsObj = [PSCustomObject]@{}
}

Set-JsonProperty -Object $settingsObj -Name "unstableOptimizations" -Value $true
Set-JsonProperty -Object $settingsObj -Name "pollingInterval" -Value 10
Set-JsonProperty -Object $settingsObj -Name "seasonEvents" -Value $false
Set-JsonProperty -Object $settingsObj -Name "drpc" -Value $false

if ($null -eq $settingsObj.PSObject.Properties["performanceMode"] -or $null -eq $settingsObj.performanceMode) {
    $perfObj = [PSCustomObject]@{
        default       = "Minimal"
        onBattery     = "Minimal"
        onEnergySaver = "Extreme"
    }
    Set-JsonProperty -Object $settingsObj -Name "performanceMode" -Value $perfObj
} else {
    Set-JsonProperty -Object $settingsObj.performanceMode -Name "default" -Value "Minimal"
}

# 同步将已裁剪的 5 个组件标记为禁用（与 Rust 后端硬裁剪保持一致）
if ($null -ne $settingsObj.PSObject.Properties["byWidget"] -and $null -ne $settingsObj.byWidget) {
    $strippedWidgets = @(
        "@seelen/window-manager",
        "@seelen/wallpaper-manager",
        "@seelen/workspaces-viewer",
        "@seelen/flyouts",
        "@seelen/task-switcher"
    )
    foreach ($widgetId in $strippedWidgets) {
        $widgetProp = $settingsObj.byWidget.PSObject.Properties[$widgetId]
        if ($null -ne $widgetProp -and $null -ne $widgetProp.Value) {
            Set-JsonProperty -Object $widgetProp.Value -Name "enabled" -Value $false
        }
    }
}

$serializedSettings = $settingsObj | ConvertTo-Json -Depth 32
Write-Utf8NoBom -Path $targetSettingsPath -Content $serializedSettings
Write-Host "  [已写入] settings.json（unstableOptimizations=true, performanceMode.default=Minimal, pollingInterval=10, seasonEvents=false）" -ForegroundColor Green

# 4B. 初始化声明式运行时配置 harbor-lite.json（若已存在则保留用户自定义，绝不覆盖）
$harborLiteCfgPath = Join-Path $targetFull "harbor-lite.json"
if (Test-Path -LiteralPath $harborLiteCfgPath) {
    Write-Host "  [保留] harbor-lite.json（保留已有声明式运行时配置）" -ForegroundColor Cyan
} else {
    $defaultHarborLiteCfg = [ordered]@{
        popupKeepAliveMax           = 3
        keepAliveWidgets            = @("@seelen/quick-settings")
        pausePreviewsWhenDockLocked = $true
        trayThrottleMs              = 300
        maxTrayIconsPerOwner        = 4
        apiEnabled                  = $true
        apiPort                     = 37075
    }
    Write-Utf8NoBom -Path $harborLiteCfgPath -Content ($defaultHarborLiteCfg | ConvertTo-Json -Depth 8)
    Write-Host "  [已生成] harbor-lite.json（默认 Keep-Alive LRU=3, apiPort=37075, pausePreviewsWhenDockLocked=true）" -ForegroundColor Green
}

# 5. 在独立配置目录内生成/刷新便携退出与启动快捷方式（不污染代码仓库）
$wscriptShell = New-Object -ComObject WScript.Shell

$quitLnkPath = Join-Path $targetFull "Quit-HarborLite.lnk"
$portableSluExe = Join-Path $distFull "slu.exe"
$quitShortcut = $wscriptShell.CreateShortcut($quitLnkPath)
$quitShortcut.TargetPath = $portableSluExe
$quitShortcut.Arguments = "quit"
$quitShortcut.WorkingDirectory = $distFull
$quitShortcut.WindowStyle = 7  # 最小化静默执行
$quitShortcut.Description = "退出 Harbor Lite（便携版独立退出，不影响商店版 Seelen UI）"
$quitShortcut.Save()
Write-Host "  [已生成] 便携退出快捷方式: $quitLnkPath -> `"$portableSluExe`" quit" -ForegroundColor Green

$launchLnkPath = Join-Path $targetFull "Launch-HarborLite.lnk"
$portableMainExe = Join-Path $distFull "seelen-ui.exe"
$launchShortcut = $wscriptShell.CreateShortcut($launchLnkPath)
$launchShortcut.TargetPath = $portableMainExe
$launchShortcut.Arguments = ""
$launchShortcut.WorkingDirectory = $distFull
$launchShortcut.WindowStyle = 1
$launchShortcut.Description = "启动便携版 Harbor Lite（独立脱离终端 Job Object）"
$launchShortcut.Save()
Write-Host "  [已生成] 便携启动快捷方式: $launchLnkPath -> `"$portableMainExe`"" -ForegroundColor Green

# 6. 仅在复制后的目标 state.yml 中确保 harbor-exit 指向便携版 Quit-HarborLite.lnk
$targetToolbarState = Join-Path $targetFull "data\seelen-fancy-toolbar\state.yml"
if (Test-Path -LiteralPath $targetToolbarState) {
    $rawYaml = [System.IO.File]::ReadAllText($targetToolbarState, [System.Text.Encoding]::UTF8)
    $newline = if ($rawYaml.Contains("`r`n")) { "`r`n" } else { "`n" }
    $lines = $rawYaml -split "\r?\n"

    $escapedQuitLnk = $quitLnkPath.Replace('\', '\\')
    $inHarborExit = $false
    $rewroteExitAction = $false

    for ($i = 0; $i -lt $lines.Length; $i++) {
        $line = $lines[$i]

        if ($line -match '^\s*-\s+id:\s*["'']?harbor-exit["'']?\s*$') {
            $inHarborExit = $true
            continue
        }

        if ($inHarborExit) {
            # 进入下一个列表项或顶级 YAML 键时结束 harbor-exit 作用域
            if ($line -match '^\s*-\s+' -or $line -match '^[A-Za-z_][A-Za-z0-9_-]*:') {
                $inHarborExit = $false
                continue
            }

            if ($line -match '^(\s*onClick:).*$') {
                $lines[$i] = "$($Matches[1]) open(`"$escapedQuitLnk`")"
                $rewroteExitAction = $true
            } elseif ($line -match '^(\s*tooltip:).*$') {
                $lines[$i] = "$($Matches[1]) return `"退出 Harbor Lite · 恢复 Windows 任务栏`""
            }
        }
    }

    if ($rewroteExitAction) {
        Write-Utf8NoBom -Path $targetToolbarState -Content ($lines -join $newline)
        Write-Host "  [已改写] state.yml 中 harbor-exit 动作已指向便携版 Quit-HarborLite.lnk（slu.exe quit）" -ForegroundColor Green
    } else {
        Write-Host "  [提示] state.yml 中未找到 harbor-exit 的 onClick 字段，保持原样。" -ForegroundColor Yellow
    }
}

Write-Host "[Harbor Lite] 配置处理完成！原始商店版目录未被修改。" -ForegroundColor Cyan
exit 0
