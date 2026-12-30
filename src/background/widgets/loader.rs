use std::{
    sync::{
        Arc,
        atomic::{AtomicU8, AtomicU64, Ordering},
    },
    time::Duration,
};

use seelen_core::{
    resource::{Widget, WidgetId, WidgetInstanceMode, WidgetStatus},
    system_state::WindowHandle,
};
use tauri::{Emitter, Listener};
use tauri_plugin_dialog::{DialogExt, MessageDialogButtons, MessageDialogKind};
use uuid::Uuid;

use crate::{
    app::get_app_handle,
    error::ResultLogExt,
    get_tokio_handle,
    resources::RESOURCES,
    state::FULL_STATE,
    system_modules::monitors::MonitorManager,
    utils::lock_free::SyncHashMap,
    widgets::{
        WidgetWebviewLabel, flush_pending_trigger,
        manager::{GAME_MODE_ACTIVE, WIDGET_MANAGER},
        notify_widget_statuses_change,
        webview::{self, WidgetWebview},
        weg::SeelenWeg,
    },
};

pub enum PodSource {
    Static,
    Runtime,
}

const LIVENESS_PROVE_INTERVAL: Duration = Duration::from_secs(5);
const LIVENESS_PROVE_WAIT_TIMEOUT: Duration = Duration::from_secs(3);
const LIVENESS_PROVE_MAX_RETRIES: u8 = 5;
// A webview still on its first mount (cold WebView2 profile, slow devices) does not answer
// pings yet; reloading it would only restart the mount. Missed pings are ignored meanwhile.
const LIVENESS_MOUNT_GRACE_PERIOD: Duration = Duration::from_secs(60);
// Grace period after session resume or soft_restart to let the webview finish reloading.
const LIVENESS_RELOAD_GRACE_PERIOD: Duration = Duration::from_secs(10);
// Widgets sit occluded/background almost all the time, so the OS never signals real
// memory pressure to their renderer and the JS heap balloons unchecked. Simulating it
// periodically forces WebView2 to actually release freed pages back to the OS.
const MEMORY_PRESSURE_INTERVAL: Duration = Duration::from_secs(30);

/// Identifies a pod among the ones that shared its label over time.
static NEXT_POD_ID: AtomicU64 = AtomicU64::new(0);

pub struct WidgetDeployment {
    pub definition: Arc<Widget>,
    pub pods: SyncHashMap<WidgetWebviewLabel, WidgetPod>,
}

impl WidgetDeployment {
    pub fn new(definition: Arc<Widget>) -> Self {
        log::trace!("Registering widget: {}", definition.id);
        Self {
            definition,
            pods: SyncHashMap::new(),
        }
    }

