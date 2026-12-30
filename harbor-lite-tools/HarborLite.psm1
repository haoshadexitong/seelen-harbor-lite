<#
.SYNOPSIS
    Harbor Lite v3 PowerShell SDK（兼容 Windows PowerShell 5.1 与 PowerShell 7）。
.DESCRIPTION
    提供面向 Harbor Lite 本地回环接口（http://127.0.0.1:37075/api/v1/*）与便携 CLI（slu.exe --json）
    的统一自动化封装：
    - 只读查询接口默认走 127.0.0.1 回环 HTTP，并在 API 关闭或不可达时自动回退至 slu.exe --json。
    - 写操作（POST）仅在内存中临时读取 %LOCALAPPDATA%\com.harbor.seelen-lite\api.token 注入
      Authorization: Bearer 请求头，绝不在控制台、日志或返回值中输出任何令牌明文。
    - 自动从脚本所在目录解析便携产物目录（兼容源码仓库 dist\ 与独立解压包布局）。
#>

Set-StrictMode -Version Latest

function Resolve-HarborLiteDefaultDistDirInternal {
    $parentDir = Split-Path -Parent $PSScriptRoot
    $candidates = @(
        (Join-Path $parentDir "dist"),
        $parentDir,
        $PSScriptRoot
    )
    foreach ($dir in $candidates) {
        if ((Test-Path -LiteralPath (Join-Path $dir "seelen-ui.exe")) -or (Test-Path -LiteralPath (Join-Path $dir "slu.exe"))) {
            return $dir
        }
    }
    return (Join-Path $parentDir "dist")
}

$script:DefaultDistDir = Resolve-HarborLiteDefaultDistDirInternal
$script:DefaultConfigDir = Join-Path $env:APPDATA "com.harbor.seelen-lite"
$script:DefaultLocalDataDir = Join-Path $env:LOCALAPPDATA "com.harbor.seelen-lite"

function Get-HarborLiteApiPortInternal {
    param([int]$PortOverride = 0)
    if ($PortOverride -gt 0) {
        return $PortOverride
    }
    $cfgPath = Join-Path $script:DefaultConfigDir "harbor-lite.json"
    if (Test-Path -LiteralPath $cfgPath) {
        try {
            $cfg = Get-Content -LiteralPath $cfgPath -Raw -Encoding UTF8 | ConvertFrom-Json
            if ($null -ne $cfg.PSObject.Properties["apiPort"] -and [int]$cfg.apiPort -ge 1024 -and [int]$cfg.apiPort -le 65535) {
                return [int]$cfg.apiPort
            }
        } catch {}
    }
    return 37075
}

function Read-HarborLiteBearerTokenInternal {
    $tokenPath = Join-Path $script:DefaultLocalDataDir "api.token"
    if (-not (Test-Path -LiteralPath $tokenPath)) {
        throw "未找到 Harbor Lite 本地接口令牌文件（请确认 Harbor Lite v3 正在运行且 apiEnabled=true）。"
    }
    $token = ([System.IO.File]::ReadAllText($tokenPath, [System.Text.Encoding]::UTF8)).Trim()
    if ([string]::IsNullOrWhiteSpace($token)) {
        throw "Harbor Lite 本地接口令牌文件为空。"
    }
    return $token
}

function Invoke-HarborLiteSluJsonInternal {
    param(
        [Parameter(Mandatory)][string[]]$CliArgs,
        [string]$DistDir = $script:DefaultDistDir
    )
    $sluExe = Join-Path $DistDir "slu.exe"
    if (-not (Test-Path -LiteralPath $sluExe)) {
        throw "未找到便携版 CLI：$sluExe"
    }
    $fullArgs = @("--json") + $CliArgs
    $raw = (& $sluExe @fullArgs 2>&1 | Out-String).Trim()
    if ($LASTEXITCODE -ne 0) {
        throw "slu.exe $($CliArgs -join ' ') 执行失败（退出码 $LASTEXITCODE）：$raw"
    }
    if ([string]::IsNullOrWhiteSpace($raw)) {
        return [PSCustomObject]@{ ok = $true }
    }
    try {
        return ($raw | ConvertFrom-Json)
    } catch {
        return [PSCustomObject]@{ ok = $true; raw = $raw }
    }
}

