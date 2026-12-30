use slu_ipc::messages::{IpcResponse, SvcAction};

use crate::{
    error::Result,
    modules::{
        startup::StartupManager, taskbar::TaskbarManager,
        window_positioning::WindowPositioningManager,
    },
};

async fn _process_action(command: SvcAction) -> Result<()> {
    match command {
        SvcAction::Stop => crate::exit(0),
        // -----------------------------------------------------------------------
        SvcAction::SetStartup(enabled) => StartupManager::instance().set_run_on_logon(enabled)?,
        SvcAction::ShowWindow { window, state } => {
            WindowPositioningManager::instance().set_state(window, state, false)?
        }
        SvcAction::ShowWindowAsync { window, state } => {
            WindowPositioningManager::instance().set_state(window, state, true)?
        }
        SvcAction::SetWindowPosition { window, rect, .. } => {
            WindowPositioningManager::instance().set_position(window, &rect)?
        }
        SvcAction::DeferWindowPositions {
            list,
            animated,
            animation_duration,
            easing,
        } => WindowPositioningManager::instance().place_batch(
            list,
            animated,
            animation_duration,
            &easing,
        )?,
        SvcAction::SetForeground(window) => {
            WindowPositioningManager::instance().set_foreground(window)?
        }
        // Harbor Lite: global-shortcuts and wallpaper-manager are hard-stripped.
        SvcAction::SetShortcuts(_)
        | SvcAction::StartShortcutRegistration
        | SvcAction::StopShortcutRegistration
        | SvcAction::SetNativeWallpaper { .. }
        | SvcAction::RestoreNativeWallpaper => {}
        SvcAction::HideNativeTaskbar => TaskbarManager::instance().hide(),
        SvcAction::RestoreNativeTaskbar => TaskbarManager::instance().restore()?,
    }
    Ok(())
}

pub async fn process_action(command: SvcAction) -> IpcResponse {
    log::trace!("Processing action: {:?}", command);
    match _process_action(command).await {
        Ok(()) => IpcResponse::Success,
        Err(err) => IpcResponse::Err(err.to_string()),
    }
}