    /// Re-evaluates all widget instances and returns any evicted pods so the caller can drop
    /// their WebView windows AFTER releasing `WIDGET_MANAGER.deployments`'s `TracedMutex`.
    #[must_use]
    pub fn reconcile(&self) -> Vec<WidgetPod> {
        match self.definition.instances {
            WidgetInstanceMode::Single => {
                if self.pods.is_empty() {
                    let label = WidgetWebviewLabel::new(&self.definition.id, None, None);
                    let instance = WidgetPod::create(label, None, PodSource::Static);
                    self.pods.upsert(instance.label.clone(), instance);
                }
                Vec::new()
            }
            WidgetInstanceMode::Multiple => {
                let nil_id = Uuid::nil();
                if !self.definition.lazy && self.pods.is_empty() {
                    let label = WidgetWebviewLabel::new(&self.definition.id, None, Some(&nil_id));
                    let instance = WidgetPod::create(label, None, PodSource::Static);
                    self.pods.upsert(instance.label.clone(), instance);
                }

                let replicas_ids = FULL_STATE
                    .load()
                    .get_widget_instances_ids(&self.definition.id);

                // Remove deleted static instances; drop them outside the registry locks.
                let removed = self.pods.retain_and_collect(|(label, pod)| {
                    if matches!(pod.source, PodSource::Runtime) {
                        return true;
                    }
                    let instance_id = label.instance_id.expect("Missing instance id");
                    instance_id == nil_id || replicas_ids.contains(&instance_id)
                });

                // Add new instances
                for replica_id in replicas_ids {
                    if !self
                        .pods
                        .any(|(label, _)| label.instance_id == Some(replica_id))
                    {
                        let label =
                            WidgetWebviewLabel::new(&self.definition.id, None, Some(&replica_id));
                        let instance = WidgetPod::create(label, None, PodSource::Static);
                        self.pods.upsert(instance.label.clone(), instance);
                    }
                }
                removed
            }
            WidgetInstanceMode::ReplicaByMonitor => {
                let configs = FULL_STATE.load();
                let connected_ids = MonitorManager::instance().get_cached_ids();

                // Remove disabled or disconnected instances; drop them outside the registry locks.
                let removed = self.pods.retain_and_collect(|(label, _)| {
                    let monitor_id = label.monitor_id.as_ref().expect("Missing monitor id");
                    connected_ids.contains(monitor_id)
                        && configs.is_widget_enable_on_monitor(&self.definition.id, monitor_id)
                });

                // Add new/enabled instances
                for monitor_id in connected_ids {
                    if self
                        .pods
                        .any(|(label, _)| label.monitor_id.as_ref() == Some(&monitor_id))
                    {
                        continue;
                    }

                    if !configs.is_widget_enable_on_monitor(&self.definition.id, &monitor_id) {
                        continue;
                    }

                    let label =
                        WidgetWebviewLabel::new(&self.definition.id, Some(&monitor_id), None);
                    let instance = WidgetPod::create(label, None, PodSource::Static);
                    self.pods.upsert(instance.label.clone(), instance);
                }
                removed
            }
        }
    }

    /// The returned creations must be executed after releasing the registry locks.
    #[must_use]
    pub fn start_all_webviews(&self) -> Vec<WebviewCreation> {
        let mut creations = Vec::new();
        self.pods.for_each(|(_k, pod)| {
            creations.extend(pod.run(&self.definition));
        });
        creations
    }

    /// The returned creation must be executed after releasing the registry locks.
    #[must_use]
    pub fn start_webview(&self, label: &WidgetWebviewLabel) -> Option<WebviewCreation> {
        self.pods
            .get(label, |pod| pod.run(&self.definition))
            .flatten()
    }

    pub fn create_runtime_instance(&self, instance_id: &Uuid, owner_hwnd: Option<WindowHandle>) {
        let label = WidgetWebviewLabel::new(&self.definition.id, None, Some(instance_id));
        let instance = WidgetPod::create(label, owner_hwnd, PodSource::Runtime);
        self.pods.upsert(instance.label.clone(), instance);
    }

    #[must_use]
    pub fn take_pod(&self, label: &WidgetWebviewLabel) -> Option<WidgetPod> {
        self.pods.remove(label)
    }
}

pub struct WidgetPod {
    pub label: WidgetWebviewLabel,
    pub source: PodSource,
    id: u64,

    window: Option<WidgetWebview>,
    _status: WidgetStatus,
    owner_hwnd: Option<WindowHandle>,

    live: Arc<tokio::sync::Notify>,
    liveness_event_id: Option<tauri::EventId>,
    liveness_prove_handle: Option<tokio::task::JoinHandle<()>>,
    memory_pressure_handle: Option<tokio::task::JoinHandle<()>>,
    retries: Arc<AtomicU8>,
}

