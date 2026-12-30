use std::{
    collections::HashSet,
    path::{Path, PathBuf},
    sync::LazyLock,
};

use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use slu_utils::{Debounce, debounce};

use crate::{
    error::{Result, ResultLogExt},
    event_manager,
    system_modules::start::{StartMenuEvent, StartMenuManager},
    utils::{constants::SEELEN_COMMON, lock_free::SyncVec},
};

use super::imp;

/// Bumped when the format of [`IconExtractorRequest`] changes.
const FAILURES_CACHE_FILE: &str = "icon_failures3.yml";

/// File extensions that are per-file (each has its own unique icon).
/// Everything else is per-extension (all files of that type share the same shell icon).
const PER_FILE_EXTENSIONS: &[&str] = &["exe", "lnk", "url"];

/// Returns the real file path for Windows `path,index` icon notation (e.g. `"file.ico,0"` → `"file.ico"`).
/// For normal paths the input is returned unchanged.
fn real_path_for_ext(path: &Path) -> std::borrow::Cow<'_, std::path::Path> {
    if let Some(s) = path.to_str()
        && let Some(comma) = s.rfind(',')
        && s[comma + 1..].trim().parse::<i32>().is_ok()
    {
        return std::borrow::Cow::Owned(PathBuf::from(&s[..comma]));
    }
    std::borrow::Cow::Borrowed(path)
}

pub struct IconExtractor {
    failures: SyncVec<IconExtractorRequest>,
    in_flight: Mutex<HashSet<IconExtractorRequest>>,
    save_failures: Debounce<()>,
}

/// Returns `true` for empty requests that can never resolve to a valid icon.
fn is_empty_request(request: &IconExtractorRequest) -> bool {
    match request {
        IconExtractorRequest::AppUMID(umid) => umid.trim().is_empty(),
        IconExtractorRequest::Path(path) => path.as_os_str().is_empty(),
        IconExtractorRequest::Extension(ext) => ext.trim().is_empty(),
    }
}

/// Returns `true` for expected extraction misses (dangling shortcuts, missing files,
/// `.url` files without `IconFile`, default shell icon index 0, or unloaded PropertyStore UMIDs)
/// that should log at `debug!` rather than polluting logs with `[ERROR]`.
fn is_expected_icon_miss(err_msg: &str) -> bool {
    err_msg.contains("File not found:")
        || err_msg.contains("No shortcut found for umid")
        || err_msg.contains("Url does not have IconFile")
        || err_msg.contains("Icon index is 0")
        || err_msg.contains("Icon index ")
        || err_msg.contains("Failed to get file information")
        || err_msg.contains("cannot find the file")
        || err_msg.contains("cannot find the path")
}

/// Represents a request to extract an icon.
///
/// - `AppUMID`: extract by application user model ID.
/// - `Path`: extract from a specific file path (used for exe/lnk/url).
/// - `Extension`: marks an entire file extension as failed (e.g. `"js"` covers all `*.js` files).
///   This avoids storing hundreds of individual path failures for non-executable file types.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum IconExtractorRequest {
    AppUMID(String),
    Path(PathBuf),
    /// Glob-like failure record: any file with this extension should be skipped.
    Extension(String),
}

#[derive(Debug, Clone)]
pub struct IconExtractorTask {
    request: IconExtractorRequest,
    /// When `true` this is a revalidation attempt; extraction errors are silently ignored
    /// (they are already known failures and will be re-recorded if they still fail).
    revalidating: bool,
}

event_manager!(IconExtractor, IconExtractorTask);

impl IconExtractor {
    fn create() -> Self {
        let mut extractor = Self {
            failures: SyncVec::new(),
            in_flight: Mutex::new(HashSet::new()),
            save_failures: debounce(
                |_| {
                    let path = SEELEN_COMMON.app_cache_dir().join(FAILURES_CACHE_FILE);
                    if let Ok(file) = std::fs::File::create(&path) {
                        serde_yaml::to_writer(file, &Self::instance().failures.to_vec())
                            .log_error();
                    }
                },
                std::time::Duration::from_secs(2),
            ),
        };

        extractor.init().log_error();

        Self::subscribe(|task| {
            let m = Self::instance();
            let result = if m.is_failed(&task.request) {
                Ok(())
            } else {
                Self::process(&task.request)
            };

            if let Err(err) = result {
                if !task.revalidating {
                    let msg = err.to_string();
                    if is_expected_icon_miss(&msg) {
                        log::debug!("Skipping unresolvable icon ({:?}): {msg}", task.request);
                    } else {
                        log::warn!("Failed to extract icon ({:?}): {err}", task.request);
                    }
                }
                m.record_failure(task.request.clone());
                m.save_failures.call(());
            }

            m.in_flight.lock().remove(&task.request);
        });

        StartMenuManager::subscribe(|event| {
            if matches!(event, StartMenuEvent::ItemsRefreshed) {
                Self::instance().revalidate_property_store_failures();
            }
        });

        extractor
    }

    pub fn init(&mut self) -> Result<()> {
        let cached = SEELEN_COMMON.app_cache_dir().join(FAILURES_CACHE_FILE);
        if cached.exists() {
            let buff = std::fs::read(cached)?;
            let failures = serde_yaml::from_slice::<Vec<IconExtractorRequest>>(&buff)?;
            self.failures = failures.into();
        }
        Ok(())
    }

