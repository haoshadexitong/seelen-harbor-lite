//! Harbor Lite v3 loopback REST & WebSocket diagnostics / automation API (`127.0.0.1:37075`).
//!
//! - Read-only `GET /dashboard` and `GET /api/v1/*` are accessible on loopback without auth.
//! - All mutating `POST /api/v1/*` and external `GET /api/v1/events` WebSocket require the
//!   per-boot user-DACL token in `%LOCALAPPDATA%\com.harbor.seelen-lite\api.token`.
//! - Shared snapshot builders are also called directly by `slu.exe --json`.

use std::path::Path;

use salvo::{
    http::{HeaderValue, header},
    prelude::*,
    websocket::WebSocketUpgrade,
};
use seelen_core::{
    handlers::SeelenEvent,
    resource::{ResourceKind, WidgetId, WidgetTriggerPayload},
};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::{
    app::emit_to_webviews,
    error::Result,
    logger,
    resources::RESOURCES,
    server::{auth, events::handle_external_connection},
    state::{FULL_STATE, PERFORMANCE_MODE, harbor_lite},
    system_modules::{
        app_previews::AppPreviewsManager, monitors::MonitorManager, system_tray::SystemTrayManager,
    },
    utils::constants::SEELEN_COMMON,
    widgets::{
        dismiss_widget_internal, manager::WIDGET_MANAGER, popup_pool, trigger_widget_internal,
        weg::SeelenWeg,
    },
};

const HARBOR_LITE_EDITION: &str = "harbor-lite-v3";
const STRIPPED_MODULES_COUNT: usize = 11;

const DASHBOARD_HTML: &str = include_str!("../../static/dashboard/index.html");
const DASHBOARD_CSP: &str = "default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; connect-src 'self' ws://127.0.0.1:*; img-src 'self' data:";

// ── Shared Data Builders (used by HTTP API & `slu.exe --json`) ────────────────

#[derive(Debug, Default, Clone, Copy)]
pub struct ProcessPerfMetrics {
    pub pid: u32,
    pub handle_count: u32,
    pub thread_count: u32,
    pub gdi_objects: u32,
    pub user_objects: u32,
    pub working_set_bytes: u64,
    pub private_bytes: u64,
    pub cpu_time_ms: u64,
}

#[cfg(windows)]
pub fn collect_process_perf() -> ProcessPerfMetrics {
    use windows::Win32::{
        Foundation::{CloseHandle, FILETIME},
        System::{
            Diagnostics::ToolHelp::{
                CreateToolhelp32Snapshot, TH32CS_SNAPTHREAD, THREADENTRY32, Thread32First,
                Thread32Next,
            },
            ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX},
            Threading::{
                GR_GDIOBJECTS, GR_USEROBJECTS, GetCurrentProcess, GetCurrentProcessId,
                GetGuiResources, GetProcessHandleCount, GetProcessTimes,
            },
        },
    };

    let pid = unsafe { GetCurrentProcessId() };
    let hproc = unsafe { GetCurrentProcess() };

    let mut handle_count = 0u32;
    let _ = unsafe { GetProcessHandleCount(hproc, &mut handle_count) };

    let gdi_objects = unsafe { GetGuiResources(hproc, GR_GDIOBJECTS) };
    let user_objects = unsafe { GetGuiResources(hproc, GR_USEROBJECTS) };

    let mut pmc = PROCESS_MEMORY_COUNTERS_EX::default();
    let pmc_size = std::mem::size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32;
    let (working_set_bytes, private_bytes) = if unsafe {
        GetProcessMemoryInfo(hproc, &mut pmc as *mut _ as *mut _, pmc_size)
    }
    .is_ok()
    {
        (pmc.WorkingSetSize as u64, pmc.PrivateUsage as u64)
    } else {
        (0, 0)
    };

    let (mut creation, mut exit, mut kernel, mut user) = (
        FILETIME::default(),
        FILETIME::default(),
        FILETIME::default(),
        FILETIME::default(),
    );
    let cpu_time_ms =
        if unsafe { GetProcessTimes(hproc, &mut creation, &mut exit, &mut kernel, &mut user) }
            .is_ok()
        {
            let k = ((kernel.dwHighDateTime as u64) << 32) | (kernel.dwLowDateTime as u64);
            let u = ((user.dwHighDateTime as u64) << 32) | (user.dwLowDateTime as u64);
            (k.saturating_add(u)) / 10_000
        } else {
            0
        };

    let mut thread_count = 0u32;
    if let Ok(snap) = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0) } {
        let mut entry = THREADENTRY32 {
            dwSize: std::mem::size_of::<THREADENTRY32>() as u32,
            ..Default::default()
        };
        if unsafe { Thread32First(snap, &mut entry) }.is_ok() {
            loop {
                if entry.th32OwnerProcessID == pid {
                    thread_count += 1;
                }
                if unsafe { Thread32Next(snap, &mut entry) }.is_err() {
                    break;
                }
            }
        }
        let _ = unsafe { CloseHandle(snap) };
    }

    ProcessPerfMetrics {
        pid,
        handle_count,
        thread_count,
        gdi_objects,
        user_objects,
        working_set_bytes,
        private_bytes,
        cpu_time_ms,
    }
}