impl WidgetPod {
    fn create(
        label: WidgetWebviewLabel,
        owner_hwnd: Option<WindowHandle>,
        source: PodSource,
    ) -> Self {
        Self {
            label,
            source,
            id: NEXT_POD_ID.fetch_add(1, Ordering::Relaxed),
            window: None,
            _status: WidgetStatus::Pending,
            owner_hwnd,
            live: Arc::new(tokio::sync::Notify::new()),
            liveness_event_id: None,
            liveness_prove_handle: None,
            memory_pressure_handle: None,
            retries: Arc::new(AtomicU8::new(0)),
        }
    }

    pub fn status(&self) -> &WidgetStatus {
        &self._status
    }

    pub fn hwnd(&self) -> Option<WindowHandle> {
        webview::native_window(&self.window.as_ref()?.0)
            .ok()
            .map(|window| window.handle())
    }

    pub fn set_status(&mut self, status: WidgetStatus) {
        log::trace!(target: &self.label.decoded, "status changed to: {status:?}");
        self._status = status;
        notify_widget_statuses_change();
    }

    pub fn is_ready(&self) -> bool {
        self.window.is_some() && self.status() == &WidgetStatus::Ready
    }

    pub fn is_visible(&self) -> bool {
        self.window
            .as_ref()
            .and_then(|w| w.0.is_visible().ok())
            .unwrap_or(false)
    }

    pub fn webview_handle(&self) -> Option<tauri::WebviewWindow> {
        self.window.as_ref().map(|w| w.handle())
    }

    /// Marks the pod as restarting and returns a cloned webview handle so `reload()` executes
    /// AFTER releasing both `WIDGET_MANAGER.deployments` and `deployment.pods` `TracedMutex` locks.
    #[must_use]
    pub fn soft_restart(&mut self) -> Option<tauri::WebviewWindow> {
        let handle = self.window.as_ref()?.handle();
        self.set_status(WidgetStatus::Restarting);
        Some(handle)
    }

    /// Marks the pod as being created. The webview itself is built by the returned
    /// [`WebviewCreation`], outside the registry locks: building a WebView2 can take seconds on
    /// a cold start, and holding the locks meanwhile blocks (or times out) every other widget
    /// operation.
    fn run(&mut self, definition: &Arc<Widget>) -> Option<WebviewCreation> {
        if self.status() != &WidgetStatus::Pending {
            return None;
        }

        self.set_status(WidgetStatus::Creating);
        Some(WebviewCreation {
            definition: definition.clone(),
            label: self.label.clone(),
            owner_hwnd: self.owner_hwnd,
            pod_id: self.id,
        })
    }

    /// Returns whether the pod is ready to receive triggers (and its native HWND if `@seelen/weg`
    /// so Harbor Lite can immediately re-apply persisted 3-screen Dock lock outside locks).
    fn attach(&mut self, window: WidgetWebview) -> (bool, Option<WindowHandle>) {
        self.window = Some(window);
        // The webview can report its status before it gets attached here.
        if self.status() == &WidgetStatus::Creating {
            self.set_status(WidgetStatus::Mounting);
        } else {
            notify_widget_statuses_change();
        }
        self.start_liveness_prove();
        self.start_memory_pressure_simulation();
        let weg_hwnd = (self.label.widget_id == WidgetId::known_weg())
            .then(|| self.hwnd())
            .flatten();
        (self.is_ready(), weg_hwnd)
    }

    fn start_memory_pressure_simulation(&mut self) {
        let Some(window) = &self.window else {
            return;
        };
        let webview = window.handle();

        let handle = get_tokio_handle().spawn(async move {
            loop {
                tokio::time::sleep(MEMORY_PRESSURE_INTERVAL).await;
                webview::simulate_memory_pressure(&webview);
            }
        });

        self.memory_pressure_handle = Some(handle);
    }

