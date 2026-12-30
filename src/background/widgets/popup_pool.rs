//! Bounded LRU keep-alive pool for lazy popup WebView2 widgets.
//!
//! Pinned widgets (configured via `harbor-lite.json` -> `keepAliveWidgets`, default
//! `["@seelen/quick-settings"]`) never consume an LRU slot and are never evicted.
//! All other lazy popups (`preset == Popup && lazy`) remain warm for instant reopen up
//! to `popupKeepAliveMax`, evicting the least-recently-used *hidden* popup when exceeded.

use std::{collections::VecDeque, sync::LazyLock};

use seelen_core::{resource::WidgetId, state::HarborLiteConfig};
use serde::Serialize;

use crate::{utils::lock_free::TracedMutex, widgets::manager::WIDGET_MANAGER};

static POPUP_POOL: LazyLock<PopupKeepAlivePool> = LazyLock::new(PopupKeepAlivePool::new);

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PopupPoolSnapshot {
    pub max: u32,
    pub pinned: Vec<String>,
    pub active: Vec<String>,
}

struct PopupKeepAlivePool {
    /// Front = least-recently-used, back = most-recently-used.
    lru: TracedMutex<VecDeque<WidgetId>>,
}

impl PopupKeepAlivePool {
    fn new() -> Self {
        Self {
            lru: TracedMutex::new(VecDeque::new()),
        }
    }

    fn record_access_with_config(
        &self,
        widget_id: &WidgetId,
        config: &HarborLiteConfig,
        is_visible: impl Fn(&WidgetId) -> bool,
    ) -> Vec<WidgetId> {
        let mut lru = self.lru.lock();
        lru.retain(|id| id != widget_id);

        if config.is_pinned_keep_alive(&widget_id.to_string()) {
            return Vec::new();
        }

        lru.push_back(widget_id.clone());

        let max = config.popup_keep_alive_max as usize;
        let mut evicted = Vec::new();
        while lru.len() > max {
            let candidate = lru
                .iter()
                .position(|id| id != widget_id && !is_visible(id));
            match candidate {
                Some(idx) => {
                    if let Some(id) = lru.remove(idx) {
                        evicted.push(id);
                    }
                }
                // Never evict currently visible popups.
                None => break,
            }
        }
        evicted
    }

    fn remove(&self, widget_id: &WidgetId) {
        self.lru.lock().retain(|id| id != widget_id);
    }

    fn active_ids(&self) -> Vec<String> {
        self.lru.lock().iter().map(|id| id.to_string()).collect()
    }
}

/// Records that a lazy popup widget was triggered and closes any evicted hidden popups
/// outside all internal locks.
pub fn touch_and_evict(widget_id: &WidgetId) {
    let config = crate::state::harbor_lite::get_config();
    let evicted = POPUP_POOL.record_access_with_config(widget_id, &config, |id| {
        WIDGET_MANAGER.is_widget_visible(id)
    });

    for id in evicted {
        log::debug!("Popup keep-alive pool evicting hidden LRU popup: {id}");
        WIDGET_MANAGER.close_widget_webviews(&id);
    }
}

/// Removes a popup from the LRU list when its WebView window is destroyed.
pub fn remove(widget_id: &WidgetId) {
    POPUP_POOL.remove(widget_id);
}

/// Returns a snapshot of the pool configuration and active LRU entries for diagnostics/API.
pub fn snapshot() -> PopupPoolSnapshot {
    let config = crate::state::harbor_lite::get_config();
    PopupPoolSnapshot {
        max: config.popup_keep_alive_max,
        pinned: config.keep_alive_widgets.clone(),
        active: POPUP_POOL.active_ids(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg(max: u32, pinned: &[&str]) -> HarborLiteConfig {
        HarborLiteConfig {
            popup_keep_alive_max: max,
            keep_alive_widgets: pinned.iter().map(|s| (*s).to_string()).collect(),
            ..HarborLiteConfig::default()
        }
    }

    #[test]
    fn lru_evicts_oldest_hidden_popup_when_over_limit() {
        let pool = PopupKeepAlivePool::new();
        let config = cfg(2, &["@seelen/quick-settings"]);

        let a: WidgetId = "@seelen/network-popup".into();
        let b: WidgetId = "@seelen/bluetooth-popup".into();
        let c: WidgetId = "@seelen/calendar-popup".into();

        assert!(pool.record_access_with_config(&a, &config, |_| false).is_empty());
        assert!(pool.record_access_with_config(&b, &config, |_| false).is_empty());
        // Touching `a` promotes it to MRU so `b` becomes oldest.
        assert!(pool.record_access_with_config(&a, &config, |_| false).is_empty());

        let evicted = pool.record_access_with_config(&c, &config, |_| false);
        assert_eq!(evicted, vec![b]);
        assert_eq!(
            pool.active_ids(),
            vec!["@seelen/network-popup", "@seelen/calendar-popup"]
        );
    }

    #[test]
    fn pinned_widgets_are_exempt_from_eviction() {
        let pool = PopupKeepAlivePool::new();
        let config = cfg(1, &["@seelen/quick-settings"]);

        let pinned: WidgetId = "@seelen/quick-settings".into();
        let a: WidgetId = "@seelen/media-popup".into();

        assert!(pool.record_access_with_config(&pinned, &config, |_| false).is_empty());
        assert!(pool.record_access_with_config(&a, &config, |_| false).is_empty());
        assert_eq!(pool.active_ids(), vec!["@seelen/media-popup"]);
    }

    #[test]
    fn visible_popups_are_never_evicted() {
        let pool = PopupKeepAlivePool::new();
        let config = cfg(1, &[]);

        let a: WidgetId = "@seelen/media-popup".into();
        let b: WidgetId = "@seelen/notifications".into();

        assert!(pool.record_access_with_config(&a, &config, |_| true).is_empty());
        // Even though `a` is oldest, it is visible so it must not be evicted.
        assert!(pool.record_access_with_config(&b, &config, |id| id == &a).is_empty());
        assert_eq!(pool.active_ids().len(), 2);
    }

    #[test]
    fn zero_limit_evicts_all_other_hidden_popups() {
        let pool = PopupKeepAlivePool::new();
        let config = cfg(0, &[]);

        let a: WidgetId = "@seelen/media-popup".into();
        let b: WidgetId = "@seelen/notifications".into();

        assert!(pool.record_access_with_config(&a, &config, |_| false).is_empty());
        let evicted = pool.record_access_with_config(&b, &config, |_| false);
        assert_eq!(evicted, vec![a]);
    }
}