#[cfg(not(windows))]
pub fn collect_process_perf() -> ProcessPerfMetrics {
    ProcessPerfMetrics {
        pid: std::process::id(),
        ..Default::default()
    }
}

#[cfg(windows)]
fn is_service_pipe_running() -> bool {
    use slu_utils::windows::WindowsString;
    use slu_ipc::{IPC, ServiceIpc};
    use windows::Win32::{
        Foundation::{ERROR_SEM_TIMEOUT, GetLastError},
        System::Pipes::WaitNamedPipeW,
    };

    let pipe = WindowsString::from_str(&ServiceIpc::path());
    let ok = unsafe { WaitNamedPipeW(pipe.as_pcwstr(), 0) }.as_bool();
    if ok {
        return true;
    }
    unsafe { GetLastError() == ERROR_SEM_TIMEOUT }
}

#[cfg(not(windows))]
fn is_service_pipe_running() -> bool {
    false
}

fn count_root_pngs(dir: &Path) -> usize {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return 0;
    };
    entries
        .flatten()
        .filter(|e| {
            let p = e.path();
            p.is_file()
                && p.extension()
                    .and_then(|ext| ext.to_str())
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("png"))
        })
        .count()
}

pub fn build_health_json() -> Value {
    let mut widgets_ready = 0usize;
    let mut widgets_total = 0usize;
    WIDGET_MANAGER.deployments.for_each(|(_, deploy)| {
        if deploy.pods.is_empty() {
            widgets_total += 1;
        } else {
            deploy.pods.for_each(|(_, pod)| {
                widgets_total += 1;
                if pod.is_ready() {
                    widgets_ready += 1;
                }
            });
        }
    });

    let pool = popup_pool::snapshot();
    let temp_pngs = count_root_pngs(SEELEN_COMMON.app_temp_dir());
    let clipboard_exists = SEELEN_COMMON.clipboard_history_path().exists();

    json!({
        "ok": true,
        "edition": HARBOR_LITE_EDITION,
        "version": env!("CARGO_PKG_VERSION"),
        "pid": std::process::id(),
        "uptimeSec": logger::process_uptime_secs(),
        "serviceRunning": is_service_pipe_running(),
        "dockLocked": SeelenWeg::is_dock_locked(),
        "widgetsReady": widgets_ready,
        "widgetsTotal": widgets_total,
        "keepAliveCount": pool.active.len() + pool.pinned.len(),
        "tempRootPngCount": temp_pngs,
        "clipboardHistoryExists": clipboard_exists,
        "strippedModulesCount": STRIPPED_MODULES_COUNT,
        "logErrors": logger::log_error_count(),
        "logWarns": logger::log_warn_count(),
    })
}

