use std::path::Path;

use crate::error::Result;

/// Harbor Lite portable mode: never reads or triggers Store Seelen UI's `\Seelen\Seelen UI Service`
/// Windows Task Scheduler entry.
pub fn is_enabled() -> Result<bool> {
    Ok(false)
}

pub fn launch_service(_service_exe: &Path) -> Result<()> {
    Err("Task Scheduler startup is disabled in Harbor Lite portable mode".into())
}
