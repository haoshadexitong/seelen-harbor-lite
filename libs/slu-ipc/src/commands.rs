use std::path::PathBuf;

use seelen_core::resource::ResourceKind;
use serde::{Deserialize, Serialize};

// ===== Execution mode =====

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommandExecutionMode {
    Direct,
    MainInstance,
}

pub trait SluCliCommand {
    fn execution_mode(&self) -> CommandExecutionMode {
        CommandExecutionMode::MainInstance
    }
}

// ===== Top-level =====

/// Harbor Lite / Seelen UI Command Line Interface
#[derive(Debug, clap::Parser)]
#[command(version, name = "Harbor Lite (slu)")]
pub struct AppCli {
    /// Prints some extra information on the console.
    #[arg(long, default_value_t)]
    pub verbose: bool,
    /// Outputs structured JSON suitable for scripts and automation.
    #[arg(long, global = true, default_value_t)]
    pub json: bool,
    #[command(subcommand)]
    pub command: AppCommand,
}

#[derive(Debug, Serialize, Deserialize, clap::Subcommand)]
pub enum AppCommand {
    /// Prints Harbor Lite health, isolation, and log error/warn counters.
    Health,
    /// Prints Harbor Lite live state (dock lock, monitors, performance mode, config).
    Status,
    /// Prints Harbor Lite live process performance telemetry (handles, threads, memory, CPU).
    Perf,
    /// Manage the 3-screen native Dock lock state.
    Dock(DockCli),
    /// Inspect system tray icons.
    Tray(TrayCli),
    /// Reload Harbor Lite themes and harbor-lite.json configuration.
    Theme(ThemeCli),
    /// Opens the Seelen settings gui.
    Settings,
    VirtualDesk(VirtualDesktopCli),
    Debugger(DebuggerCli),
    #[command(hide = true)]
    WindowManager(WindowManagerCli),
    Popup(PopupsCli),
    Weg(WegCli),
    Widget(WidgetCli),
    Resource(ResourceManagerCli),
    Art(ArtCli),
    #[command(hide = true)]
    TaskSwitcher(TaskSwitcherClient),
    #[command(hide = true)]
    Wallpaper(WallpaperCli),
    #[command(hide = true)]
    Event(EventCli),
    /// Toggle the global shortcuts pause state
    #[command(hide = true)]
    ToggleShortcutsPause,
    /// Gracefully closes Seelen UI.
    Quit,
    /// Restarts Seelen UI.
    Restart,
}

impl SluCliCommand for AppCommand {
    fn execution_mode(&self) -> CommandExecutionMode {
        match self {
            AppCommand::Art(_) => CommandExecutionMode::Direct,
            AppCommand::Resource(r) => r.execution_mode(),
            _ => CommandExecutionMode::MainInstance,
        }
    }
}

// ===== Debugger =====

/// Debugger cli
#[derive(Debug, Serialize, Deserialize, clap::Args)]
pub struct DebuggerCli {
    #[command(subcommand)]
    pub subcommand: DebuggerSubCommand,
}

#[derive(Debug, Serialize, Deserialize, clap::Subcommand)]
pub enum DebuggerSubCommand {
    /// Toggles the tracing of window events
    ToggleWinEvents,
}

// ===== Art =====

#[derive(Debug, Clone, Copy, Serialize, Deserialize, clap::ValueEnum)]
pub enum ArtVariant {
    SeelenLogo,
    SeelenLogoSmall,
}

#[derive(Debug, Clone, Serialize, Deserialize, clap::Args)]
pub struct ArtCli {
    pub variant: ArtVariant,
}

// ===== Resource =====

/// Manage the Seelen Resources.
#[derive(Debug, Serialize, Deserialize, clap::Args)]
pub struct ResourceManagerCli {
    #[command(subcommand)]
    pub subcommand: ResourceSubCommand,
}

