use crate::error::Result;

impl crate::tauri_handlers::Handlers {
    pub fn set_as_wallpaper(_webview: tauri::WebviewWindow) -> Result<()> {
        // Harbor Lite: wallpaper-manager is hard-stripped.
        Ok(())
    }
}
