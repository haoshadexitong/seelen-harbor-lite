//! Harbor Lite: seasonal events are hard-stripped (no bundled event takeovers or background timers).

use seelen_core::resource::Event;

impl crate::tauri_handlers::Handlers {
    pub fn get_running_season_event() -> Option<Event> {
        None
    }
}
