use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

use cubby_core::vault::{compute_file_sha256, validate_sha256_hex};
use futures_util::StreamExt;
use reqwest::{Client, StatusCode};
use sha2::{Digest, Sha256};
use tokio::io::AsyncWriteExt;
use uuid::Uuid;

use crate::error::CubbyFfiError;
use crate::init_process_hygiene;
use crate::models::PeerSyncConfig;
use crate::printing::{
    FfiOfficePdfCacheEntry, FfiOfficePdfSyncResult, FfiPrintProvisioningPayload,
};

use super::{
    build_pinned_reqwest_client, check_cancelled, classify_reqwest_error, format_base_url,
    hex_lower, map_http_error, percent_encode_query_value, run_cancellable, SyncCancellationToken,
    TempFileGuard,
};

/// Maximum aggregate size of the out-of-Vault iPhone Office print PDF cache (150 MiB).
const MAX_OFFICE_PDF_CACHE_BYTES: u64 = 150 * 1024 * 1024;
const OFFICE_PDF_MANIFEST_FILENAME: &str = "manifest.json";
const OFFICE_PDF_SHA_HEADER: &str = "x-cubby-pdf-sha256";

pub(super) async fn fetch_print_provisioning(
    config: PeerSyncConfig,
    cancel_token: Option<Arc<SyncCancellationToken>>,
) -> Result<Option<FfiPrintProvisioningPayload>, CubbyFfiError> {
    init_process_hygiene();
    check_cancelled(cancel_token.as_ref())?;

    let base_url = format_base_url(&config.host, config.port)?;
    let (client, pin_mismatch) = build_pinned_reqwest_client(&config.cert_fingerprint)?;

    run_cancellable(cancel_token.as_ref(), async {
        let resp = client
            .get(format!("{base_url}/v1/sync/print-provisioning"))
            .bearer_auth(&config.bearer_token)
            .send()
            .await
            .map_err(|e| classify_reqwest_error(e, &pin_mismatch))?;

        if resp.status() == StatusCode::NOT_FOUND {
            return Ok(None);
        }
        if !resp.status().is_success() {
            return Err(map_http_error(resp).await);
        }

        let payload = resp
            .json::<FfiPrintProvisioningPayload>()
            .await
            .map_err(|e| classify_reqwest_error(e, &pin_mismatch))?;
        Ok(Some(payload))
    })
    .await
}

