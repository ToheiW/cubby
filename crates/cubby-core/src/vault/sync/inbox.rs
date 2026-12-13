//! Bidirectional **Inbox** manifest reconciliation (`sync_inbox_manifest`) over the same HLC
//! stream (`ADR-0015`).
//!
//! Because `vault/inbox/` is a pure filesystem drop-folder (`ADR-0008`), `sync_inbox_manifest`
//! tracks the relative path, SHA-256 digest, size, mtime, tombstone flag, and HLC of every
//! non-ignored file inside `vault/inbox/`. Remote deletions route through [`TrashAdapter`] so
//! MacBook Inbox deletions land in macOS Trash and iOS/non-desktop deletions land in `.trash/`.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::time::UNIX_EPOCH;

use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};

use crate::vault::sync::blobs::verify_ancestors_no_symlinks;
use crate::vault::sync::compute_file_sha256;
use crate::vault::sync::hlc::{current_wall_ms, HlcClock, HlcTimestamp};
use crate::vault::{Vault, VaultError, VAULT_INBOX_DIRNAME};

/// Soft warning threshold (250 MB) for oversized untriaged **Inbox** files (`ADR-0015`).
/// Files larger than this still sync cleanly but surface a non-blocking warning.
pub const OVERSIZED_INBOX_WARNING_BYTES: u64 = 250 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncInboxManifestEntry {
    /// Path relative to `vault/inbox/` using forward slashes (matching `InboxItem.relative_path`).
    pub relative_path: String,
    pub sha256: Option<String>,
    pub size_bytes: i64,
    pub mtime_ms: i64,
    pub deleted: bool,
    pub hlc: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OversizedInboxWarning {
    pub relative_path: String,
    pub size_bytes: u64,
    pub threshold_bytes: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NeededInboxBlob {
    /// Path relative to `vault/inbox/` (matching `sync_inbox_manifest.relative_path`).
    pub inbox_relative_path: String,
    /// Path relative to `<vault_root>/` (`inbox/<inbox_relative_path>`), ready for blob installation.
    pub vault_relative_path: String,
    pub sha256: String,
    pub size_bytes: i64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InboxManifestRefreshResult {
    pub added: usize,
    pub updated: usize,
    pub deleted: usize,
    pub unchanged: usize,
    pub oversized_warnings: Vec<OversizedInboxWarning>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InboxReconcileResult {
    pub applied_active: usize,
    pub applied_deletes: usize,
    pub skipped_stale: usize,
    pub trashed_files: usize,
    pub needed_blobs: Vec<NeededInboxBlob>,
    pub oversized_warnings: Vec<OversizedInboxWarning>,
}

/// Validates a path relative to `vault/inbox/` (no traversal, absolute paths, backslashes, NULs,
/// empty segments `//`, `.` or `..`).
pub(crate) fn validate_inbox_manifest_relative_path(relative_path: &str) -> Result<PathBuf, VaultError> {
    if relative_path.is_empty()
        || relative_path.trim().is_empty()
        || relative_path.contains('\\')
        || relative_path.contains('\0')
        || relative_path
            .split('/')
            .any(|seg| seg.is_empty() || seg == "." || seg == "..")
    {
        return Err(VaultError::Validation(format!(
            "Invalid sync Inbox relative path: {relative_path}"
        )));
    }

    let mut clean = PathBuf::new();
    let mut parts = 0usize;
    for comp in Path::new(relative_path).components() {
        match comp {
            Component::Normal(part) => {
                clean.push(part);
                parts += 1;
            }
            _ => {
                return Err(VaultError::Validation(format!(
                    "Sync Inbox path escapes vault/inbox/: {relative_path}"
                )));
            }
        }
    }
    if parts == 0 {
        return Err(VaultError::Validation(format!(
            "Invalid sync Inbox relative path: {relative_path}"
        )));
    }
    Ok(clean)
}

fn file_mtime_ms(meta: &fs::Metadata) -> i64 {
    meta.modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_millis().min(i64::MAX as u128) as i64)
        .unwrap_or(0)
}

fn prune_empty_inbox_parents(inbox_root: &Path, start_dir: Option<&Path>) {
    let Ok(canonical_inbox) = fs::canonicalize(inbox_root) else {
        return;
    };
    let mut current = start_dir.map(Path::to_path_buf);
    while let Some(dir) = current {
        let Ok(canonical_dir) = fs::canonicalize(&dir) else {
            break;
        };
        if canonical_dir == canonical_inbox || !canonical_dir.starts_with(&canonical_inbox) {
            break;
        }
        let is_empty = fs::read_dir(&canonical_dir)
            .ok()
            .and_then(|mut it| it.next())
            .is_none();
        if !is_empty {
            break;
        }
        if fs::remove_dir(&canonical_dir).is_err() {
            break;
        }
        current = dir.parent().map(Path::to_path_buf);
    }
}

impl Vault {
    /// Scans `vault/inbox/` (honoring all `ADR-0008` ignore rules), compares against
    /// `sync_inbox_manifest`, hashes added or modified files, marks missing files as tombstones
    /// (`deleted = 1`), advances HLC monotonically for every detected change, and returns soft
    /// warnings for any active Inbox file exceeding [`OVERSIZED_INBOX_WARNING_BYTES`] (250 MB).
    pub fn refresh_local_inbox_manifest(&mut self) -> Result<InboxManifestRefreshResult, VaultError> {
        self.refresh_local_inbox_manifest_with_threshold(OVERSIZED_INBOX_WARNING_BYTES)
    }

    /// Same as [`Vault::refresh_local_inbox_manifest`] with a configurable oversized warning
    /// threshold (primarily useful for tests).
    pub fn refresh_local_inbox_manifest_with_threshold(
        &mut self,
        warning_threshold_bytes: u64,
    ) -> Result<InboxManifestRefreshResult, VaultError> {
        let scanned_items = self.scan_inbox()?;
        let existing_entries = self.list_inbox_manifest_entries()?;
        let existing_by_path: HashMap<String, SyncInboxManifestEntry> = existing_entries
            .into_iter()
            .map(|e| (e.relative_path.clone(), e))
            .collect();

        let inbox_dir = self.inbox_dir();
        let mut seen_paths: HashSet<String> = HashSet::with_capacity(scanned_items.len());
        let mut upserts: Vec<(String, String, i64, i64, bool)> = Vec::new();
        let mut result = InboxManifestRefreshResult::default();

        for item in scanned_items {
            let rel_path = item.relative_path;
            seen_paths.insert(rel_path.clone());

            let full_path = inbox_dir.join(&rel_path);
            let meta = match fs::symlink_metadata(&full_path) {
                Ok(m) if m.is_file() && !m.file_type().is_symlink() => m,
                _ => continue,
            };

            let size_bytes = meta.len() as i64;
            let mtime_ms = file_mtime_ms(&meta);

            if meta.len() > warning_threshold_bytes {
                result.oversized_warnings.push(OversizedInboxWarning {
                    relative_path: rel_path.clone(),
                    size_bytes: meta.len(),
                    threshold_bytes: warning_threshold_bytes,
                });
            }

            if let Some(prev) = existing_by_path.get(&rel_path) {
                if !prev.deleted && prev.mtime_ms < 0 {
                    // Pending un-hydrated remote Inbox file (blob download not yet complete):
                    // hydrate `mtime_ms` only if disk already matches `prev.sha256`; never revert
                    // a pending remote update back to a stale on-disk version.
                    let digest = compute_file_sha256(&full_path)?;
                    if prev.sha256.as_deref() == Some(digest.as_str()) {
                        upserts.push((rel_path, digest, size_bytes, mtime_ms.max(0), false));
                    }
                    result.unchanged += 1;
                    continue;
                }
                if !prev.deleted
                    && prev.sha256.is_some()
                    && prev.size_bytes == size_bytes
                    && prev.mtime_ms == mtime_ms
                {
                    result.unchanged += 1;
                    continue;
                }
                let digest = compute_file_sha256(&full_path)?;
                if !prev.deleted && prev.sha256.as_deref() == Some(digest.as_str()) {
                    // File content unchanged (e.g. mtime touched only) — refresh mtime without bumping HLC.
                    upserts.push((rel_path, digest, size_bytes, mtime_ms.max(0), false));
                    result.unchanged += 1;
                } else {
                    upserts.push((rel_path, digest, size_bytes, mtime_ms.max(0), true));
                    if prev.deleted {
                        result.added += 1;
                    } else {
                        result.updated += 1;
                    }
                }
            } else {
                let digest = compute_file_sha256(&full_path)?;
                upserts.push((rel_path, digest, size_bytes, mtime_ms.max(0), true));
                result.added += 1;
            }
        }

        let mut deleted_paths: Vec<String> = Vec::new();
        for (rel_path, prev) in &existing_by_path {
            // Never tombstone un-hydrated (`mtime_ms < 0`) entries whose blob has not downloaded yet.
            if !prev.deleted && prev.mtime_ms >= 0 && !seen_paths.contains(rel_path) {
                deleted_paths.push(rel_path.clone());
                result.deleted += 1;
            }
        }
        deleted_paths.sort();

        if upserts.is_empty() && deleted_paths.is_empty() {
            return Ok(result);
        }

        let tx = self
            .conn
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let (device_id, last_hlc_raw): (String, String) = tx.query_row(
            "SELECT device_id, last_hlc FROM sync_meta WHERE id = 1",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        let last_hlc = HlcTimestamp::parse(&last_hlc_raw)
            .map_err(|err| VaultError::Validation(err.to_string()))?;
        let mut hlc_clock = HlcClock::new(device_id, last_hlc)
            .map_err(|err| VaultError::Validation(err.to_string()))?;
        let mut hlc_advanced = false;

        for (rel_path, digest, size_bytes, mtime_ms, bump_hlc) in upserts {
            if bump_hlc {
                let hlc = hlc_clock.tick().to_string();
                hlc_advanced = true;
                tx.execute(
                    "INSERT INTO sync_inbox_manifest (relative_path, sha256, size_bytes, mtime_ms, deleted, hlc)
                     VALUES (?1, ?2, ?3, ?4, 0, ?5)
                     ON CONFLICT(relative_path) DO UPDATE SET
                         sha256 = excluded.sha256,
                         size_bytes = excluded.size_bytes,
                         mtime_ms = excluded.mtime_ms,
                         deleted = 0,
                         hlc = excluded.hlc",
                    params![rel_path, digest, size_bytes, mtime_ms, hlc],
                )?;
            } else {
                tx.execute(
                    "UPDATE sync_inbox_manifest SET size_bytes = ?1, mtime_ms = ?2 WHERE relative_path = ?3",
                    params![size_bytes, mtime_ms, rel_path],
                )?;
            }
        }

        for rel_path in deleted_paths {
            let hlc = hlc_clock.tick().to_string();
            hlc_advanced = true;
            tx.execute(
                "UPDATE sync_inbox_manifest
                 SET sha256 = NULL, size_bytes = 0, deleted = 1, hlc = ?1
                 WHERE relative_path = ?2",
                params![hlc, rel_path],
            )?;
        }

        if hlc_advanced {
            tx.execute(
                "UPDATE sync_meta SET last_hlc = ?1 WHERE id = 1",
                params![hlc_clock.last().to_string()],
            )?;
        }
        tx.commit()?;

        Ok(result)
    }

    /// Lists all rows in `sync_inbox_manifest` (active and tombstoned) ordered by `hlc ASC, relative_path ASC`.
    pub fn list_inbox_manifest_entries(&self) -> Result<Vec<SyncInboxManifestEntry>, VaultError> {
        let mut stmt = self.conn.prepare(
            "SELECT relative_path, sha256, size_bytes, mtime_ms, deleted, hlc
             FROM sync_inbox_manifest
             ORDER BY hlc ASC, relative_path ASC",
        )?;
        let mapped = stmt.query_map([], |row| {
            let deleted: i64 = row.get(4)?;
            Ok(SyncInboxManifestEntry {
                relative_path: row.get(0)?,
                sha256: row.get(1)?,
                size_bytes: row.get(2)?,
                mtime_ms: row.get(3)?,
                deleted: deleted != 0,
                hlc: row.get(5)?,
            })
        })?;
        Ok(mapped.collect::<Result<Vec<_>, _>>()?)
    }

    /// Lists `sync_inbox_manifest` entries with `hlc > since_hlc` ordered by `hlc ASC`.
    pub fn list_inbox_manifest_since_hlc(
        &self,
        since_hlc: &str,
    ) -> Result<Vec<SyncInboxManifestEntry>, VaultError> {
        let mut stmt = self.conn.prepare(
            "SELECT relative_path, sha256, size_bytes, mtime_ms, deleted, hlc
             FROM sync_inbox_manifest
             WHERE hlc > ?1
             ORDER BY hlc ASC, relative_path ASC",
        )?;
        let mapped = stmt.query_map(params![since_hlc], |row| {
            let deleted: i64 = row.get(4)?;
            Ok(SyncInboxManifestEntry {
                relative_path: row.get(0)?,
                sha256: row.get(1)?,
                size_bytes: row.get(2)?,
                mtime_ms: row.get(3)?,
                deleted: deleted != 0,
                hlc: row.get(5)?,
            })
        })?;
        Ok(mapped.collect::<Result<Vec<_>, _>>()?)
    }

    /// Reconciles remote peer `sync_inbox_manifest` entries using HLC LWW:
    /// - Validates every path strictly inside `vault/inbox/` (rejecting traversal/symlinks).
    /// - Absorbs remote HLCs into `sync_meta.last_hlc`.
    /// - For winning remote tombstones (`deleted = true`), updates `sync_inbox_manifest` and
    ///   routes any existing local Inbox file through [`TrashAdapter`] after commit, then prunes
    ///   empty subfolders under `vault/inbox/`.
    /// - For winning remote active files (`deleted = false`), records the manifest entry and
    ///   returns [`NeededInboxBlob`] when the local file is missing or its SHA-256 differs.
    /// - Emits soft [`OversizedInboxWarning`] for active remote entries exceeding 250 MB.
    pub fn reconcile_remote_inbox_manifest(
        &mut self,
        remote_entries: &[SyncInboxManifestEntry],
    ) -> Result<InboxReconcileResult, VaultError> {
        self.reconcile_remote_inbox_manifest_with_threshold(
            remote_entries,
            OVERSIZED_INBOX_WARNING_BYTES,
        )
    }

    /// Same as [`Vault::reconcile_remote_inbox_manifest`] with a configurable oversized warning
    /// threshold.
    pub fn reconcile_remote_inbox_manifest_with_threshold(
        &mut self,
        remote_entries: &[SyncInboxManifestEntry],
        warning_threshold_bytes: u64,
    ) -> Result<InboxReconcileResult, VaultError> {
        let mut result = InboxReconcileResult::default();
        if remote_entries.is_empty() {
            return Ok(result);
        }

        // Validate all remote entries upfront before opening a write transaction.
        let mut parsed: Vec<(&SyncInboxManifestEntry, PathBuf, HlcTimestamp)> =
            Vec::with_capacity(remote_entries.len());
        for entry in remote_entries {
            let clean_rel = validate_inbox_manifest_relative_path(&entry.relative_path)?;
            let ts = HlcTimestamp::parse(&entry.hlc)
                .map_err(|err| VaultError::Validation(err.to_string()))?;
            if !entry.deleted {
                let Some(ref sha) = entry.sha256 else {
                    return Err(VaultError::Validation(format!(
                        "Active sync_inbox_manifest entry '{}' is missing sha256",
                        entry.relative_path
                    )));
                };
                if sha.len() != 64 || !sha.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) {
                    return Err(VaultError::Validation(format!(
                        "Invalid sha256 digest for sync Inbox entry '{}'",
                        entry.relative_path
                    )));
                }
            }
            parsed.push((entry, clean_rel, ts));
        }

        let inbox_dir = self.inbox_dir();
        let mut files_to_trash: Vec<(PathBuf, Option<PathBuf>)> = Vec::new();

        {
            let tx = self
                .conn
                .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;

            let (device_id, last_hlc_raw): (String, String) = tx.query_row(
                "SELECT device_id, last_hlc FROM sync_meta WHERE id = 1",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )?;
            let last_hlc = HlcTimestamp::parse(&last_hlc_raw)
                .map_err(|err| VaultError::Validation(err.to_string()))?;
            let mut hlc_clock = HlcClock::new(device_id, last_hlc)
                .map_err(|err| VaultError::Validation(err.to_string()))?;

            let physical_ms = current_wall_ms();
            for (_, _, ts) in &parsed {
                hlc_clock.absorb_at(ts, physical_ms);
            }

            for (entry, clean_rel, _) in &parsed {
                let local_row: Option<(Option<String>, bool, String)> = tx
                    .query_row(
                        "SELECT sha256, deleted, hlc FROM sync_inbox_manifest WHERE relative_path = ?1",
                        params![entry.relative_path],
                        |row| {
                            let del: i64 = row.get(1)?;
                            Ok((row.get(0)?, del != 0, row.get(2)?))
                        },
                    )
                    .optional()?;

                if let Some((_, _, ref local_hlc)) = local_row {
                    if entry.hlc <= *local_hlc {
                        result.skipped_stale += 1;
                        continue;
                    }
                }

                let local_file = inbox_dir.join(clean_rel);
                let ancestors_safe = verify_ancestors_no_symlinks(&inbox_dir, clean_rel).is_ok();

                if entry.deleted {
                    tx.execute(
                        "INSERT INTO sync_inbox_manifest (relative_path, sha256, size_bytes, mtime_ms, deleted, hlc)
                         VALUES (?1, ?2, ?3, ?4, 1, ?5)
                         ON CONFLICT(relative_path) DO UPDATE SET
                             sha256 = excluded.sha256,
                             size_bytes = excluded.size_bytes,
                             mtime_ms = excluded.mtime_ms,
                             deleted = 1,
                             hlc = excluded.hlc",
                        params![
                            entry.relative_path,
                            entry.sha256,
                            entry.size_bytes,
                            entry.mtime_ms.max(0),
                            entry.hlc
                        ],
                    )?;
                    result.applied_deletes += 1;
                    if ancestors_safe {
                        if let Ok(meta) = fs::symlink_metadata(&local_file) {
                            if meta.is_file() && !meta.file_type().is_symlink() {
                                if let (Ok(canon_inbox), Ok(canon_file)) =
                                    (fs::canonicalize(&inbox_dir), fs::canonicalize(&local_file))
                                {
                                    if canon_file.starts_with(&canon_inbox)
                                        && canon_file != canon_inbox
                                    {
                                        let parent = canon_file.parent().map(Path::to_path_buf);
                                        files_to_trash.push((canon_file, parent));
                                    }
                                }
                            }
                        }
                    }
                } else {
                    result.applied_active += 1;
                    let expected_sha = entry.sha256.as_deref().expect("validated sha256");
                    let size_u64 = entry.size_bytes.max(0) as u64;
                    if size_u64 > warning_threshold_bytes {
                        result.oversized_warnings.push(OversizedInboxWarning {
                            relative_path: entry.relative_path.clone(),
                            size_bytes: size_u64,
                            threshold_bytes: warning_threshold_bytes,
                        });
                    }

                    let matched_local_mtime: Option<i64> = if ancestors_safe {
                        match fs::symlink_metadata(&local_file) {
                            Ok(meta) if meta.is_file() && !meta.file_type().is_symlink() => {
                                if compute_file_sha256(&local_file)
                                    .ok()
                                    .is_some_and(|actual| actual == expected_sha)
                                {
                                    Some(file_mtime_ms(&meta).max(0))
                                } else {
                                    None
                                }
                            }
                            _ => None,
                        }
                    } else {
                        None
                    };

                    // Mark un-hydrated active rows with `mtime_ms = -1` until `install_verified_blob`
                    // writes the verified bytes onto disk, preventing interrupted-sync false deletes/reverts.
                    let stored_mtime_ms = matched_local_mtime.unwrap_or(-1);
                    tx.execute(
                        "INSERT INTO sync_inbox_manifest (relative_path, sha256, size_bytes, mtime_ms, deleted, hlc)
                         VALUES (?1, ?2, ?3, ?4, 0, ?5)
                         ON CONFLICT(relative_path) DO UPDATE SET
                             sha256 = excluded.sha256,
                             size_bytes = excluded.size_bytes,
                             mtime_ms = excluded.mtime_ms,
                             deleted = 0,
                             hlc = excluded.hlc",
                        params![
                            entry.relative_path,
                            entry.sha256,
                            entry.size_bytes,
                            stored_mtime_ms,
                            entry.hlc
                        ],
                    )?;

                    if matched_local_mtime.is_none() {
                        result.needed_blobs.push(NeededInboxBlob {
                            inbox_relative_path: entry.relative_path.clone(),
                            vault_relative_path: format!(
                                "{VAULT_INBOX_DIRNAME}/{}",
                                entry.relative_path
                            ),
                            sha256: expected_sha.to_string(),
                            size_bytes: entry.size_bytes,
                        });
                    }
                }
            }

            tx.execute(
                "UPDATE sync_meta SET last_hlc = ?1 WHERE id = 1",
                params![hlc_clock.last().to_string()],
            )?;
            tx.commit()?;
        }

        // Route remotely deleted Inbox files through TrashAdapter AFTER commit.
        if !files_to_trash.is_empty() {
            let paths: Vec<PathBuf> = files_to_trash.iter().map(|(p, _)| p.clone()).collect();
            self.trash.trash_paths(&paths)?;
            result.trashed_files = paths.len();
            for (_, parent_dir) in files_to_trash {
                prune_empty_inbox_parents(&inbox_dir, parent_dir.as_deref());
            }
        }

        Ok(result)
    }
}
