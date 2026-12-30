mod debugger;
mod self_pipe;
pub mod shortcuts;
mod svc_pipe;

pub use self_pipe::SelfPipe;
pub use svc_pipe::ServicePipe;

use std::sync::atomic::Ordering;

use slu_ipc::commands::{AppCommand, DockCommand, ThemeCommand, TrayCommand};

use crate::{
    error::Result,
    resources::cli as resources_cli,
    server::api,
    virtual_desktops::cli as vd_cli,
    widgets::{
        cli as widget_cli, popups::cli as popups_cli, show_settings,
        weg::{SeelenWeg, cli as weg_cli},
    },
};

/// WARNING: seelen-ui.exe CLI commands are deprecated.
///
/// Use `slu` instead.
#[derive(Debug, clap::Parser)]
#[command(version, name = "Seelen UI")]
struct MainCli {
    #[arg(long, default_value_t)]
    silent: bool,
    #[arg(long, default_value_t)]
    verbose: bool,
    /// Path or URI to open (e.g. from the Windows protocol handler).
    uri: Option<String>,
}

/// Called at startup by the main executable. If a URI is present it is forwarded
/// to the running instance via IPC and the process exits; otherwise returns Ok(())
/// so normal app startup continues.
pub async fn handle_console_client() -> Result<()> {
    use clap::Parser;
    let cli = match MainCli::try_parse() {
        Ok(cli) => cli,
        Err(e) => e.exit(),
    };

    if cli.silent {
        crate::SILENT.store(true, Ordering::SeqCst);
    }
    if cli.verbose {
        crate::VERBOSE.store(true, Ordering::SeqCst);
        println!("Received args: {:#?}", std::env::args().collect::<Vec<_>>());
        println!("Parsed CLI: {cli:#?}");
    }

    if let Some(uri) = cli.uri {
        log::warn!("Harbor Lite portable mode ignores URI/file protocol argument: {uri}");
        std::process::exit(0);
    }

    Ok(())
}