pub(super) async fn sync_office_print_pdfs(
    config: PeerSyncConfig,
    cache_dir: String,
    today_iso: Option<String>,
    cancel_token: Option<Arc<SyncCancellationToken>>,
) -> Result<Option<FfiOfficePdfSyncResult>, CubbyFfiError> {
    init_process_hygiene();
    check_cancelled(cancel_token.as_ref())?;

    let trimmed_cache = cache_dir.trim();
    if trimmed_cache.is_empty() {
        return Err(CubbyFfiError::Validation {
            message: "Office PDF cache directory cannot be empty".to_string(),
        });
    }
    let cache_root = PathBuf::from(trimmed_cache);
    let base_url = format_base_url(&config.host, config.port)?;
    let (client, pin_mismatch) = build_pinned_reqwest_client(&config.cert_fingerprint)?;

    let manifest_url = match today_iso.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        Some(today) => format!(
            "{base_url}/v1/sync/office-print-pdfs?today={}",
            percent_encode_query_value(today)
        ),
        None => format!("{base_url}/v1/sync/office-print-pdfs"),
    };

    let manifest: WireOfficePrintPdfManifest = match run_cancellable(cancel_token.as_ref(), async {
        let resp = client
            .get(&manifest_url)
            .bearer_auth(&config.bearer_token)
            .send()
            .await
            .map_err(|e| classify_reqwest_error(e, &pin_mismatch))?;

        if resp.status() == StatusCode::NOT_FOUND {
            return Ok(None);
        }
        if !resp.status().is_success() {
            return Err(map_http_error(resp).await);
        }

        let parsed = resp
            .json::<WireOfficePrintPdfManifest>()
            .await
            .map_err(|e| classify_reqwest_error(e, &pin_mismatch))?;
        Ok(Some(parsed))
    })
    .await?
    {
        Some(m) => m,
        None => return Ok(None),
    };

    let cache_root_create = cache_root.clone();
    tokio::task::spawn_blocking(move || {
        fs::create_dir_all(&cache_root_create).map_err(|e| CubbyFfiError::Io {
            message: format!("Failed to create Office PDF cache directory: {e}"),
        })
    })
    .await
    .map_err(|e| CubbyFfiError::Internal {
        message: format!("Create Office PDF cache dir task panicked: {e}"),
    })??;

    let mut retained_entries: Vec<FfiOfficePdfCacheEntry> = Vec::new();
    let mut retained_filenames: HashSet<String> = HashSet::new();
    let mut total_cache_bytes: u64 = 0;
    let mut downloaded_count: u32 = 0;

    for entry in &manifest.entries {
        check_cancelled(cancel_token.as_ref())?;
        if !is_safe_office_asset_id(&entry.asset_id) {
            continue;
        }
        if validate_sha256_hex(&entry.pdf_sha256).is_err()
            || validate_sha256_hex(&entry.source_sha256).is_err()
        {
            continue;
        }
        if total_cache_bytes.saturating_add(entry.pdf_size_bytes) > MAX_OFFICE_PDF_CACHE_BYTES {
            continue;
        }

        let filename = format!("{}.pdf", entry.asset_id);
        let final_path = cache_root.join(&filename);

        // Reuse already-cached verified PDF when SHA-256 matches.
        let check_path = final_path.clone();
        let expected_sha = entry.pdf_sha256.clone();
        let already_valid = tokio::task::spawn_blocking(move || {
            match fs::symlink_metadata(&check_path) {
                Ok(meta) if meta.is_file() && !meta.file_type().is_symlink() => {
                    compute_file_sha256(&check_path)
                        .map(|sha| sha.eq_ignore_ascii_case(&expected_sha))
                        .unwrap_or(false)
                }
                _ => false,
            }
        })
        .await
        .unwrap_or(false);

        if !already_valid {
            let downloaded_ok = download_verified_office_pdf(
                &client,
                &pin_mismatch,
                &base_url,
                &config.bearer_token,
                &cache_root,
                &entry.asset_id,
                &entry.pdf_sha256,
                cancel_token.as_ref(),
            )
            .await?;
            if !downloaded_ok {
                continue;
            }
            downloaded_count = downloaded_count.saturating_add(1);
        }

        total_cache_bytes = total_cache_bytes.saturating_add(entry.pdf_size_bytes);
        retained_filenames.insert(filename);
        retained_entries.push(FfiOfficePdfCacheEntry {
            asset_id: entry.asset_id.clone(),
            source_sha256: entry.source_sha256.clone(),
            pdf_sha256: entry.pdf_sha256.clone(),
            pdf_size_bytes: entry.pdf_size_bytes,
            converted_at: entry.converted_at.clone(),
            local_pdf_path: final_path.to_string_lossy().into_owned(),
        });
    }

    // Prune stale `.pdf` files and persist `manifest.json` atomically.
    let cache_root_prune = cache_root.clone();
    let entries_for_manifest = retained_entries.clone();
    let pruned_count = tokio::task::spawn_blocking(move || -> Result<u32, CubbyFfiError> {
        let mut pruned = 0u32;
        if let Ok(read_dir) = fs::read_dir(&cache_root_prune) {
            for dir_entry in read_dir.flatten() {
                let path = dir_entry.path();
                let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
                    continue;
                };
                if name.ends_with(".pdf") && !retained_filenames.contains(name) {
                    if fs::remove_file(&path).is_ok() {
                        pruned = pruned.saturating_add(1);
                    }
                }
            }
        }

        let manifest_tmp = cache_root_prune.join(format!(".manifest-{}.tmp", Uuid::new_v4()));
        let manifest_final = cache_root_prune.join(OFFICE_PDF_MANIFEST_FILENAME);
        let bytes = serde_json::to_vec_pretty(&entries_for_manifest).map_err(|e| {
            CubbyFfiError::Internal {
                message: format!("Failed to serialize Office PDF cache manifest: {e}"),
            }
        })?;
        fs::write(&manifest_tmp, &bytes).map_err(|e| CubbyFfiError::Io {
            message: format!("Failed to write Office PDF cache manifest: {e}"),
        })?;
        fs::rename(&manifest_tmp, &manifest_final).map_err(|e| CubbyFfiError::Io {
            message: format!("Failed to install Office PDF cache manifest: {e}"),
        })?;
        Ok(pruned)
    })
    .await
    .map_err(|e| CubbyFfiError::Internal {
        message: format!("Prune Office PDF cache task panicked: {e}"),
    })??;

    Ok(Some(FfiOfficePdfSyncResult {
        today: manifest.today,
        current_week_start: manifest.current_week_start,
        next_week_start: manifest.next_week_start,
        entries: retained_entries,
        downloaded_count,
        pruned_count,
    }))
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct WireOfficePrintPdfEntry {
    asset_id: String,
    source_sha256: String,
    pdf_sha256: String,
    pdf_size_bytes: u64,
    converted_at: String,
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct WireOfficePrintPdfManifest {
    #[allow(dead_code)]
    schema_version: u32,
    today: String,
    current_week_start: String,
    next_week_start: String,
    #[serde(default)]
    entries: Vec<WireOfficePrintPdfEntry>,
}

fn is_safe_office_asset_id(asset_id: &str) -> bool {
    !asset_id.is_empty()
        && asset_id.len() <= 128
        && asset_id != "."
        && asset_id != ".."
        && !asset_id.contains("..")
        && !asset_id.contains('/')
        && !asset_id.contains('\\')
        && !asset_id.chars().any(|c| c.is_whitespace() || c.is_control())
}

#[allow(clippy::too_many_arguments)]
async fn download_verified_office_pdf(
    client: &Client,
    pin_mismatch: &AtomicBool,
    base_url: &str,
    bearer_token: &str,
    cache_root: &Path,
    asset_id: &str,
    expected_pdf_sha256: &str,
    cancel: Option<&Arc<SyncCancellationToken>>,
) -> Result<bool, CubbyFfiError> {
    let encoded_id = percent_encode_query_value(asset_id);
    let url = format!("{base_url}/v1/sync/office-print-pdfs/{encoded_id}");

    let resp = run_cancellable(cancel, async {
        client
            .get(&url)
            .bearer_auth(bearer_token)
            .send()
            .await
            .map_err(|e| classify_reqwest_error(e, pin_mismatch))
    })
    .await?;

    if resp.status() == StatusCode::NOT_FOUND {
        return Ok(false);
    }
    if !resp.status().is_success() {
        return Err(map_http_error(resp).await);
    }

    if let Some(header_val) = resp.headers().get(OFFICE_PDF_SHA_HEADER) {
        let header_str = header_val.to_str().unwrap_or("").trim();
        if !header_str.eq_ignore_ascii_case(expected_pdf_sha256) {
            return Err(CubbyFfiError::IntegrityError {
                message: format!(
                    "Office PDF header SHA-256 mismatch for '{asset_id}': expected {expected_pdf_sha256}, got {header_str}"
                ),
            });
        }
    }

    let tmp_path = cache_root.join(format!(".office-pdf-dl-{}.tmp", Uuid::new_v4()));
    let final_path = cache_root.join(format!("{asset_id}.pdf"));
    let mut guard = TempFileGuard::new(tmp_path.clone());

    let mut tmp_file = tokio::fs::File::create(&tmp_path)
        .await
        .map_err(|e| CubbyFfiError::Io {
            message: format!("Failed to create Office PDF temp file: {e}"),
        })?;

    let mut hasher = Sha256::new();
    let mut stream = resp.bytes_stream();
    while let Some(chunk_res) = run_cancellable(cancel, async {
        Ok(stream.next().await)
    })
    .await?
    {
        let chunk = chunk_res.map_err(|e| classify_reqwest_error(e, pin_mismatch))?;
        hasher.update(&chunk);
        tmp_file.write_all(&chunk).await.map_err(|e| CubbyFfiError::Io {
            message: format!("Failed writing Office PDF chunk: {e}"),
        })?;
    }

    tmp_file.flush().await.map_err(|e| CubbyFfiError::Io {
        message: format!("Failed flushing Office PDF temp file: {e}"),
    })?;
    tmp_file.sync_all().await.map_err(|e| CubbyFfiError::Io {
        message: format!("Failed syncing Office PDF temp file: {e}"),
    })?;
    drop(tmp_file);

    let actual_sha = hex_lower(&hasher.finalize());
    if !actual_sha.eq_ignore_ascii_case(expected_pdf_sha256) {
        return Err(CubbyFfiError::IntegrityError {
            message: format!(
                "Office PDF SHA-256 mismatch for '{asset_id}': expected {expected_pdf_sha256}, got {actual_sha}"
            ),
        });
    }

    let tmp_for_rename = tmp_path.clone();
    let final_for_rename = final_path.clone();
    tokio::task::spawn_blocking(move || {
        if let Ok(meta) = fs::symlink_metadata(&final_for_rename) {
            if meta.file_type().is_symlink() {
                return Err(CubbyFfiError::Validation {
                    message: "Refusing to overwrite symlink in Office PDF cache".to_string(),
                });
            }
        }
        fs::rename(&tmp_for_rename, &final_for_rename).map_err(|e| CubbyFfiError::Io {
            message: format!("Failed to install verified Office PDF: {e}"),
        })
    })
    .await
    .map_err(|e| CubbyFfiError::Internal {
        message: format!("Install Office PDF rename task panicked: {e}"),
    })??;

    guard.disarm();
    Ok(true)
}
