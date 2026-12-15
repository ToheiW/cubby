//! Content-addressed SHA-256 blob manifest, missing-blob detection, lookup, and tamper-verified
//! atomic installation for both **Assets** (`assets/...`) and **Inbox** (`inbox/...`) files
//! (`ADR-0015`).

use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Component, Path, PathBuf};

use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::vault::sync::compute_file_sha256;
use crate::vault::{
    Vault, VaultError, VAULT_ASSETS_DIRNAME, VAULT_CLASSROOM_PHOTOS_DIRNAME, VAULT_INBOX_DIRNAME,
};

pub const CLASSROOM_MEDIA_PHOTOS_SUBDIR: &str = "photos";
pub const CLASSROOM_MEDIA_AVATARS_SUBDIR: &str = "avatars";
pub const CLASSROOM_MEDIA_COVERS_SUBDIR: &str = "covers";
pub const CLASSROOM_MEDIA_ENROLMENTS_SUBDIR: &str = "enrolments";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum BlobKind {
    Asset,
    Inbox,
    ClassroomPhoto,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ClassroomMediaKind {
    Photo,
    Avatar,
    Cover,
    Enrolment,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BlobManifestEntry {
    pub sha256: String,
    pub kind: BlobKind,
    /// Path relative to `<vault_root>/` (`assets/...`, `inbox/...`, or `classroom_photos/...`).
    pub relative_path: String,
    pub size_bytes: u64,
}

/// Device-local retention policy controlling whether archived-**Semester** **Classroom Photos**
/// (`semesters.archived = 1`) are excluded from blob sync manifests (`ADR-0020`).
///
/// Pruned photos (`classroom_photos.file_pruned = 1`) are ALWAYS excluded regardless of policy.
/// **Unassigned** photos (`activity_id IS NULL`), `avatars/`, `covers/`, `enrolments/`,
/// curriculum `assets/`, and `inbox/` are NEVER excluded.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BlobRetentionPolicy {
    pub exclude_archived_semesters: bool,
}

impl BlobRetentionPolicy {
    pub const fn retain_all() -> Self {
        Self {
            exclude_archived_semesters: false,
        }
    }

    pub const fn mobile_default() -> Self {
        Self {
            exclude_archived_semesters: true,
        }
    }
}

/// Validates that `sha256` is a 64-character lowercase hexadecimal digest.
pub fn validate_sha256_hex(sha256: &str) -> Result<(), VaultError> {
    if sha256.len() != 64 || !sha256.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) {
        return Err(VaultError::Validation(format!(
            "Invalid SHA-256 hex digest: '{sha256}'"
        )));
    }
    Ok(())
}

/// Validates that `relative_path` is strictly contained within `assets/`, `inbox/`, or
/// `classroom_photos/` inside the Vault root, rejecting absolute paths, empty segments (`//`),
/// `.`, `..`, backslashes, NUL bytes, whitespace-only segments, and malformed classroom media
/// shapes before `Path::components()` normalization can mask them.
pub fn validate_vault_blob_relative_path(
    relative_path: &str,
) -> Result<(BlobKind, PathBuf), VaultError> {
    if relative_path.is_empty()
        || relative_path.trim().is_empty()
        || relative_path.contains('\\')
        || relative_path.contains('\0')
        || relative_path
            .split('/')
            .any(|seg| seg.is_empty() || seg.trim().is_empty() || seg == "." || seg == "..")
    {
        return Err(VaultError::Validation(format!(
            "Invalid Vault blob relative path: '{relative_path}'"
        )));
    }

    let mut clean = PathBuf::new();
    let mut components = Path::new(relative_path).components();
    let first = match components.next() {
        Some(Component::Normal(p)) => p,
        _ => {
            return Err(VaultError::Validation(format!(
                "Vault blob path must begin with assets/, inbox/, or classroom_photos/: '{relative_path}'"
            )));
        }
    };

    let kind = if first == VAULT_ASSETS_DIRNAME {
        BlobKind::Asset
    } else if first == VAULT_INBOX_DIRNAME {
        BlobKind::Inbox
    } else if first == VAULT_CLASSROOM_PHOTOS_DIRNAME {
        BlobKind::ClassroomPhoto
    } else {
        return Err(VaultError::Validation(format!(
            "Vault blob path must reside under assets/, inbox/, or classroom_photos/: '{relative_path}'"
        )));
    };
    clean.push(first);

    let mut sub_parts = Vec::new();
    for comp in components {
        match comp {
            Component::Normal(part) => {
                clean.push(part);
                sub_parts.push(part);
            }
            _ => {
                return Err(VaultError::Validation(format!(
                    "Vault blob path contains disallowed path component: '{relative_path}'"
                )));
            }
        }
    }

    if sub_parts.is_empty() {
        return Err(VaultError::Validation(format!(
            "Vault blob path must reference a file inside assets/, inbox/, or classroom_photos/: '{relative_path}'"
        )));
    }

    if kind == BlobKind::ClassroomPhoto {
        classify_classroom_media_subparts(&sub_parts, relative_path)?;
    }

    Ok((kind, clean))
}

/// Validates that `relative_path` matches one of the four strict Classroom Hub managed media
/// shapes under `classroom_photos/`:
/// - `classroom_photos/photos/<photo_id>/<filename>`
/// - `classroom_photos/avatars/<student_id>/<token>/<filename>`
/// - `classroom_photos/covers/<activity_id>/<token>/<filename>`
/// - `classroom_photos/enrolments/<face_ref_id>/<filename>`
pub fn validate_classroom_photo_relative_path(
    relative_path: &str,
) -> Result<(ClassroomMediaKind, PathBuf), VaultError> {
    let (kind, clean) = validate_vault_blob_relative_path(relative_path)?;
    if kind != BlobKind::ClassroomPhoto {
        return Err(VaultError::Validation(format!(
            "Classroom media path must reside under classroom_photos/: '{relative_path}'"
        )));
    }
    let sub_parts: Vec<&std::ffi::OsStr> = clean
        .components()
        .skip(1)
        .filter_map(|c| match c {
            Component::Normal(part) => Some(part),
            _ => None,
        })
        .collect();
    let media_kind = classify_classroom_media_subparts(&sub_parts, relative_path)?;
    Ok((media_kind, clean))
}

fn classify_classroom_media_subparts(
    sub_parts: &[&std::ffi::OsStr],
    relative_path: &str,
) -> Result<ClassroomMediaKind, VaultError> {
    match sub_parts.first().and_then(|s| s.to_str()) {
        Some(CLASSROOM_MEDIA_PHOTOS_SUBDIR) if sub_parts.len() == 3 => {
            Ok(ClassroomMediaKind::Photo)
        }
        Some(CLASSROOM_MEDIA_AVATARS_SUBDIR) if sub_parts.len() == 4 => {
            Ok(ClassroomMediaKind::Avatar)
        }
        Some(CLASSROOM_MEDIA_COVERS_SUBDIR) if sub_parts.len() == 4 => {
            Ok(ClassroomMediaKind::Cover)
        }
        Some(CLASSROOM_MEDIA_ENROLMENTS_SUBDIR) if sub_parts.len() == 3 => {
            Ok(ClassroomMediaKind::Enrolment)
        }
        _ => Err(VaultError::Validation(format!(
            "Invalid classroom_photos relative path shape: '{relative_path}'"
        ))),
    }
}

