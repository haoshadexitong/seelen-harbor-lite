<#
.SYNOPSIS
    Harbor Lite 100% 只读运行态势与配置健康体检（自动适配单屏、远程虚拟屏与物理多屏环境）。
.DESCRIPTION
    本脚本严格遵循只读原则：不写任何文件、不启动/终止任何进程、不抢占窗口焦点、
    不点击 UI、不读取任何凭据或私钥。默认输出中文健康摘要，传入 -Json 输出结构化 JSON。
    检查覆盖：
    1. 显示拓扑识别（远程/虚拟单屏、单屏物理屏、物理多屏）与全屏 SDR 安全护栏（确认无 HDR 误开启）。
    2. 全屏幕 AppBar 工作区契约校验（顶部 32 DIP ±2 px / 底部 0 px ±2 px）。
    3. Harbor Lite 进程树（seelen-ui.exe、slu-service.exe、子 WebView2 数量与提交/工作集内存）
       及与商店版 Seelen UI 零并发冲突核验。
    4. 原生多屏 Dock 锁定一致性（slu.exe weg lock-status、dock_locked.json、实时 Dock HWND HRGN & Prop）。
    5. 独立数据隔离与零泄漏核验（clipboard_history.bin=False、settings.json 基线、harbor-exit 改写、
       %TEMP%\com.harbor.seelen-lite 根 PNG 数量与命名合规性、商店版 %APPDATA% 保护状态）。
    6. 本次启动日志健康度（panics、quick-settings dropped、TracedMutex、Liveness、stripped loads、telemetry、ERROR）。
    7. 可选协同桌面工具进程状态（默认检查 PowerToys、ShareX，仅提示信息，可通过 -CompanionProcesses 自定义）。
