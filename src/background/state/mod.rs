//! Seelen UI user state: settings, per-widget items (toolbar, weg), performance mode and the
//! watcher of the user resources folder.

mod application;
mod domain;
pub mod harbor_lite;

use std::{path::PathBuf, sync::Once};

use seelen_core::{
    handlers::SeelenEvent,
    resource::IconPackEntry,
    state::{
        AppConfig, PerformanceMode, Settings, ToolbarState, WegItems,
        by_monitor::MonitorConfiguration, by_wallpaper::WallpaperInstanceSettings,
    },
};
use tauri::WebviewWindow;

use crate::{
    app::emit_to_webviews,
    error::Result,
    widgets::permissions::{WidgetPerm, request_widget_permission},
};

use self::application::BUNDLED_SETTINGS_BY_APP;

pub use self::{
    application::{
        AppSettings, FULL_STATE, PERFORMANCE_MODE, StateManager, TOOLBAR_ITEMS_MANAGER,
        WEG_ITEMS_MANAGER, initialize_user_resources_watcher, is_stripped_widget,
    },
    domain::StateEvent,
};

/// Bridges the state events to the webviews. Registered on the first command access, as the
/// webviews always fetch the state before listening to its changes.
fn register_webviews_bridge() {
    static REGISTER: Once = Once::new();
    REGISTER.call_once(|| {
        StateManager::subscribe(|event| match event {
            StateEvent::SettingsChanged { settings } => {
                emit_to_webviews(SeelenEvent::StateSettingsChanged, &*settings);
            }
            StateEvent::PerformanceModeChanged { mode } => {
                emit_to_webviews(SeelenEvent::StatePerformanceModeChanged, mode);
            }
        });
    });
}

impl crate::tauri_handlers::Handlers {
    pub fn state_get_toolbar_items() -> ToolbarState {
        TOOLBAR_ITEMS_MANAGER.get()
    }

    pub fn state_write_toolbar_items(webview: WebviewWindow, items: ToolbarState) -> Result<()> {
        request_widget_permission(&webview, WidgetPerm::ModifyConfiguration)?;
        TOOLBAR_ITEMS_MANAGER.write(items)
    }

    pub fn state_get_weg_items() -> WegItems {
        WEG_ITEMS_MANAGER.get()
    }

    pub fn state_write_weg_items(webview: WebviewWindow, items: WegItems) -> Result<()> {
        request_widget_permission(&webview, WidgetPerm::ModifyConfiguration)?;
        WEG_ITEMS_MANAGER.write(items)
    }

    pub fn state_get_settings(path: Option<PathBuf>) -> Result<Settings> {
        register_webviews_bridge();
        if let Some(path) = path {
            Ok(Settings::load(path)?)
        } else {
            Ok(FULL_STATE.load().settings.clone())
        }
    }

    pub fn state_get_default_settings() -> Result<Settings> {
        let mut settings = Settings::default();
        settings.sanitize()?;
        Ok(settings)
    }

    pub fn state_get_default_monitor_settings() -> MonitorConfiguration {
        MonitorConfiguration::default()
    }

    pub fn state_get_default_wallpaper_settings() -> WallpaperInstanceSettings {
        WallpaperInstanceSettings::default()
    }

    pub fn state_write_settings(webview: WebviewWindow, mut settings: Settings) -> Result<()> {
        request_widget_permission(&webview, WidgetPerm::ModifyConfiguration)?;
        settings.sanitize()?;
        FULL_STATE.rcu(move |state| {
            let mut state = state.cloned();
            state.settings = settings.clone();
            state
        });
        FULL_STATE.load().write_settings()?;
        crate::backups::application::on_settings_saved();
        Ok(())
    }

    pub fn state_get_settings_by_app() -> Vec<AppConfig> {
        BUNDLED_SETTINGS_BY_APP.iter().cloned().collect()
    }

    pub fn state_request_wallpaper_addition() -> Result<()> {
        // Harbor Lite: wallpaper-manager is hard-stripped.
        Ok(())
    }

    pub fn state_add_icon_to_custom_icon_pack(_icon: IconPackEntry) -> Result<()> {
        todo!()
    }

    pub fn state_get_performance_mode() -> PerformanceMode {
        register_webviews_bridge();
        PERFORMANCE_MODE.load()
    }
}