pub fn verify_ancestors_no_symlinks(
    root: &Path,
    relative_clean: &Path,
) -> Result<(), VaultError> {
    let mut current = root.to_path_buf();
    for comp in relative_clean.components() {
        current.push(comp);
        match fs::symlink_metadata(&current) {
            Ok(meta) => {
                if meta.file_type().is_symlink() {
                    return Err(VaultError::Validation(format!(
                        "Refusing to traverse symlink inside Vault blob path: {}",
                        current.display()
                    )));
                }
            }
            Err(err) if err.kind() == io::ErrorKind::NotFound => {
                // Path doesn't exist yet (will be created as regular directories/file).
            }
            Err(err) => return Err(VaultError::Io(err)),
        }
    }
    Ok(())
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

pub(in crate::vault) fn resolve_existing_contained_blob(
    vault_root: &Path,
    allowed_root: &Path,
    expected_kind: BlobKind,
    relative_path: &str,
) -> Option<PathBuf> {
    let Ok((kind, clean_rel)) = validate_vault_blob_relative_path(relative_path) else {
        return None;
    };
    if kind != expected_kind {
        return None;
    }
    if verify_ancestors_no_symlinks(vault_root, &clean_rel).is_err() {
        return None;
    }
    let full = vault_root.join(&clean_rel);
    let meta = fs::symlink_metadata(&full).ok()?;
    if !meta.is_file() || meta.file_type().is_symlink() {
        return None;
    }
    let canon_root = fs::canonicalize(allowed_root).ok()?;
    let canon_full = fs::canonicalize(&full).ok()?;
    if canon_full.starts_with(&canon_root) && canon_full != canon_root {
        Some(canon_full)
    } else {
        None
    }
}

fn on_disk_classroom_blob_size_bytes(vault_root: &Path, relative_path: &str) -> u64 {
    let classroom_root = vault_root.join(VAULT_CLASSROOM_PHOTOS_DIRNAME);
    resolve_existing_contained_blob(
        vault_root,
        &classroom_root,
        BlobKind::ClassroomPhoto,
        relative_path,
    )
    .and_then(|canon| fs::symlink_metadata(canon).ok())
    .map(|meta| meta.len())
    .unwrap_or(0)
}

/// Shared read-only manifest query used by both [`Vault::list_recorded_blob_manifest`] and
/// [`Vault::create_bootstrap_snapshot_with_threshold`] (`VACUUM INTO`).
pub(in crate::vault::sync) fn query_recorded_blob_manifest(
    conn: &Connection,
    vault_root: &Path,
) -> Result<Vec<BlobManifestEntry>, VaultError> {
    query_recorded_blob_manifest_with_policy(conn, vault_root, BlobRetentionPolicy::retain_all())
}

/// Policy-aware read-only manifest query (`ADR-0020`):
/// - Always excludes `classroom_photos` rows with `file_pruned = 1`.
/// - When `policy.exclude_archived_semesters` is `true`, also excludes `classroom_photos`
///   attached to a **Photo Activity** in an archived **Semester** (`semesters.archived = 1`),
///   while always retaining **Unassigned** photos (`activity_id IS NULL`), `avatars/`, `covers/`,
///   `enrolments/`, curriculum `assets/`, and `inbox/`.
pub(in crate::vault::sync) fn query_recorded_blob_manifest_with_policy(
    conn: &Connection,
    vault_root: &Path,
    policy: BlobRetentionPolicy,
) -> Result<Vec<BlobManifestEntry>, VaultError> {
    let mut entries = Vec::new();

    {
        let mut stmt = conn.prepare(
            "SELECT relative_path, content_sha256, COALESCE(size_bytes, 0)
             FROM assets
             WHERE kind != 'text'
               AND relative_path IS NOT NULL
               AND content_sha256 IS NOT NULL
             ORDER BY relative_path ASC",
        )?;
        let mapped = stmt.query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, i64>(2)?,
            ))
        })?;
        for row in mapped {
            let (relative_path, sha256, size_bytes) = row?;
            entries.push(BlobManifestEntry {
                sha256,
                kind: BlobKind::Asset,
                relative_path,
                size_bytes: size_bytes.max(0) as u64,
            });
        }
    }

    {
        let mut stmt = conn.prepare(
            "SELECT relative_path, sha256, size_bytes
             FROM sync_inbox_manifest
             WHERE deleted = 0 AND sha256 IS NOT NULL
             ORDER BY relative_path ASC",
        )?;
        let mapped = stmt.query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, i64>(2)?,
            ))
        })?;
        for row in mapped {
            let (inbox_rel, sha256, size_bytes) = row?;
            entries.push(BlobManifestEntry {
                sha256,
                kind: BlobKind::Inbox,
                relative_path: format!("{VAULT_INBOX_DIRNAME}/{inbox_rel}"),
                size_bytes: size_bytes.max(0) as u64,
            });
        }
    }

    // Classroom Hub: 1. classroom_photos (`photos/<photo_id>/<file>`), always excluding pruned rows
    // and optionally excluding archived-semester photos under mobile retention policy (`ADR-0020`).
    {
        let sql = if policy.exclude_archived_semesters {
            "SELECT cp.relative_path, cp.content_sha256, cp.size_bytes
             FROM classroom_photos cp
             LEFT JOIN photo_activities pa ON pa.id = cp.activity_id
             LEFT JOIN semesters s ON s.id = pa.semester_id
             WHERE cp.file_pruned = 0
               AND (cp.activity_id IS NULL OR COALESCE(s.archived, 0) = 0)
             ORDER BY cp.relative_path ASC"
        } else {
            "SELECT relative_path, content_sha256, size_bytes
             FROM classroom_photos
             WHERE file_pruned = 0
             ORDER BY relative_path ASC"
        };
        let mut stmt = conn.prepare(sql)?;
        let mapped = stmt.query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, i64>(2)?,
            ))
        })?;
        for row in mapped {
            let (relative_path, sha256, size_bytes) = row?;
            entries.push(BlobManifestEntry {
                sha256,
                kind: BlobKind::ClassroomPhoto,
                relative_path,
                size_bytes: size_bytes.max(0) as u64,
            });
        }
    }

    // Classroom Hub: 2. student avatars (`avatars/<student_id>/<token>/<file>`)
    {
        let mut stmt = conn.prepare(
            "SELECT avatar_relative_path, avatar_sha256
             FROM students
             WHERE avatar_relative_path IS NOT NULL
               AND avatar_sha256 IS NOT NULL
             ORDER BY avatar_relative_path ASC",
        )?;
        let mapped = stmt.query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?;
        for row in mapped {
            let (relative_path, sha256) = row?;
            let size_bytes = on_disk_classroom_blob_size_bytes(vault_root, &relative_path);
            entries.push(BlobManifestEntry {
                sha256,
                kind: BlobKind::ClassroomPhoto,
                relative_path,
                size_bytes,
            });
        }
    }

    // Classroom Hub: 3. activity covers (`covers/<activity_id>/<token>/<file>`)
    {
        let mut stmt = conn.prepare(
            "SELECT cover_relative_path, cover_sha256
             FROM photo_activities
             WHERE cover_relative_path IS NOT NULL
               AND cover_sha256 IS NOT NULL
             ORDER BY cover_relative_path ASC",
        )?;
        let mapped = stmt.query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?;
        for row in mapped {
            let (relative_path, sha256) = row?;
            let size_bytes = on_disk_classroom_blob_size_bytes(vault_root, &relative_path);
            entries.push(BlobManifestEntry {
                sha256,
                kind: BlobKind::ClassroomPhoto,
                relative_path,
                size_bytes,
            });
        }
    }

    // Classroom Hub: 4. face enrolment images (`enrolments/<face_ref_id>/<file>`)
    {
        let mut stmt = conn.prepare(
            "SELECT enrolment_relative_path, enrolment_sha256, COALESCE(enrolment_size_bytes, 0)
             FROM face_references
             WHERE enrolment_relative_path IS NOT NULL
               AND enrolment_sha256 IS NOT NULL
             ORDER BY enrolment_relative_path ASC",
        )?;
        let mapped = stmt.query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, i64>(2)?,
            ))
        })?;
        for row in mapped {
            let (relative_path, sha256, size_bytes) = row?;
            entries.push(BlobManifestEntry {
                sha256,
                kind: BlobKind::ClassroomPhoto,
                relative_path,
                size_bytes: size_bytes.max(0) as u64,
            });
        }
    }

    Ok(entries)
}