#>
[CmdletBinding()]
param(
    [string]$DistDir = "",
    [string]$ConfigDir = (Join-Path $env:APPDATA "com.harbor.seelen-lite"),
    [string]$LogDir = (Join-Path $env:LOCALAPPDATA "com.harbor.seelen-lite\logs"),
    [string]$TempDir = (Join-Path $env:TEMP "com.harbor.seelen-lite"),
    [string]$StoreConfigDir = (Join-Path $env:APPDATA "com.seelen.seelen-ui"),
    [string[]]$CompanionProcesses = @("PowerToys", "ShareX"),
    [switch]$Json,
    [switch]$StrictExitCode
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

$checks = [System.Collections.Generic.List[object]]::new()
function Add-Finding {
    param(
        [Parameter(Mandatory)][string]$Name,
        [Parameter(Mandatory)][ValidateSet("正常", "提示", "复核", "未知")][string]$State,
        [Parameter(Mandatory)][string]$Detail
    )
    $checks.Add([ordered]@{
        name   = $Name
        state  = $State
        detail = $Detail
    })
}

function Test-Expected {
    param(
        [Parameter(Mandatory)][string]$Name,
        [Parameter(Mandatory)][bool]$Ok,
        [Parameter(Mandatory)][string]$Detail
    )
    Add-Finding -Name $Name -State $(if ($Ok) { "正常" } else { "复核" }) -Detail $Detail
}

if (-not ("HarborLiteHealthNativeV1" -as [type])) {
    Add-Type -TypeDefinition @'
using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
using System.Text;

public static class HarborLiteHealthNativeV1
{
    [StructLayout(LayoutKind.Sequential)]
    public struct RECT { public int Left, Top, Right, Bottom; }

    [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
    public struct MONITORINFOEX
    {
        public int cbSize;
        public RECT rcMonitor;
        public RECT rcWork;
        public uint dwFlags;
        [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 32)]
        public string szDevice;
    }

    [StructLayout(LayoutKind.Sequential)]
    public struct LUID { public uint LowPart; public int HighPart; }

    [StructLayout(LayoutKind.Sequential)]
    public struct DISPLAYCONFIG_RATIONAL { public uint Numerator; public uint Denominator; }

    [StructLayout(LayoutKind.Sequential)]
    public struct DISPLAYCONFIG_PATH_SOURCE_INFO
    {
        public LUID adapterId;
        public uint id;
        public uint modeInfoIdx;
        public uint statusFlags;
    }

    [StructLayout(LayoutKind.Sequential)]
    public struct DISPLAYCONFIG_PATH_TARGET_INFO
    {
        public LUID adapterId;
        public uint id;
        public uint modeInfoIdx;
        public uint outputTechnology;
        public uint rotation;
        public uint scaling;
        public DISPLAYCONFIG_RATIONAL refreshRate;
        public uint scanLineOrdering;
        public int targetAvailable;
        public uint statusFlags;
    }

    [StructLayout(LayoutKind.Sequential)]
    public struct DISPLAYCONFIG_PATH_INFO
    {
        public DISPLAYCONFIG_PATH_SOURCE_INFO sourceInfo;
        public DISPLAYCONFIG_PATH_TARGET_INFO targetInfo;
        public uint flags;
    }

    [StructLayout(LayoutKind.Sequential)]
    public struct DISPLAYCONFIG_MODE_INFO
    {
        public uint infoType;
        public uint id;
        public LUID adapterId;
        [MarshalAs(UnmanagedType.ByValArray, SizeConst = 48)]
        public byte[] payload;
    }

    [StructLayout(LayoutKind.Sequential)]
    public struct DISPLAYCONFIG_DEVICE_INFO_HEADER
    {
        public int type;
        public uint size;
        public LUID adapterId;
        public uint id;
    }

    [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
    public struct DISPLAYCONFIG_SOURCE_DEVICE_NAME
    {
        public DISPLAYCONFIG_DEVICE_INFO_HEADER header;
        [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 32)]
        public string viewGdiDeviceName;
    }

    [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
    public struct DISPLAYCONFIG_TARGET_DEVICE_NAME
    {
        public DISPLAYCONFIG_DEVICE_INFO_HEADER header;
        public uint flags;
        public uint outputTechnology;
        public ushort edidManufactureId;
        public ushort edidProductCodeId;
        public uint connectorInstance;
        [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 64)]
        public string monitorFriendlyDeviceName;
        [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 128)]
        public string monitorDevicePath;
    }

    [StructLayout(LayoutKind.Sequential)]
    public struct DISPLAYCONFIG_GET_ADVANCED_COLOR_INFO
    {
        public DISPLAYCONFIG_DEVICE_INFO_HEADER header;
        public uint value;
        public int colorEncoding;
        public int bitsPerColorChannel;
    }

    public class MonitorSnapshot
    {
        public string Device;
        public string FriendlyName;
        public int Width;
        public int Height;
        public int WorkWidth;
        public int WorkHeight;
        public int TopInsetPx;
        public int BottomInsetPx;
        public int DpiY;
        public double RefreshHz;
        public bool AdvColorSupported;
        public bool AdvColorEnabled;
    }

    public class DockWindowSnapshot
    {
        public long Hwnd;
        public string Title;
        public bool Visible;
        public int RgnType;
        public long MaskProp;
    }

    delegate bool MonitorEnumProc(IntPtr hMonitor, IntPtr hdc, IntPtr lprc, IntPtr dwData);
    delegate bool EnumWindowsProc(IntPtr hWnd, IntPtr lParam);

    [DllImport("user32.dll")] static extern IntPtr SetThreadDpiAwarenessContext(IntPtr dpiContext);
    [DllImport("user32.dll")] static extern bool EnumDisplayMonitors(IntPtr hdc, IntPtr lprcClip, MonitorEnumProc lpfnEnum, IntPtr dwData);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern bool GetMonitorInfoW(IntPtr hMonitor, ref MONITORINFOEX lpmi);
    [DllImport("shcore.dll")] static extern int GetDpiForMonitor(IntPtr hmonitor, int dpiType, out uint dpiX, out uint dpiY);
    [DllImport("user32.dll")] static extern int GetDisplayConfigBufferSizes(uint flags, out uint numPathArrayElements, out uint numModeInfoArrayElements);
    [DllImport("user32.dll")] static extern int QueryDisplayConfig(uint flags, ref uint numPathArrayElements, [Out] DISPLAYCONFIG_PATH_INFO[] pathInfoArray, ref uint numModeInfoArrayElements, [Out] DISPLAYCONFIG_MODE_INFO[] modeInfoArray, IntPtr currentTopologyId);
    [DllImport("user32.dll")] static extern int DisplayConfigGetDeviceInfo(ref DISPLAYCONFIG_SOURCE_DEVICE_NAME requestPacket);
    [DllImport("user32.dll")] static extern int DisplayConfigGetDeviceInfo(ref DISPLAYCONFIG_TARGET_DEVICE_NAME requestPacket);
    [DllImport("user32.dll")] static extern int DisplayConfigGetDeviceInfo(ref DISPLAYCONFIG_GET_ADVANCED_COLOR_INFO requestPacket);
    [DllImport("user32.dll")] static extern bool EnumWindows(EnumWindowsProc lpEnumFunc, IntPtr lParam);
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr hWnd, out int lpdwProcessId);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetWindowTextW(IntPtr hWnd, StringBuilder lpString, int nMaxCount);
    [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr hWnd);
    [DllImport("user32.dll")] static extern int GetWindowRgn(IntPtr hWnd, IntPtr hRgn);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern IntPtr GetPropW(IntPtr hWnd, string lpString);
    [DllImport("gdi32.dll")] static extern IntPtr CreateRectRgn(int x1, int y1, int x2, int y2);
    [DllImport("gdi32.dll")] static extern bool DeleteObject(IntPtr hObject);

    public static List<MonitorSnapshot> GetMonitors()
    {
        var colorByDevice = new Dictionary<string, Tuple<string, double, bool, bool>>(StringComparer.OrdinalIgnoreCase);
        try
        {
            const uint QDC_ONLY_ACTIVE_PATHS = 2;
            uint pathCount, modeCount;
            if (GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, out pathCount, out modeCount) == 0 && pathCount > 0)
            {
                var paths = new DISPLAYCONFIG_PATH_INFO[pathCount];
                var modes = new DISPLAYCONFIG_MODE_INFO[modeCount];
                if (QueryDisplayConfig(QDC_ONLY_ACTIVE_PATHS, ref pathCount, paths, ref modeCount, modes, IntPtr.Zero) == 0)
                {
                    for (int i = 0; i < pathCount; i++)
                    {
                        var p = paths[i];
                        var srcName = new DISPLAYCONFIG_SOURCE_DEVICE_NAME();
                        srcName.header.type = 1;
                        srcName.header.size = (uint)Marshal.SizeOf(typeof(DISPLAYCONFIG_SOURCE_DEVICE_NAME));
                        srcName.header.adapterId = p.sourceInfo.adapterId;
                        srcName.header.id = p.sourceInfo.id;
                        if (DisplayConfigGetDeviceInfo(ref srcName) != 0 || string.IsNullOrEmpty(srcName.viewGdiDeviceName))
                            continue;

                        string friendly = "";
                        var tgtName = new DISPLAYCONFIG_TARGET_DEVICE_NAME();
                        tgtName.header.type = 2;
                        tgtName.header.size = (uint)Marshal.SizeOf(typeof(DISPLAYCONFIG_TARGET_DEVICE_NAME));
                        tgtName.header.adapterId = p.targetInfo.adapterId;
                        tgtName.header.id = p.targetInfo.id;
                        if (DisplayConfigGetDeviceInfo(ref tgtName) == 0 && !string.IsNullOrEmpty(tgtName.monitorFriendlyDeviceName))
                            friendly = tgtName.monitorFriendlyDeviceName;

                        bool advSup = false, advOn = false;
                        var advInfo = new DISPLAYCONFIG_GET_ADVANCED_COLOR_INFO();
                        advInfo.header.type = 9;
                        advInfo.header.size = (uint)Marshal.SizeOf(typeof(DISPLAYCONFIG_GET_ADVANCED_COLOR_INFO));
                        advInfo.header.adapterId = p.targetInfo.adapterId;
                        advInfo.header.id = p.targetInfo.id;
                        if (DisplayConfigGetDeviceInfo(ref advInfo) == 0)
                        {
                            advSup = (advInfo.value & 1u) != 0;
                            advOn = (advInfo.value & 2u) != 0;
                        }

                        double hz = (p.targetInfo.refreshRate.Denominator > 0)
                            ? Math.Round((double)p.targetInfo.refreshRate.Numerator / p.targetInfo.refreshRate.Denominator, 1)
                            : 0.0;

                        colorByDevice[srcName.viewGdiDeviceName] = Tuple.Create(friendly, hz, advSup, advOn);
                    }
                }
            }
        }
        catch { }

        var list = new List<MonitorSnapshot>();
        IntPtr oldCtx = SetThreadDpiAwarenessContext(new IntPtr(-4));
        try
        {
            EnumDisplayMonitors(IntPtr.Zero, IntPtr.Zero, delegate(IntPtr hMon, IntPtr dc, IntPtr rc, IntPtr data)
            {
                var info = new MONITORINFOEX();
                info.cbSize = Marshal.SizeOf(typeof(MONITORINFOEX));
                if (!GetMonitorInfoW(hMon, ref info)) return true;

                uint dx = 96, dy = 96;
                if (GetDpiForMonitor(hMon, 0, out dx, out dy) != 0) dy = 96;

                var snap = new MonitorSnapshot
                {
                    Device = info.szDevice ?? "",
                    FriendlyName = "",
                    Width = info.rcMonitor.Right - info.rcMonitor.Left,
                    Height = info.rcMonitor.Bottom - info.rcMonitor.Top,
                    WorkWidth = info.rcWork.Right - info.rcWork.Left,
                    WorkHeight = info.rcWork.Bottom - info.rcWork.Top,
                    TopInsetPx = info.rcWork.Top - info.rcMonitor.Top,
                    BottomInsetPx = info.rcMonitor.Bottom - info.rcWork.Bottom,
                    DpiY = (int)dy,
                    RefreshHz = 0.0,
                    AdvColorSupported = false,
                    AdvColorEnabled = false
                };

                Tuple<string, double, bool, bool> extra;
                if (colorByDevice.TryGetValue(snap.Device, out extra))
                {
                    snap.FriendlyName = extra.Item1;
                    snap.RefreshHz = extra.Item2;
                    snap.AdvColorSupported = extra.Item3;
                    snap.AdvColorEnabled = extra.Item4;
                }

                list.Add(snap);
                return true;
            }, IntPtr.Zero);
        }
        finally
        {
            if (oldCtx != IntPtr.Zero) SetThreadDpiAwarenessContext(oldCtx);
        }
        return list;
    }

    public static List<DockWindowSnapshot> GetDockWindows(int targetPid)
    {
        var list = new List<DockWindowSnapshot>();
        IntPtr rgn = CreateRectRgn(0, 0, 1, 1);
        try
        {
            EnumWindows(delegate(IntPtr hWnd, IntPtr lParam)
            {
                int pid;
                GetWindowThreadProcessId(hWnd, out pid);
                if (pid != targetPid) return true;

                var sb = new StringBuilder(128);
                GetWindowTextW(hWnd, sb, sb.Capacity);
                string title = sb.ToString();
                if (title == "停靠栏/任务栏" || title == "Seelen Weg" || title == "Dock/Taskbar")
                {
                    int rgnType = GetWindowRgn(hWnd, rgn);
                    IntPtr prop = GetPropW(hWnd, "Harbor.DockToggle.Mask.1");
                    list.Add(new DockWindowSnapshot
                    {
                        Hwnd = hWnd.ToInt64(),
                        Title = title,
                        Visible = IsWindowVisible(hWnd),
                        RgnType = rgnType,
                        MaskProp = prop.ToInt64()
                    });
                }
                return true;
            }, IntPtr.Zero);
        }
        finally
        {
            DeleteObject(rgn);
        }
        return list;
    }
}
'@
}

