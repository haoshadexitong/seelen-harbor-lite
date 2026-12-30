//! Native 3-screen Dock lock/unlock for Harbor Lite.
//!
//! Replaces the external Store-MSIX-coupled `HarborDockToggle.exe` with an in-process Rust
//! implementation that applies an empty `HRGN` (`SetWindowRgn(hwnd, CreateRectRgn(0,0,0,0), TRUE)`)
//! to every `@seelen/weg` pod across all connected monitors, persists state across reloads and
//! display reconnects, and leaves AppBar workarea reservations (Top 32 DIP / Bottom 0 px) untouched.

use std::{
    path::PathBuf,
    sync::{
        LazyLock, Once,
        atomic::{AtomicBool, Ordering},
    },
};

use parking_lot::Mutex;
use seelen_core::{handlers::SeelenEvent, resource::WidgetId, system_state::WindowHandle};
use serde::{Deserialize, Serialize};

use crate::{
    app::emit_to_webviews,
    error::{Result, ResultLogExt},
    utils::{atomic_write_file, constants::SEELEN_COMMON},
    widgets::manager::WIDGET_MANAGER,
};

static DOCK_LOCKED: AtomicBool = AtomicBool::new(false);
static DOCK_LOCK_LOADED: Once = Once::new();
/// Serializes Dock lock/unlock transitions so Win32 `SetWindowRgn`/`SetPropW` always finish
/// before `DOCK_LOCKED` is published to concurrent `is_locked()` / `slu weg lock-status` callers.
static DOCK_LOCK_OP: LazyLock<Mutex<()>> = LazyLock::new(|| Mutex::new(()));

#[derive(Debug, Default, Serialize, Deserialize)]
struct PersistedDockLock {
    locked: bool,
}

fn state_path() -> PathBuf {
    SEELEN_COMMON.app_data_dir().join("dock_locked.json")
}

fn ensure_loaded() {
    DOCK_LOCK_LOADED.call_once(|| {
        let path = state_path();
        if let Ok(bytes) = std::fs::read(&path)
            && let Ok(persisted) = serde_json::from_slice::<PersistedDockLock>(&bytes)
        {
            DOCK_LOCKED.store(persisted.locked, Ordering::Release);
            log::info!(
                "Loaded persisted Harbor Lite Dock lock state: locked={}",
                persisted.locked
            );
        }
    });
}

fn persist_state(locked: bool) -> Result<()> {
    let payload = serde_json::to_vec_pretty(&PersistedDockLock { locked })?;
    atomic_write_file(&state_path(), &payload)
}

/// Returns whether the 3-screen Dock is currently locked hidden.
pub fn is_locked() -> bool {
    ensure_loaded();
    DOCK_LOCKED.load(Ordering::Acquire)
}

/// Core transition helper: applies Win32 clipping BEFORE publishing `DOCK_LOCKED`,
/// then persists and emits so observing `lock-status == 1` guarantees clipping is active.
fn transition_locked<FApply, FPersist, FEmit>(
    state: &AtomicBool,
    locked: bool,
    apply: FApply,
    persist: FPersist,
    emit: FEmit,
) -> bool
where
    FApply: FnOnce(bool),
    FPersist: FnOnce(bool),
    FEmit: FnOnce(bool),
{
    apply(locked);
    state.store(locked, Ordering::Release);
    persist(locked);
    emit(locked);
    locked
}

/// Sets the 3-screen Dock lock state, applying Win32 HWND clipping BEFORE publishing
/// the new atomic state so `slu weg lock-status` never outruns `SetWindowRgn`/`SetPropW`.
pub fn set_locked(locked: bool) -> Result<bool> {
    ensure_loaded();
    let _guard = DOCK_LOCK_OP.lock();
    let result = transition_locked(
        &DOCK_LOCKED,
        locked,
        apply_to_all_weg_pods,
        |val| persist_state(val).log_error(),
        |val| emit_to_webviews(SeelenEvent::WegDockLockChanged, val),
    );
    log::info!("Harbor Lite 3-screen Dock lock set to locked={result}");
    Ok(result)
}

/// Toggles the 3-screen Dock lock state and returns the new locked boolean.
pub fn toggle_locked() -> Result<bool> {
    ensure_loaded();
    let _guard = DOCK_LOCK_OP.lock();
    let next = !DOCK_LOCKED.load(Ordering::Acquire);
    let result = transition_locked(
        &DOCK_LOCKED,
        next,
        apply_to_all_weg_pods,
        |val| persist_state(val).log_error(),
        |val| emit_to_webviews(SeelenEvent::WegDockLockChanged, val),
    );
    log::info!("Harbor Lite 3-screen Dock lock set to locked={result}");
    Ok(result)
}

