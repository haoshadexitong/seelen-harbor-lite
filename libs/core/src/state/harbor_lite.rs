use serde::{Deserialize, Serialize};

/// Declarative Harbor Lite runtime configuration stored at
/// `%APPDATA%\com.harbor.seelen-lite\harbor-lite.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(all(feature = "gen-binds", not(feature = "salvo")), derive(ts_rs::TS))]
#[serde(default, rename_all = "camelCase")]
pub struct HarborLiteConfig {
    /// Maximum number of lazy popups kept warm in the LRU pool after first open (0..=6).
    pub popup_keep_alive_max: u32,
    /// Pinned widget IDs that stay mounted forever and are exempt from LRU eviction.
    pub keep_alive_widgets: Vec<String>,
    /// Pause background window thumbnail/color captures while the 3-screen Dock is locked.
    pub pause_previews_when_dock_locked: bool,
    /// Coalescing window (ms) for `SystemTrayChanged` broadcasts (50..=5000).
    pub tray_throttle_ms: u32,
    /// Maximum cached content-hashed PNG files per tray icon owner (1..=16).
    pub max_tray_icons_per_owner: u32,
    /// Enable the loopback `/api/v1/*` and `/dashboard` routes on `127.0.0.1:<apiPort>`.
    pub api_enabled: bool,
    /// Loopback HTTP/WS API port (1024..=65535; default 37075).
    pub api_port: u16,
}

impl Default for HarborLiteConfig {
    fn default() -> Self {
        Self {
            popup_keep_alive_max: 3,
            keep_alive_widgets: vec!["@seelen/quick-settings".to_owned()],
            pause_previews_when_dock_locked: true,
            tray_throttle_ms: 300,
            max_tray_icons_per_owner: 4,
            api_enabled: true,
            api_port: 37_075,
        }
    }
}

impl HarborLiteConfig {
    /// Returns a validated copy with all numeric bounds clamped and widget IDs deduplicated.
    pub fn sanitized(mut self) -> Self {
        self.popup_keep_alive_max = self.popup_keep_alive_max.min(6);
        self.tray_throttle_ms = self.tray_throttle_ms.clamp(50, 5_000);
        self.max_tray_icons_per_owner = self.max_tray_icons_per_owner.clamp(1, 16);
        if self.api_port < 1024 {
            self.api_port = 37_075;
        }
        let mut seen = std::collections::HashSet::new();
        self.keep_alive_widgets.retain(|id| {
            let trimmed = id.trim();
            !trimmed.is_empty() && seen.insert(trimmed.to_owned())
        });
        self
    }

    /// Returns true if `widget_id` is explicitly pinned in `keep_alive_widgets`.
    pub fn is_pinned_keep_alive(&self, widget_id: &str) -> bool {
        self.keep_alive_widgets
            .iter()
            .any(|id| id.eq_ignore_ascii_case(widget_id))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn harbor_lite_config_defaults_and_clamps() {
        let cfg = HarborLiteConfig::default();
        assert_eq!(cfg.popup_keep_alive_max, 3);
        assert_eq!(cfg.keep_alive_widgets, vec!["@seelen/quick-settings"]);
        assert!(cfg.pause_previews_when_dock_locked);
        assert_eq!(cfg.tray_throttle_ms, 300);
        assert_eq!(cfg.max_tray_icons_per_owner, 4);
        assert!(cfg.api_enabled);
        assert_eq!(cfg.api_port, 37_075);

        let extreme = HarborLiteConfig {
            popup_keep_alive_max: 99,
            keep_alive_widgets: vec![
                "@seelen/quick-settings".into(),
                "@seelen/quick-settings".into(),
                "  ".into(),
            ],
            pause_previews_when_dock_locked: false,
            tray_throttle_ms: 5,
            max_tray_icons_per_owner: 0,
            api_enabled: true,
            api_port: 80,
        }
        .sanitized();

        assert_eq!(extreme.popup_keep_alive_max, 6);
        assert_eq!(extreme.keep_alive_widgets, vec!["@seelen/quick-settings"]);
        assert_eq!(extreme.tray_throttle_ms, 50);
        assert_eq!(extreme.max_tray_icons_per_owner, 1);
        assert_eq!(extreme.api_port, 37_075);
    }

    #[test]
    fn harbor_lite_config_partial_json_uses_defaults() {
        let parsed: HarborLiteConfig = serde_json::from_str(r#"{"popupKeepAliveMax":5}"#).unwrap();
        let cfg = parsed.sanitized();
        assert_eq!(cfg.popup_keep_alive_max, 5);
        assert_eq!(cfg.api_port, 37_075);
        assert!(cfg.pause_previews_when_dock_locked);
    }
}
