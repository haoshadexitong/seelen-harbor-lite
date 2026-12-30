use std::path::PathBuf;

use sysinfo::ProcessesToUpdate;
use windows::Win32::System::RemoteDesktop::ProcessIdToSessionId;

use crate::{
    error::Result, modules::app_management::domain::AppManagementSystem, windows_api::WindowsApi,
};

const APP_EXE_NAME: &str = "seelen-ui.exe";

pub struct WindowsAppManagement;

impl WindowsAppManagement {
    fn sibling_app_exe() -> Result<PathBuf> {
        let exe = std::env::current_exe()?.with_file_name(APP_EXE_NAME);
        Ok(exe.canonicalize().unwrap_or(exe))
    }
}

impl AppManagementSystem for WindowsAppManagement {
    fn create() -> Self {
        Self
    }

    fn launch_app(&self) -> Result<()> {
        // Harbor Lite portable isolation: ALWAYS spawn our own sibling executable,
        // never the Store MSIX package AUMID.
        let sibling = Self::sibling_app_exe()?;
        std::process::Command::new(&sibling).spawn()?;
        Ok(())
    }

    fn kill_app_instances(&self) -> Result<()> {
        let current_session = WindowsApi::current_session_id();
        let expected_exe = Self::sibling_app_exe()?;

        let mut sys = sysinfo::System::new();
        sys.refresh_processes(ProcessesToUpdate::All, true);
        let instances = sys.processes().values().filter(|p| {
            let Some(proc_exe) = p.exe() else {
                return false;
            };
            let proc_canon = proc_exe.canonicalize().unwrap_or_else(|_| proc_exe.to_path_buf());
            if !proc_canon
                .to_string_lossy()
                .eq_ignore_ascii_case(&expected_exe.to_string_lossy())
            {
                return false;
            }
            let mut session_id = 0u32;
            let in_session =
                unsafe { ProcessIdToSessionId(p.pid().as_u32(), &mut session_id).is_ok() };
            in_session && session_id == current_session
        });
        for instance in instances {
            instance.kill();
        }
        Ok(())
    }
}