pub fn build_state_json() -> Value {
    let state = FULL_STATE.load();
    let monitors = MonitorManager::instance().get_cached_data();
    let config = harbor_lite::get_config();
    let perf_mode = format!("{:?}", PERFORMANCE_MODE.load());

    json!({
        "dockLocked": SeelenWeg::is_dock_locked(),
        "performanceMode": perf_mode,
        "activeThemes": state.settings.active_themes,
        "monitors": monitors,
        "config": *config,
    })
}

pub fn build_widgets_json() -> Value {
    let pool = popup_pool::snapshot();
    let cfg = harbor_lite::get_config();
    let mut rows: Vec<Value> = Vec::new();

    WIDGET_MANAGER.deployments.for_each(|(widget_id, deploy)| {
        let id_str = widget_id.to_string();
        let preset = format!("{:?}", deploy.definition.preset);
        let lazy = deploy.definition.lazy;
        let keep_alive = cfg.is_pinned_keep_alive(&id_str)
            || pool.active.iter().any(|active_id| active_id == &id_str);

        if deploy.pods.is_empty() {
            rows.push(json!({
                "id": id_str,
                "label": Value::Null,
                "status": "Pending",
                "preset": preset,
                "lazy": lazy,
                "keepAlive": keep_alive,
                "visible": false,
                "hwnd": Value::Null,
                "monitorId": Value::Null,
            }));
        } else {
            deploy.pods.for_each(|(_, pod)| {
                rows.push(json!({
                    "id": id_str,
                    "label": pod.label.raw,
                    "status": format!("{:?}", pod.status()),
                    "preset": preset,
                    "lazy": lazy,
                    "keepAlive": keep_alive,
                    "visible": pod.is_visible(),
                    "hwnd": pod.hwnd(),
                    "monitorId": pod.label.monitor_id.as_ref().map(|m| m.to_string()),
                }));
            });
        }
    });

    rows.sort_by(|a, b| {
        let ka = a["id"].as_str().unwrap_or("");
        let kb = b["id"].as_str().unwrap_or("");
        ka.cmp(kb)
    });

    json!({
        "widgets": rows,
        "keepAlivePool": pool,
    })
}