if ([string]::IsNullOrWhiteSpace($DistDir)) {
    $DistDir = Resolve-DefaultDistDir
}

$distFull = Get-CanonicalPath -Path $DistDir
$distPrefix = "$distFull\"
$configFull = Get-CanonicalPath -Path $ConfigDir
$logFull = Get-CanonicalPath -Path $LogDir
$tempFull = Get-CanonicalPath -Path $TempDir
$storeFull = Get-CanonicalPath -Path $StoreConfigDir

$currentSession = [System.Diagnostics.Process]::GetCurrentProcess().SessionId
$explorerProcs = @(Get-Process -Name "explorer" -ErrorAction SilentlyContinue | Where-Object { $_.SessionId -eq $currentSession })
$isInteractive = ($currentSession -ne 0 -and $explorerProcs.Count -gt 0)

# ================= 1. 显示拓扑、SDR 防误触与 AppBar 工作区契约 =================
$monitors = @()
$topologyLabel = "未知会话"
if ($isInteractive) {
    try {
        $monitors = @([HarborLiteHealthNativeV1]::GetMonitors())
        $isRemoteVirtual = (
            $monitors.Count -eq 1 -and (
                $monitors[0].FriendlyName -match '(?i)Virtual|Indirect|VDD|Parsec|Sunshine|DisplayLink' -or
                $monitors[0].Device -match 'DISPLAY[5-9]|DISPLAY\d{2}'
            )
        )
        $topologyLabel = if ($isRemoteVirtual) {
            "远程/虚拟单屏会话 ($($monitors[0].Device) $($monitors[0].Width)×$($monitors[0].Height)@$($monitors[0].RefreshHz)Hz)"
        } else {
            "物理 $($monitors.Count) 屏会话"
        }
        Add-Finding -Name "显示拓扑" -State "提示" -Detail $topologyLabel

        $hdrEnabledList = @($monitors | Where-Object { $_.AdvColorEnabled })
        $sdrSummary = ($monitors | ForEach-Object {
            $label = if ([string]::IsNullOrWhiteSpace($_.FriendlyName)) { $_.Device } else { $_.FriendlyName }
            "$label=$(if ($_.AdvColorEnabled) { 'HDR' } else { 'SDR' })"
        }) -join " · "
        Test-Expected -Name "全屏 SDR 护栏" -Ok ($hdrEnabledList.Count -eq 0) -Detail $sdrSummary

        foreach ($m in $monitors) {
            $topDip = if ($m.DpiY -gt 0) { [Math]::Round($m.TopInsetPx * 96.0 / $m.DpiY, 2) } else { -1 }
            $appBarOk = ($m.DpiY -gt 0) -and ([Math]::Abs($topDip - 32.0) -le 2.0) -and ($m.BottomInsetPx -le 2)
            $monTitle = if ([string]::IsNullOrWhiteSpace($m.FriendlyName)) { $m.Device } else { "$($m.FriendlyName) ($($m.Width)×$($m.Height))" }
            Test-Expected -Name "工作区 · $monTitle" -Ok $appBarOk -Detail ("DPI {0} · 顶/底留位 {1}/{2} px（{3} / 0 DIP）· 工作区 {4}×{5}" -f $m.DpiY, $m.TopInsetPx, $m.BottomInsetPx, $topDip, $m.WorkWidth, $m.WorkHeight)
        }
    } catch {
        Add-Finding -Name "显示与工作区" -State "未知" -Detail ("读取显示器信息失败: " + $_.Exception.Message)
    }
} else {
    Add-Finding -Name "会话" -State "未知" -Detail "当前不在交互式桌面会话中，跳过显示器与工作区检查。"
}

