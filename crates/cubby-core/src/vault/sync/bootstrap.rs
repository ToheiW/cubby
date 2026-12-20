//! Fast first-time **bootstrap** snapshot generation (`VACUUM INTO`) and paired-device Vault
//! installation (`ADR-0015`).
//!
//! Avoids replaying historical outbox ops when onboarding a new iPhone or iPad: the source
//! MacBook produces a consistent point-in-time SQLite snapshot paired with a complete SHA-256
//! blob manifest (**Assets** and **Inbox**), and the target device installs the snapshot while
//! preserving the shared `vault_id`, generating a brand-new unique `sync_meta.device_id`, clearing
//! inherited `sync_outbox` / `sync_peers`, and seeding the source peer cursor at `source_outbox_seq`.

use std::fs;
use std::path::Path;
use std::sync::Arc;

use chrono::Utc;
use rusqlite::{params, Connection, OpenFlags};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::vault::sync::blobs::{query_recorded_blob_manifest, BlobManifestEntry};
use crate::vault::sync::hlc::{current_wall_ms, HlcClock, HlcTimestamp};
use crate::vault::sync::inbox::{OversizedInboxWarning, OVERSIZED_INBOX_WARNING_BYTES};
use crate::vault::sync::SYNC_DOMAIN_TABLES;
use crate::vault::trash::TrashAdapter;
use crate::vault::{
    Vault, VaultError, VAULT_ASSETS_DIRNAME, VAULT_CLASSROOM_PHOTOS_DIRNAME, VAULT_DB_FILENAME,
    VAULT_INBOX_DIRNAME,
};

/// Deterministic UUIDv5 IDs of the 6 starter **Learning Domains** seeded by migration 0010.
/// Present in every freshly created Vault and therefore ignored when checking [`Vault::is_virgin_empty`].
const STARTER_LEARNING_DOMAIN_IDS_SQL: &str = "(
    '5f537db0-0c29-5563-8456-6cda29b3ed8a',
    '5805aa54-5897-5ae9-8eb3-113501d1e441',
    '3753e9ee-a2a0-5690-bfdc-e5e00c0d731a',
    'a9862a85-2085-585c-9df7-d4165a7f718d',
    '42125dc2-8947-5a05-ad23-a18a4bfec547',
    '763eda1b-1f76-59d8-a136-92abe6c7d7e8'
)";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BootstrapSnapshotMetadata {
    pub vault_id: String,
    pub source_device_id: String,
    pub outbox_seq: i64,
    pub last_hlc: String,
    pub blobs: Vec<BlobManifestEntry>,
    pub oversized_inbox_warnings: Vec<OversizedInboxWarning>,
}

