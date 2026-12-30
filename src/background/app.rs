use slu_ipc::messages::SvcAction;
use tauri::{AppHandle, Emitter, Wry};

use seelen_core::system_state::InstallInfo;

use crate::{
    APP_HANDLE,
    cli::ServicePipe,
    error::{Result, ResultLogExt},
    migrations::Migrations,
    platform::{self, startup},
    resources::RESOURCES,
    session::reemit_session,
    state::{AppSettings, FULL_STATE, initialize_user_resources_watcher},
    system_modules::{start::StartMenuManager, user::reemit_user},
    widgets::{manager::WIDGET_MANAGER, weg::SeelenWeg},
};

/// Tauri app handle
pub fn get_app_handle<'a>() -> &'a AppHandle<Wry> {
    APP_HANDLE
        .get()
        .expect("get_app_handle called but app is still not initialized")
}

pub fn emit_to_webviews<S>(event: &str, payload: S)
where
    S: serde::Serialize,
{
    if !crate::platform::session::is_interactive() {
        return;
    }

    // serialized once and shared by both transports
    let payload = match serde_json::to_string(&payload) {
        Ok(payload) => payload,
        Err(err) => {
            log::error!("Failed to serialize event {event}: {err}");
            return;
        }
    };

    crate::server::events::EVENTS_HUB.publish(event, &payload);
    // kept for backward compatibility with widgets listening via the tauri api
    get_app_handle().emit_str(event, payload).log_error();
}

pub struct SeelenUI {}

/* ============== Methods ============== */
impl SeelenUI {
    /// this fn prepares the app loading assets and settings in memory parallelly
    pub async fn pre_start() -> Result<()> {
        Migrations::run_all()?;

        // Harbor Lite: `validate_webview_runtime()` already verified WebView2 >= 110 in <1 ms.
        // Skip the throwaway `check_for_webview_optimal_state()` probe window (~1.0-1.5 s cold)
        // and move Start Menu indexing off the startup critical path (~2.0-5.7 s).
        crate::measure!("RESOURCES", RESOURCES.initialize().await);
        crate::measure!("APP SETTINGS", FULL_STATE.load());

        crate::system_modules::start::ensure_bridge_registered();
        StartMenuManager::initialize_in_background();

        FULL_STATE.rcu(|state| {
            let mut state = state.cloned();
            state.complete_initialization(&RESOURCES);
            state
        });

        Ok(())
    }

    pub async fn start() -> Result<()> {
        let state = FULL_STATE.load();
        rust_i18n::set_locale(state.locale());

        if state.is_weg_enabled() {
            SeelenWeg::hide_native_taskbar();
        }

        WIDGET_MANAGER.reconcile()?;
        SeelenWeg::listen_for_taskbar_changes();
        platform::start()?;
        crate::widgets::webview::start_z_order_guard();
        crate::widgets::webview::listen_for_shell_restart();

        // Harbor Lite: clipboard, drpc, seasonEvents, and global-shortcuts are hard-stripped.
        initialize_user_resources_watcher()?;

        Ok(())
    }

    pub fn on_settings_change(state: &AppSettings) -> Result<()> {
        rust_i18n::set_locale(state.locale());

        let restore_result = if state.is_weg_enabled() {
            SeelenWeg::hide_native_taskbar();
            Ok(())
        } else {
            SeelenWeg::restore_native_taskbar()
        };

        // Re-emit user and session so streaming mode redaction takes effect immediately.
        reemit_user();
        reemit_session();
        restore_result
    }

    pub fn is_auto_start_enabled() -> Result<bool> {
        startup::is_enabled()
    }

    pub fn set_auto_start(enabled: bool) -> Result<()> {
        ServicePipe::request(SvcAction::SetStartup(enabled))
    }
}

impl crate::tauri_handlers::Handlers {
    pub fn get_installation_information() -> InstallInfo {
        platform::info::get_install_info()
    }
}