impl Vault {
    /// Returns the complete SHA-256 blob manifest across all file-backed **Assets** and active
    /// **Inbox** files present in this Vault (backfilling any missing Asset SHA-256 digests and
    /// refreshing `sync_inbox_manifest` first so the manifest is authoritative).
    pub fn list_blob_manifest(&mut self) -> Result<Vec<BlobManifestEntry>, VaultError> {
        self.backfill_missing_asset_sha256()?;
        self.refresh_local_inbox_manifest()?;
        self.list_recorded_blob_manifest()
    }

    /// Reads the currently recorded blob manifest from SQLite (`assets`, active
    /// `sync_inbox_manifest`, and the four Classroom Hub media tables) without mutating disk or
    /// database state. Always excludes `classroom_photos` rows with `file_pruned = 1`.
    pub fn list_recorded_blob_manifest(&self) -> Result<Vec<BlobManifestEntry>, VaultError> {
        query_recorded_blob_manifest(&self.conn, &self.root)
    }

    /// Reads the currently recorded blob manifest filtered by `policy` (`ADR-0020`).
    pub fn list_recorded_blob_manifest_with_policy(
        &self,
        policy: BlobRetentionPolicy,
    ) -> Result<Vec<BlobManifestEntry>, VaultError> {
        query_recorded_blob_manifest_with_policy(&self.conn, &self.root, policy)
    }

    /// Filters a peer-supplied manifest (such as [`BootstrapSnapshotMetadata::blobs`]) against
    /// this Vault's SQLite state under `policy` (`ADR-0020`) without bumping
    /// `SYNC_PROTOCOL_VERSION`.
    ///
    /// Always drops `classroom_photos/photos/...` entries whose row has `file_pruned = 1`.
    /// When `policy.exclude_archived_semesters` is `true`, also drops `classroom_photos/photos/...`
    /// entries attached to a **Photo Activity** in an archived **Semester** (`semesters.archived = 1`).
    /// Never excludes **Unassigned** photos, `avatars/`, `covers/`, `enrolments/`, `assets/`, or
    /// `inbox/`.
    pub fn filter_manifest_for_policy(
        &self,
        entries: &[BlobManifestEntry],
        policy: BlobRetentionPolicy,
    ) -> Result<Vec<BlobManifestEntry>, VaultError> {
        use std::collections::HashSet;

        let exclude_archived = i64::from(policy.exclude_archived_semesters);
        let excluded_photo_paths: HashSet<String> = {
            let mut stmt = self.conn.prepare(
                "SELECT cp.relative_path
                 FROM classroom_photos cp
                 LEFT JOIN photo_activities pa ON pa.id = cp.activity_id
                 LEFT JOIN semesters s ON s.id = pa.semester_id
                 WHERE cp.file_pruned = 1
                    OR (?1 = 1 AND cp.activity_id IS NOT NULL AND COALESCE(s.archived, 0) = 1)",
            )?;
            let rows = stmt.query_map(rusqlite::params![exclude_archived], |row| {
                row.get::<_, String>(0)
            })?;
            rows.collect::<Result<HashSet<_>, _>>()?
        };

        let mut filtered = Vec::with_capacity(entries.len());
        for entry in entries {
            let should_drop = entry.kind == BlobKind::ClassroomPhoto
                && matches!(
                    validate_classroom_photo_relative_path(&entry.relative_path),
                    Ok((ClassroomMediaKind::Photo, _))
                )
                && excluded_photo_paths.contains(&entry.relative_path);
            if !should_drop {
                filtered.push(entry.clone());
            }
        }
        Ok(filtered)
    }

    /// Returns all recorded **Asset**, active **Inbox**, and non-pruned **ClassroomPhoto** blobs
    /// whose backing file is missing on disk or whose on-disk SHA-256 differs from the recorded
    /// digest.
    pub fn missing_blob_entries(&self) -> Result<Vec<BlobManifestEntry>, VaultError> {
        self.missing_blob_entries_with_policy(BlobRetentionPolicy::retain_all())
    }

