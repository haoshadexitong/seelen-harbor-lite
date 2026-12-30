use std::{collections::HashMap, path::PathBuf};

use seelen_core::system_state::RelaunchArguments;

use crate::{
    app::{SeelenUI, get_app_handle},
    error::Result,
    platform::shell,
    resources::icon_extractor::{
        request_icon_extraction_from_file, request_icon_extraction_from_umid,
    },
    widgets::permissions::{WidgetPerm, request_widget_permission},
};

impl crate::tauri_handlers::Handlers {
    pub fn log_from_webview(level: u8, message: String, location: String) {
        let level = match level {
            1 => log::Level::Trace,
            2 => log::Level::Debug,
            3 => log::Level::Info,
            4 => log::Level::Warn,
            _ => log::Level::Error,
        };
        log::log!(target: &location, level, "{message}");
    }

    pub fn open_file(webview: tauri::WebviewWindow, path: String) -> Result<()> {
        request_widget_permission(&webview, WidgetPerm::OpenFile)?;
        shell::open(&path)
    }

    pub fn select_file_on_explorer(path: PathBuf) -> Result<()> {
        shell::reveal(&path)
    }

    pub fn run(
        webview: tauri::WebviewWindow,
        program: String,
        args: Option<RelaunchArguments>,
        working_dir: Option<PathBuf>,
        elevated: bool,
    ) -> Result<()> {
        request_widget_permission(&webview, WidgetPerm::Run)?;
        let args = args.map(|args| args.to_string());
        shell::execute(&program, args.as_deref(), working_dir.as_deref(), elevated)
    }

    pub fn app_exit() {
        get_app_handle().exit(0);
    }

    pub fn app_restart() {
        get_app_handle().restart();
    }

    pub fn get_user_envs() -> HashMap<String, String> {
        std::env::vars().collect::<HashMap<String, String>>()
    }

    pub fn set_auto_start(enabled: bool) -> Result<()> {
        SeelenUI::set_auto_start(enabled)
    }

    pub fn get_auto_start_status() -> Result<bool> {
        SeelenUI::is_auto_start_enabled()
    }

    // used to request icon extraction
    pub fn get_icon(path: Option<PathBuf>, umid: Option<String>) -> Result<()> {
        if let Some(umid) = umid {
            request_icon_extraction_from_umid(&umid);
        }
        if let Some(path) = path {
            request_icon_extraction_from_file(&path);
        }
        Ok(())
    }

    pub async fn check_for_updates() -> Result<bool> {
        // Harbor Lite: updater is hard-stripped.
        Ok(false)
    }

    pub async fn install_last_available_update() -> Result<()> {
        Err("Updater is disabled in Harbor Lite".into())
    }

    /// Harbor Lite: global-shortcuts is hard-stripped.
    pub async fn request_to_user_input_shortcut() -> Result<Option<Vec<String>>> {
        Ok(None)
    }
}