/// Returns `Some(text)` when the command produced output for the client to print
/// (e.g. `slu health --json`), `None` otherwise.
pub async fn process_app_command(cmd: AppCommand, json_output: bool) -> Result<Option<String>> {
    match cmd {
        AppCommand::Health => {
            let val = api::build_health_json();
            if json_output {
                return Ok(Some(serde_json::to_string_pretty(&val)?));
            }
            return Ok(Some(format!(
                "Harbor Lite {} (pid={}, uptime={}s, service={}, dock_locked={}, widgets={}/{}, pngs={}, errors={}, warns={})",
                val["edition"].as_str().unwrap_or("v3"),
                val["pid"],
                val["uptimeSec"],
                val["serviceRunning"],
                val["dockLocked"],
                val["widgetsReady"],
                val["widgetsTotal"],
                val["tempRootPngCount"],
                val["logErrors"],
                val["logWarns"],
            )));
        }
        AppCommand::Status => {
            let val = api::build_state_json();
            if json_output {
                return Ok(Some(serde_json::to_string_pretty(&val)?));
            }
            return Ok(Some(format!(
                "dock_locked={} performance_mode={} monitors={} themes={}",
                val["dockLocked"],
                val["performanceMode"].as_str().unwrap_or("?"),
                val["monitors"].as_array().map(Vec::len).unwrap_or(0),
                val["activeThemes"],
            )));
        }
        AppCommand::Perf => {
            let val = api::build_perf_json();
            if json_output {
                return Ok(Some(serde_json::to_string_pretty(&val)?));
            }
            let private_mb = val["privateBytes"].as_u64().unwrap_or(0) as f64 / (1024.0 * 1024.0);
            let ws_mb = val["workingSetBytes"].as_u64().unwrap_or(0) as f64 / (1024.0 * 1024.0);
            return Ok(Some(format!(
                "pid={} handles={} threads={} gdi={} user={} private={:.1}MB ws={:.1}MB cpu={}ms previews_paused={}",
                val["pid"],
                val["handleCount"],
                val["threadCount"],
                val["gdiObjects"],
                val["userObjects"],
                private_mb,
                ws_mb,
                val["cpuTimeMs"],
                val["previewsPaused"],
            )));
        }
        AppCommand::Dock(dock) => {
            let val = match dock.command {
                DockCommand::Status => api::build_dock_json(),
                DockCommand::Lock => {
                    let locked = SeelenWeg::set_dock_locked(true)?;
                    serde_json::json!({ "ok": true, "locked": locked })
                }
                DockCommand::Unlock => {
                    let locked = SeelenWeg::set_dock_locked(false)?;
                    serde_json::json!({ "ok": true, "locked": locked })
                }
                DockCommand::Toggle => {
                    let locked = SeelenWeg::toggle_dock_lock()?;
                    serde_json::json!({ "ok": true, "locked": locked })
                }
            };
            if json_output {
                return Ok(Some(serde_json::to_string_pretty(&val)?));
            }
            let locked = val["locked"].as_bool().unwrap_or(false);
            return Ok(Some(if locked { "locked" } else { "unlocked" }.to_string()));
        }
        AppCommand::Tray(tray) => match tray.command {
            TrayCommand::List => {
                let val = api::build_tray_list_json();
                if json_output {
                    return Ok(Some(serde_json::to_string_pretty(&val)?));
                }
                let count = val["count"].as_u64().unwrap_or(0);
                return Ok(Some(format!("tray_icons={count}")));
            }
        },
        AppCommand::Theme(theme) => match theme.command {
            ThemeCommand::Reload => {
                let val = api::reload_theme_and_config().await?;
                if json_output {
                    return Ok(Some(serde_json::to_string_pretty(&val)?));
                }
                return Ok(Some(format!(
                    "Reloaded {} themes and harbor-lite.json",
                    val["themesCount"]
                )));
            }
        },
        AppCommand::Settings => {
            show_settings()?;
        }
        AppCommand::VirtualDesk(command) => {
            vd_cli::process(command)?;
        }
        AppCommand::Debugger(command) => {
            debugger::process(command)?;
        }
        AppCommand::WindowManager(_command) => {
            log::debug!("Harbor Lite: window-manager is hard-stripped");
        }
        AppCommand::Weg(command) => {
            let out = weg_cli::process(command)?;
            if json_output {
                return Ok(Some(
                    serde_json::json!({ "ok": true, "value": out }).to_string(),
                ));
            }
            return Ok(out);
        }
        AppCommand::Widget(command) => {
            return widget_cli::run(command, json_output);
        }
        AppCommand::Resource(command) => {
            resources_cli::process(command).await?;
        }
        AppCommand::Popup(command) => {
            popups_cli::process(command)?;
        }
        AppCommand::TaskSwitcher(_command) => {
            log::debug!("Harbor Lite: task-switcher is hard-stripped");
        }
        AppCommand::Wallpaper(_command) => {
            log::debug!("Harbor Lite: wallpaper-manager is hard-stripped");
        }
        AppCommand::Event(_command) => {
            let msg = "Season events are disabled in Harbor Lite.";
            if json_output {
                return Ok(Some(
                    serde_json::json!({ "ok": false, "error": msg }).to_string(),
                ));
            }
            return Ok(Some(msg.to_string()));
        }
        AppCommand::ToggleShortcutsPause => {
            log::debug!("Harbor Lite: global-shortcuts is hard-stripped");
        }
        // deferred so the IPC response reaches the client before the process goes down
        AppCommand::Quit => {
            tokio::spawn(async {
                tokio::time::sleep(std::time::Duration::from_millis(100)).await;
                crate::tauri_handlers::Handlers::app_exit();
            });
            if json_output {
                return Ok(Some(serde_json::json!({ "ok": true, "action": "quit" }).to_string()));
            }
        }
        AppCommand::Restart => {
            tokio::spawn(async {
                tokio::time::sleep(std::time::Duration::from_millis(100)).await;
                crate::tauri_handlers::Handlers::app_restart();
            });
            if json_output {
                return Ok(Some(serde_json::json!({ "ok": true, "action": "restart" }).to_string()));
            }
        }
        _ => {
            return Err("Command does not support instance execution".into());
        }
    }
    if json_output {
        return Ok(Some(serde_json::json!({ "ok": true }).to_string()));
    }
    Ok(None)
}
