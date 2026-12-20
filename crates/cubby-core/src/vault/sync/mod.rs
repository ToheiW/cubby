pub mod apply;
pub mod blobs;
pub mod bootstrap;
pub mod conflicts;
pub mod hlc;
pub mod inbox;
pub mod protocol;
pub mod schema;
#[cfg(test)]
mod reconciler_tests;
#[cfg(test)]
mod tests;

use std::fs::File;
use std::io::{self, Read};
use std::path::Path;

use chrono::Utc;
use rusqlite::{params, OptionalExtension, Transaction};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::vault::{Vault, VaultError};

pub use apply::{ApplySyncOpsResult, RemoteApplyContext};
pub use blobs::{
    extract_referenced_blob_shas, validate_classroom_photo_relative_path, validate_sha256_hex,
    validate_vault_blob_relative_path, verify_ancestors_no_symlinks, BlobKind, BlobManifestEntry,
    BlobRetentionPolicy, ClassroomMediaKind, ReferencedBlobShas, BLOB_BEARING_SHA_COLUMNS,
    CLASSROOM_MEDIA_AVATARS_SUBDIR, CLASSROOM_MEDIA_COVERS_SUBDIR,
    CLASSROOM_MEDIA_ENROLMENTS_SUBDIR, CLASSROOM_MEDIA_PHOTOS_SUBDIR,
};
pub use bootstrap::{
    install_bootstrap_snapshot, install_bootstrap_snapshot_for_device_with_trash,
    install_bootstrap_snapshot_with_trash, BootstrapSnapshotMetadata,
};
pub use conflicts::{
    format_hlc_utc_date, merge_concurrent_markdown_notes, merge_prep_completed_steps_json,
    UniqueNameResolution,
};
pub use hlc::{current_wall_ms, HlcClock, HlcError, HlcTimestamp};
pub use inbox::{
    InboxManifestRefreshResult, InboxReconcileResult, NeededInboxBlob, OversizedInboxWarning,
    SyncInboxManifestEntry, OVERSIZED_INBOX_WARNING_BYTES,
};
pub use protocol::{
    decode_bootstrap_manifest_json, encode_bootstrap_frame_header, parse_bootstrap_frame_prefix,
    BlobUploadResponse, BootstrapManifest, HandshakeRequest, HandshakeResponse, LocalSyncStatus,
    PairRequest, PairResponse, PairedDeviceInfo, QrPairingPayload, SyncErrorResponse,
    SyncOpsPullResponse, SyncOpsPushRequest, SyncOpsPushResponse, BONJOUR_SERVICE_TYPE,
    BONJOUR_SERVICE_TYPE_LOCAL, BOOTSTRAP_STREAM_MAGIC, MAX_BOOTSTRAP_HEADER_BYTES,
    QR_PAIRING_SCHEMA_VERSION, SYNC_PROTOCOL_VERSION,
};

