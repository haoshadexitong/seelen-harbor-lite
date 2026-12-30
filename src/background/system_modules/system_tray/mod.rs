mod application;
mod domain;

use std::{
    sync::{
        LazyLock, Once,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use parking_lot::Mutex;
use seelen_core::{
    handlers::SeelenEvent,
    system_state::{SysTrayIcon, SystrayIconAction},
};

use crate::{app::emit_to_webviews, error::Result, get_tokio_handle};

pub use self::application::SystemTrayManager;
use self::domain::SystemTrayEvent;

static LAST_TRAY_EMIT: LazyLock<Mutex<Option<Instant>>> = LazyLock::new(|| Mutex::new(None));
static TRAY_FLUSH_SCHEDULED: AtomicBool = AtomicBool::new(false);

fn tray_broadcast_throttle() -> Duration {
    Duration::from_millis(crate::state::harbor_lite::get_config().tray_throttle_ms as u64)
}

fn emit_tray_changed_throttled() {
    let throttle = tray_broadcast_throttle();
    let wait_for = {
        let mut last = LAST_TRAY_EMIT.lock();
        let now = Instant::now();
        match *last {
            Some(prev) if now.duration_since(prev) < throttle => {
                Some(throttle - now.duration_since(prev))
            }
            _ => {
                *last = Some(now);
                None
            }
        }
    };

    if let Some(delay) = wait_for {
        if TRAY_FLUSH_SCHEDULED
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
        {
            get_tokio_handle().spawn(async move {
                tokio::time::sleep(delay).await;
                TRAY_FLUSH_SCHEDULED.store(false, Ordering::Release);
                *LAST_TRAY_EMIT.lock() = Some(Instant::now());
                emit_to_webviews(
                    SeelenEvent::SystemTrayChanged,
                    SystemTrayManager::instance().icons(),
                );
            });
        }
        return;
    }

    emit_to_webviews(
        SeelenEvent::SystemTrayChanged,
        SystemTrayManager::instance().icons(),
    );
}

/// Manager instance, bridging its events to the webviews on first access.
fn get_manager() -> &'static SystemTrayManager {
    static REGISTER: Once = Once::new();
    REGISTER.call_once(|| {
        SystemTrayManager::subscribe(|event| match event {
            SystemTrayEvent::Changed => {
                emit_tray_changed_throttled();
            }
            // stored by the manager, nothing changes for the webviews
            SystemTrayEvent::VersionNegotiated { .. } => {}
        });
    });
    SystemTrayManager::instance()
}

impl crate::tauri_handlers::Handlers {
    pub fn get_system_tray_icons() -> Vec<SysTrayIcon> {
        get_manager().icons()
    }

    pub fn send_system_tray_icon_action(id: String, action: SystrayIconAction) -> Result<()> {
        get_manager().send_action(&id, &action)
    }

    pub fn set_system_tray_icon_promoted(id: String, promoted: bool) -> Result<()> {
        get_manager().set_promoted(&id, promoted)
    }

    pub fn set_system_tray_icons_order(ids: Vec<String>) -> Result<()> {
        get_manager().set_order(&ids)
    }
}