    fn start_liveness_prove(&mut self) {
        if let Some(window) = &self.window {
            if let Some(old_id) = self.liveness_event_id.take() {
                window.0.unlisten(old_id);
            }
            let live = self.live.clone();
            let event_id = window.0.listen("internal::liveness-pong", move |_event| {
                live.notify_waiters();
            });
            self.liveness_event_id = Some(event_id);
        }

        let live = self.live.clone();
        let label = self.label.clone();
        let retries = self.retries.clone();

        let handle = get_tokio_handle().spawn(async move {
            let app = get_app_handle();
            let mut was_suspended = false;
            let mount_deadline = tokio::time::Instant::now() + LIVENESS_MOUNT_GRACE_PERIOD;

            loop {
                tokio::time::sleep(LIVENESS_PROVE_INTERVAL).await;
                if !crate::platform::session::is_interactive() {
                    was_suspended = true;
                    continue;
                }

                // After session resume, reset state and wait for webview to finish reloading.
                if was_suspended {
                    was_suspended = false;
                    retries.store(0, Ordering::SeqCst);
                    tokio::time::sleep(LIVENESS_RELOAD_GRACE_PERIOD).await;
                    continue;
                }

                // `notify_waiters` only wakes futures that already exist: create it before the
                // ping so a fast pong is not lost.
                let pong = live.notified();
                let _ = app.emit_to(&label.raw, "internal::liveness-ping", ());

                tokio::select! {
                    _ = pong => {
                        // Widget is healthy: reset consecutive failure counter.
                        retries.store(0, Ordering::SeqCst);
                    }
                    _ = tokio::time::sleep(LIVENESS_PROVE_WAIT_TIMEOUT) => {
                        if tokio::time::Instant::now() < mount_deadline && is_mounting(&label) {
                            log::debug!("Liveness ping missed during the initial mount of {label}");
                            continue;
                        }

                        let attempt = retries.fetch_add(1, Ordering::SeqCst);
                        log::warn!("Liveness prove failed for {label} (attempt {}/{LIVENESS_PROVE_MAX_RETRIES}), reloading webview.", attempt + 1);

                        if attempt < LIVENESS_PROVE_MAX_RETRIES {
                            let reload_handle = WIDGET_MANAGER
                                .deployments
                                .get(&label.widget_id, |deployment| {
                                    deployment
                                        .pods
                                        .get(&label, |pod| pod.soft_restart())
                                        .flatten()
                                })
                                .flatten();
                            // Execute WebView2 reload AFTER releasing TracedMutex locks.
                            if let Some(webview) = reload_handle {
                                webview.reload().log_error();
                            }
                        } else {
                            log::error!("Liveness prove failed for {label} too many times, giving up.");
                            let lang = rust_i18n::locale();
                            let widget_name = RESOURCES
                                .widgets
                                .read_async(&label.widget_id, |_, w| {
                                    w.metadata.display_name.get(&lang).to_string()
                                })
                                .await
                                .unwrap_or_else(|| label.widget_id.to_string());
                            app.dialog()
                                .message(t!("widget_liveness.failed_description", widget_name = widget_name))
                                .title(t!("widget_liveness.failed_title"))
                                .kind(MessageDialogKind::Error)
                                .buttons(MessageDialogButtons::Ok)
                                .show(|_| {});
                            break;
                        }
                    }
                }
            }
        });

        self.liveness_prove_handle = Some(handle);
    }
}

impl Drop for WidgetPod {
    fn drop(&mut self) {
        log::trace!(target: &self.label.decoded, "dropped");
        if let (Some(event_id), Some(window)) = (self.liveness_event_id.take(), &self.window) {
            window.0.unlisten(event_id);
        }
        if let Some(handle) = self.liveness_prove_handle.take() {
            handle.abort();
        }
        if let Some(handle) = self.memory_pressure_handle.take() {
            handle.abort();
        }
    }
}

/// A webview build requested by [`WidgetPod::run`], executed without holding any lock.
pub struct WebviewCreation {
    definition: Arc<Widget>,
    label: WidgetWebviewLabel,
    owner_hwnd: Option<WindowHandle>,
    pod_id: u64,
}