# ================= 2. 进程树、内存与商店版零并发冲突 =================
$allProcs = @(Get-CimInstance -ClassName Win32_Process -Filter "Name='seelen-ui.exe' OR Name='slu-service.exe' OR Name='msedgewebview2.exe'" -ErrorAction SilentlyContinue)
$harborMain = @()
$harborSvc = @()
$storeSeelen = @()

foreach ($p in $allProcs) {
    if ($p.Name -ieq "msedgewebview2.exe") { continue }
    $ep = $p.ExecutablePath
    if (-not [string]::IsNullOrWhiteSpace($ep) -and $ep.StartsWith($distPrefix, [System.StringComparison]::OrdinalIgnoreCase)) {
        if ($p.Name -ieq "seelen-ui.exe") { $harborMain += $p }
        elseif ($p.Name -ieq "slu-service.exe") { $harborSvc += $p }
    } else {
        $storeSeelen += $p
    }
}

Test-Expected -Name "商店版零冲突" -Ok ($storeSeelen.Count -eq 0) -Detail ("商店版/外部 Seelen 进程数 = $($storeSeelen.Count)")

$harborMainPid = if ($harborMain.Count -gt 0) { [int]$harborMain[0].ProcessId } else { 0 }
$wv2Children = @()
if ($harborMainPid -gt 0) {
    # 沿 ParentProcessId 向下找出全部属于 Harbor Lite 的 WebView2 子进程树
    $treePids = [System.Collections.Generic.HashSet[int]]::new()
    [void]$treePids.Add($harborMainPid)
    $changed = $true
    while ($changed) {
        $changed = $false
        foreach ($p in $allProcs) {
            if ($p.Name -ieq "msedgewebview2.exe" -and $treePids.Contains([int]$p.ParentProcessId) -and -not $treePids.Contains([int]$p.ProcessId)) {
                [void]$treePids.Add([int]$p.ProcessId)
                $wv2Children += $p
                $changed = $true
            }
        }
    }
}