#[derive(Debug, Serialize, Deserialize, clap::Subcommand)]
pub enum ResourceSubCommand {
    /// loads a widget into the internal registry
    Load {
        kind: ClapResourceKind,
        path: PathBuf,
    },
    /// deletes the widget from internal registry
    Unload {
        kind: ClapResourceKind,
        path: PathBuf,
    },
    /// Bundles a widget into a single file to be shared.
    ///
    /// Exported file will be at the same location as the passed path
    /// with a filename `export_{date}.yml`.
    Bundle {
        kind: ClapResourceKind,
        path: PathBuf,
    },
    /// Translates a resource text file to all the supported languages by Seelen UI
    /// this file should contain the source language key and value in order to be translated.
    ///
    /// Example:
    /// ```yaml
    /// # The file will be completed with the rest of the supported languages
    /// en: Some text to be translated
    /// ```
    Translate {
        /// The file to be translated
        path: PathBuf,
        /// The source language of the file, by default `en`
        source_lang: Option<String>,
    },
}

impl SluCliCommand for ResourceSubCommand {
    fn execution_mode(&self) -> CommandExecutionMode {
        match self {
            ResourceSubCommand::Bundle { .. } => CommandExecutionMode::Direct,
            ResourceSubCommand::Translate { .. } => CommandExecutionMode::Direct,
            ResourceSubCommand::Load { .. } | ResourceSubCommand::Unload { .. } => {
                CommandExecutionMode::MainInstance
            }
        }
    }
}

impl SluCliCommand for ResourceManagerCli {
    fn execution_mode(&self) -> CommandExecutionMode {
        self.subcommand.execution_mode()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, clap::ValueEnum)]
pub enum ClapResourceKind {
    Theme,
    Widget,
    Plugin,
    IconPack,
    Wallpaper,
    SoundPack,
}

impl From<ClapResourceKind> for ResourceKind {
    fn from(value: ClapResourceKind) -> Self {
        match value {
            ClapResourceKind::Theme => ResourceKind::Theme,
            ClapResourceKind::IconPack => ResourceKind::IconPack,
            ClapResourceKind::Widget => ResourceKind::Widget,
            ClapResourceKind::Plugin => ResourceKind::Plugin,
            ClapResourceKind::Wallpaper => ResourceKind::Wallpaper,
            ClapResourceKind::SoundPack => ResourceKind::SoundPack,
        }
    }
}

// ===== VirtualDesktop =====

/// Manage the Seelen Window Manager.
#[derive(Debug, Serialize, Deserialize, clap::Args)]
#[command(alias = "vd")]
pub struct VirtualDesktopCli {
    #[command(subcommand)]
    pub subcommand: VdCommand,
}

#[derive(Debug, Serialize, Deserialize, clap::Subcommand)]
pub enum VdCommand {
    /// Switch to a neighbor workspace
    SwitchTo { direction: DirectionOrIndex },
    /// Send the active window to a neighbor workspace
    SendTo { direction: DirectionOrIndex },
    /// Move to a neighbor workspace and switch to it
    MoveTo { direction: DirectionOrIndex },
    /// Create a new workspace column
    CreateNewWorkspace,
    /// Create a new workspace row
    CreateNewWorkspaceRow,
    /// Destroy the current workspace column or row if there is only one column
    DestroyCurrentWorkspace,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub enum DirectionOrIndex {
    Direction(Direction),
    Index(usize),
}

impl std::str::FromStr for DirectionOrIndex {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        if let Ok(n) = s.parse::<usize>() {
            Ok(Self::Index(n))
        } else {
            Ok(match s.to_lowercase().as_str() {
                "left" => Self::Direction(Direction::Left),
                "right" => Self::Direction(Direction::Right),
                "up" => Self::Direction(Direction::Up),
                "down" => Self::Direction(Direction::Down),
                _ => return Err("Invalid direction or index".to_string()),
            })
        }
    }
}

// ===== Dock / Tray / Theme =====

/// Manage Harbor Lite's 3-screen Dock lock state.
#[derive(Debug, Serialize, Deserialize, clap::Args)]
pub struct DockCli {
    #[command(subcommand)]
    pub command: DockCommand,
}

#[derive(Debug, Serialize, Deserialize, clap::Subcommand)]
pub enum DockCommand {
    /// Show current 3-screen Dock lock status and active pods.
    Status,
    /// Lock the Dock hidden on all connected displays.
    Lock,
    /// Unlock and restore the Dock on all connected displays.
    Unlock,
    /// Toggle 3-screen Dock lock state.
    Toggle,
}

