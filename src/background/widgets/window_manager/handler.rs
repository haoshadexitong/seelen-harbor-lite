use std::collections::HashMap;

use seelen_core::{
    rect::Rect,
    state::TwmGlobalRuntimeTree,
    system_state::WindowIdentity,
};

use crate::error::Result;

impl crate::tauri_handlers::Handlers {
    pub fn wm_get_render_tree() -> TwmGlobalRuntimeTree {
        // Harbor Lite: window-manager is hard-stripped (never initializes WM_STATE).
        TwmGlobalRuntimeTree::default()
    }

    pub fn set_app_windows_positions(
        _webview: tauri::WebviewWindow,
        _positions: HashMap<WindowIdentity, Rect>,
    ) -> Result<()> {
        Ok(())
    }

    pub fn wm_set_stack_active_window(
        _webview: tauri::WebviewWindow,
        _id: WindowIdentity,
    ) -> Result<()> {
        Ok(())
    }
}