/// Authoritative list of all 54 domain tables captured by SQLite sync triggers (`ADR-0015`,
/// `ADR-0019`), ordered in parent-before-child foreign-key order for downstream sync reconciliation.
pub const SYNC_DOMAIN_TABLES: &[&str] = &[
    "themes",
    "tags",
    "print_profiles",
    "asset_groups",
    "lessons",
    "assets",
    "props",
    "lesson_themes",
    "lesson_tags",
    "lesson_assets",
    "asset_themes",
    "asset_tags",
    "asset_group_themes",
    "asset_group_tags",
    "lesson_asset_groups",
    "schedule_template_config",
    "schedule_template_rows",
    "schedule_template_slots",
    "timetable_weeks",
    "timetable_week_days",
    "timetable_week_rows",
    "timetable_week_slots",
    "timetable_slot_items",
    "timetable_unscheduled_items",
    "timetable_week_asset_prep",
    "calendar_events",
    "calendar_todos",
    // Classroom Hub (migration 0010)
    "classes",
    "students",
    "semesters",
    "learning_domains",
    "class_report_sections",
    "report_section_domains",
    "observations",
    "observation_students",
    "observation_domains",
    "unsorted_notes",
    "monthly_reports",
    "report_observations",
    "collation_groups",
    "collation_group_observations",
    "collation_observation_overrides",
    "photo_activities",
    "activity_rosters",
    "classroom_photos",
    "photo_tags",
    "face_references",
    "face_rejections",
    "face_dismissals",
    "photo_report_selections",
    "photo_report_done",
    "photo_report_notices",
    // Lesson Reflections & Class Pulse (migration 0012)
    "lesson_reflections",
    "class_pulses",
];

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncMeta {
    pub device_id: String,
    pub vault_id: String,
    pub last_hlc: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncOutboxEntry {
    pub seq: i64,
    pub table_name: String,
    pub pk_json: String,
    pub op: String,
    pub row_json: Option<String>,
    pub hlc: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncRowClockEntry {
    pub table_name: String,
    pub pk_json: String,
    pub hlc: String,
    pub deleted: bool,
}

/// Non-secret peer cursor record stored in `sync_peers` (`ADR-0015`).
/// Bearer tokens / hashes are NEVER stored here so bootstrap snapshots leak zero credentials.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncPeer {
    pub peer_device_id: String,
    pub peer_name: String,
    pub last_pulled_seq: i64,
    pub last_pushed_seq: i64,
    pub last_synced_at: Option<String>,
    pub paired_at: String,
}

/// Computes the lowercase 64-character SHA-256 hex digest of an in-memory byte slice.
pub fn compute_bytes_sha256(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    hex_lower(&hasher.finalize())
}

/// Streams a file in 64 KiB chunks to compute its lowercase 64-character SHA-256 hex digest
/// without loading the entire file into memory.
pub fn compute_file_sha256(path: &Path) -> io::Result<String> {
    let mut file = File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hex_lower(&hasher.finalize()))
}

fn hex_lower(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}

impl Vault {
    /// Reads the singleton `sync_meta` row (`device_id`, shared `vault_id`, `last_hlc`).
    pub fn sync_meta(&self) -> Result<SyncMeta, VaultError> {
        let meta = self.conn.query_row(
            "SELECT device_id, vault_id, last_hlc FROM sync_meta WHERE id = 1",
            [],
            |row| {
                Ok(SyncMeta {
                    device_id: row.get(0)?,
                    vault_id: row.get(1)?,
                    last_hlc: row.get(2)?,
                })
            },
        )?;
        Ok(meta)
    }

    /// Advances `sync_meta.last_hlc` strictly monotonically using the local wall clock and
    /// persists the new timestamp.
    pub fn tick_hlc(&mut self) -> Result<HlcTimestamp, VaultError> {
        self.tick_hlc_at(current_wall_ms())
    }