/// Inspect system tray state.
#[derive(Debug, Serialize, Deserialize, clap::Args)]
pub struct TrayCli {
    #[command(subcommand)]
    pub command: TrayCommand,
}

#[derive(Debug, Serialize, Deserialize, clap::Subcommand)]
pub enum TrayCommand {
    /// List active system tray icons.
    List,
}

/// Manage Harbor Lite themes and configuration.
#[derive(Debug, Serialize, Deserialize, clap::Args)]
pub struct ThemeCli {
    #[command(subcommand)]
    pub command: ThemeCommand,
}

#[derive(Debug, Serialize, Deserialize, clap::Subcommand)]
pub enum ThemeCommand {
    /// Reload harbor-lite.json and user themes without restarting.
    Reload,
}

// ===== Widget =====

#[derive(Debug, Serialize, Deserialize, clap::Args)]
pub struct WidgetCli {
    #[command(subcommand)]
    pub command: WidgetCommand,
}

#[derive(Debug, Serialize, Deserialize, clap::Subcommand)]
pub enum WidgetCommand {
    /// Lists all Harbor Lite widgets and keep-alive pool state.
    List,
    /// Shows runtime status of all widgets or a specific widget id.
    Status { widget_id: Option<String> },
    /// Triggers a widget.
    Trigger { widget_id: String },
    /// Dismisses an open widget.
    Dismiss { widget_id: String },
    /// Soft-reloads active WebView(s) for a widget.
    Reload { widget_id: String },
    /// Pre-warms a lazy widget WebView on demand.
    Prewarm { widget_id: String },
}

// ===== Popups =====

/// Manage the Seelen Popups.
#[derive(Debug, Serialize, Deserialize, clap::Args)]
pub struct PopupsCli {
    #[command(subcommand)]
    pub subcommand: PopupsCommand,
}

#[derive(Debug, Serialize, Deserialize, clap::Subcommand)]
pub enum PopupsCommand {
    Create {
        /// json config
        config: String,
    },
    Update {
        /// id
        id: String,
        /// json config
        config: String,
    },
    Close {
        /// id
        id: String,
    },
    #[command(hide = true)]
    InternalSetShortcut { json: String },
}

// ===== Weg =====

/// Seelen's dock commands
#[derive(Debug, Serialize, Deserialize, clap::Args)]
pub struct WegCli {
    #[command(subcommand)]
    pub subcommand: WegCommand,
}

#[derive(Debug, Serialize, Deserialize, clap::Subcommand)]
pub enum WegCommand {
    /// Set foreground to the application which is idx-nth on the weg. If it is not started, then starts it.
    ForegroundOrRunApp {
        /// Which index should be started on weg.
        index: usize,
    },
    /// Toggle native 3-screen Dock lock (hidden/restored across all displays).
    ToggleLock,
    /// Lock the Dock hidden on all connected displays.
    Lock,
    /// Unlock and restore the Dock on all connected displays.
    Unlock,
    /// Print current Dock lock status (`1` = locked, `0` = unlocked).
    LockStatus,
}

// ===== WindowManager =====

#[derive(Debug, Clone, Copy, Serialize, Deserialize, clap::ValueEnum)]
pub enum AllowedReservations {
    Left,
    Right,
    Top,
    Bottom,
    Stack,
    Float,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, clap::ValueEnum)]
pub enum Direction {
    Left,
    Right,
    Up,
    Down,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, clap::ValueEnum)]
pub enum Sizing {
    Increase,
    Decrease,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, clap::ValueEnum)]
pub enum StepWay {
    Next,
    Prev,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, clap::ValueEnum)]
pub enum Axis {
    Horizontal,
    Vertical,
    Top,
    Bottom,
    Left,
    Right,
}

/// Manage the Seelen Window Manager.
#[derive(Debug, Serialize, Deserialize, clap::Args)]
#[command(alias = "wm")]
pub struct WindowManagerCli {
    #[command(subcommand)]
    pub subcommand: WmCommand,
}

