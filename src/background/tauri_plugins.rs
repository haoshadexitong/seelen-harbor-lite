use tauri::{Builder, Wry};

pub fn register_plugins(app_builder: Builder<Wry>) -> Builder<Wry> {
    // Harbor Lite: updater and deep-link plugins are intentionally omitted so this portable
    // fork never auto-updates over itself or hijacks Store Seelen UI's URI scheme.
    app_builder.plugin(tauri_plugin_dialog::init())
}
