# Seelen Harbor Lite v3 — 便携裁剪版与开放接口技术手册

> **基线仓库**：基于 [`eythaann/Seelen-UI`](https://github.com/eythaann/Seelen-UI) 标签 `v2.9.0`（上游提交 `35e17f0`）深度二次开发的独立轻量化衍生分支 `harbor-lite`（Harbor Lite **v3**，修改日期：2026-12-30）  
> **许可协议**：`AGPL-3.0-or-later`（完整保留上游 [LICENSE](LICENSE) 与版权声明；依据 AGPLv3 第 5 条特此声明本仓库包含对上游源码的修改；本项目为非官方社区衍生版，与 Seelen Inc 无隶属或背书关系）  
> **隔离原则**：100% 独立便携运行（`com.harbor.seelen-lite`），**不触碰** Microsoft Store 商店版 MSIX 安装包与 `%APPDATA%\com.seelen.seelen-ui\` 配置目录；严禁同时运行两套桌面壳层，支持便携回滚与一键回滚商店版。  
> **同场对比实测**：完整 Harbor Lite v3 vs. Store Seelen UI v2.9.0 同场基准数据见 [BENCHMARK_VS_SEELEN_UI.md](BENCHMARK_VS_SEELEN_UI.md)（Quick Settings 静置重开快 `7.2×`、右栏三弹窗快 `5.9×–11.5×`、宿主内存 `-53.5%`、线程 `-42.1%`、全弹窗关闭 `12/12` vs `8/12`、`0 WARN / 0 ERROR`）。

---

## 1. 架构隔离、11 项硬裁剪与三轮性能优化总览

### 1.1 便携版独立隔离边界（Side-by-Side Coexistence）
- **目录隔离**：
  - 独立配置：`%APPDATA%\com.harbor.seelen-lite\`（含声明式 `harbor-lite.json`、`dock_locked.json`、`Launch-HarborLite.lnk`、`Quit-HarborLite.lnk`；强制跳过 `clipboard_history.bin`）
  - 独立日志与令牌：`%LOCALAPPDATA%\com.harbor.seelen-lite\logs\Harbor Lite.log`、`SLU Service.log`、`api.token`（受保护 NTFS DACL）
  - 独立临时目录：`%TEMP%\com.harbor.seelen-lite\`
- **内核对象与凭据隔离**：
  - 命名管道（Named Pipes）：`harbor-lite` / `harbor-lite-service`
  - 任务栏保护事件：`HarborLite.TaskbarGuard.*`（经 `slu_ipc` 注入 `sluhk.dll`）
  - 单实例互斥锁：`Local\Harbor-Lite-*`；回环接口与诊断面板：`http://127.0.0.1:37075`（严禁绑定 `0.0.0.0`）
  - 凭据命名空间：`SessionManager` 隔离为 `"HarborLite:auth"`，移除启动期无条件 `PasswordVault` 唤醒
  - 禁用 `\Seelen` 计划任务注册、禁用 `seelen-ui.uri` 协议接管、跳过上游 Minisign 签名校验（保留 `SHA256SUMS` 静态资源完整性校验）。

### 1.2 硬裁剪清单（11 项模块 + 死依赖 + 冗余内嵌资产）
- **5 项组件硬裁剪**：`@seelen/window-manager`（FancyZones 替代）、`@seelen/wallpaper-manager`（Wallpaper Engine 替代）、`@seelen/workspaces-viewer`、`@seelen/flyouts`、`@seelen/task-switcher`。
- **6 项后台系统硬裁剪**：`global-shortcuts`（含服务侧热键）、`clipboard`（含移除 OS 级 `AddClipboardFormatListener` / `WM_CLIPBOARDUPDATE` 钩子）、`telemetry`、`updater`、`seasonEvents`、`drpc`。
- **死 Rust Crate 清理**：移除 `discord-rich-presence`、`tauri-plugin-updater`、`minisign`、`salvo/oapi`、`seelen-core/salvo`（保留 `/ping`、`/resources/*`、`/dashboard`、`/api/v1/*`）。
- **内嵌前端大瘦身（`./dist-ui`）**：图标按静态引用裁剪 `49,500 → 1,826` SVGs（保留全部 307 引用图标 + `CgToolbar*` + 全套 1,541 Lucide `lu` 与完整 `IconName` 类型）；多语言精简 `72 → 3`（`en`/`zh-CN`/`zh-TW` + `en` 回退）并裁剪 `calendar-popup` 的 `moment/min/locales`（`-300 KB` JS）；`seelen-ui.exe` 从 v1 `52.38 MB` 瘦身至 v3 **`29.46 MB`（-43.8%）**。

### 1.3 v1 → v2 → v3 源码级根因修复与性能加固
1. **Rust 句柄/线程/CPU 深度瘦身（v3 核心）**：
   - `media_devices/application/windows.rs`：以 RAII `Arc<SessionRegistration>` + `DeviceRegistration` 在锁外释放音频会话/设备回调，提前过滤已过期会话并释放被替换设备；`windows_api/devices.rs` 保存并在 `Drop` 中反注册全部 4 个 WinRT `DeviceWatcher` 事件令牌。
   - `languages/application/windows.rs`：将原每小时 3,600 次短命 `std::thread::spawn` TSF COM 轮询（原占 `198.8 s` 已退出线程 CPU）收敛为 **1 条常驻 `SLU - TSF COM` 线程** + 焦点变更事件唤醒（3s 空闲兜底）。
   - `user_folders/application/windows.rs`：将 7 个递归 `Debouncer`（14 线程）合并为 **1 个共享 `NonRecursive` `Debouncer`**。
   - `app_previews/application/mod.rs`：用共享 `KeyedDebounce<WindowHandle>` 替代逐窗线程，并在 `Minimal`/`Extreme` 或 `pausePreviewsWhenDockLocked && dockLocked` 时暂停后台抓帧（保留按需悬停回退）。
   - `notifications/application/windows/mod.rs` & `network/application/`：通知改为 `WpnServiceEvent` 驱动 + 30s 兜底并复用单 `UserNotificationListener`；网络状态抖动经 1.5s `KeyedDebounce` 合并。
   - **线程池与空闲定时器收缩**：Tokio 限为 `worker_threads(2)` / `max_blocking_threads(8)`；共享 6 线程 FIFO `event_dispatcher`（`SLU - EventWorker-0..5`）；`checksums.rs` 与 `start/` 改用局部 4 线程 `with_scoped_rayon_pool(4, ...)`（零常驻空闲 rayon 池）；空闲检查放宽（`hook 1s→5s`、`apps 5s→15s`、`cursor 250ms` 无监听即跳过）→ **`seelen-ui.exe` 线程从 `138–150` 降至 `92`（-33.3% / -38.7%），宿主提交内存从 `95.0 MB` 降至 `52.9 MB`（-44.3%），全树提交内存降至 `337.3 MB`**。
2. **共享渲染器零漂移（v3 前端）**：
   - 移除 `weg` 废弃的 `GetUserAppWindowsPreviews` / `UserAppWindowsPreviewsChanged` 订阅；按 `$effect` 动态门控 `GlobalMouseMove`（`fancy-toolbar` 在 `hideMode === Never` 时不订阅，`weg` 在 `dockLocked === true` 时退订）；`SANDBOX.compile()` 增加 128 项 LRU 缓存；`weg/state/jumpLists.ts` 限制 LRU 48 并清理已退出应用；移除 `icon_pack/mod.ts` 冗余双克隆；隐藏时跳过 `theming.ts` 60s 日期变量 DOM 写入；`apps-menu` 延迟加载 `SystemEnumSettings` 至首次打开并落盘 `system_settings_index_v1.json` 缓存。
3. **Quick Settings 常驻 + 通用弹窗 Keep-Alive LRU 池（v3 升级）**：
   - `@seelen/quick-settings` 永久固定保活（`lazy: false`、`closeOnHide: false`、静默 `ready({ show: false })`、`--process-per-site` + 7 项安全 WebView2 精简标志），静置 >35s 稳定 **`48.6 ms` 中位 / `50.0 ms` 最大**。
   - 新增 `widgets/popup_pool.rs`（`PopupKeepAlivePool`，默认 `popupKeepAliveMax = 3`）：`calendar` / `network` / `bluetooth` / `media` / `notifications` 均受池保活，>35s 后重开低至 **`32.8–33.0 ms`**；满槽时仅在锁外淘汰最久未用的隐藏弹窗，并在隐藏态自动暂停 `media-popup` 250 ms 计时器与蓝牙扫描。
4. **纵深硬移除 HDR + 空间 `#2148`（`250 ms`）+ `Esc` 关闭**：
   - 前端 `RadioButtons.svelte` 移除 HDR 开关 + 后端 `set_monitor_hdr()`/`WindowsMonitors::set_hdr()` 硬阻断为空操作；`actionEvaluator.ts` + `popup_toggle.ts` 按按钮物理矩形 `anchorRect ± 12 px` 精确作用域化 `REPEAT_CLICK_SUPPRESS_MS = 250`，全弹窗 `blur` / `re-click` / `Esc` 100% 通过。
5. **托盘 PNG 零泄漏 + `S_OK (0x00000000)` 过滤 + 全零日志噪音**：
   - `tray_icon.rs` 像素哈希去重缓存（`maxTrayIconsPerOwner = 4`）+ `trayThrottleMs = 300` 合并节流；`error.rs` 过滤 Windows 伪错误 `S_OK (0x00000000)`；非打包 WinRT `0x80070490`、Win11 24H2 Wi-Fi `0x80070005` 及悬挂 `.lnk` 图标（含 `get_shell_icon` 回退与去重）降级 `debug!`；`slu_ipc::app` 降至 `Debug` → **60s 稳态日志 `0 B / 0 行`，全会话 `0 WARN / 0 ERROR / 0 Panic`**。
6. **原生 Dock 锁定（零顺序竞态）+ 阻塞式优雅退出**：
   - `dock_lock.rs` 以 `DOCK_LOCK_OP` 串行，先完成 `SetWindowRgn` + `SetProp("Harbor.DockToggle.Mask.1")` 再发布状态与持久化 `dock_locked.json`；`main.rs` 退出时使用 3 秒有界阻塞 `ServicePipe::request_sync(SvcAction::Stop)`。

---

## 2. Harbor Lite v3 开放接口与声明式配置参考

### 2.1 声明式运行时配置（`%APPDATA%\com.harbor.seelen-lite\harbor-lite.json`）
由 `Seed-HarborLiteConfig.ps1` 首次自动生成，`-UpdateOnly` 时严格保留用户自定义值：
```json
{
  "popupKeepAliveMax": 3,
  "keepAliveWidgets": ["@seelen/quick-settings"],
  "pausePreviewsWhenDockLocked": true,
  "trayThrottleMs": 300,
  "maxTrayIconsPerOwner": 4,
  "apiEnabled": true,
  "apiPort": 37075
}
```

### 2.2 本地回环 HTTP / WebSocket API 与离线诊断面板（`http://127.0.0.1:37075`）
- **安全边界**：严格绑定 `127.0.0.1`、关闭通配 CORS（无 `Access-Control-Allow-Origin: *`）；所有写操作（`POST`）与 WebSocket 事件流强制校验每次启动生成的 256-bit 随机十六进制令牌（`%LOCALAPPDATA%\com.harbor.seelen-lite\api.token`，受保护 NTFS DACL 仅允许 `SYSTEM` / `Administrators` / 当前用户，无继承、无 `Users`/`Everyone`，支持 `Authorization: Bearer <token>` 或 `X-Harbor-Token: <token>`，严禁打印明文）。
- **免令牌只读端点（`GET`）**：
  - `GET /dashboard` — 零外链、零外部 CDN/字体、严格 CSP 的离线暗色玻璃诊断与 API 调试面板
  - `GET /api/v1/health` — 健康状态、PID、运行秒数、错误/警告计数、PNG 数、剪贴板隔离状态
  - `GET /api/v1/state` — 聚合状态与当前生效 `harbor-lite.json` 配置
  - `GET /api/v1/widgets` — 全部 19 个组件注册状态与 Keep-Alive LRU 池明细
  - `GET /api/v1/dock` — 原生三屏 Dock 锁定状态与持久化信息
  - `GET /api/v1/perf` — 宿主实时句柄、线程、GDI/USER、内存、CPU、预览暂停与 LRU 池指标
  - `GET /api/v1/schema.json` — 全部端点机器可读 JSON Schema
- **令牌鉴权控制与事件流端点（需 Bearer / `X-Harbor-Token`）**：
  - `POST /api/v1/dock/{lock|unlock|toggle}` — 锁定 / 解锁 / 切换所有屏幕 Dock
  - `POST /api/v1/widgets/{id}/{trigger|dismiss|reload|prewarm}` — 触发 / 收起 / 重载 / 预热指定组件
  - `POST /api/v1/theme/reload` — 热重载主题与配置
  - `POST /api/v1/app/quit` — 阻塞式优雅退出 Harbor Lite
  - `GET /api/v1/events?token=<token>&events=...` — 实时受控 WebSocket 事件流

### 2.3 便携 CLI（`.\dist\slu.exe --json`）
支持全局 `--json` 结构化输出（5 个已裁剪命令已在 `--help` 隐藏，兼容原有 `slu weg *`）：
```powershell
dist\slu.exe health --json                     # 健康快照
dist\slu.exe status --json                     # 聚合状态与配置
dist\slu.exe perf --json                       # 宿主性能与 Keep-Alive 池指标
dist\slu.exe dock status --json                # 原生 Dock 锁定状态（另支持 lock / unlock / toggle）
dist\slu.exe widget list --json                # 组件与池状态列表（另支持 status / trigger / dismiss / reload / prewarm <id>）
dist\slu.exe tray list --json                  # 当前系统托盘图标快照
dist\slu.exe theme reload --json               # 热重载主题
dist\slu.exe weg lock-status|lock|unlock|toggle-lock  # 兼容旧版 Dock 锁子命令
```

### 2.4 PowerShell SDK（`.\harbor-lite-tools\HarborLite.psm1`）
兼容 Windows PowerShell 5.1 与 PowerShell 7；优先走 `127.0.0.1:37075`，不可达时自动回退至 `dist\slu.exe --json`；`POST` 写操作仅在内存临时读取 `api.token`，绝不打印或落盘令牌：
```powershell
Import-Module .\harbor-lite-tools\HarborLite.psm1 -Force

Get-HarborLiteHealth                           # GET /api/v1/health
Get-HarborLiteState                            # GET /api/v1/state
Get-HarborLiteWidgets                          # GET /api/v1/widgets
Get-HarborLitePerf                             # GET /api/v1/perf
Get-HarborLiteDockLock                         # GET /api/v1/dock
Set-HarborLiteDockLock -Toggle                 # 支持开关参数: -Toggle / -Locked / -Unlocked
Invoke-HarborLiteWidget -Id '@seelen/quick-settings' -Action Trigger  # Trigger|Dismiss|Reload|Prewarm
Invoke-HarborLiteThemeReload                   # POST /api/v1/theme/reload
Stop-HarborLite                                # POST /api/v1/app/quit（失败回退 Quit-HarborLite.ps1）
```

---

## 3. 本地零停机重建命令（Windows x64）

- **工具链前提**：`rust-toolchain.toml` 自动锁定 `nightly-2026-05-22`（`x86_64-pc-windows-msvc`）、MSVC Build Tools 2022 + Windows SDK `10.0.22621.0`、Node.js `v24+` + `npm`。
- **零停机布局**：前端产物输出至 `./dist-ui`（`src/tauri.conf.json` 指向 `../dist-ui`），`cleanDist()` 绝不触碰运行中的 `dist\*.exe`/`*.dll`；新产物暂存 `dist-next\` 后 64 ms 原子切换。

```powershell
Set-Location <repo-root>
npm ci
npm run build:lib
npm run type-check
npm test
npm run build:ui -- --production
cargo check --workspace --tests
cargo test --workspace
cargo build --release -p sluhk
cargo build --release -p seelen-ui --bins --features custom-protocol
```

---

## 4. 便携产物清单与 SHA-256（v3 `.\dist\`）

| 文件 | v1 大小 | v2 大小 | **v3 大小** | **v3 SHA-256** |
|---|---:|---:|---:|---|
| **`seelen-ui.exe`** | 52.38 MB | 29.33 MB | **29.46 MB** (`30,891,520 B`) | `900D703B2AC5C8560A2153647C518B0BCDB2AE19023EFE195E629C03971D12B3` |
| **`slu-service.exe`** | 1.23 MB | 1.23 MB | **1.23 MB** (`1,293,312 B`) | `BDC1FC5BD9C36473718F650A967E1AAEDDF811C0C5E12EE4457E832763F09429` |
| **`slu.exe`** | 7.72 MB | 7.72 MB | **7.73 MB** (`8,109,568 B`) | `E3C2665A90B9CBA69478272507C4377DA57C0DB1557B23A028011F8C7DE1B359` |
| **`sluhk.dll`** | 0.31 MB | 0.31 MB | **0.31 MB** (`324,608 B`) | `95119CDDAD98B61C4266240A6460AC5BAA38369F5CFEE340131728531E466CAA` |
| **`static\dashboard\index.html`** | — | — | `32,244 B` | 纳入 `SHA256SUMS`（`DF8BB0B5...`，前缀 `C5A974F5...`） |

---

## 5. 日常运维脚本与无损回滚

以下示例均在仓库根目录（`<repo-root>`）执行，所有脚本均自动基于 `$PSScriptRoot` 与 `%APPDATA%` / `%LOCALAPPDATA%` 解析路径，零硬编码目录：

```powershell
# 幂等刷新配置（补齐 harbor-lite.json，保留 dock_locked.json 与用户偏好）
& pwsh -NoProfile -ExecutionPolicy Bypass -File .\harbor-lite-tools\Seed-HarborLiteConfig.ps1 -UpdateOnly

# 脱离式安全启动（经 explorer.exe + Launch-HarborLite.lnk 启动，终端关闭不退出）
& pwsh -NoProfile -ExecutionPolicy Bypass -File .\harbor-lite-tools\Launch-HarborLite.ps1

# 只读健康体检（自动适配单屏、远程虚拟屏与物理多屏环境）
& pwsh -NoProfile -ExecutionPolicy Bypass -File .\harbor-lite-tools\Health-HarborLite.ps1 -StrictExitCode

# 优雅退出 Harbor Lite（恢复原生 Windows 任务栏）
& pwsh -NoProfile -ExecutionPolicy Bypass -File .\harbor-lite-tools\Quit-HarborLite.ps1

# 可选本地备份回滚（若曾手工备份 dist-v2-backup\ 或 dist-v1-backup\）
& pwsh -NoProfile -ExecutionPolicy Bypass -File .\harbor-lite-tools\Quit-HarborLite.ps1
Copy-Item .\dist-v2-backup\* .\dist\ -Force
& pwsh -NoProfile -ExecutionPolicy Bypass -File .\harbor-lite-tools\Launch-HarborLite.ps1

# 一键无损回滚至原版商店 MSIX Seelen UI（商店配置 100% 完好）
& pwsh -NoProfile -ExecutionPolicy Bypass -File .\harbor-lite-tools\Rollback-ToStoreSeelen.ps1
```
