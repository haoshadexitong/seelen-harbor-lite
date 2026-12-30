use crate::{error::Result, modules::startup::domain::StartupSystem};

/// Harbor Lite portable mode: never creates, modifies, or deletes Windows Task Scheduler tasks.
pub struct WindowsStartup;

impl StartupSystem for WindowsStartup {
    fn create() -> Self {
        Self
    }

    fn register_service(&self) -> Result<()> {
        log::debug!("Harbor Lite portable mode: skipping Task Scheduler registration");
        Ok(())
    }

    fn set_run_on_logon(&self, enabled: bool) -> Result<()> {
        log::debug!(
            "Harbor Lite portable mode: ignoring set_run_on_logon({enabled}) (no Task Scheduler edits)"
        );
        Ok(())
    }

    fn unregister_service(&self) -> Result<()> {
        log::debug!("Harbor Lite portable mode: skipping Task Scheduler unregistration");
        Ok(())
    }
}
