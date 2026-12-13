//! Content-addressed SHA-256 blob manifest, missing-blob detection, lookup, and tamper-verified
//! atomic installation for both **Assets** (`assets/...`) and **Inbox** (`inbox/...`) files
//! (`ADR-0015`).

use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Component, Path, PathBuf};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::vault::sync::compute_file_sha256;
use crate::vault::{Vault, VaultError, VAULT_ASSETS_DIRNAME, VAULT_INBOX_DIRNAME};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum BlobKind {
    Asset,
    Inbox,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BlobManifestEntry {
    pub sha256: String,
    pub kind: BlobKind,
    /// Path relative to `<vault_root>/` (`assets/...` or `inbox/...`).
    pub relative_path: String,
    pub size_bytes: u64,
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

/// Validates that `relative_path` is strictly contained within `assets/` or `inbox/` inside the
/// Vault root, rejecting absolute paths, empty segments (`//`), `.`, `..`, backslashes, NUL bytes,
/// and empty paths before `Path::components()` normalization can mask them.
pub fn validate_vault_blob_relative_path(
    relative_path: &str,
) -> Result<(BlobKind, PathBuf), VaultError> {
    if relative_path.is_empty()
        || relative_path.trim().is_empty()
        || relative_path.contains('\\')
        || relative_path.contains('\0')
        || relative_path
            .split('/')
            .any(|seg| seg.is_empty() || seg == "." || seg == "..")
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
                "Vault blob path must begin with assets/ or inbox/: '{relative_path}'"
            )));
        }
    };

    let kind = if first == VAULT_ASSETS_DIRNAME {
        BlobKind::Asset
    } else if first == VAULT_INBOX_DIRNAME {
        BlobKind::Inbox
    } else {
        return Err(VaultError::Validation(format!(
            "Vault blob path must reside under assets/ or inbox/: '{relative_path}'"
        )));
    };
    clean.push(first);

    let mut sub_components = 0usize;
    for comp in components {
        match comp {
            Component::Normal(part) => {
                clean.push(part);
                sub_components += 1;
            }
            _ => {
                return Err(VaultError::Validation(format!(
                    "Vault blob path contains disallowed path component: '{relative_path}'"
                )));
            }
        }
    }

    if sub_components == 0 {
        return Err(VaultError::Validation(format!(
            "Vault blob path must reference a file inside assets/ or inbox/: '{relative_path}'"
        )));
    }

    Ok((kind, clean))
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

impl Vault {
    /// Returns the complete SHA-256 blob manifest across all file-backed **Assets** and active
    /// **Inbox** files present in this Vault (backfilling any missing Asset SHA-256 digests and
    /// refreshing `sync_inbox_manifest` first so the manifest is authoritative).
    pub fn list_blob_manifest(&mut self) -> Result<Vec<BlobManifestEntry>, VaultError> {
        self.backfill_missing_asset_sha256()?;
        self.refresh_local_inbox_manifest()?;
        self.list_recorded_blob_manifest()
    }

    /// Reads the currently recorded blob manifest from SQLite (`assets` + active
    /// `sync_inbox_manifest`) without mutating disk or database state.
    pub fn list_recorded_blob_manifest(&self) -> Result<Vec<BlobManifestEntry>, VaultError> {
        let mut entries = Vec::new();

        {
            let mut stmt = self.conn.prepare(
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
            let mut stmt = self.conn.prepare(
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

        Ok(entries)
    }

    /// Returns all recorded **Asset** and active **Inbox** blobs whose backing file is missing on
    /// disk or whose on-disk SHA-256 differs from the recorded digest.
    pub fn missing_blob_entries(&self) -> Result<Vec<BlobManifestEntry>, VaultError> {
        let manifest = self.list_recorded_blob_manifest()?;
        let mut missing = Vec::new();
        for entry in manifest {
            let Ok((_, clean_rel)) = validate_vault_blob_relative_path(&entry.relative_path) else {
                continue;
            };
            let full_path = self.root.join(&clean_rel);
            let matches = match fs::symlink_metadata(&full_path) {
                Ok(meta) if meta.is_file() && !meta.file_type().is_symlink() => {
                    compute_file_sha256(&full_path)
                        .ok()
                        .is_some_and(|actual| actual == entry.sha256)
                }
                _ => false,
            };
            if !matches {
                missing.push(entry);
            }
        }
        Ok(missing)
    }

    /// Looks up a local on-disk file inside `assets/` or `inbox/` matching `sha256` (for serving
    /// `HEAD /sync/blobs/:sha256` and `GET /sync/blobs/:sha256` in Ticket 04).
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
                if let Ok((BlobKind::Asset, clean_rel)) = validate_vault_blob_relative_path(&rel) {
                    if verify_ancestors_no_symlinks(&self.root, &clean_rel).is_err() {
                        continue;
                    }
                    let full = self.root.join(&clean_rel);
                    if let Ok(meta) = fs::symlink_metadata(&full) {
                        if meta.is_file() && !meta.file_type().is_symlink() {
                            if let (Ok(canon_root), Ok(canon_full)) =
                                (fs::canonicalize(&assets_root), fs::canonicalize(&full))
                            {
                                if canon_full.starts_with(&canon_root) && canon_full != canon_root {
                                    return Ok(Some(canon_full));
                                }
                            }
                        }
                    }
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
                if let Ok((BlobKind::Inbox, clean_rel)) = validate_vault_blob_relative_path(&rel) {
                    if verify_ancestors_no_symlinks(&self.root, &clean_rel).is_err() {
                        continue;
                    }
                    let full = self.root.join(&clean_rel);
                    if let Ok(meta) = fs::symlink_metadata(&full) {
                        if meta.is_file() && !meta.file_type().is_symlink() {
                            if let (Ok(canon_root), Ok(canon_full)) =
                                (fs::canonicalize(&inbox_root), fs::canonicalize(&full))
                            {
                                if canon_full.starts_with(&canon_root) && canon_full != canon_root {
                                    return Ok(Some(canon_full));
                                }
                            }
                        }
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