    pub fn instance() -> &'static IconExtractor {
        static ICON_EXTRACTOR: LazyLock<IconExtractor> = LazyLock::new(IconExtractor::create);
        &ICON_EXTRACTOR
    }

    pub fn request(&self, request: IconExtractorRequest) {
        if is_empty_request(&request) || self.is_failed(&request) {
            return;
        }
        if !self.in_flight.lock().insert(request.clone()) {
            return;
        }
        Self::send(IconExtractorTask {
            request,
            revalidating: false,
        });
    }

    /// Returns true if this request is already known to fail and should be skipped.
    fn is_failed(&self, request: &IconExtractorRequest) -> bool {
        if self.failures.contains(request) {
            return true;
        }
        // For generic file paths, also check if the whole extension has been marked as failed.
        if let IconExtractorRequest::Path(path) = request {
            let real = real_path_for_ext(path);
            if let Some(ext) = real.extension() {
                let ext_lower = ext.to_string_lossy().to_lowercase();
                if !PER_FILE_EXTENSIONS.contains(&ext_lower.as_str()) {
                    return self
                        .failures
                        .contains(&IconExtractorRequest::Extension(ext_lower));
                }
            }
        }
        false
    }

    /// Records a failure. For non-executable file types the whole extension is recorded
    /// as a glob pattern (`Extension`), collapsing any previously stored individual paths
    /// with that extension to keep the failure list compact.
    fn record_failure(&self, request: IconExtractorRequest) {
        if let IconExtractorRequest::Path(ref path) = request {
            let real = real_path_for_ext(path);
            if let Some(ext) = real.extension() {
                let ext_lower = ext.to_string_lossy().to_lowercase();
                if !PER_FILE_EXTENSIONS.contains(&ext_lower.as_str()) {
                    // Remove any individual path entries already stored for this extension.
                    self.failures.retain(|f| match f {
                        IconExtractorRequest::Path(p) => {
                            p.extension()
                                .map(|e| e.to_string_lossy().to_lowercase())
                                .as_deref()
                                != Some(&ext_lower)
                        }
                        _ => true,
                    });
                    let ext_entry = IconExtractorRequest::Extension(ext_lower);
                    if !self.failures.contains(&ext_entry) {
                        self.failures.push(ext_entry);
                    }
                    return;
                }
            }
        }
        self.failures.push(request);
    }

    pub fn clear_failures(&self) {
        self.failures.clear();
        let path = SEELEN_COMMON.app_cache_dir().join(FAILURES_CACHE_FILE);
        std::fs::remove_file(path).log_error();
    }

    /// Re-queues all `AppUMID(PropertyStore)` failures so they are retried after the
    /// start menu has been refreshed. The entries are removed from the failures list
    /// first so `is_failed` does not skip them immediately.
    fn revalidate_property_store_failures(&self) {
        let to_retry: Vec<IconExtractorRequest> = self
            .failures
            .to_vec()
            .into_iter()
            .filter(|r| matches!(r, IconExtractorRequest::AppUMID(id) if imp::depends_on_start_menu(id)))
            .collect();

        if to_retry.is_empty() {
            return;
        }

        log::debug!(
            "Revalidating {} PropertyStore UMID icon failure(s) after start menu refresh",
            to_retry.len()
        );

        self.failures.retain(|r| !to_retry.contains(r));
        self.save_failures.call(());
        for request in to_retry {
            Self::send(IconExtractorTask {
                request,
                revalidating: true,
            });
        }
    }

    fn process(request: &IconExtractorRequest) -> Result<()> {
        match request {
            IconExtractorRequest::AppUMID(umid) => {
                imp::extract_from_app_id(umid)?;
            }
            IconExtractorRequest::Path(path) => {
                imp::extract_from_file(path)?;
            }
            IconExtractorRequest::Extension(_) => {
                // Extension entries are failure markers, not actionable requests.
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_requests_are_rejected() {
        assert!(is_empty_request(&IconExtractorRequest::Path(PathBuf::new())));
        assert!(is_empty_request(&IconExtractorRequest::AppUMID("   ".into())));
        assert!(!is_empty_request(&IconExtractorRequest::Path(PathBuf::from(
            r"C:\Windows\notepad.exe"
        ))));
    }

    #[test]
    fn expected_icon_misses_classify_as_debug() {
        assert!(is_expected_icon_miss(
            "App(\"File not found: C:\\\\NonExistent\\\\MissingApp\")"
        ));
        assert!(is_expected_icon_miss("App(\"No shortcut found for umid Foo.Bar\")"));
        assert!(is_expected_icon_miss("App(\"Url does not have IconFile\")"));
        assert!(is_expected_icon_miss("App(\"Icon index is 0\")"));
        assert!(!is_expected_icon_miss("Io(PermissionDenied)"));
    }

    #[test]
    fn in_flight_set_deduplicates_requests() {
        let in_flight = Mutex::new(HashSet::new());
        let req = IconExtractorRequest::Path(PathBuf::from(r"C:\foo\bar.lnk"));
        assert!(in_flight.lock().insert(req.clone()));
        assert!(!in_flight.lock().insert(req.clone()));
        assert!(in_flight.lock().remove(&req));
        assert!(in_flight.lock().insert(req));
    }
}
