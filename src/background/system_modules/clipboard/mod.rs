use seelen_core::system_state::ClipboardData;

use crate::error::Result;

/// Harbor Lite: clipboard monitoring and `clipboard_history.bin` persistence are hard-stripped.
#[allow(dead_code)]
pub fn init_clipboard_manager() {}

impl crate::tauri_handlers::Handlers {
    pub fn clipboard_get_data() -> ClipboardData {
        ClipboardData {
            history: Vec::new(),
            is_history_enabled: false,
            pinned_ids: Vec::new(),
        }
    }

    pub fn clipboard_delete_entry(_id: String) -> Result<()> {
        Ok(())
    }

    pub fn clipboard_clear_history() -> Result<()> {
        Ok(())
    }

    pub fn clipboard_pin_entry(_id: String) -> Result<()> {
        Ok(())
    }

    pub fn clipboard_unpin_entry(_id: String) -> Result<()> {
        Ok(())
    }

    pub fn clipboard_set_content(_id: String) -> Result<()> {
        Ok(())
    }

    pub fn clipboard_paste(_id: String, _plain: bool) -> Result<()> {
        Ok(())
    }
}