pub fn build_widget_status_json(widget_id: Option<&str>) -> Value {
    let all = build_widgets_json();
    let Some(target) = widget_id else {
        return all;
    };
    let filtered: Vec<Value> = all["widgets"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .filter(|item| item["id"].as_str() == Some(target))
        .collect();
    json!({
        "widgetId": target,
        "instances": filtered,
    })
}

pub fn build_dock_json() -> Value {
    let weg_id = WidgetId::known_weg();
    let mut pods = Vec::new();
    WIDGET_MANAGER.deployments.get(&weg_id, |deploy| {
        deploy.pods.for_each(|(_, pod)| {
            pods.push(json!({
                "label": pod.label.raw,
                "monitorId": pod.label.monitor_id.as_ref().map(|m| m.to_string()),
                "status": format!("{:?}", pod.status()),
                "visible": pod.is_visible(),
                "hwnd": pod.hwnd(),
            }));
        });
    });

    json!({
        "locked": SeelenWeg::is_dock_locked(),
        "pods": pods,
    })
}

pub fn build_perf_json() -> Value {
    let metrics = collect_process_perf();
    let pool = popup_pool::snapshot();

    json!({
        "pid": metrics.pid,
        "uptimeSec": logger::process_uptime_secs(),
        "handleCount": metrics.handle_count,
        "threadCount": metrics.thread_count,
        "gdiObjects": metrics.gdi_objects,
        "userObjects": metrics.user_objects,
        "workingSetBytes": metrics.working_set_bytes,
        "privateBytes": metrics.private_bytes,
        "cpuTimeMs": metrics.cpu_time_ms,
        "previewsPaused": AppPreviewsManager::is_paused(),
        "keepAlivePool": pool,
        "logErrors": logger::log_error_count(),
        "logWarns": logger::log_warn_count(),
    })
}

pub fn build_tray_list_json() -> Value {
    let icons = SystemTrayManager::instance().icons();
    json!({
        "count": icons.len(),
        "icons": icons,
    })
}

pub async fn reload_theme_and_config() -> Result<Value> {
    let config = harbor_lite::reload_config();
    RESOURCES.load_all_of_type(ResourceKind::Theme, false).await?;
    RESOURCES.emit_themes();
    emit_to_webviews(
        SeelenEvent::StateSettingsChanged,
        &FULL_STATE.load().settings,
    );
    Ok(json!({
        "ok": true,
        "themesCount": RESOURCES.themes().len(),
        "config": *config,
    }))
}

/// Static OpenAPI 3.1 specification describing the Harbor Lite v3 loopback API.
pub fn openapi_schema_json() -> &'static str {
    r#"{
  "openapi": "3.1.0",
  "info": {
    "title": "Harbor Lite Local API",
    "version": "3.0.0",
    "description": "Loopback-only (127.0.0.1) diagnostics, widget orchestration, and event stream API for Harbor Lite. Read-only GET endpoints are unauthenticated; mutating POST and /api/v1/events WebSocket require the per-boot user-DACL bearer token in %LOCALAPPDATA%\\com.harbor.seelen-lite\\api.token."
  },
  "servers": [
    { "url": "http://127.0.0.1:37075" }
  ],
  "components": {
    "securitySchemes": {
      "BearerAuth": { "type": "http", "scheme": "bearer" },
      "HarborToken": { "type": "apiKey", "in": "header", "name": "X-Harbor-Token" }
    }
  },
  "paths": {
    "/dashboard": { "get": { "summary": "Offline self-contained diagnostics and API playground HTML" } },
    "/api/v1/health": { "get": { "summary": "Process health, isolation, and log error/warn counters" } },
    "/api/v1/state": { "get": { "summary": "Dock lock, performance mode, monitors, active themes, and harbor-lite.json" } },
    "/api/v1/widgets": { "get": { "summary": "All widgets, pod statuses, HWNDs, and keep-alive LRU pool" } },
    "/api/v1/dock": { "get": { "summary": "3-screen native Dock lock state and active pod HWNDs" } },
    "/api/v1/perf": { "get": { "summary": "Live Win32 handle, thread, GDI/USER, memory, CPU, and pool telemetry" } },
    "/api/v1/schema.json": { "get": { "summary": "OpenAPI 3.1 JSON schema" } },
    "/api/v1/dock/lock": { "post": { "summary": "Lock 3-screen Dock hidden", "security": [{ "BearerAuth": [] }, { "HarborToken": [] }] } },
    "/api/v1/dock/unlock": { "post": { "summary": "Unlock and restore 3-screen Dock", "security": [{ "BearerAuth": [] }, { "HarborToken": [] }] } },
    "/api/v1/dock/toggle": { "post": { "summary": "Toggle 3-screen Dock lock", "security": [{ "BearerAuth": [] }, { "HarborToken": [] }] } },
    "/api/v1/widgets/{id}/trigger": { "post": { "summary": "Trigger a widget by URL-encoded widget id", "security": [{ "BearerAuth": [] }, { "HarborToken": [] }] } },
    "/api/v1/widgets/{id}/dismiss": { "post": { "summary": "Dismiss an open widget by URL-encoded widget id", "security": [{ "BearerAuth": [] }, { "HarborToken": [] }] } },
    "/api/v1/widgets/{id}/reload": { "post": { "summary": "Soft-reload active WebView(s) for a widget", "security": [{ "BearerAuth": [] }, { "HarborToken": [] }] } },
    "/api/v1/widgets/{id}/prewarm": { "post": { "summary": "Pre-warm a lazy widget WebView on demand", "security": [{ "BearerAuth": [] }, { "HarborToken": [] }] } },
    "/api/v1/theme/reload": { "post": { "summary": "Reload harbor-lite.json and user themes", "security": [{ "BearerAuth": [] }, { "HarborToken": [] }] } },
    "/api/v1/app/quit": { "post": { "summary": "Gracefully quit Harbor Lite (100ms deferred)", "security": [{ "BearerAuth": [] }, { "HarborToken": [] }] } },
    "/api/v1/events": { "get": { "summary": "Authenticated WebSocket stream (?token=...&events=a,b)", "security": [{ "BearerAuth": [] }, { "HarborToken": [] }] } }
  }
}"#
}