    /// Advances `sync_meta.last_hlc` strictly monotonically at an explicit physical wall-clock ms.
    pub fn tick_hlc_at(&mut self, physical_wall_ms: u64) -> Result<HlcTimestamp, VaultError> {
        let tx = self
            .conn
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let (device_id, last_raw): (String, String) = tx.query_row(
            "SELECT device_id, last_hlc FROM sync_meta WHERE id = 1",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        let last = HlcTimestamp::parse(&last_raw)
            .map_err(|err| VaultError::Validation(err.to_string()))?;
        let mut clock =
            HlcClock::new(device_id, last).map_err(|err| VaultError::Validation(err.to_string()))?;
        let next = clock.tick_at(physical_wall_ms);
        tx.execute(
            "UPDATE sync_meta SET last_hlc = ?1 WHERE id = 1",
            params![next.to_string()],
        )?;
        tx.commit()?;
        Ok(next)
    }

    /// Absorbs a remote peer's HLC timestamp into `sync_meta.last_hlc` so future local writes
    /// are guaranteed strictly greater than both the prior local HLC and `remote`.
    pub fn absorb_remote_hlc(&mut self, remote: &HlcTimestamp) -> Result<HlcTimestamp, VaultError> {
        self.absorb_remote_hlc_at(remote, current_wall_ms())
    }

    /// Absorbs a remote peer's HLC timestamp at an explicit physical wall-clock ms.
    pub fn absorb_remote_hlc_at(
        &mut self,
        remote: &HlcTimestamp,
        physical_wall_ms: u64,
    ) -> Result<HlcTimestamp, VaultError> {
        let tx = self
            .conn
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let (device_id, last_raw): (String, String) = tx.query_row(
            "SELECT device_id, last_hlc FROM sync_meta WHERE id = 1",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        let last = HlcTimestamp::parse(&last_raw)
            .map_err(|err| VaultError::Validation(err.to_string()))?;
        let mut clock =
            HlcClock::new(device_id, last).map_err(|err| VaultError::Validation(err.to_string()))?;
        let next = clock.absorb_at(remote, physical_wall_ms);
        tx.execute(
            "UPDATE sync_meta SET last_hlc = ?1 WHERE id = 1",
            params![next.to_string()],
        )?;
        tx.commit()?;
        Ok(next)
    }

    /// Executes `f` inside a `BEGIN IMMEDIATE` transaction with `sync_control.suppress_triggers = 1`
    /// so remote-apply or internal maintenance writes never echo back into `sync_outbox`.
    /// Restores `suppress_triggers = 0` before commit (and SQLite rollback restores it on error).
    pub fn with_sync_triggers_suppressed<T, F>(&mut self, f: F) -> Result<T, VaultError>
    where
        F: FnOnce(&Transaction<'_>) -> Result<T, VaultError>,
    {
        let tx = self
            .conn
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        tx.execute(
            "UPDATE sync_control SET suppress_triggers = 1 WHERE id = 1",
            [],
        )?;
        let output = f(&tx)?;
        tx.execute(
            "UPDATE sync_control SET suppress_triggers = 0 WHERE id = 1",
            [],
        )?;
        tx.commit()?;
        Ok(output)
    }

    /// Lazily backfills `assets.content_sha256` for any existing file-backed Assets whose
    /// `content_sha256` is still `NULL` and whose backing file exists on disk.
    ///
    /// Performs zero database writes when all present file-backed Assets already have digests,
    /// and suppresses sync triggers during the backfill write so pre-existing v8 Vaults do not
    /// emit spurious outbox noise on upgrade.
    pub fn backfill_missing_asset_sha256(&mut self) -> Result<usize, VaultError> {
        let missing: Vec<(String, String)> = {
            let mut stmt = self.conn.prepare(
                "SELECT id, relative_path
                 FROM assets
                 WHERE kind != 'text'
                   AND relative_path IS NOT NULL
                   AND content_sha256 IS NULL",
            )?;
            let mapped = stmt.query_map([], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
            })?;
            mapped.collect::<Result<Vec<_>, _>>()?
        };

        if missing.is_empty() {
            return Ok(0);
        }

        let mut computed: Vec<(String, String)> = Vec::with_capacity(missing.len());
        for (asset_id, relative_path) in missing {
            let full_path = self.root.join(&relative_path);
            if !full_path.is_file() {
                continue;
            }
            if let Ok(digest) = compute_file_sha256(&full_path) {
                computed.push((asset_id, digest));
            }
        }

        if computed.is_empty() {
            return Ok(0);
        }

        let updated = self.with_sync_triggers_suppressed(|tx| {
            let mut count = 0usize;
            for (asset_id, digest) in &computed {
                count += tx.execute(
                    "UPDATE assets SET content_sha256 = ?1 WHERE id = ?2 AND content_sha256 IS NULL",
                    params![digest, asset_id],
                )?;
            }
            Ok(count)
        })?;

        Ok(updated)
    }

    /// Reads the stored `content_sha256` column for a single Asset (if present).
    pub fn asset_content_sha256(&self, asset_id: &str) -> Result<Option<String>, VaultError> {
        let sha: Option<Option<String>> = self
            .conn
            .query_row(
                "SELECT content_sha256 FROM assets WHERE id = ?1",
                params![asset_id],
                |row| row.get(0),
            )
            .optional()?;
        Ok(sha.flatten())
    }

    /// Lists `sync_outbox` entries with `seq > since_seq` ordered by `seq ASC`.
    pub fn list_sync_outbox_since(&self, since_seq: i64) -> Result<Vec<SyncOutboxEntry>, VaultError> {
        let mut stmt = self.conn.prepare(
            "SELECT seq, table_name, pk_json, op, row_json, hlc
             FROM sync_outbox
             WHERE seq > ?1
             ORDER BY seq ASC",
        )?;
        let mapped = stmt.query_map(params![since_seq], |row| {
            Ok(SyncOutboxEntry {
                seq: row.get(0)?,
                table_name: row.get(1)?,
                pk_json: row.get(2)?,
                op: row.get(3)?,
                row_json: row.get(4)?,
                hlc: row.get(5)?,
            })
        })?;
        Ok(mapped.collect::<Result<Vec<_>, _>>()?)
    }

    /// Looks up a single `sync_row_clock` entry by `(table_name, pk_json)`.
    pub fn get_sync_row_clock(
        &self,
        table_name: &str,
        pk_json: &str,
    ) -> Result<Option<SyncRowClockEntry>, VaultError> {
        let row = self
            .conn
            .query_row(
                "SELECT table_name, pk_json, hlc, deleted
                 FROM sync_row_clock
                 WHERE table_name = ?1 AND pk_json = ?2",
                params![table_name, pk_json],
                |row| {
                    let deleted: i64 = row.get(3)?;
                    Ok(SyncRowClockEntry {
                        table_name: row.get(0)?,
                        pk_json: row.get(1)?,
                        hlc: row.get(2)?,
                        deleted: deleted != 0,
                    })
                },
            )
            .optional()?;
        Ok(row)
    }

    /// Returns the highest `seq` currently present in `sync_outbox` (or `0` when empty).
    pub fn latest_outbox_seq(&self) -> Result<i64, VaultError> {
        let seq: i64 = self.conn.query_row(
            "SELECT COALESCE(MAX(seq), 0) FROM sync_outbox",
            [],
            |row| row.get(0),
        )?;
        Ok(seq)
    }

    /// Inserts or updates a paired peer record in `sync_peers` (metadata + cursors only; never
    /// credentials). Preserves existing `last_pulled_seq` / `last_pushed_seq` / `paired_at` when
    /// the peer already exists.
    pub fn upsert_sync_peer(
        &mut self,
        peer_device_id: &str,
        peer_name: &str,
    ) -> Result<SyncPeer, VaultError> {
        let trimmed_id = peer_device_id.trim();
        if trimmed_id.is_empty() {
            return Err(VaultError::Validation(
                "peer_device_id must not be empty".to_string(),
            ));
        }
        let clean_name = if peer_name.trim().is_empty() {
            trimmed_id
        } else {
            peer_name.trim()
        };
        let now = Utc::now().to_rfc3339();
        self.conn.execute(
            "INSERT INTO sync_peers (
                peer_device_id, peer_name, last_pulled_seq, last_pushed_seq, last_synced_at, paired_at
             ) VALUES (?1, ?2, 0, 0, NULL, ?3)
             ON CONFLICT(peer_device_id) DO UPDATE SET
                peer_name = excluded.peer_name",
            params![trimmed_id, clean_name, now],
        )?;
        self.get_sync_peer(trimmed_id)?
            .ok_or_else(|| VaultError::NotFound(format!("Sync peer not found: {trimmed_id}")))
    }

    /// Lists all paired peers in `sync_peers` ordered by `paired_at ASC, peer_device_id ASC`.
    pub fn list_sync_peers(&self) -> Result<Vec<SyncPeer>, VaultError> {
        let mut stmt = self.conn.prepare(
            "SELECT peer_device_id, peer_name, last_pulled_seq, last_pushed_seq, last_synced_at, paired_at
             FROM sync_peers
             ORDER BY paired_at ASC, peer_device_id ASC",
        )?;
        let mapped = stmt.query_map([], |row| {
            Ok(SyncPeer {
                peer_device_id: row.get(0)?,
                peer_name: row.get(1)?,
                last_pulled_seq: row.get(2)?,
                last_pushed_seq: row.get(3)?,
                last_synced_at: row.get(4)?,
                paired_at: row.get(5)?,
            })
        })?;
        Ok(mapped.collect::<Result<Vec<_>, _>>()?)
    }

    /// Looks up a single paired peer by `peer_device_id`.
    pub fn get_sync_peer(&self, peer_device_id: &str) -> Result<Option<SyncPeer>, VaultError> {
        let row = self
            .conn
            .query_row(
                "SELECT peer_device_id, peer_name, last_pulled_seq, last_pushed_seq, last_synced_at, paired_at
                 FROM sync_peers
                 WHERE peer_device_id = ?1",
                params![peer_device_id],
                |row| {
                    Ok(SyncPeer {
                        peer_device_id: row.get(0)?,
                        peer_name: row.get(1)?,
                        last_pulled_seq: row.get(2)?,
                        last_pushed_seq: row.get(3)?,
                        last_synced_at: row.get(4)?,
                        paired_at: row.get(5)?,
                    })
                },
            )
            .optional()?;
        Ok(row)
    }

    /// Removes a peer record from `sync_peers`. Returns `true` if a row was deleted.
    pub fn remove_sync_peer(&mut self, peer_device_id: &str) -> Result<bool, VaultError> {
        let deleted = self.conn.execute(
            "DELETE FROM sync_peers WHERE peer_device_id = ?1",
            params![peer_device_id],
        )?;
        Ok(deleted > 0)
    }

    /// Monotonically advances `last_pulled_seq` and/or `last_pushed_seq` and stamps
    /// `last_synced_at` for `peer_device_id`.
    pub fn update_sync_peer_cursors(
        &mut self,
        peer_device_id: &str,
        last_pulled_seq: Option<i64>,
        last_pushed_seq: Option<i64>,
    ) -> Result<SyncPeer, VaultError> {
        let now = Utc::now().to_rfc3339();
        let updated = self.conn.execute(
            "UPDATE sync_peers
             SET last_pulled_seq = CASE
                     WHEN ?2 IS NOT NULL AND ?2 > last_pulled_seq THEN ?2
                     ELSE last_pulled_seq
                 END,
                 last_pushed_seq = CASE
                     WHEN ?3 IS NOT NULL AND ?3 > last_pushed_seq THEN ?3
                     ELSE last_pushed_seq
                 END,
                 last_synced_at = ?4
             WHERE peer_device_id = ?1",
            params![peer_device_id, last_pulled_seq, last_pushed_seq, now],
        )?;
        if updated == 0 {
            return Err(VaultError::NotFound(format!(
                "Sync peer not found: {peer_device_id}"
            )));
        }
        self.get_sync_peer(peer_device_id)?
            .ok_or_else(|| VaultError::NotFound(format!("Sync peer not found: {peer_device_id}")))
    }

    /// Counts distinct local `sync_outbox` entries with `seq > peer.last_pushed_seq` (or total
    /// outbox count when `peer_device_id` is `None` or not yet paired) — powers the iOS offline
    /// pending-edits badge (US 7).
    pub fn pending_unsynced_edit_count(
        &self,
        peer_device_id: Option<&str>,
    ) -> Result<usize, VaultError> {
        let watermark = match peer_device_id {
            Some(id) => self
                .get_sync_peer(id)?
                .map(|p| p.last_pushed_seq)
                .unwrap_or(0),
            None => 0,
        };
        let count: i64 = self.conn.query_row(
            "SELECT COUNT(*) FROM sync_outbox WHERE seq > ?1",
            params![watermark],
            |row| row.get(0),
        )?;
        Ok(count.max(0) as usize)
    }
}
