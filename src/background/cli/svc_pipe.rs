use std::path::PathBuf;

use slu_ipc::{IPC, ServiceIpc, messages::SvcAction};
use tauri_plugin_dialog::{DialogExt, MessageDialogButtons, MessageDialogKind};

use crate::{app::get_app_handle, error::Result, get_tokio_handle};

pub struct ServicePipe;

impl ServicePipe {
    /// will ignore any response
    pub fn request(message: SvcAction) -> Result<()> {
        get_tokio_handle().spawn(async move {
            if let Err(err) = ServiceIpc::send(message.clone()).await {
                log::error!("Error sending message to service {err}. Message: {message:?}");
            }
        });
        Ok(())
    }

    pub fn request_sync(message: SvcAction) -> Result<()> {
        ServiceIpc::send_blocking(message.clone())?.ok()?;
        Ok(())
    }

    pub fn is_running() -> bool {
        ServiceIpc::can_stablish_connection()
    }

    pub fn service_path() -> Result<PathBuf> {
        // Harbor Lite portable isolation: ALWAYS use sibling slu-service.exe,
        // never Store MSIX Microsoft\WindowsApps\slu-service.exe.
        Ok(std::env::current_exe()?.with_file_name("slu-service.exe"))
    }

    /// Launches the portable sibling `slu-service.exe` in the current user session
    /// without touching Windows Task Scheduler or requesting UAC elevation.
    pub async fn start_service() -> Result<()> {
        let service_path = Self::service_path()?;
        if !service_path.exists() {
            return Err(format!("Harbor Lite service binary not found: {}", service_path.display()).into());
        }

        if let Err(err) = std::process::Command::new(&service_path).spawn() {
            log::error!("Failed to launch Harbor Lite service ({}): {err}", service_path.display());
            get_app_handle()
                .dialog()
                .message(t!("service.not_running_description"))
                .title(t!("service.not_running"))
                .kind(MessageDialogKind::Error)
                .buttons(MessageDialogButtons::Ok)
                .blocking_show();
            return Err(err.into());
        }

        let mut counter = 0;
        while !Self::is_running() && counter < 30 {
            log::debug!("Waiting for Harbor Lite service IPC...");
            counter += 1;
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        }

        if !Self::is_running() {
            get_app_handle()
                .dialog()
                .message(t!("service.not_running_description"))
                .title(t!("service.not_running"))
                .kind(MessageDialogKind::Error)
                .buttons(MessageDialogButtons::Ok)
                .blocking_show();
            return Err("Service not running".into());
        }

        Ok(())
    }
}