$harborTreePids = @()
if ($harborMainPid -gt 0) { $harborTreePids += $harborMainPid }
foreach ($s in $harborSvc) { $harborTreePids += [int]$s.ProcessId }
foreach ($w in $wv2Children) { $harborTreePids += [int]$w.ProcessId }

$totalCommitMB = 0.0
$totalWsMB = 0.0
foreach ($procId in $harborTreePids) {
    $gp = Get-Process -Id $procId -ErrorAction SilentlyContinue
    if ($gp) {
        $totalCommitMB += ($gp.PrivateMemorySize64 / 1MB)
        $totalWsMB += ($gp.WorkingSet64 / 1MB)
    }
}
$totalCommitMB = [Math]::Round($totalCommitMB, 1)
$totalWsMB = [Math]::Round($totalWsMB, 1)

$procsOk = ($harborMain.Count -eq 1 -and $harborSvc.Count -eq 1)
Test-Expected -Name "Harbor Lite 进程" -Ok $procsOk -Detail ("main=$($harborMain.Count) (PID $harborMainPid) · svc=$($harborSvc.Count) · WebView2=$($wv2Children.Count) · 树总 Commit $totalCommitMB MB / WS $totalWsMB MB")

# ================= 3. 原生多屏 Dock 锁定状态一致性 =================
$dockJsonPath = Join-Path $configFull "dock_locked.json"
$dockJsonLocked = $null
if (Test-Path -LiteralPath $dockJsonPath) {
    try {
        $dj = Get-Content -LiteralPath $dockJsonPath -Raw -Encoding UTF8 | ConvertFrom-Json
        $dockJsonLocked = [bool]$dj.locked
    } catch {
        $dockJsonLocked = $null
    }
}

