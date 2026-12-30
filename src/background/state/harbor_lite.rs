//! Harbor Lite v3 declarative runtime configuration (`%APPDATA%\com.harbor.seelen-lite\harbor-lite.json`).

use std::{
    path::PathBuf,
    sync::{Arc, LazyLock},
};

use arc_swap::ArcSwap;
use seelen_core::state::HarborLiteConfig;

use crate::utils::constants::SEELEN_COMMON;

static HARBOR_LITE_CONFIG: LazyLock<ArcSwap<HarborLiteConfig>> =
    LazyLock::new(|| ArcSwap::from_pointee(load_from_disk()));

pub fn config_path() -> PathBuf {
    SEELEN_COMMON.app_data_dir().join("harbor-lite.json")
}

fn load_from_disk() -> HarborLiteConfig {
    let path = config_path();
    if !path.exists() {
        return HarborLiteConfig::default();
    }
    match std::fs::read(&path) {
        Ok(bytes) => match serde_json::from_slice::<HarborLiteConfig>(&bytes) {
            Ok(cfg) => {
                let sanitized = cfg.sanitized();
                log::info!("Loaded Harbor Lite runtime config from {}", path.display());
                sanitized
            }
            Err(err) => {
                log::warn!(
                    "Invalid harbor-lite.json at {} ({err}); using safe defaults",
                    path.display()
                );
                HarborLiteConfig::default()
            }
        },
        Err(err) => {
            log::warn!(
                "Failed to read harbor-lite.json at {} ({err}); using safe defaults",
                path.display()
            );
            HarborLiteConfig::default()
        }
    }
}

/// Returns the current active Harbor Lite runtime configuration (lock-free read).
pub fn get_config() -> Arc<HarborLiteConfig> {
    HARBOR_LITE_CONFIG.load_full()
}

/// Reloads `harbor-lite.json` from disk and swaps it into active memory.
pub fn reload_config() -> Arc<HarborLiteConfig> {
    let updated = Arc::new(load_from_disk());
    HARBOR_LITE_CONFIG.store(updated.clone());
    updated
}

impl crate::tauri_handlers::Handlers {
    pub fn get_harbor_lite_config() -> HarborLiteConfig {
        (*get_config()).clone()
    }
}
