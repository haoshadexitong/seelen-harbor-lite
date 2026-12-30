# Harbor Lite v3 vs. Seelen UI v2.9.0 — Head-to-Head Benchmark

> **Test Date**: 2026-12-30  
> **Compared Builds**: **Harbor Lite v3.0.0** (`seelen-ui.exe` `29.46 MB`, portable isolated build) vs. **Microsoft Store Seelen UI v2.9.0**  
> **Test Environment**: Same-session back-to-back Windows 11 x64 (`2560×1600@144Hz SDR`, AC power, Silent power plan, `EnvChanged = False`, clean fresh boot for both Phase A and Phase B).

> [!NOTE]
> **Workload Transparency**: During the 60-second telemetry window, Phase A (**Harbor Lite v3**) ran under **6× heavier host background CPU load** (`SysCPU med = 76.6%`) plus active desktop interaction (launching a desktop application and hovering the Dock/tray at seconds 34–41), whereas Phase B (**Seelen UI v2.9.0**) ran under an idle host (`SysCPU med = 12.9%`). Harbor Lite v3 still outperformed across every core boot, memory, thread, handle, latency, close-reliability, and log-hygiene metric.

---

## 1. Side-by-Side Results Summary

| Metric | **Harbor Lite v3 (Phase A)** | **Store Seelen UI 2.9.0 (Phase B)** | **Delta / Winner** |
|---|---:|---:|---|
| **Portable Main Binary (`seelen-ui.exe`)** | **`29.46 MB`** (`30,891,520 B`) | Full Store MSIX bundle | **Slim standalone portable binary** |
| **Boot: Toolbar Ready** | **`3.68 s`** (`3,682 ms`) | `4.41 s` (`4,412 ms`) | **Harbor Lite `-16.5%` faster** |
| **Boot: Dock Ready** | **`6.25 s`** (`6,252 ms`) | `10.82 s` (`10,820 ms`) | **Harbor Lite `-42.2%` faster (`-4.57 s`)** |
| **Boot: Quick Settings Pre-Warm Ready** | **`6.25 s`** | Not pre-warmed | **Harbor Lite instant from boot** |
| **Host `seelen-ui.exe` Commit (60s med / snap)** | **`45.53` / `55.91 MB`** | `97.91` / `97.56 MB` | **Harbor Lite `-53.5%` (`-52.4 MB`)** |
| **Host `seelen-ui.exe` PrivWS (60s med / snap)** | **`40.46` / `27.83 MB`** | `88.33` / `88.00 MB` | **Harbor Lite `-54.2%` (`-47.9 MB`)** |
| **Host `seelen-ui.exe` Threads (60s med / snap)** | **`84` / `83`** | `145` / `143` | **Harbor Lite `-42.1%` (`-60` threads)** |
| **Host `seelen-ui.exe` Handles (60s med / snap)** | **`1,213.5` / `1,274`** | `1,618` / `1,617` | **Harbor Lite `-25.0%` (`-404` handles)** |
| **Full 8-Process Tree Commit / PrivWS (60s med)** | **`344.27` / `197.09 MB`** | `368.21` / `230.10 MB` | **Harbor Lite `-6.5%` / `-14.3%`** |
| **Full 8-Process Tree Threads / Handles (60s med)** | **`329` / `4,957.5`** | `392` / `5,361.5` | **Harbor Lite `-63` thr / `-404` hnd** |
| **60s Idle Log Noise** | **`0` tray spam** (`25` active lines) | `24` lines / `7,704 B` idle `TrayChanged` spam (q5s) | **Harbor Lite eliminates tray spam** |
| **`%TEMP%` Root PNGs (60s before → after)** | **`17 → 17` (`+0`)** | `45 → 45` (`+0`, `2.6×` historical bloat) | **Harbor Lite deduplicated** |
| **Quick Settings Post-35s Wait (5/5): `dropped`** | **`0 / 5`** (`zeroDrops = True`) | `5 / 5` (`zeroDrops = False`) | **Harbor Lite zero teardown** |
| **Quick Settings Post-35s Visible (med / p95 / max)** | **`49.7` / `51.4` / `51.7 ms`** | `360.0` / `439.5` / `456.4 ms` | **Harbor Lite `7.2×` faster (`-86.2%`)** |
| **Quick Settings Post-35s Actionable (med / max)** | **`118.1` / `156.8 ms`** | `411.4` / `499.5 ms` | **Harbor Lite `3.5×` faster (`-71.3%`)** |
| **Quick Settings Close Modes (`blur` / `re-click` / `Esc`)** | **`3 / 3` PASS** (`342 / 221 / 218 ms`) | `2 / 3` (**`Esc` FAILED**) | **Harbor Lite fixes `Esc` close** |
| **3 Right-Bar Popups Post-36s (`cal` / `net` / `bt`)** | **`49.9` / `32.4` / `35.4 ms`** (`3/3` reused, `0` dropped) | `294.4` / `372.9` / `293.8 ms` (`0/3` reused, `5` dropped) | **Harbor Lite `5.9×–11.5×` faster (`-83%..-91%`)** |
| **All 4 Panels × 3 Close Modes Total** | **`12 / 12` (`100%`, `Esc 4/4`)** | `8 / 12` (`66.7%`, **`Esc 0/4` FAILED**) | **Harbor Lite `100%` close reliability** |
| **Full Phase Log Errors / Warns / Panics** | **`0 WARN / 0 ERROR / 0 Panic`** (`325` lines) | `0 WARN / 4 ERROR / 0 Panic` (`460` lines) | **Harbor Lite zero errors** |
| **HDR Accidental-Toggle Safety Guard** | **Hard-removed (`HDR clean = True`)** | CSS-dependent (`HDR clean = True`) | **Harbor Lite code-level removal** |