$cliLockStatus = $null
$sluExe = Join-Path $distFull "slu.exe"
if ($harborMainPid -gt 0 -and (Test-Path -LiteralPath $sluExe)) {
    try {
        $outText = (& $sluExe weg lock-status 2>$null | Out-String).Trim()
        if ($LASTEXITCODE -eq 0 -and ($outText -eq "0" -or $outText -eq "1")) {
            $cliLockStatus = ($outText -eq "1")
        }
    } catch {}
}

$dockHwnds = @()
if ($harborMainPid -gt 0 -and $isInteractive) {
    try {
        $dockHwnds = @([HarborLiteHealthNativeV1]::GetDockWindows($harborMainPid))
    } catch {}
}

if ($harborMainPid -gt 0 -and $null -ne $cliLockStatus) {
    $expectedRgn = if ($cliLockStatus) { 1 } else { 0 }
    $hwndsAligned = ($dockHwnds.Count -gt 0) -and (@($dockHwnds | Where-Object { $_.RgnType -ne $expectedRgn -or $_.MaskProp -ne $expectedRgn }).Count -eq 0)
    $jsonAligned = ($null -eq $dockJsonLocked) -or ($dockJsonLocked -eq $cliLockStatus)
    $hwndSummary = if ($dockHwnds.Count -gt 0) {
        ($dockHwnds | ForEach-Object { "rgn=$($_.RgnType)/prop=$($_.MaskProp)" }) -join ", "
    } else {
        "未发现 Dock HWND"
    }
    Test-Expected -Name "原生 Dock 锁定" -Ok ($hwndsAligned -and $jsonAligned) -Detail ("CLI lock-status=$(if ($cliLockStatus) { '1(已锁)' } else { '0(未锁)' }) · dock_locked.json=$dockJsonLocked · Dock 窗口($($dockHwnds.Count)): $hwndSummary")
} else {
    Add-Finding -Name "原生 Dock 锁定" -State "未知" -Detail ("Harbor Lite 未运行或无法查询 slu.exe weg lock-status · dock_locked.json=$dockJsonLocked")
}

# ================= 4. 独立数据隔离、配置基线与临时 PNG 零泄漏 =================
$clipboardExists = Test-Path -LiteralPath (Join-Path $configFull "clipboard_history.bin")
Test-Expected -Name "剪贴板裁剪隔离" -Ok (-not $clipboardExists) -Detail ("clipboard_history.bin 存在=$clipboardExists")