    /// Policy-aware variant of [`Vault::missing_blob_entries`] (`ADR-0020`).
    pub fn missing_blob_entries_with_policy(
        &self,
        policy: BlobRetentionPolicy,
    ) -> Result<Vec<BlobManifestEntry>, VaultError> {
        let manifest = self.list_recorded_blob_manifest_with_policy(policy)?;
        let mut missing = Vec::new();
        for entry in manifest {
            let Ok((_, clean_rel)) = validate_vault_blob_relative_path(&entry.relative_path) else {
                continue;
            };
            let matches = if verify_ancestors_no_symlinks(&self.root, &clean_rel).is_err() {
                false
            } else {
                let full_path = self.root.join(&clean_rel);
                match fs::symlink_metadata(&full_path) {
                    Ok(meta) if meta.is_file() && !meta.file_type().is_symlink() => {
                        compute_file_sha256(&full_path)
                            .ok()
                            .is_some_and(|actual| actual == entry.sha256)
                    }
                    _ => false,
                }
            };
            if !matches {
                let mut entry = entry;
                if entry.kind == BlobKind::ClassroomPhoto
                    && matches!(
                        validate_classroom_photo_relative_path(&entry.relative_path),
                        Ok((ClassroomMediaKind::Avatar | ClassroomMediaKind::Cover, _))
                    )
                {
                    entry.size_bytes = 0;
                }
                missing.push(entry);
            }
        }
        Ok(missing)
    }

    /// Looks up a local on-disk file inside `assets/`, `inbox/`, or `classroom_photos/` matching
    /// `sha256` (for serving `HEAD /sync/blobs/:sha256` and `GET /sync/blobs/:sha256`).
    pub fn find_blob_path_by_sha256(&self, sha256: &str) -> Result<Option<PathBuf>, VaultError> {
        validate_sha256_hex(sha256)?;

        // Check Assets first.
        {
            let assets_root = self.root.join(VAULT_ASSETS_DIRNAME);
            let mut stmt = self.conn.prepare(
                "SELECT relative_path FROM assets
                 WHERE kind != 'text'
                   AND relative_path IS NOT NULL
                   AND content_sha256 = ?1",
            )?;
            let paths: Vec<String> = stmt
                .query_map([sha256], |row| row.get(0))?
                .collect::<Result<_, _>>()?;
            for rel in paths {
                if let Some(found) =
                    resolve_existing_contained_blob(&self.root, &assets_root, BlobKind::Asset, &rel)
                {
                    return Ok(Some(found));
                }
            }
        }

        // Check active Inbox manifest entries next.
        {
            let inbox_root = self.root.join(VAULT_INBOX_DIRNAME);
            let mut stmt = self.conn.prepare(
                "SELECT relative_path FROM sync_inbox_manifest
                 WHERE deleted = 0 AND sha256 = ?1",
            )?;
            let paths: Vec<String> = stmt
                .query_map([sha256], |row| row.get(0))?
                .collect::<Result<_, _>>()?;
            for inbox_rel in paths {
                let rel = format!("{VAULT_INBOX_DIRNAME}/{inbox_rel}");
                if let Some(found) =
                    resolve_existing_contained_blob(&self.root, &inbox_root, BlobKind::Inbox, &rel)
                {
                    return Ok(Some(found));
                }
            }
        }

        // Check all four Classroom Hub managed media tables under `classroom_photos/`.
        {
            let classroom_root = self.root.join(VAULT_CLASSROOM_PHOTOS_DIRNAME);
            let classroom_queries = [
                "SELECT relative_path FROM classroom_photos WHERE file_pruned = 0 AND content_sha256 = ?1",
                "SELECT avatar_relative_path FROM students
                 WHERE avatar_relative_path IS NOT NULL AND avatar_sha256 = ?1",
                "SELECT cover_relative_path FROM photo_activities
                 WHERE cover_relative_path IS NOT NULL AND cover_sha256 = ?1",
                "SELECT enrolment_relative_path FROM face_references
                 WHERE enrolment_relative_path IS NOT NULL AND enrolment_sha256 = ?1",
            ];
            for sql in classroom_queries {
                let mut stmt = self.conn.prepare(sql)?;
                let paths: Vec<String> = stmt
                    .query_map([sha256], |row| row.get(0))?
                    .collect::<Result<_, _>>()?;
                for rel in paths {
                    if let Some(found) = resolve_existing_contained_blob(
                        &self.root,
                        &classroom_root,
                        BlobKind::ClassroomPhoto,
                        &rel,
                    ) {
                        return Ok(Some(found));
                    }
                }
            }
        }

        Ok(None)
    }

    /// Verifies `bytes` against `expected_sha256` and atomically writes the blob to
    /// `<vault_root>/<relative_path>` (strictly contained inside `assets/` or `inbox/`).
    /// Returns [`VaultError::Validation`] and leaves zero partial files behind on SHA-256 mismatch.
    pub fn install_verified_blob(
        &self,
        relative_path: &str,
        expected_sha256: &str,
        bytes: &[u8],
    ) -> Result<PathBuf, VaultError> {
        let mut cursor = io::Cursor::new(bytes);
        self.install_verified_blob_from_reader(relative_path, expected_sha256, &mut cursor)
    }

    /// Streams a blob in 64 KiB chunks into a sibling temp file, verifies the computed SHA-256
    /// against `expected_sha256`, deletes the temp file and returns [`VaultError::Validation`] on
    /// tamper/mismatch, and atomically renames into place on match.
    pub fn install_verified_blob_from_reader<R: Read>(
        &self,
        relative_path: &str,
        expected_sha256: &str,
        reader: &mut R,
    ) -> Result<PathBuf, VaultError> {
        validate_sha256_hex(expected_sha256)?;
        let (kind, clean_rel) = validate_vault_blob_relative_path(relative_path)?;
        verify_ancestors_no_symlinks(&self.root, &clean_rel)?;

        let allowed_root = match kind {
            BlobKind::Asset => self.root.join(VAULT_ASSETS_DIRNAME),
            BlobKind::Inbox => self.root.join(VAULT_INBOX_DIRNAME),
            BlobKind::ClassroomPhoto => self.root.join(VAULT_CLASSROOM_PHOTOS_DIRNAME),
        };
        fs::create_dir_all(&allowed_root)?;

        let dest_path = self.root.join(&clean_rel);
        let parent_dir = dest_path.parent().ok_or_else(|| {
            VaultError::Validation(format!("Invalid blob destination path: '{relative_path}'"))
        })?;
        fs::create_dir_all(parent_dir)?;

        // Canonical containment check on parent directory before writing temp file.
        let canon_allowed = fs::canonicalize(&allowed_root)?;
        let canon_parent = fs::canonicalize(parent_dir)?;
        if !canon_parent.starts_with(&canon_allowed) {
            return Err(VaultError::Validation(format!(
                "Blob path escapes allowed directory: '{relative_path}'"
            )));
        }

        // Hidden dot-prefixed temp file so Inbox scanner (`ADR-0008`) ignores in-flight writes.
        let tmp_name = format!(".cubby-blob-{}.tmp", Uuid::new_v4());
        let tmp_path = canon_parent.join(tmp_name);

        let write_result = (|| -> Result<String, VaultError> {
            let mut tmp_file = File::create(&tmp_path)?;
            let mut hasher = Sha256::new();
            let mut buf = [0u8; 64 * 1024];
            loop {
                let n = reader.read(&mut buf)?;
                if n == 0 {
                    break;
                }
                hasher.update(&buf[..n]);
                tmp_file.write_all(&buf[..n])?;
            }
            tmp_file.sync_all()?;
            Ok(hex_lower(&hasher.finalize()))
        })();

        let actual_sha = match write_result {
            Ok(sha) => sha,
            Err(err) => {
                let _ = fs::remove_file(&tmp_path);
                return Err(err);
            }
        };

        if actual_sha != expected_sha256 {
            let _ = fs::remove_file(&tmp_path);
            return Err(VaultError::Validation(format!(
                "SHA-256 mismatch for blob '{relative_path}': expected {expected_sha256}, got {actual_sha}"
            )));
        }

        let final_path = canon_parent.join(
            dest_path
                .file_name()
                .ok_or_else(|| VaultError::Validation("Missing blob filename".to_string()))?,
        );
        if let Err(err) = fs::rename(&tmp_path, &final_path) {
            let _ = fs::remove_file(&tmp_path);
            return Err(VaultError::Io(err));
        }

        // For Inbox blobs, align sync_inbox_manifest mtime_ms with the installed file's mtime so
        // the next `refresh_local_inbox_manifest()` does not re-hash or emit a spurious update!
        if kind == BlobKind::Inbox {
            let _ = self.hydrate_inbox_manifest_blob(relative_path, expected_sha256, &final_path);
        }

        Ok(final_path)
    }

