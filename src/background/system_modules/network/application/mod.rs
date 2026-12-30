#[cfg(windows)]
mod windows;

use std::{
    sync::{LazyLock, OnceLock},
    time::Duration,
};

use seelen_core::system_state::{Hotspot, NetworkAdapter};

use crate::{
    error::{Result, ResultLogExt},
    event_manager,
    utils::keyed_debounce::KeyedDebounce,
};

use super::domain::{NetworkEvent, NetworkSysEvent, NetworkSystem};

#[cfg(windows)]
type Platform = windows::WindowsNetwork;

/// Coalesces rapid `NotifyIpInterfaceChange` / virtual-adapter bursts (WSL/VPN/Hyper-V).
const NETWORK_EVENT_DEBOUNCE: Duration = Duration::from_millis(1500);
const DEBOUNCE_ADAPTERS: u8 = 0;
const DEBOUNCE_STATUS: u8 = 1;

/// Stateless: everything is queried on demand.
pub struct NetworkManager {
    platform: Platform,
    debounce: OnceLock<KeyedDebounce<u8>>,
}

event_manager!(NetworkManager, NetworkEvent);

impl NetworkManager {
    pub fn instance() -> &'static Self {
        static MANAGER: LazyLock<NetworkManager> = LazyLock::new(|| {
            let mut m = NetworkManager::create();
            m.init().log_error();
            m
        });
        &MANAGER
    }

    fn create() -> Self {
        Self {
            platform: Platform::create(),
            debounce: OnceLock::new(),
        }
    }

    fn init(&mut self) -> Result<()> {
        let _ = self.debounce.set(KeyedDebounce::new(
            NETWORK_EVENT_DEBOUNCE,
            |kind| {
                let manager = Self::instance();
                match kind {
                    DEBOUNCE_ADAPTERS => manager.send_adapters(),
                    DEBOUNCE_STATUS => manager.send_status(),
                    _ => {}
                }
            },
        ));
        self.platform.init(Self::on_platform_event)
    }

    fn on_platform_event(event: NetworkSysEvent) {
        let manager = Self::instance();
        if let Some(debounce) = manager.debounce.get() {
            match event {
                NetworkSysEvent::AdaptersChanged => debounce.call(DEBOUNCE_ADAPTERS),
                NetworkSysEvent::StatusChanged => debounce.call(DEBOUNCE_STATUS),
            }
            return;
        }
        match event {
            NetworkSysEvent::AdaptersChanged => manager.send_adapters(),
            NetworkSysEvent::StatusChanged => manager.send_status(),
        }
    }

    fn send_status(&self) {
        if let Some(has_internet) = self.platform.has_internet().ok_logged() {
            log::trace!(target: "network", "Internet connection: {has_internet}");
            Self::send(NetworkEvent::InternetChanged { has_internet });
        }
        // the default route (`is_default`) may have moved to another adapter
        self.send_adapters();
        if let Some(hotspot) = self.platform.hotspot().ok_logged() {
            Self::send(NetworkEvent::HotspotChanged { hotspot });
        }
    }

    fn send_adapters(&self) {
        if let Some(adapters) = self.platform.adapters().ok_logged() {
            Self::send(NetworkEvent::AdaptersChanged { adapters });
        }
    }

    pub fn adapters(&self) -> Result<Vec<NetworkAdapter>> {
        self.platform.adapters()
    }

    pub fn has_internet(&self) -> Result<bool> {
        self.platform.has_internet()
    }

    pub fn hotspot(&self) -> Result<Option<Hotspot>> {
        self.platform.hotspot()
    }

    pub fn set_hotspot_enabled(&self, enabled: bool) -> Result<()> {
        self.platform.set_hotspot_enabled(enabled)
    }
}