function Invoke-HarborLiteApiInternal {
    param(
        [Parameter(Mandatory)][ValidateSet("GET", "POST")][string]$Method,
        [Parameter(Mandatory)][string]$Path,
        [object]$Body = $null,
        [int]$Port = 0,
        [string[]]$FallbackCliArgs = @(),
        [string]$DistDir = $script:DefaultDistDir,
        [int]$TimeoutSec = 5
    )

    $resolvedPort = Get-HarborLiteApiPortInternal -PortOverride $Port
    $uri = "http://127.0.0.1:${resolvedPort}${Path}"
    $headers = @{}

    if ($Method -eq "POST") {
        # 令牌仅在此调用栈内临时持有并写入请求头，绝不打印或写入日志
        $headers["Authorization"] = "Bearer " + (Read-HarborLiteBearerTokenInternal)
    }

    try {
        $params = @{
            Uri         = $uri
            Method      = $Method
            Headers     = $headers
            TimeoutSec  = $TimeoutSec
            ErrorAction = "Stop"
        }
        if ($null -ne $Body) {
            $params["Body"] = ($Body | ConvertTo-Json -Depth 12 -Compress)
            $params["ContentType"] = "application/json; charset=utf-8"
        }
        return Invoke-RestMethod @params
    } catch {
        if ($FallbackCliArgs.Count -gt 0) {
            return Invoke-HarborLiteSluJsonInternal -CliArgs $FallbackCliArgs -DistDir $DistDir
        }
        throw
    } finally {
        $headers.Clear()
    }
}

<#
.SYNOPSIS
    获取 Harbor Lite v3 实时健康状态（GET /api/v1/health，失败自动回退 slu health --json）。
#>
function Get-HarborLiteHealth {
    [CmdletBinding()]
    param(
        [int]$Port = 0,
        [string]$DistDir = $script:DefaultDistDir
    )
    return Invoke-HarborLiteApiInternal -Method "GET" -Path "/api/v1/health" -Port $Port -FallbackCliArgs @("health") -DistDir $DistDir
}

<#
.SYNOPSIS
    获取 Harbor Lite v3 聚合状态与生效配置（GET /api/v1/state，回退 slu status --json）。
#>
function Get-HarborLiteState {
    [CmdletBinding()]
    param(
        [int]$Port = 0,
        [string]$DistDir = $script:DefaultDistDir
    )
    return Invoke-HarborLiteApiInternal -Method "GET" -Path "/api/v1/state" -Port $Port -FallbackCliArgs @("status") -DistDir $DistDir
}

<#
.SYNOPSIS
    获取 Harbor Lite v3 全部组件与 Keep-Alive 状态（GET /api/v1/widgets，回退 slu widget list --json）。
#>
function Get-HarborLiteWidgets {
    [CmdletBinding()]
    param(
        [int]$Port = 0,
        [string]$DistDir = $script:DefaultDistDir
    )
    return Invoke-HarborLiteApiInternal -Method "GET" -Path "/api/v1/widgets" -Port $Port -FallbackCliArgs @("widget", "list") -DistDir $DistDir
}

<#
.SYNOPSIS
    获取 Harbor Lite v3 宿主性能指标（句柄、线程、内存、GDI/USER、Keep-Alive 池）。
#>
function Get-HarborLitePerf {
    [CmdletBinding()]
    param(
        [int]$Port = 0,
        [string]$DistDir = $script:DefaultDistDir
    )
    return Invoke-HarborLiteApiInternal -Method "GET" -Path "/api/v1/perf" -Port $Port -FallbackCliArgs @("perf") -DistDir $DistDir
}

<#
.SYNOPSIS
    查询原生多屏 Dock 锁定状态（GET /api/v1/dock，回退 slu dock status --json）。
#>
function Get-HarborLiteDockLock {
    [CmdletBinding()]
    param(
        [int]$Port = 0,
        [string]$DistDir = $script:DefaultDistDir
    )
    return Invoke-HarborLiteApiInternal -Method "GET" -Path "/api/v1/dock" -Port $Port -FallbackCliArgs @("dock", "status") -DistDir $DistDir
}

<#
.SYNOPSIS
    设置或切换原生多屏 Dock 锁定状态（支持 -Locked、-Unlocked、-Toggle）。