    /// Updates `sync_inbox_manifest.mtime_ms` (>= 0) and `size_bytes` for a newly installed
    /// verified Inbox blob so `refresh_local_inbox_manifest()` recognizes the file as hydrated
    /// without re-hashing or bumping HLC.
    pub fn hydrate_inbox_manifest_blob(
        &self,
        vault_relative_path: &str,
        sha256: &str,
        file_path: &Path,
    ) -> Result<(), VaultError> {
        let Some(inbox_rel) =
            vault_relative_path.strip_prefix(&format!("{VAULT_INBOX_DIRNAME}/"))
        else {
            return Ok(());
        };
        let meta = fs::symlink_metadata(file_path)?;
        let mtime_ms = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_millis().min(i64::MAX as u128) as i64)
            .unwrap_or(0);
        self.conn.execute(
            "UPDATE sync_inbox_manifest
             SET mtime_ms = ?1, size_bytes = ?2
             WHERE relative_path = ?3 AND sha256 = ?4 AND deleted = 0",
            rusqlite::params![mtime_ms, meta.len() as i64, inbox_rel, sha256],
        )?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;

    use tempfile::TempDir;

    use super::*;
    use crate::vault::{compute_bytes_sha256, VAULT_CLASSROOM_PHOTOS_DIRNAME};

    #[test]
    fn validates_classroom_photo_relative_paths_and_rejects_traversal_and_symlinks() {
        // All four valid Classroom Hub managed media shapes under classroom_photos/
        let valid_cases = [
            (
                "classroom_photos/photos/photo-1/IMG_001.jpg",
                ClassroomMediaKind::Photo,
            ),
            (
                "classroom_photos/avatars/stu-1/tok-abc/avatar.png",
                ClassroomMediaKind::Avatar,
            ),
            (
                "classroom_photos/covers/act-1/tok-xyz/cover photo.webp",
                ClassroomMediaKind::Cover,
            ),
            (
                "classroom_photos/enrolments/ref-1/crop_01.jpg",
                ClassroomMediaKind::Enrolment,
            ),
        ];

        for (raw, expected_media_kind) in valid_cases {
            let (blob_kind, clean_rel) =
                validate_vault_blob_relative_path(raw).expect("valid classroom photo path");
            assert_eq!(blob_kind, BlobKind::ClassroomPhoto);
            assert_eq!(clean_rel, PathBuf::from(raw));

            let (media_kind, clean_rel2) =
                validate_classroom_photo_relative_path(raw).expect("valid classroom media kind");
            assert_eq!(media_kind, expected_media_kind);
            assert_eq!(clean_rel2, clean_rel);
        }

        // JSON serialization matches camelCase convention (`classroomPhoto`)
        assert_eq!(
            serde_json::to_string(&BlobKind::ClassroomPhoto).expect("serialize"),
            "\"classroomPhoto\""
        );

        // Invalid shapes: wrong depth, unknown subspace, traversal, absolute paths, bad chars
        let invalid_cases = [
            "classroom_photos",
            "classroom_photos/",
            "classroom_photos/file.jpg",
            "classroom_photos/other/id/file.jpg",
            "classroom_photos/photos/file.jpg",
            "classroom_photos/photos/photo-1/nested/file.jpg",
            "classroom_photos/avatars/stu-1/file.jpg",
            "classroom_photos/avatars/stu-1/tok-1/extra/file.jpg",
            "classroom_photos/covers/act-1/file.jpg",
            "classroom_photos/covers/act-1/tok-1/extra/file.jpg",
            "classroom_photos/enrolments/file.jpg",
            "classroom_photos/enrolments/ref-1/nested/file.jpg",
            "/classroom_photos/photos/photo-1/IMG_001.jpg",
            "classroom_photos/photos/../escape/IMG_001.jpg",
            "classroom_photos/photos/photo-1/../../escape.jpg",
            "classroom_photos/photos/./photo-1/IMG_001.jpg",
            "classroom_photos/photos//photo-1/IMG_001.jpg",
            "classroom_photos\\photos\\photo-1\\IMG_001.jpg",
            "classroom_photos/photos/photo-1/IMG\0.jpg",
            "classroom_photos/photos/   /IMG_001.jpg",
            "classroom_photos/photos/photo-1/   ",
        ];

        for bad in invalid_cases {
            assert!(
                validate_vault_blob_relative_path(bad).is_err(),
                "expected invalid classroom path to be rejected: {bad:?}"
            );
            assert!(
                validate_classroom_photo_relative_path(bad).is_err(),
                "expected classroom validator to reject: {bad:?}"
            );
        }

        // Vault creation creates `<vault>/classroom_photos/` isolated from `assets/` and `inbox/`.
        let dir = TempDir::new().expect("temp dir");
        let vault_root = dir.path().join("Vault");
        let vault = Vault::create(&vault_root).expect("create vault");
        assert!(vault_root.join(VAULT_CLASSROOM_PHOTOS_DIRNAME).is_dir());

        // Atomic verified install works for classroom_photos/... and rejects symlinked ancestors!
        let payload = b"jpeg-bytes-classroom-photo";
        let sha = compute_bytes_sha256(payload);
        let rel = "classroom_photos/photos/p1/trip.jpg";
        let installed = vault
            .install_verified_blob(rel, &sha, payload)
            .expect("install classroom photo blob");
        assert_eq!(fs::read(&installed).expect("read installed"), payload);

        // Tampered bytes must be rejected and leave zero files behind.
        let tampered_rel = "classroom_photos/enrolments/r1/face.jpg";
        let err = vault.install_verified_blob(tampered_rel, &sha, b"corrupted");
        assert!(err.is_err(), "tampered classroom blob must be rejected");
        assert!(!vault_root.join(tampered_rel).exists());

        // Symlinked ancestor inside `classroom_photos/` must be rejected!
        #[cfg(unix)]
        {
            use std::os::unix::fs::symlink;
            let outside = dir.path().join("outside");
            fs::create_dir_all(&outside).expect("outside dir");
            let avatars_dir = vault_root.join(VAULT_CLASSROOM_PHOTOS_DIRNAME).join("avatars");
            fs::create_dir_all(&avatars_dir).expect("avatars dir");
            symlink(&outside, avatars_dir.join("stu-sym")).expect("create symlink");

            let sym_rel = "classroom_photos/avatars/stu-sym/tok1/avatar.jpg";
            let sym_err = vault.install_verified_blob(sym_rel, &sha, payload);
            assert!(sym_err.is_err(), "symlinked ancestor must be rejected");
            assert!(!outside.join("tok1").join("avatar.jpg").exists());
        }
    }