#[derive(Debug, Clone, Serialize, Deserialize, clap::Subcommand)]
pub enum WmCommand {
    /// Toggles the Seelen Window Manager.
    Toggle,
    /// Reserve space for a incoming window.
    Reserve {
        /// The position of the new window.
        side: AllowedReservations,
    },
    /// Cancels the current reservation
    CancelReservation,
    /// Increases or decreases the size of the window
    Width {
        /// What to do with the width.
        action: Sizing,
    },
    /// Increases or decreases the size of the window
    Height {
        /// What to do with the height.
        action: Sizing,
    },
    /// Resets the size of the containers in current workspace to the default size.
    ResetWorkspaceSize,
    /// Toggles the floating state of the window
    ToggleFloat,
    /// Toggles workspace layout mode to monocle (single stack)
    ToggleMonocle,
    /// Cycles the foregrounf node if it is a stack
    CycleStack { way: StepWay },
    /// Focuses the window in the specified position.
    Focus {
        /// The position of the window to focus.
        side: Direction,
    },
    /// Moves the window to the specified position
    Move {
        /// Direction to move
        side: Direction,
    },
    /// Moves the window to another monitor in the specified side
    MoveToMonitor {
        /// Direction to move
        side: Direction,
    },
}

// ===== TaskSwitcher =====

#[derive(Debug, Serialize, Deserialize, clap::Args)]
pub struct TaskSwitcherClient {
    #[command(subcommand)]
    pub command: TaskSwitcherCommand,
}

#[derive(Debug, Serialize, Deserialize, clap::Subcommand)]
pub enum TaskSwitcherCommand {
    SelectNextTask {
        #[clap(long)]
        auto_confirm: bool,
    },
    SelectPreviousTask {
        #[clap(long)]
        auto_confirm: bool,
    },
}

// ===== Wallpaper =====

/// Wallpaper manager commands
#[derive(Debug, Serialize, Deserialize, clap::Args)]
pub struct WallpaperCli {
    #[command(subcommand)]
    pub command: WallpaperCommand,
}

#[derive(Debug, Serialize, Deserialize, clap::Subcommand)]
pub enum WallpaperCommand {
    /// Cycle to the next wallpaper
    Next,
    /// Cycle to the previous wallpaper
    Prev,
}

// ===== Seasonal events =====

/// Manage Seelen UI seasonal events (e.g. Christmas).
#[derive(Debug, Serialize, Deserialize, clap::Args)]
pub struct EventCli {
    #[command(subcommand)]
    pub command: EventCommand,
}

#[derive(Debug, Serialize, Deserialize, clap::Subcommand)]
pub enum EventCommand {
    /// Force a seasonal event to be active, ignoring the current date (useful for dev testing).
    ///
    /// `name` is the event's folder name (e.g. `christmas`). Run `slu event clear` or restart
    /// Seelen UI to return to the normal date-based behavior.
    Set { name: String },
    /// Clear a forced seasonal event and return to the date-based behavior.
    Clear,
    /// List the available seasonal events.
    List,
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::Parser;

    #[test]
    fn global_json_flag_works_before_and_after_subcommands() {
        let cli1 = AppCli::try_parse_from(["slu", "--json", "health"]).unwrap();
        assert!(cli1.json);
        assert!(matches!(cli1.command, AppCommand::Health));

        let cli2 = AppCli::try_parse_from(["slu", "perf", "--json"]).unwrap();
        assert!(cli2.json);
        assert!(matches!(cli2.command, AppCommand::Perf));

        let cli3 = AppCli::try_parse_from(["slu", "dock", "toggle", "--json"]).unwrap();
        assert!(cli3.json);
        assert!(matches!(
            cli3.command,
            AppCommand::Dock(DockCli {
                command: DockCommand::Toggle
            })
        ));

        let cli4 = AppCli::try_parse_from([
            "slu",
            "widget",
            "prewarm",
            "@seelen/quick-settings",
            "--json",
        ])
        .unwrap();
        assert!(cli4.json);
        assert!(matches!(
            cli4.command,
            AppCommand::Widget(WidgetCli {
                command: WidgetCommand::Prewarm { ref widget_id }
            }) if widget_id == "@seelen/quick-settings"
        ));
    }

    #[test]
    fn legacy_weg_commands_remain_parseable() {
        let cli = AppCli::try_parse_from(["slu", "weg", "lock-status"]).unwrap();
        assert!(!cli.json);
        assert!(matches!(
            cli.command,
            AppCommand::Weg(WegCli {
                subcommand: WegCommand::LockStatus
            })
        ));
    }
}