impl Vault {
    /// Returns `true` ONLY when this Vault is truly virgin empty and safe to overwrite during
    /// first-time peer bootstrap (`ADR-0015`):
    /// - Zero paired peers in `sync_peers`
    /// - Zero recorded outbox ops (`latest_outbox_seq == 0`)
    /// - Zero `sync_inbox_manifest` rows and zero files in `<vault>/inbox/`
    /// - Zero user rows across EVERY table in [`SYNC_DOMAIN_TABLES`] (ignoring only the 6
    ///   migration-seeded starter `learning_domains`)
    ///
    /// Any non-empty foreign Vault returns `false` so peer handshake sends its real `vault_id`
    /// and enforces `409 VaultMismatch` rather than overwriting local teacher data.
    pub fn is_virgin_empty(&self) -> Result<bool, VaultError> {
        let has_peers: bool = self.conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM sync_peers)",
            [],
            |row| row.get(0),
        )?;
        if has_peers || self.latest_outbox_seq()? != 0 {
            return Ok(false);
        }

        let has_inbox_manifest: bool = self.conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM sync_inbox_manifest)",
            [],
            |row| row.get(0),
        )?;
        if has_inbox_manifest || !self.scan_inbox()?.is_empty() {
            return Ok(false);
        }

        for &table in SYNC_DOMAIN_TABLES {
            let has_user_rows: bool = if table == "learning_domains" {
                let sql = format!(
                    "SELECT EXISTS(SELECT 1 FROM learning_domains WHERE id NOT IN {STARTER_LEARNING_DOMAIN_IDS_SQL})"
                );
                self.conn.query_row(&sql, [], |row| row.get(0))?
            } else {
                let sql = format!("SELECT EXISTS(SELECT 1 FROM \"{table}\")");
                self.conn.query_row(&sql, [], |row| row.get(0))?
            };
            if has_user_rows {
                return Ok(false);
            }
        }

        Ok(true)
    }

    /// Generates a consistent point-in-time SQLite snapshot at `dest_db_path` using SQLite
    /// `VACUUM INTO ?1` and returns the matching [`BootstrapSnapshotMetadata`] (including the
    /// exact `outbox_seq`, `vault_id`, `source_device_id`, complete SHA-256 blob manifest for
    /// **Assets** and **Inbox**, and any > 250 MB oversized Inbox warnings).
    pub fn create_bootstrap_snapshot(
        &mut self,
        dest_db_path: &Path,
    ) -> Result<BootstrapSnapshotMetadata, VaultError> {
        self.create_bootstrap_snapshot_with_threshold(dest_db_path, OVERSIZED_INBOX_WARNING_BYTES)
    }

    /// Same as [`Vault::create_bootstrap_snapshot`] with a configurable oversized Inbox warning
    /// threshold (primarily useful for tests).
    pub fn create_bootstrap_snapshot_with_threshold(
        &mut self,
        dest_db_path: &Path,
        warning_threshold_bytes: u64,
    ) -> Result<BootstrapSnapshotMetadata, VaultError> {
        // Ensure all Asset SHA-256 digests and Inbox manifest rows are fresh before snapshotting.
        self.backfill_missing_asset_sha256()?;
        let inbox_refresh =
            self.refresh_local_inbox_manifest_with_threshold(warning_threshold_bytes)?;

        if let Some(parent) = dest_db_path.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent)?;
            }
        }
        if dest_db_path.exists() {
            fs::remove_file(dest_db_path)?;
        }

        let dest_str = dest_db_path.to_str().ok_or_else(|| {
            VaultError::Validation(format!(
                "Bootstrap snapshot path must be valid UTF-8: {}",
                dest_db_path.display()
            ))
        })?;

        self.conn.execute("VACUUM INTO ?1", params![dest_str])?;

        // Read metadata directly from the freshly vacuumed snapshot so `outbox_seq`, `last_hlc`,
        // and `blobs` match the exact point-in-time snapshot bytes atomically.
        let snap_conn = Connection::open_with_flags(
            dest_db_path,
            OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )?;
        let (source_device_id, vault_id, last_hlc): (String, String, String) =
            snap_conn.query_row(
                "SELECT device_id, vault_id, last_hlc FROM sync_meta WHERE id = 1",
                [],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )?;
        let outbox_seq: i64 = snap_conn.query_row(
            "SELECT COALESCE(MAX(seq), 0) FROM sync_outbox",
            [],
            |row| row.get(0),
        )?;

        let blobs = query_recorded_blob_manifest(&snap_conn, &self.root)?;

        Ok(BootstrapSnapshotMetadata {
            vault_id,
            source_device_id,
            outbox_seq,
            last_hlc,
            blobs,
            oversized_inbox_warnings: inbox_refresh.oversized_warnings,
        })
    }
}

