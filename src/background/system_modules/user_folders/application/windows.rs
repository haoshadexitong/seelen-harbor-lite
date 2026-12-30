use std::{
    collections::HashSet,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

use notify_debouncer_full::{
    DebounceEventResult, Debouncer, FileIdMap, new_debouncer,
    notify::{ReadDirectoryChangesWatcher, RecursiveMode},
};
use seelen_core::system_state::FolderType;
use tauri::Manager;

use crate::{
    app::get_app_handle,
    error::Result,
    system_modules::user_folders::domain::{UserFoldersEvent, UserFoldersSystem},
};

const WATCHER_DEBOUNCE: Duration = Duration::from_secs(1);

pub struct WindowsUserFolders {
    /// Single shared non-recursive watcher covering all user folders (saves 12 threads and
    /// avoids recursive cloud-synced Documents/Downloads churn).
    watcher: Option<Debouncer<ReadDirectoryChangesWatcher, FileIdMap>>,
}

impl UserFoldersSystem for WindowsUserFolders {
    fn create() -> Self {
        Self { watcher: None }
    }

    fn init<F>(&mut self, folders: &[(FolderType, PathBuf)], on_event: F) -> Result<()>
    where
        F: Fn(UserFoldersEvent) + Send + Sync + 'static,
    {
        let watched_roots: Vec<(FolderType, String)> = folders
            .iter()
            .map(|(folder, path)| (*folder, normalize_path_prefix(path)))
            .collect();
        let on_event = Arc::new(on_event);

        let mut debouncer = new_debouncer(
            WATCHER_DEBOUNCE,
            None,
            move |result: DebounceEventResult| match result {
                Ok(events) => {
                    let mut affected = HashSet::new();
                    for event in events {
                        for path in &event.paths {
                            let norm = normalize_path_prefix(path);
                            for (folder, root) in &watched_roots {
                                if path_belongs_to_root(&norm, root) {
                                    affected.insert(*folder);
                                }
                            }
                        }
                    }
                    for folder in affected {
                        on_event(UserFoldersEvent::FolderChanged { folder });
                    }
                }
                Err(errors) => log::error!("User Folders Watcher Error: {errors:?}"),
            },
        )?;

        for (folder, path) in folders {
            if let Err(err) = debouncer.watch(path, RecursiveMode::NonRecursive) {
                log::error!("Failed to watch user folder {folder:?} ({path:?}): {err:?}");
            }
        }
        self.watcher = Some(debouncer);
        Ok(())
    }

    fn folder_path(&self, folder: FolderType) -> Option<PathBuf> {
        let resolver = get_app_handle().path();
        match folder {
            FolderType::Recent => {
                Some(resolver.data_dir().ok()?.join("Microsoft\\Windows\\Recent"))
            }
            FolderType::Desktop => resolver.desktop_dir().ok(),
            FolderType::Downloads => resolver.download_dir().ok(),
            FolderType::Documents => resolver.document_dir().ok(),
            FolderType::Pictures => resolver.picture_dir().ok(),
            FolderType::Videos => resolver.video_dir().ok(),
            FolderType::Music => resolver.audio_dir().ok(),
        }
    }
}

fn normalize_path_prefix(path: &Path) -> String {
    let raw = path.to_string_lossy().replace('/', "\\");
    let stripped = raw.strip_prefix(r"\\?\").unwrap_or(&raw);
    stripped.trim_end_matches('\\').to_lowercase()
}

fn path_belongs_to_root(path: &str, root: &str) -> bool {
    if path == root {
        return true;
    }
    path.strip_prefix(root)
        .is_some_and(|rest| rest.starts_with('\\'))
}