    #[test]
    fn classroom_media_appears_in_manifest_missing_detection_sha_lookup_and_bootstrap_snapshot() {
        let dir = TempDir::new().expect("temp dir");
        let vault_root = dir.path().join("MacVault");
        let mut vault = Vault::create(&vault_root).expect("create vault");

        let photo_bytes = b"photo-jpeg-data";
        let avatar_bytes = b"avatar-png-data";
        let cover_bytes = b"cover-webp-data";
        let enrol_bytes = b"enrolment-crop-data";

        let photo_sha = compute_bytes_sha256(photo_bytes);
        let avatar_sha = compute_bytes_sha256(avatar_bytes);
        let cover_sha = compute_bytes_sha256(cover_bytes);
        let enrol_sha = compute_bytes_sha256(enrol_bytes);

        let photo_rel = "classroom_photos/photos/ph-1/class.jpg";
        let avatar_rel = "classroom_photos/avatars/stu-1/tok-a/mia.png";
        let cover_rel = "classroom_photos/covers/act-1/tok-c/autumn.webp";
        let enrol_rel = "classroom_photos/enrolments/fr-enrol/face.jpg";

        // Seed Classroom Hub rows referencing all four managed media namespaces + a photo-backed
        // face_reference (which must NOT create a duplicate null manifest entry).
        vault
            .conn()
            .execute_batch(&format!(
                "INSERT INTO classes (id, name, academic_year, coverage_radar_target, archived, created_at, updated_at)
                 VALUES ('cls-1', 'K2 Bears', '2026-27', 3, 0, '2026-09-01T00:00:00Z', '2026-09-01T00:00:00Z');
                 INSERT INTO semesters (id, name, start_date, end_date, archived, created_at, updated_at)
                 VALUES ('sem-1', '2026-27 Fall', '2026-09-01', '2027-01-31', 0, '2026-09-01T00:00:00Z', '2026-09-01T00:00:00Z');
                 INSERT INTO students (id, class_id, full_name, short_name, aliases_json, pronouns, avatar_color, avatar_relative_path, avatar_sha256, active, face_consent, created_at, updated_at)
                 VALUES ('stu-1', 'cls-1', 'Mia Chen', 'Mia', '[]', NULL, 'blue', '{avatar_rel}', '{avatar_sha}', 1, 1, '2026-09-01T00:00:00Z', '2026-09-01T00:00:00Z');
                 INSERT INTO photo_activities (id, class_id, semester_id, name, description, cover_relative_path, cover_sha256, activity_date, category, created_at, updated_at)
                 VALUES ('act-1', 'cls-1', 'sem-1', 'Leaf Collage', NULL, '{cover_rel}', '{cover_sha}', '2026-10-05', 'art', '2026-10-05T00:00:00Z', '2026-10-05T00:00:00Z');
                 INSERT INTO classroom_photos (id, activity_id, relative_path, content_sha256, size_bytes, original_filename, captured_at, created_at, updated_at)
                 VALUES ('ph-1', 'act-1', '{photo_rel}', '{photo_sha}', {}, 'class.jpg', NULL, '2026-10-05T00:00:00Z', '2026-10-05T00:00:00Z');
                 INSERT INTO face_references (id, student_id, photo_id, enrolment_relative_path, enrolment_sha256, enrolment_size_bytes, box_x, box_y, box_w, box_h, added_at)
                 VALUES ('fr-photo', 'stu-1', 'ph-1', NULL, NULL, NULL, 0.1, 0.1, 0.2, 0.2, '2026-10-05T00:00:00Z');
                 INSERT INTO face_references (id, student_id, photo_id, enrolment_relative_path, enrolment_sha256, enrolment_size_bytes, box_x, box_y, box_w, box_h, added_at)
                 VALUES ('fr-enrol', 'stu-1', NULL, '{enrol_rel}', '{enrol_sha}', {}, 0.2, 0.2, 0.3, 0.3, '2026-10-05T00:00:00Z');",
                photo_bytes.len(),
                enrol_bytes.len(),
            ))
            .expect("seed classroom rows");

        // All 4 must appear in the recorded manifest AND as missing blobs before files exist.
        let manifest = vault
            .list_recorded_blob_manifest()
            .expect("list recorded manifest");
        let classroom_entries: Vec<&BlobManifestEntry> = manifest
            .iter()
            .filter(|e| e.kind == BlobKind::ClassroomPhoto)
            .collect();
        assert_eq!(classroom_entries.len(), 4);

        let missing_before = vault.missing_blob_entries().expect("missing before");
        assert_eq!(missing_before.len(), 4);
        assert!(vault.find_blob_path_by_sha256(&photo_sha).unwrap().is_none());

        // Install all 4 blobs atomically with SHA-256 verification.
        vault
            .install_verified_blob(photo_rel, &photo_sha, photo_bytes)
            .expect("install photo");
        vault
            .install_verified_blob(avatar_rel, &avatar_sha, avatar_bytes)
            .expect("install avatar");
        vault
            .install_verified_blob(cover_rel, &cover_sha, cover_bytes)
            .expect("install cover");
        vault
            .install_verified_blob(enrol_rel, &enrol_sha, enrol_bytes)
            .expect("install enrolment");

        // Now zero missing blobs, and SHA-256 lookup resolves all 4 files cleanly.
        assert!(vault.missing_blob_entries().expect("missing after").is_empty());
        for (sha, expected_bytes) in [
            (&photo_sha, photo_bytes.as_slice()),
            (&avatar_sha, avatar_bytes.as_slice()),
            (&cover_sha, cover_bytes.as_slice()),
            (&enrol_sha, enrol_bytes.as_slice()),
        ] {
            let found = vault
                .find_blob_path_by_sha256(sha)
                .expect("lookup sha")
                .expect("blob found");
            assert_eq!(fs::read(&found).expect("read found"), expected_bytes);
        }

        // VACUUM INTO bootstrap snapshot manifest includes all 4 classroom blobs with accurate sizes!
        let snap_path = dir.path().join("bootstrap.db");
        let meta = vault
            .create_bootstrap_snapshot(&snap_path)
            .expect("bootstrap snapshot");
        let snap_classroom: Vec<&BlobManifestEntry> = meta
            .blobs
            .iter()
            .filter(|e| e.kind == BlobKind::ClassroomPhoto)
            .collect();
        assert_eq!(snap_classroom.len(), 4);
        let avatar_entry = snap_classroom
            .iter()
            .find(|e| e.relative_path == avatar_rel)
            .expect("avatar in snapshot");
        assert_eq!(avatar_entry.size_bytes, avatar_bytes.len() as u64);
        let cover_entry = snap_classroom
            .iter()
            .find(|e| e.relative_path == cover_rel)
            .expect("cover in snapshot");
        assert_eq!(cover_entry.size_bytes, cover_bytes.len() as u64);
    }