/// Installs a `VACUUM INTO` bootstrap SQLite snapshot into `target_vault_root`, creating a ready
/// paired-device [`Vault`] without replaying historical ops:
///
/// - Preserves the shared `sync_meta.vault_id`.
/// - Generates a fresh, unique local `sync_meta.device_id` guaranteed `!= source_peer_device_id`
///   and `!= snapshot.device_id` so paired devices never collide on `device_id` in HLC timestamps.
/// - Advances `sync_meta.last_hlc` strictly past the snapshot's HLC under the new `device_id`.
/// - Clears inherited `sync_outbox` and `sync_peers` rows so historical ops are not echoed back.
/// - Seeds `sync_peers` for `source_peer_device_id` with `last_pulled_seq = source_outbox_seq`
///   and `last_pushed_seq = 0`.
/// - Verifies `PRAGMA foreign_key_check` passes with zero violations.
pub fn install_bootstrap_snapshot(
    target_vault_root: &Path,
    snapshot_db_path: &Path,
    source_peer_device_id: &str,
    source_peer_name: &str,
    source_outbox_seq: i64,
) -> Result<Vault, VaultError> {
    let trash = crate::vault::default_trash_adapter(target_vault_root);
    install_bootstrap_snapshot_with_trash(
        target_vault_root,
        snapshot_db_path,
        source_peer_device_id,
        source_peer_name,
        source_outbox_seq,
        trash,
    )
}

/// Same as [`install_bootstrap_snapshot`] with an injected [`TrashAdapter`].
pub fn install_bootstrap_snapshot_with_trash(
    target_vault_root: &Path,
    snapshot_db_path: &Path,
    source_peer_device_id: &str,
    source_peer_name: &str,
    source_outbox_seq: i64,
    trash: Arc<dyn TrashAdapter>,
) -> Result<Vault, VaultError> {
    install_bootstrap_snapshot_for_device_with_trash(
        target_vault_root,
        snapshot_db_path,
        source_peer_device_id,
        source_peer_name,
        source_outbox_seq,
        None,
        trash,
    )
}