// ── HTTP Handlers ─────────────────────────────────────────────────────────────

#[handler]
pub async fn dashboard(res: &mut Response) {
    res.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("text/html; charset=utf-8"),
    );
    res.headers_mut().insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static(DASHBOARD_CSP),
    );
    res.headers_mut().insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    res.headers_mut().insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("no-store"),
    );
    res.render(Text::Html(DASHBOARD_HTML));
}

#[handler]
pub async fn api_health(res: &mut Response) {
    res.render(Json(build_health_json()));
}

#[handler]
pub async fn api_state(res: &mut Response) {
    res.render(Json(build_state_json()));
}

#[handler]
pub async fn api_widgets(res: &mut Response) {
    res.render(Json(build_widgets_json()));
}

#[handler]
pub async fn api_dock(res: &mut Response) {
    res.render(Json(build_dock_json()));
}

#[handler]
pub async fn api_perf(res: &mut Response) {
    res.render(Json(build_perf_json()));
}

#[handler]
pub async fn api_schema(res: &mut Response) {
    res.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/json; charset=utf-8"),
    );
    res.render(Text::Json(openapi_schema_json()));
}

#[handler]
pub async fn api_dock_action(req: &mut Request, res: &mut Response) {
    if !auth::require_auth(req, res) {
        return;
    }
    let action = req.param::<String>("action").unwrap_or_default();
    let result = match action.as_str() {
        "lock" => SeelenWeg::set_dock_locked(true),
        "unlock" => SeelenWeg::set_dock_locked(false),
        "toggle" => SeelenWeg::toggle_dock_lock(),
        _ => {
            res.status_code(StatusCode::NOT_FOUND);
            res.render(Json(json!({ "ok": false, "error": format!("unknown dock action: {action}") })));
            return;
        }
    };
    match result {
        Ok(locked) => res.render(Json(json!({ "ok": true, "locked": locked }))),
        Err(err) => {
            res.status_code(StatusCode::INTERNAL_SERVER_ERROR);
            res.render(Json(json!({ "ok": false, "error": err.to_string() })));
        }
    }
}

fn decode_widget_id(raw: &str) -> WidgetId {
    let decoded = urlencoding::decode(raw)
        .map(|cow| cow.into_owned())
        .unwrap_or_else(|_| raw.to_string());
    WidgetId::from(decoded)
}

#[handler]
pub async fn api_widget_action(req: &mut Request, res: &mut Response) {
    if !auth::require_auth(req, res) {
        return;
    }
    let raw_id = req.param::<String>("id").unwrap_or_default();
    let action = req.param::<String>("action").unwrap_or_default();
    let widget_id = decode_widget_id(&raw_id);

    let result: Result<Value> = match action.as_str() {
        "trigger" => trigger_widget_internal(WidgetTriggerPayload::new(widget_id.clone()))
            .map(|()| json!({ "ok": true, "id": widget_id.to_string(), "action": "trigger" })),
        "dismiss" => dismiss_widget_internal(widget_id.clone())
            .map(|()| json!({ "ok": true, "id": widget_id.to_string(), "action": "dismiss" })),
        "reload" => WIDGET_MANAGER.reload_widget(&widget_id).map(|count| {
            json!({ "ok": true, "id": widget_id.to_string(), "action": "reload", "reloaded": count })
        }),
        "prewarm" => WIDGET_MANAGER.prewarm_widget(&widget_id).map(|count| {
            json!({ "ok": true, "id": widget_id.to_string(), "action": "prewarm", "started": count })
        }),
        _ => {
            res.status_code(StatusCode::NOT_FOUND);
            res.render(Json(json!({ "ok": false, "error": format!("unknown widget action: {action}") })));
            return;
        }
    };

    match result {
        Ok(body) => res.render(Json(body)),
        Err(err) => {
            res.status_code(StatusCode::BAD_REQUEST);
            res.render(Json(json!({ "ok": false, "error": err.to_string() })));
        }
    }
}