    #[test]
    fn blob_retention_policy_excludes_pruned_and_archived_semester_photos_while_keeping_essential_media_and_unarchiving() {
        use std::collections::BTreeSet;

        use crate::vault::sync::SYNC_PROTOCOL_VERSION;
        use crate::vault::{
            ActivityCategory, CreateClassInput, CreateFileAssetFromBytesInput,
            CreatePhotoActivityInput, CreateSemesterInput, CreateStudentInput,
            ImportClassroomPhotoBytesInput, NormalizedFaceBox,
        };

        assert_eq!(SYNC_PROTOCOL_VERSION, 1);

        let dir = TempDir::new().expect("temp dir");
        let vault_root = dir.path().join("PolicyVault");
        let mut vault = Vault::create(&vault_root).expect("create vault");

        // 1. Asset + Inbox file
        let asset = vault
            .create_file_asset_from_bytes(CreateFileAssetFromBytesInput {
                filename: "worksheet.txt".to_string(),
                bytes: b"asset-bytes".to_vec(),
                ..Default::default()
            })
            .expect("asset");
        let asset_rel = asset.relative_path.expect("asset rel");
        fs::write(vault.inbox_dir().join("drop.txt"), b"inbox-bytes").expect("write inbox");
        vault
            .refresh_local_inbox_manifest()
            .expect("refresh inbox");
        let inbox_rel = "inbox/drop.txt".to_string();

        // 2. Class, Student (with avatar + enrolment), Active Semester, Archived Semester
        let class = vault
            .create_class(CreateClassInput {
                name: "K2 Bears".to_string(),
                ..Default::default()
            })
            .expect("class");
        let sem_active = vault
            .create_semester(CreateSemesterInput {
                name: "2026-27 Fall".to_string(),
                ..Default::default()
            })
            .expect("active sem");
        let sem_archived = vault
            .create_semester(CreateSemesterInput {
                name: "2025-26 Spring".to_string(),
                ..Default::default()
            })
            .expect("archived sem");
        vault
            .set_semester_archived(&sem_archived.id, true)
            .expect("archive sem");

        let mia = vault
            .create_student(CreateStudentInput {
                class_id: class.id.clone(),
                full_name: "Mia Chen".to_string(),
                short_name: "Mia".to_string(),
                ..Default::default()
            })
            .expect("mia");
        let mia = vault
            .set_student_avatar_from_bytes(&mia.id, "mia.png", b"avatar-bytes")
            .expect("set avatar");
        let avatar_rel = mia.avatar_relative_path.expect("avatar rel");
        vault
            .set_student_face_consent(&mia.id, true)
            .expect("opt in mia");
        let enrol = vault
            .add_enrolment_face_reference_from_bytes(
                &mia.id,
                "enrol.jpg",
                b"enrol-bytes",
                NormalizedFaceBox::new(0.1, 0.1, 0.4, 0.4),
            )
            .expect("enrol");
        let enrol_rel = enrol.enrolment_relative_path.expect("enrol rel");

        let act_active = vault
            .create_photo_activity(CreatePhotoActivityInput {
                class_id: class.id.clone(),
                semester_id: sem_active.id.clone(),
                name: "Active Art".to_string(),
                activity_date: "2026-10-01".to_string(),
                category: Some(ActivityCategory::Art),
                ..Default::default()
            })
            .expect("act active");
        let act_active = vault
            .set_photo_activity_cover_from_bytes(&act_active.id, "active_cover.jpg", b"act-cov")
            .expect("active cover");
        let active_cover_rel = act_active.cover_relative_path.expect("active cover rel");

        let act_archived = vault
            .create_photo_activity(CreatePhotoActivityInput {
                class_id: class.id.clone(),
                semester_id: sem_archived.id.clone(),
                name: "Archived Trip".to_string(),
                activity_date: "2026-04-01".to_string(),
                category: Some(ActivityCategory::Ib),
                ..Default::default()
            })
            .expect("act archived");
        let act_archived = vault
            .set_photo_activity_cover_from_bytes(
                &act_archived.id,
                "archived_cover.jpg",
                b"arch-cov",
            )
            .expect("archived cover");
        let archived_cover_rel = act_archived
            .cover_relative_path
            .expect("archived cover rel");

        let ph_active = vault
            .import_classroom_photo_from_bytes(ImportClassroomPhotoBytesInput {
                filename: "active.jpg".to_string(),
                bytes: b"active-photo-bytes".to_vec(),
                activity_id: Some(act_active.id.clone()),
                captured_at: None,
            })
            .expect("ph active");
        let ph_archived = vault
            .import_classroom_photo_from_bytes(ImportClassroomPhotoBytesInput {
                filename: "archived.jpg".to_string(),
                bytes: b"archived-photo-bytes".to_vec(),
                activity_id: Some(act_archived.id.clone()),
                captured_at: None,
            })
            .expect("ph archived");
        let ph_pruned = vault
            .import_classroom_photo_from_bytes(ImportClassroomPhotoBytesInput {
                filename: "pruned.jpg".to_string(),
                bytes: b"pruned-photo-bytes".to_vec(),
                activity_id: Some(act_archived.id.clone()),
                captured_at: None,
            })
            .expect("ph pruned");
        let ph_unassigned = vault
            .import_classroom_photo_from_bytes(ImportClassroomPhotoBytesInput {
                filename: "unassigned.jpg".to_string(),
                bytes: b"unassigned-photo-bytes".to_vec(),
                activity_id: None,
                captured_at: None,
            })
            .expect("ph unassigned");

        // Mark `ph_pruned` pruned (leaving file absent, and verify even if file were present
        // find_blob_path_by_sha256 excludes file_pruned = 1).
        vault
            .conn()
            .execute(
                "UPDATE classroom_photos SET file_pruned = 1 WHERE id = ?1",
                rusqlite::params![ph_pruned.id],
            )
            .expect("mark ph_pruned");
        assert!(
            vault
                .find_blob_path_by_sha256(&ph_pruned.content_sha256)
                .expect("lookup pruned sha")
                .is_none(),
            "pruned photo must not be served by find_blob_path_by_sha256"
        );
        fs::remove_file(vault_root.join(&ph_pruned.relative_path)).expect("unlink pruned");

        // Remove `ph_archived`, `ph_active`, `ph_unassigned`, `avatar`, `archived_cover`, `enrol`
        // on disk to simulate an unhydrated device testing `missing_blob_entries*`.
        for rel in [
            &ph_active.relative_path,
            &ph_archived.relative_path,
            &ph_unassigned.relative_path,
            &avatar_rel,
            &archived_cover_rel,
            &enrol_rel,
        ] {
            fs::remove_file(vault_root.join(rel)).expect("unlink for missing check");
        }

        let paths_of = |entries: &[BlobManifestEntry]| -> BTreeSet<String> {
            entries.iter().map(|e| e.relative_path.clone()).collect()
        };

        // Default manifest & bootstrap snapshot exclude `ph_pruned` everywhere, keep `ph_archived`.
        let recorded = vault.list_recorded_blob_manifest().expect("recorded");
        let recorded_paths = paths_of(&recorded);
        assert!(!recorded_paths.contains(&ph_pruned.relative_path));
        for expected in [
            &asset_rel,
            &inbox_rel,
            &avatar_rel,
            &enrol_rel,
            &active_cover_rel,
            &archived_cover_rel,
            &ph_active.relative_path,
            &ph_archived.relative_path,
            &ph_unassigned.relative_path,
        ] {
            assert!(
                recorded_paths.contains(expected),
                "default manifest missing {expected}"
            );
        }

        let snap_path = dir.path().join("policy_boot.db");
        let snap_meta = vault
            .create_bootstrap_snapshot(&snap_path)
            .expect("bootstrap snap");
        assert!(!paths_of(&snap_meta.blobs).contains(&ph_pruned.relative_path));
        assert!(paths_of(&snap_meta.blobs).contains(&ph_archived.relative_path));

        let missing_default = paths_of(&vault.missing_blob_entries().expect("missing default"));
        assert!(!missing_default.contains(&ph_pruned.relative_path));
        assert!(missing_default.contains(&ph_archived.relative_path));
        assert!(missing_default.contains(&ph_active.relative_path));
        assert!(missing_default.contains(&ph_unassigned.relative_path));

        // Mobile policy (`exclude_archived_semesters: true`): omits `ph_archived` & `ph_pruned`,
        // ALWAYS keeps `ph_unassigned`, `avatars/`, `covers/` (even for archived semester!),
        // `enrolments/`, `assets/`, `inbox/`, and `ph_active`.
        let mobile_policy = BlobRetentionPolicy {
            exclude_archived_semesters: true,
        };
        let mobile_manifest = paths_of(
            &vault
                .list_recorded_blob_manifest_with_policy(mobile_policy)
                .expect("mobile manifest"),
        );
        assert!(!mobile_manifest.contains(&ph_pruned.relative_path));
        assert!(!mobile_manifest.contains(&ph_archived.relative_path));
        for expected in [
            &asset_rel,
            &inbox_rel,
            &avatar_rel,
            &enrol_rel,
            &active_cover_rel,
            &archived_cover_rel,
            &ph_active.relative_path,
            &ph_unassigned.relative_path,
        ] {
            assert!(
                mobile_manifest.contains(expected),
                "mobile manifest must keep {expected}"
            );
        }

        let mobile_missing = paths_of(
            &vault
                .missing_blob_entries_with_policy(mobile_policy)
                .expect("mobile missing"),
        );
        assert!(!mobile_missing.contains(&ph_pruned.relative_path));
        assert!(!mobile_missing.contains(&ph_archived.relative_path));
        assert!(mobile_missing.contains(&ph_active.relative_path));
        assert!(mobile_missing.contains(&ph_unassigned.relative_path));
        assert!(mobile_missing.contains(&avatar_rel));
        assert!(mobile_missing.contains(&archived_cover_rel));
        assert!(mobile_missing.contains(&enrol_rel));

        // `filter_manifest_for_policy` filters bootstrap manifest entries (including synthetic
        // pruned entries) against local DB state.
        let mut raw_entries = snap_meta.blobs.clone();
        raw_entries.push(BlobManifestEntry {
            sha256: ph_pruned.content_sha256.clone(),
            kind: BlobKind::ClassroomPhoto,
            relative_path: ph_pruned.relative_path.clone(),
            size_bytes: ph_pruned.size_bytes as u64,
        });
        let filtered_mobile = paths_of(
            &vault
                .filter_manifest_for_policy(&raw_entries, mobile_policy)
                .expect("filter mobile"),
        );
        assert!(!filtered_mobile.contains(&ph_pruned.relative_path));
        assert!(!filtered_mobile.contains(&ph_archived.relative_path));
        assert!(filtered_mobile.contains(&ph_active.relative_path));
        assert!(filtered_mobile.contains(&ph_unassigned.relative_path));
        assert!(filtered_mobile.contains(&archived_cover_rel));
        assert!(filtered_mobile.contains(&avatar_rel));
        assert!(filtered_mobile.contains(&enrol_rel));
        assert!(filtered_mobile.contains(&asset_rel));
        assert!(filtered_mobile.contains(&inbox_rel));

        let filtered_all = paths_of(
            &vault
                .filter_manifest_for_policy(
                    &raw_entries,
                    BlobRetentionPolicy {
                        exclude_archived_semesters: false,
                    },
                )
                .expect("filter all"),
        );
        assert!(!filtered_all.contains(&ph_pruned.relative_path));
        assert!(filtered_all.contains(&ph_archived.relative_path));

        // Unarchiving the semester re-includes `ph_archived` (while `ph_pruned` remains excluded).
        vault
            .set_semester_archived(&sem_archived.id, false)
            .expect("unarchive sem");
        let after_unarchive_missing = paths_of(
            &vault
                .missing_blob_entries_with_policy(mobile_policy)
                .expect("missing after unarchive"),
        );
        assert!(after_unarchive_missing.contains(&ph_archived.relative_path));
        assert!(!after_unarchive_missing.contains(&ph_pruned.relative_path));
        let after_unarchive_filtered = paths_of(
            &vault
                .filter_manifest_for_policy(&raw_entries, mobile_policy)
                .expect("filter after unarchive"),
        );
        assert!(after_unarchive_filtered.contains(&ph_archived.relative_path));
        assert!(!after_unarchive_filtered.contains(&ph_pruned.relative_path));
    }
}