impl WebviewCreation {
    pub fn execute(self) {
        let window = match WidgetWebview::create(&self.definition, &self.label, self.owner_hwnd) {
            Ok(window) => window,
            Err(err) => {
                log::error!("Failed to create webview {}: {err}", self.label);
                self.with_pod(|pod| pod.set_status(WidgetStatus::CrashedOnCreation));
                return;
            }
        };

        watch_destruction(&window, self.label.clone(), self.pod_id);
        if self.definition.debug {
            window.0.open_devtools();
        }

        let mut window = Some(window);
        let attach_result =
            self.with_pod(|pod| pod.attach(window.take().expect("window already taken")));
        // The pod was removed or replaced while its webview was being built: the orphan
        // window is destroyed here, outside the registry locks.
        drop(window);

        if let Some((ready, weg_hwnd)) = attach_result {
            if let Some(hwnd) = weg_hwnd {
                SeelenWeg::apply_dock_lock_to_hwnd(hwnd);
            }
            if ready {
                flush_pending_trigger(&self.label);
            }
        }
    }

    /// Runs `f` only if the pod that requested this creation still exists.
    fn with_pod<T>(&self, f: impl FnOnce(&mut WidgetPod) -> T) -> Option<T> {
        WIDGET_MANAGER
            .deployments
            .get(&self.label.widget_id, |deploy| {
                deploy
                    .pods
                    .get(&self.label, |pod| (pod.id == self.pod_id).then(|| f(pod)))
                    .flatten()
            })
            .flatten()
    }
}

fn watch_destruction(window: &WidgetWebview, label: WidgetWebviewLabel, pod_id: u64) {
    window.0.on_window_event(move |event| {
        if let tauri::WindowEvent::Destroyed = event {
            // Defer window creation off the UI message-loop thread.
            // Calling start_all_webviews() (→ WidgetWebview::create → builder.build)
            // synchronously here triggers a re-entrant ZwUserDestroyWindow while the
            // message pump is still inside the destruction handler, which causes the
            // APPLICATION_HANG_ENDTASK_HungThreadIsIdle crash.
            let label = label.clone();
            std::thread::spawn(move || {
                let mut dropped_pods = Vec::new();
                let creations = WIDGET_MANAGER
                    .deployments
                    .get(&label.widget_id, |deploy| {
                        // A newer pod already owns this label: the window was an older one's.
                        if deploy
                            .pods
                            .get(&label, |pod| pod.id != pod_id)
                            .unwrap_or(false)
                        {
                            return Vec::new();
                        }
                        if let Some(old_pod) = deploy.take_pod(&label) {
                            dropped_pods.push(old_pod);
                        }
                        crate::widgets::popup_pool::remove(&label.widget_id);
                        dropped_pods.extend(deploy.reconcile());
                        // suspend_all() destroys every widget when game mode starts; respawning
                        // here would bring them back on top of the game. resume_all() starts
                        // them again once game mode ends.
                        let pinned_keep_alive = crate::state::harbor_lite::get_config()
                            .is_pinned_keep_alive(&deploy.definition.id.to_string());
                        if (deploy.definition.lazy && !pinned_keep_alive)
                            || GAME_MODE_ACTIVE.load(Ordering::Acquire)
                        {
                            return Vec::new();
                        }
                        deploy.start_all_webviews()
                    })
                    .unwrap_or_default();
                // Drop evicted pods outside WIDGET_MANAGER.deployments TracedMutex.
                drop(dropped_pods);
                for creation in creations {
                    creation.execute();
                }
            });
        }
    });
}

fn is_mounting(label: &WidgetWebviewLabel) -> bool {
    WIDGET_MANAGER
        .deployments
        .get(&label.widget_id, |deploy| {
            deploy
                .pods
                .get(label, |pod| pod.status() == &WidgetStatus::Mounting)
        })
        .flatten()
        .unwrap_or(false)
}