/// Re-applies the current persisted lock state to every live `@seelen/weg` pod
/// (e.g. after monitor hotplug / display reconnect / widget reconcile).
pub fn reapply_all() {
    let locked = is_locked();
    if locked {
        apply_to_all_weg_pods(true);
    }
}

/// Applies the current lock state to a newly attached `@seelen/weg` pod window.
pub fn apply_to_pod_hwnd(hwnd: WindowHandle) {
    if is_locked() {
        apply_to_hwnd(hwnd, true);
    }
}

fn apply_to_all_weg_pods(locked: bool) {
    // Collect HWNDs inside the lock, then execute Win32 calls outside all TracedMutex locks.
    let mut hwnds = Vec::new();
    WIDGET_MANAGER
        .deployments
        .get(&WidgetId::known_weg(), |deploy| {
            deploy.pods.for_each(|(_, pod)| {
                if let Some(hwnd) = pod.hwnd() {
                    hwnds.push(hwnd);
                }
            });
        });

    for hwnd in hwnds {
        apply_to_hwnd(hwnd, locked);
    }
}

#[cfg(windows)]
fn apply_to_hwnd(hwnd_raw: WindowHandle, locked: bool) {
    use windows::{
        Win32::{
            Foundation::{HANDLE, HWND},
            Graphics::Gdi::{
                CreateRectRgn, DeleteObject, RDW_ALLCHILDREN, RDW_ERASE, RDW_FRAME, RDW_INVALIDATE,
                RDW_UPDATENOW, RedrawWindow, SetWindowRgn,
            },
            UI::WindowsAndMessaging::{IsWindow, RemovePropW, SetPropW},
        },
        core::w,
    };

    let hwnd = HWND(hwnd_raw as _);
    unsafe {
        if !IsWindow(Some(hwnd)).as_bool() {
            return;
        }

        let prop_name = w!("Harbor.DockToggle.Mask.1");
        if locked {
            let rgn = CreateRectRgn(0, 0, 0, 0);
            if rgn.is_invalid() {
                log::warn!("CreateRectRgn failed while locking Dock hwnd 0x{hwnd_raw:x}");
                return;
            }
            // On success Windows owns `rgn`; only free it on failure (return value 0).
            if SetWindowRgn(hwnd, Some(rgn), true) == 0 {
                let _ = DeleteObject(rgn.into());
                log::warn!("SetWindowRgn(empty) failed for Dock hwnd 0x{hwnd_raw:x}");
                return;
            }
            let _ = SetPropW(hwnd, prop_name, Some(HANDLE(1 as _)));
        } else {
            let _ = SetWindowRgn(hwnd, None, true);
            let _ = RemovePropW(hwnd, prop_name);
            let _ = RedrawWindow(
                Some(hwnd),
                None,
                None,
                RDW_INVALIDATE | RDW_UPDATENOW | RDW_ALLCHILDREN | RDW_FRAME | RDW_ERASE,
            );
        }
    }
}

#[cfg(not(windows))]
fn apply_to_hwnd(_hwnd_raw: WindowHandle, _locked: bool) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn persisted_dock_lock_roundtrip() {
        let json = serde_json::to_vec(&PersistedDockLock { locked: true }).unwrap();
        let decoded: PersistedDockLock = serde_json::from_slice(&json).unwrap();
        assert!(decoded.locked);
    }

    #[test]
    fn transition_applies_hwnd_clipping_before_publishing_locked_state() {
        let state = AtomicBool::new(false);
        let events = std::cell::RefCell::new(Vec::<(&'static str, bool)>::new());

        let out = transition_locked(
            &state,
            true,
            |_val| {
                // While applying Win32 clipping, the published flag must STILL be false
                // so concurrent lock-status readers never see 1 before SetWindowRgn finishes.
                events
                    .borrow_mut()
                    .push(("apply", state.load(Ordering::Acquire)));
            },
            |_val| {
                events
                    .borrow_mut()
                    .push(("persist", state.load(Ordering::Acquire)));
            },
            |_val| {
                events
                    .borrow_mut()
                    .push(("emit", state.load(Ordering::Acquire)));
            },
        );

        assert!(out);
        assert!(state.load(Ordering::Acquire));
        assert_eq!(
            events.into_inner(),
            vec![("apply", false), ("persist", true), ("emit", true)]
        );
    }
}