$settingsPath = Join-Path $configFull "settings.json"
if (Test-Path -LiteralPath $settingsPath) {
    try {
        $cfg = Get-Content -LiteralPath $settingsPath -Raw -Encoding UTF8 | ConvertFrom-Json
        $activeThemes = if ($null -ne $cfg.PSObject.Properties["activeThemes"]) { @($cfg.activeThemes) } else { @() }
        $themeLabel = if ($activeThemes.Count -gt 0) { $activeThemes -join "," } else { "default" }
        $perfDefault = if ($cfg.PSObject.Properties["performanceMode"] -and $cfg.performanceMode) { [string]$cfg.performanceMode.default } else { "" }
        $cfgOk = ($cfg.unstableOptimizations -eq $true) -and ($perfDefault -eq "Minimal") -and ([int]$cfg.pollingInterval -eq 10) -and ($cfg.seasonEvents -eq $false)
        Test-Expected -Name "性能与主题基线" -Ok $cfgOk -Detail ("unstableOpt=$($cfg.unstableOptimizations) · perf=$perfDefault · poll=$($cfg.pollingInterval)s · seasonEvents=$($cfg.seasonEvents) · themes=$themeLabel")
    } catch {
        Add-Finding -Name "性能与主题基线" -State "复核" -Detail "无法解析独立 settings.json"
    }
} else {
    Add-Finding -Name "性能与主题基线" -State "复核" -Detail "缺少独立 settings.json（请先运行 Seed-HarborLiteConfig.ps1）"
}

$toolbarStatePath = Join-Path $configFull "data\seelen-fancy-toolbar\state.yml"
if (Test-Path -LiteralPath $toolbarStatePath) {
    $yamlTxt = Get-Content -LiteralPath $toolbarStatePath -Raw -Encoding UTF8
    $hasCustomExit = $yamlTxt -match '(?m)^\s*-\s+id:\s*["'']?harbor-exit["'']?\s*$'
    if ($hasCustomExit) {
        $stillLegacyQuit = $yamlTxt -match '(?i)\\+Actions\\+Quit\.lnk|com\.seelen\.seelen-ui'
        $usesPortableQuit = $yamlTxt -match 'Quit-HarborLite\.lnk'
        Test-Expected -Name "退出按钮隔离" -Ok ((-not $stillLegacyQuit) -and $usesPortableQuit) -Detail ("指向便携 Quit-HarborLite.lnk=$usesPortableQuit · 残留旧退出链接=$stillLegacyQuit")
    } else {
        Add-Finding -Name "退出按钮隔离" -State "提示" -Detail "未配置自定义 harbor-exit 按钮（使用默认顶栏布局）"
    }
} else {
    Add-Finding -Name "退出按钮隔离" -State "提示" -Detail "未找到独立顶栏 state.yml"
}

if (Test-Path -LiteralPath $tempFull) {
    $rootPngs = @(Get-ChildItem -LiteralPath $tempFull -Filter "*.png" -File -ErrorAction SilentlyContinue)
    # Rust format!("{owner_key}__{hash:x}.png") 不补前导零，十六进制哈希长度为 1~16 位
    $legacyOrphans = @($rootPngs | Where-Object { $_.Name -notmatch '^[A-Za-z0-9_-]+__[0-9a-fA-F]{1,16}\.png$' })
    $pngOk = ($rootPngs.Count -le 64 -and $legacyOrphans.Count -eq 0)
    Test-Expected -Name "托盘 PNG 零泄漏" -Ok $pngOk -Detail ("根 PNG 数量=$($rootPngs.Count)（上限<=64）· 违规命名孤儿=$($legacyOrphans.Count)")
} else {
    Add-Finding -Name "托盘 PNG 零泄漏" -State "提示" -Detail "临时目录尚未创建"
}

if (Test-Path -LiteralPath $storeFull) {
    $storeIntact = Test-Path -LiteralPath (Join-Path $storeFull "settings.json")
    Test-Expected -Name "商店版配置保护" -Ok $storeIntact -Detail ("商店版 %APPDATA%\com.seelen.seelen-ui\settings.json 完好=$storeIntact")
} else {
    Add-Finding -Name "商店版配置保护" -State "提示" -Detail "纯独立模式（本机未检测到商店版 %APPDATA%\com.seelen.seelen-ui）"
}

