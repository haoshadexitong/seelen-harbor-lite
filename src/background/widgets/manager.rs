use std::{
    sync::{
        LazyLock,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use parking_lot::{Condvar, Mutex};
use seelen_core::{
    resource::{WidgetId, WidgetLoader, WidgetStatus},
    system_state::PowerMode,
};

use crate::{
    error::{Result, ResultLogExt},
    resources::RESOURCES,
    state::FULL_STATE,
    system_modules::{
        monitors::MonitorManager,
        power::{PowerEvent, PowerManager},
    },
    utils::lock_free::SyncHashMap,
    widgets::{
        WidgetWebviewLabel,
        loader::{WebviewCreation, WidgetDeployment, WidgetPod},
        weg::SeelenWeg,
    },
};

pub static WIDGET_MANAGER: LazyLock<WidgetManager> = LazyLock::new(WidgetManager::create);
pub static GAME_MODE_ACTIVE: AtomicBool = AtomicBool::new(false);

/// Signals once `@seelen/fancy-toolbar` reaches `Ready` so background pre-warm widgets
/// stagger after the visible toolbar/dock shell without delaying perceived startup.
static TOOLBAR_READY_GATE: LazyLock<(Mutex<bool>, Condvar)> =
    LazyLock::new(|| (Mutex::new(false), Condvar::new()));
const TOOLBAR_READY_WAIT_MAX: Duration = Duration::from_millis(2500);

pub struct WidgetManager {
    /// group of widgets instances by widget resource id
    pub deployments: SyncHashMap<WidgetId, WidgetDeployment>,
}

impl WidgetManager {
    fn create() -> Self {
        let sub_id = MonitorManager::subscribe(|_event| {
            WIDGET_MANAGER.reconcile().log_error();
        });
        MonitorManager::set_event_handler_priority(&sub_id, 1);

        PowerManager::subscribe(|event| {
            if let PowerEvent::ModeChanged { mode } = event
                && FULL_STATE.load().settings.suspend_on_game_mode
            {
                match mode {
                    PowerMode::GameMode => WIDGET_MANAGER.suspend_all(),
                    _ => WIDGET_MANAGER.resume_all().log_error(),
                }
            }
        });
        // events are only emitted once the manager exists
        PowerManager::instance();

        Self {
            deployments: SyncHashMap::new(),
        }
    }

    pub fn is_ready(&self, label: &WidgetWebviewLabel) -> bool {
        self.deployments
            .get(&label.widget_id, |deploy| {
                deploy.pods.any(|(key, pod)| key == label && pod.is_ready())
            })
            .unwrap_or(false)
    }

    pub fn set_status(&self, label: &WidgetWebviewLabel, status: WidgetStatus) {
        self.deployments.get(&label.widget_id, |deploy| {
            deploy.pods.get(label, |instance| {
                instance.set_status(status);
            });
        });

        if label.widget_id == WidgetId::known_toolbar() && status == WidgetStatus::Ready {
            let (lock, cvar) = &*TOOLBAR_READY_GATE;
            let mut ready = lock.lock();
            if !*ready {
                *ready = true;
                cvar.notify_all();
            }
        }
    }

    pub fn is_widget_visible(&self, widget_id: &WidgetId) -> bool {
        self.deployments
            .get(widget_id, |deploy| {
                deploy.pods.any(|(_, pod)| pod.is_visible())
            })
            .unwrap_or(false)
    }

    /// Closes all active WebView windows belonging to `widget_id` outside all internal locks.
    pub fn close_widget_webviews(&self, widget_id: &WidgetId) {
        let handles: Vec<tauri::WebviewWindow> = self
            .deployments
            .get(widget_id, |deploy| {
                deploy
                    .pods
                    .map(|(_, pod)| pod.webview_handle())
                    .into_iter()
                    .flatten()
                    .collect()
            })
            .unwrap_or_default();
        for webview in handles {
            let _ = webview.close();
        }
    }

    /// Soft-restarts all active WebViews for `widget_id`, returning how many were reloaded.
    pub fn reload_widget(&self, widget_id: &WidgetId) -> Result<usize> {
        let handles: Vec<tauri::WebviewWindow> = self
            .deployments
            .get(widget_id, |deploy| {
                let mut list = Vec::new();
                deploy.pods.for_each(|(_, pod)| {
                    if let Some(handle) = pod.soft_restart() {
                        list.push(handle);
                    }
                });
                list
            })
            .ok_or_else(|| format!("Widget deployment not found: {widget_id}"))?;

        let count = handles.len();
        for webview in handles {
            webview.reload().log_error();
        }
        Ok(count)
    }

    /// Pre-warms a widget's WebView(s) on demand (even if `lazy: true`), returning how many started.
    pub fn prewarm_widget(&self, widget_id: &WidgetId) -> Result<usize> {
        let (removed, creations) = self
            .deployments
            .get(widget_id, |deploy| {
                let removed = deploy.reconcile();
                let creations = deploy.start_all_webviews();
                (removed, creations)
            })
            .ok_or_else(|| format!("Widget deployment not found: {widget_id}"))?;
        drop(removed);
        let started = creations.len();
        for creation in creations {
            creation.execute();
        }
        Ok(started)
    }

    pub fn suspend_all(&self) {
        GAME_MODE_ACTIVE.store(true, Ordering::Release);
        let mut dropped_pods: Vec<WidgetPod> = Vec::new();
        self.deployments.for_each(|(_, deploy)| {
            dropped_pods.extend(deploy.pods.clear_and_collect());
        });
        // Destroy WebView2 windows AFTER releasing deployments/pods TracedMutex locks.
        drop(dropped_pods);
    }

    pub fn resume_all(&self) -> Result<()> {
        GAME_MODE_ACTIVE.store(false, Ordering::Release);
        self.reconcile()
    }

    pub fn reconcile(&self) -> Result<()> {
        // remove deleted resources (drop evicted deployments outside TracedMutex)
        let mut dropped_deployments = self
            .deployments
            .retain_and_collect(|(key, _)| RESOURCES.widgets.contains_sync(key));

        let mut filtered = Vec::new();
        RESOURCES.widgets.iter_sync(|k, w| {
            if w.loader != WidgetLoader::Legacy {
                filtered.push((k.clone(), w.clone()));
            }
            true
        });

        let state = FULL_STATE.load();
        for (id, widget) in filtered {
            if !state.is_widget_enabled(&id) {
                if let Some(removed) = self.deployments.remove(&id) {
                    dropped_deployments.push(removed);
                }
                continue;
            }

            if !self.deployments.contains_key(&id) {
                self.deployments
                    .upsert(id.clone(), WidgetDeployment::new(widget));
            }
        }
        drop(dropped_deployments);

        // lazy creation of webviews to reduce startup time
        std::thread::spawn(|| {
            let harbor_cfg = crate::state::harbor_lite::get_config();
            let reconcile_deployment = |deployment: &mut WidgetDeployment| -> (Vec<WidgetPod>, Vec<WebviewCreation>) {
                let removed = deployment.reconcile();
                let pinned = harbor_cfg.is_pinned_keep_alive(&deployment.definition.id.to_string());
                if (deployment.definition.lazy && !pinned)
                    || GAME_MODE_ACTIVE.load(Ordering::Acquire)
                {
                    return (removed, Vec::new());
                }
                (removed, deployment.start_all_webviews())
            };

            // Stage 1: Visible shell chrome (toolbar + 3-screen dock) starts immediately.
            let mut started_toolbar = false;
            for priority in [WidgetId::known_toolbar(), WidgetId::known_weg()] {
                let (removed, creations) = WIDGET_MANAGER
                    .deployments
                    .get(&priority, &reconcile_deployment)
                    .unwrap_or_default();
                drop(removed);
                if priority == WidgetId::known_toolbar() && !creations.is_empty() {
                    started_toolbar = true;
                }
                for creation in creations {
                    creation.execute();
                }
            }

            // Re-apply persisted 3-screen Dock lock immediately after dock webviews attach.
            SeelenWeg::reapply_dock_lock();

            // Stage 2: Wait briefly for the toolbar to reach Ready (bounded 2.5s) before
            // starting hidden pre-warm widgets (`@seelen/quick-settings`, `keepAliveWidgets`, etc.)
            // so visible chrome renders in <2.0s without WebView2 initialization contention.
            if started_toolbar {
                let (lock, cvar) = &*TOOLBAR_READY_GATE;
                let mut ready = lock.lock();
                if !*ready {
                    cvar.wait_for(&mut ready, TOOLBAR_READY_WAIT_MAX);
                }
            }

            // All other non-lazy or keep-alive widgets
            let mut removed_all = Vec::new();
            let mut creations = Vec::new();
            WIDGET_MANAGER.deployments.for_each(|(_, deployment)| {
                let (removed, created) = reconcile_deployment(deployment);
                removed_all.extend(removed);
                creations.extend(created);
            });
            drop(removed_all);
            for creation in creations {
                creation.execute();
            }

            // Final pass after reconcile in case monitors changed while staging.
            SeelenWeg::reapply_dock_lock();
        });

        Ok(())
    }
}