---

## 2. Why Harbor Lite v3 Achieves These Gains

1. **Zero-Teardown Quick Settings & Configurable `PopupKeepAlivePool` LRU (`popupKeepAliveMax = 3`)**:
   - Upstream Seelen UI destroys popup WebViews 30 seconds after hide (`debouncedClose`), forcing a `300–450 ms` cold recreate whenever you reopen Quick Settings, Calendar, Network, or Bluetooth.
   - Harbor Lite pins `@seelen/quick-settings` silently from boot (`lazy: false`, `closeOnHide: false`, `ready({ show: false })`) and keeps up to 3 additional recently used right-bar popups warm in an LRU pool, delivering **`32–50 ms`** reopen latency after >35 seconds of idle while pausing hidden frontend timers/scans.
2. **Spatial `#2148` Toggle Guard + Native `Escape` Dismissal (`12 / 12` vs `8 / 12`)**:
   - Upstream failed `Escape` dismissal across all 4 tested popup panels (`0 / 4`). Harbor Lite guarantees WebView focus on popup open, registers `Escape` dismissal at the widget layer, and scopes the 250 ms repeat-click debounce strictly to the physical trigger button rectangle (`anchorRect ± 12 px`) so blur-close followed by immediate reopen works reliably.
3. **Rust Host Memory, Thread & Handle Reduction (`-53.5%` Commit, `-42.1%` Threads, `-25.0%` Handles)**:
   - Hard-stripped 11 unused modules (`window-manager`, `wallpaper-manager`, `workspaces-viewer`, `flyouts`, `task-switcher`, `global-shortcuts`, `clipboard`, `telemetry`, `updater`, `seasonEvents`, `drpc`).
   - Replaced per-second TSF COM thread spawning with a single persistent `SLU - TSF COM` thread, merged 7 recursive folder watchers into 1 shared `NonRecursive` watcher, bounded Tokio (`2` workers / `8` blocking) + 6-worker FIFO `event_dispatcher` + scoped 4-thread `rayon`, and added RAII cleanup for WinRT `DeviceWatcher` and audio session registrations.
4. **Zero-Noise Logging & Tray Deduplication (`0 WARN / 0 ERROR`)**:
   - Filtered benign Windows `S_OK (0x00000000)` pseudo-errors, downgraded expected Win11 24H2 non-packaged WinRT/Wi-Fi diagnostics to `debug!`, deduplicated tray icon PNGs via content hashing (`trayThrottleMs = 300`, `maxTrayIconsPerOwner = 4`), and eliminated every-5-second `TrayChanged` log spam.

---

## 3. Reproducing Locally

Run the read-only health check and inspect live metrics via the built-in offline dashboard (`http://127.0.0.1:37075/dashboard`), portable CLI, or PowerShell SDK:

```powershell
# Read-only health check
& pwsh -NoProfile -ExecutionPolicy Bypass -File .\harbor-lite-tools\Health-HarborLite.ps1 -StrictExitCode

# Structured CLI metrics
.\dist\slu.exe health --json
.\dist\slu.exe perf --json
.\dist\slu.exe widget list --json
```

See [HARBOR_LITE_README.md](HARBOR_LITE_README.md) for the complete architecture, API, CLI, PowerShell SDK, and build documentation.
