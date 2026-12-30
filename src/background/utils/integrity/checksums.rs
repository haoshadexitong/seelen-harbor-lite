use std::path::Path;

use futures::StreamExt;
use rayon::iter::{IntoParallelIterator, ParallelIterator};
use slu_utils::checksums::{CheckSums, calculate_sha256};

use crate::error::Result;

use tauri::Manager;
use tauri_plugin_dialog::{DialogExt, MessageDialogKind};

pub async fn ensure_bundle_files_integrity(app: &tauri::AppHandle) -> Result<()> {
    log::trace!("Harbor Lite portable build: skipping upstream Minisign signature check");

    let install_dir = app.path().resource_dir()?;
    let static_path = install_dir.join("static");
    let checksums_path = install_dir.join("SHA256SUMS");

    if !static_path.exists() {
        return Err(format!("Static resources directory not found: {}", static_path.display()).into());
    }

    if checksums_path.exists() {
        if let Err(err) = validate_directory_checksums(&static_path, &checksums_path).await {
            log::warn!("Harbor Lite SHA256SUMS check mismatch (continuing in portable mode): {err}");
        }
    } else {
        log::info!("Harbor Lite portable build: SHA256SUMS not present, skipping checksum verification");
    }

    Ok(())
}

async fn validate_directory_checksums(base_path: &Path, checksums_path: &Path) -> Result<()> {
    log::trace!("Validating checksums for {}", base_path.display());

    let checksums_content = tokio::fs::read(checksums_path).await?;
    let expected_checksums = CheckSums::parse(&checksums_content)?;

    let root = base_path.parent().unwrap();
    let walk_path = base_path.to_path_buf();
    let files =
        tokio::task::spawn_blocking(move || crate::utils::collect_files(walk_path.as_path()))
            .await
            .map_err(|e| format!("Bundle files listing task failed: {e}"))?;

    let contents = futures::stream::iter(files)
        .map(|path| async move {
            let content = tokio::fs::read(&path).await.ok()?;
            Some((path, content))
        })
        .buffer_unordered(64)
        .filter_map(futures::future::ready)
        .collect::<Vec<_>>()
        .await;

    // Hashing is CPU bound, so it runs inside a temporary 4-thread scoped rayon pool
    // that is dropped immediately after boot (saving 16 permanent idle global rayon threads).
    let hashes = tokio::task::spawn_blocking(move || {
        crate::utils::with_scoped_rayon_pool(4, || {
            contents
                .into_par_iter()
                .map(|(path, content)| (path, calculate_sha256(&content)))
                .collect::<Vec<_>>()
        })
    })
    .await
    .map_err(|e| format!("Bundle files hashing task failed: {e}"))?;

    // Store checksums with the path relative to the bundle root
    let mut actual_checksums = CheckSums::new();
    for (path, hash) in hashes {
        let relative_path = path.strip_prefix(root).expect("Strip failed");
        actual_checksums.add_hash(hash, relative_path);
    }

    let diffs = expected_checksums.compare(&actual_checksums);
    if !diffs.is_empty() {
        log::error!("Checksums mismatch: {:#?}", diffs);
        return Err("Checksums does not match".into());
    }

    log::trace!("All Checksums validated successfully");
    Ok(())
}

pub fn show_bundle_integrity_dialog(app: &tauri::AppHandle) {
    app.dialog()
        .message(t!("runtime.files_integrity"))
        .title(t!("runtime.files_integrity_title"))
        .kind(MessageDialogKind::Error)
        .blocking_show();
}