#[handler]
pub async fn api_theme_reload(req: &mut Request, res: &mut Response) {
    if !auth::require_auth(req, res) {
        return;
    }
    match reload_theme_and_config().await {
        Ok(body) => res.render(Json(body)),
        Err(err) => {
            res.status_code(StatusCode::INTERNAL_SERVER_ERROR);
            res.render(Json(json!({ "ok": false, "error": err.to_string() })));
        }
    }
}

#[handler]
pub async fn api_app_quit(req: &mut Request, res: &mut Response) {
    if !auth::require_auth(req, res) {
        return;
    }
    tokio::spawn(async {
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        crate::tauri_handlers::Handlers::app_exit();
    });
    res.render(Json(json!({ "ok": true, "action": "quit" })));
}

/// Authenticated external WebSocket event stream:
/// `GET /api/v1/events?token=<api.token>&events=a,b` (or `Authorization: Bearer` / `X-Harbor-Token`).
#[handler]
pub async fn api_events_ws(
    req: &mut Request,
    res: &mut Response,
) -> std::result::Result<(), StatusError> {
    let Some(token) = auth::extract_ws_token(req) else {
        return Err(StatusError::unauthorized());
    };
    if !auth::verify_token(&token) {
        return Err(StatusError::unauthorized());
    }

    let initial_events: Vec<String> = req
        .query::<String>("events")
        .map(|raw| {
            raw.split(',')
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect()
        })
        .unwrap_or_default();

    let label = format!("api-ws-{}", Uuid::new_v4());
    WebSocketUpgrade::new()
        .upgrade(req, res, move |ws| {
            handle_external_connection(ws, label, initial_events)
        })
        .await
}

pub fn build_api_router() -> Router {
    Router::new()
        .push(Router::with_path("dashboard").get(dashboard))
        .push(
            Router::with_path("api/v1")
                .push(Router::with_path("health").get(api_health))
                .push(Router::with_path("state").get(api_state))
                .push(Router::with_path("widgets").get(api_widgets))
                .push(Router::with_path("dock").get(api_dock))
                .push(Router::with_path("perf").get(api_perf))
                .push(Router::with_path("schema.json").get(api_schema))
                .push(Router::with_path("dock/{action}").post(api_dock_action))
                .push(Router::with_path("widgets/{id}/{action}").post(api_widget_action))
                .push(Router::with_path("theme/reload").post(api_theme_reload))
                .push(Router::with_path("app/quit").post(api_app_quit))
                .push(Router::with_path("events").goal(api_events_ws)),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn openapi_schema_is_valid_json() {
        let parsed: Value = serde_json::from_str(openapi_schema_json()).unwrap();
        assert_eq!(parsed["openapi"], "3.1.0");
        assert!(parsed["paths"]["/api/v1/health"].is_object());
        assert!(parsed["paths"]["/api/v1/dock/toggle"].is_object());
        assert!(parsed["paths"]["/api/v1/events"].is_object());
    }

    #[test]
    fn decode_widget_id_handles_percent_encoded_ids() {
        let id = decode_widget_id("%40seelen%2Fquick-settings");
        assert_eq!(id.to_string(), "@seelen/quick-settings");
    }

    #[test]
    fn process_perf_metrics_collect_real_values() {
        let m = collect_process_perf();
        assert_eq!(m.pid, std::process::id());
        assert!(m.handle_count > 0);
        assert!(m.thread_count >= 1);
        assert!(m.working_set_bytes > 0);
    }

    #[test]
    fn dashboard_html_is_embedded_and_offline() {
        assert!(DASHBOARD_HTML.contains("/api/v1/health"));
        assert!(!DASHBOARD_HTML.contains("https://"));
        assert!(!DASHBOARD_HTML.contains("http://cdn"));
    }
}