#>
function Set-HarborLiteDockLock {
    [CmdletBinding(DefaultParameterSetName = "Toggle")]
    param(
        [Parameter(ParameterSetName = "Lock", Mandatory)][switch]$Locked,
        [Parameter(ParameterSetName = "Unlock", Mandatory)][switch]$Unlocked,
        [Parameter(ParameterSetName = "Toggle")][switch]$Toggle,
        [int]$Port = 0,
        [string]$DistDir = $script:DefaultDistDir
    )
    $action = switch ($PSCmdlet.ParameterSetName) {
        "Lock"   { "lock" }
        "Unlock" { "unlock" }
        default  { "toggle" }
    }
    return Invoke-HarborLiteApiInternal -Method "POST" -Path "/api/v1/dock/$action" -Port $Port -FallbackCliArgs @("dock", $action) -DistDir $DistDir
}

<#
.SYNOPSIS
    触发、收起、重载或预热指定组件（POST /api/v1/widgets/{id}/{action}）。
#>
function Invoke-HarborLiteWidget {
    [CmdletBinding()]
    param(
        [Parameter(Mandatory)][string]$Id,
        [ValidateSet("Trigger", "Dismiss", "Reload", "Prewarm")][string]$Action = "Trigger",
        [int]$Port = 0,
        [string]$DistDir = $script:DefaultDistDir
    )
    $actLower = $Action.ToLowerInvariant()
    $encodedId = [System.Uri]::EscapeDataString($Id)
    return Invoke-HarborLiteApiInternal -Method "POST" -Path "/api/v1/widgets/$encodedId/$actLower" -Port $Port -FallbackCliArgs @("widget", $actLower, $Id) -DistDir $DistDir
}

<#
.SYNOPSIS
    热重载 Harbor Lite 主题与配置（POST /api/v1/theme/reload，回退 slu theme reload --json）。
#>
function Invoke-HarborLiteThemeReload {
    [CmdletBinding()]
    param(
        [int]$Port = 0,
        [string]$DistDir = $script:DefaultDistDir
    )
    return Invoke-HarborLiteApiInternal -Method "POST" -Path "/api/v1/theme/reload" -Port $Port -FallbackCliArgs @("theme", "reload") -DistDir $DistDir
}

<#
.SYNOPSIS
    优雅退出 Harbor Lite 并确认便携目录下的主进程与服务进程全部退出。
#>
function Stop-HarborLite {
    [CmdletBinding()]
    param(
        [int]$Port = 0,
        [int]$TimeoutSeconds = 10,
        [string]$DistDir = $script:DefaultDistDir
    )
    $quitScript = Join-Path $PSScriptRoot "Quit-HarborLite.ps1"
    try {
        [void](Invoke-HarborLiteApiInternal -Method "POST" -Path "/api/v1/app/quit" -Port $Port -DistDir $DistDir)
    } catch {
        if (Test-Path -LiteralPath $quitScript) {
            $global:LASTEXITCODE = 0
            & $quitScript -DistDir $DistDir -TimeoutSeconds $TimeoutSeconds
            return [PSCustomObject]@{ ok = ($LASTEXITCODE -eq 0); method = "Quit-HarborLite.ps1" }
        }
        throw
    }

    $distPrefix = ([System.IO.Path]::GetFullPath($DistDir).TrimEnd('\')) + '\'
    $deadline = (Get-Date).AddSeconds([Math]::Max(1, $TimeoutSeconds))
    while ((Get-Date) -lt $deadline) {
        $remaining = @(Get-CimInstance -ClassName Win32_Process -Filter "Name='seelen-ui.exe' OR Name='slu-service.exe'" -ErrorAction SilentlyContinue | Where-Object {
            -not [string]::IsNullOrWhiteSpace($_.ExecutablePath) -and
            $_.ExecutablePath.StartsWith($distPrefix, [System.StringComparison]::OrdinalIgnoreCase)
        })
        if ($remaining.Count -eq 0) {
            return [PSCustomObject]@{ ok = $true; remaining = 0; method = "POST /api/v1/app/quit" }
        }
        Start-Sleep -Milliseconds 250
    }
    throw "等待 ${TimeoutSeconds} 秒后仍有 Harbor Lite 进程未退出。"
}

Export-ModuleMember -Function @(
    "Get-HarborLiteHealth",
    "Get-HarborLiteState",
    "Get-HarborLiteWidgets",
    "Get-HarborLitePerf",
    "Get-HarborLiteDockLock",
    "Set-HarborLiteDockLock",
    "Invoke-HarborLiteWidget",
    "Invoke-HarborLiteThemeReload",
    "Stop-HarborLite"
)