/// Same as [`install_bootstrap_snapshot_with_trash`], optionally assigning an explicit local
/// `sync_meta.device_id` (matching the paired device ID bound to the peer Bearer token) instead
/// of generating a random UUIDv4.
pub fn install_bootstrap_snapshot_for_device_with_trash(
    target_vault_root: &Path,
    snapshot_db_path: &Path,
    source_peer_device_id: &str,
    source_peer_name: &str,
    source_outbox_seq: i64,
    local_device_id: Option<&str>,
    trash: Arc<dyn TrashAdapter>,
) -> Result<Vault, VaultError> {
    if !snapshot_db_path.is_file() {
        return Err(VaultError::InvalidSourceFile(
            snapshot_db_path.to_path_buf(),
        ));
    }
    if source_peer_device_id.trim().is_empty() {
        return Err(VaultError::Validation(
            "source_peer_device_id must not be empty".to_string(),
        ));
    }

    let validated_local_device_id = match local_device_id {
        Some(raw) => {
            let trimmed = raw.trim();
            if trimmed.is_empty()
                || trimmed.len() > 128
                || trimmed
                    .chars()
                    .any(|c| c.is_whitespace() || c.is_control())
            {
                return Err(VaultError::Validation(format!(
                    "Invalid local device_id for bootstrap: '{raw}'"
                )));
            }
            if trimmed == source_peer_device_id.trim() {
                return Err(VaultError::Validation(
                    "Local device_id must differ from source_peer_device_id".to_string(),
                ));
            }
            Some(trimmed.to_string())
        }
        None => None,
    };

    fs::create_dir_all(target_vault_root)?;
    fs::create_dir_all(target_vault_root.join(VAULT_ASSETS_DIRNAME))?;
    fs::create_dir_all(target_vault_root.join(VAULT_INBOX_DIRNAME))?;
    fs::create_dir_all(target_vault_root.join(VAULT_CLASSROOM_PHOTOS_DIRNAME))?;

    let dest_db = target_vault_root.join(VAULT_DB_FILENAME);
    let tmp_db = target_vault_root.join(format!(".cubby-bootstrap-{}.db.tmp", Uuid::new_v4()));

    // Clean any stale WAL/SHM sidecar files before replacing vault.db.
    for suffix in ["-wal", "-shm"] {
        let sidecar = target_vault_root.join(format!("{VAULT_DB_FILENAME}{suffix}"));
        if sidecar.exists() {
            let _ = fs::remove_file(&sidecar);
        }
    }

    if let Err(err) = fs::copy(snapshot_db_path, &tmp_db) {
        let _ = fs::remove_file(&tmp_db);
        return Err(VaultError::Io(err));
    }
    if let Err(err) = fs::rename(&tmp_db, &dest_db) {
        let _ = fs::remove_file(&tmp_db);
        return Err(VaultError::Io(err));
    }

    let mut vault = Vault::open(target_vault_root)?.with_trash_adapter(trash);
    let peer_name = if source_peer_name.trim().is_empty() {
        source_peer_device_id
    } else {
        source_peer_name.trim()
    };

    vault.with_sync_triggers_suppressed(|tx| {
        let (snapshot_device_id, _vault_id, snapshot_hlc_raw): (String, String, String) = tx
            .query_row(
                "SELECT device_id, vault_id, last_hlc FROM sync_meta WHERE id = 1",
                [],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )?;

        let new_device_id = match validated_local_device_id {
            Some(explicit) => {
                if explicit == snapshot_device_id {
                    return Err(VaultError::Validation(
                        "Local device_id must differ from snapshot source device_id".to_string(),
                    ));
                }
                explicit
            }
            None => {
                let mut generated = Uuid::new_v4().to_string();
                while generated == source_peer_device_id || generated == snapshot_device_id {
                    generated = Uuid::new_v4().to_string();
                }
                generated
            }
        };

        let snapshot_hlc = HlcTimestamp::parse(&snapshot_hlc_raw)
            .map_err(|err| VaultError::Validation(err.to_string()))?;
        let mut clock = HlcClock::new(new_device_id.clone(), snapshot_hlc.clone())
            .map_err(|err| VaultError::Validation(err.to_string()))?;
        let physical_ms = current_wall_ms();
        let next_hlc = clock.absorb_at(&snapshot_hlc, physical_ms);

        // Preserve `vault_id`, assign fresh unique local `device_id`, and seed absorbed `last_hlc`.
        tx.execute(
            "UPDATE sync_meta SET device_id = ?1, last_hlc = ?2 WHERE id = 1",
            params![new_device_id, next_hlc.to_string()],
        )?;

        // Clear inherited outbox and peer rows from the source device.
        tx.execute("DELETE FROM sync_outbox", [])?;
        tx.execute("DELETE FROM sync_peers", [])?;

        // Mark inherited active Inbox manifest rows as un-hydrated (`mtime_ms = -1`) until the
        // matching blobs are installed via `install_verified_blob`, so an interrupted bootstrap
        // never falsely tombstones or reverts un-downloaded Inbox files.
        tx.execute(
            "UPDATE sync_inbox_manifest SET mtime_ms = -1 WHERE deleted = 0",
            [],
        )?;

        let now = Utc::now().to_rfc3339();
        tx.execute(
            "INSERT INTO sync_peers (
                peer_device_id, peer_name, last_pulled_seq, last_pushed_seq, last_synced_at, paired_at
             ) VALUES (?1, ?2, ?3, 0, ?4, ?4)",
            params![source_peer_device_id, peer_name, source_outbox_seq, now],
        )?;

        // Verify zero foreign-key violations on the installed snapshot.
        let mut stmt = tx.prepare("PRAGMA foreign_key_check")?;
        let mut rows = stmt.query([])?;
        if let Some(row) = rows.next()? {
            let table: String = row.get(0)?;
            let rowid: Option<i64> = row.get(1)?;
            let parent: String = row.get(2)?;
            return Err(VaultError::Validation(format!(
                "Foreign key violation in bootstrap snapshot table '{table}' (rowid {rowid:?}, parent '{parent}')."
            )));
        }

        Ok(())
    })?;

    Ok(vault)
}