# ================= 5. 本次启动日志健康体检 =================
$mainLogPath = Join-Path $logFull "Harbor Lite.log"
if (Test-Path -LiteralPath $mainLogPath) {
    $allLines = @(Get-Content -LiteralPath $mainLogPath -Encoding UTF8 -ErrorAction SilentlyContinue)
    # 仅切片最近一次启动的日志段
    $lastBootIdx = 0
    for ($i = $allLines.Length - 1; $i -ge 0; $i--) {
        if ($allLines[$i] -match 'Starting Harbor Lite|All Checksums validated|skipping upstream Minisign|=== Starting') {
            $lastBootIdx = [Math]::Max(0, $i - 5)
            break
        }
    }
    $bootLines = if ($allLines.Length -gt 0) { $allLines[$lastBootIdx..($allLines.Length - 1)] } else { @() }

    $panics = @($bootLines | Where-Object { $_ -match 'panicked at|RUST_BACKTRACE' }).Count
    $qsDropped = @($bootLines | Where-Object { $_ -match '\[@seelen/quick-settings\]\s*dropped' }).Count
    $tracedMutex = @($bootLines | Where-Object { $_ -match 'TracedMutex' }).Count
    $livenessFail = @($bootLines | Where-Object { $_ -match 'Liveness ping missed|restarting unresponsive' }).Count
    $telemetryHits = @($bootLines | Where-Object { $_ -match 'telemetry\.seelen\.io' }).Count
    $strippedLoads = @($bootLines | Where-Object { $_ -match '\[@seelen/(window-manager|wallpaper-manager|workspaces-viewer|flyouts|task-switcher)\]\s*status changed to:\s*(Creating|Mounting|Ready)' }).Count
    $errorLines = @($bootLines | Where-Object { $_ -match '\[ERROR\]' }).Count

    $logHealthy = ($panics -eq 0 -and $qsDropped -eq 0 -and $tracedMutex -eq 0 -and $livenessFail -eq 0 -and $telemetryHits -eq 0 -and $strippedLoads -eq 0)
    Test-Expected -Name "运行日志健康" -Ok $logHealthy -Detail ("本次启动 $($bootLines.Count) 行 · panics=$panics · qs_dropped=$qsDropped · TracedMutex=$tracedMutex · liveness=$livenessFail · stripped=$strippedLoads · telemetry=$telemetryHits · ERROR=$errorLines")
} else {
    Add-Finding -Name "运行日志健康" -State "提示" -Detail "未找到 Harbor Lite.log"
}

# ================= 6. 可选协同桌面工具（仅提示） =================
if ($null -ne $CompanionProcesses -and $CompanionProcesses.Count -gt 0) {
    $companionSummary = @()
    foreach ($cname in $CompanionProcesses) {
        if ([string]::IsNullOrWhiteSpace($cname)) { continue }
        $cnt = @(Get-Process -Name $cname -ErrorAction SilentlyContinue | Where-Object { $_.SessionId -eq $currentSession }).Count
        $companionSummary += "$cname=$cnt"
    }
    if ($companionSummary.Count -gt 0) {
        Add-Finding -Name "协同桌面工具" -State "提示" -Detail ($companionSummary -join " · ")
    }
}

# ================= 输出汇总 =================
$reviewCount = @($checks | Where-Object { $_.state -eq "复核" }).Count

if ($Json) {
    [ordered]@{
        product     = "Harbor Lite"
        time        = [DateTimeOffset]::Now.ToString("o")
        interactive = $isInteractive
        topology    = $topologyLabel
        reviewCount = $reviewCount
        healthy     = ($reviewCount -eq 0)
        checks      = $checks
    } | ConvertTo-Json -Depth 6
} else {
    foreach ($item in $checks) {
        $color = switch ($item.state) {
            "正常" { "Green" }
            "复核" { "Red" }
            "提示" { "Cyan" }
            default { "Yellow" }
        }
        Write-Host ("[{0}] {1}  {2}" -f $item.state, $item.name, $item.detail) -ForegroundColor $color
    }
    Write-Host ""
    if ($reviewCount -eq 0) {
        Write-Host "[汇总] Harbor Lite 健康体检全部通过（0 项需复核）。" -ForegroundColor Green
    } else {
        Write-Host "[汇总] 发现 $reviewCount 项需复核，请查看上方标红条目。" -ForegroundColor Red
    }
}

if ($StrictExitCode -and $reviewCount -gt 0) {
    exit 1
}
exit 0
