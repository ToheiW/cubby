//! Device-local SQLite `FaceCache` store & privacy purge integration (`ADR-0019`).
//!
//! Stores raw 128-d `f32` face embeddings, per-photo detection/analysis state,
//! and resumable per-activity job cursors strictly outside the **Vault** folder,
//! keyed by `vault_id`, so zero biometric vectors ever enter `vault.db`,
//! `VACUUM INTO` bootstrap snapshots, or LAN peer sync.

mod evaluate;
mod privacy;
mod store;
#[cfg(test)]
mod tests;

pub use evaluate::{
    ActivityFaceEvaluation, ActivityFaceSuggestion, ActivityReviewQueueItem,
    ModelRebuildResetResult, ReferenceAdmissionResetResult,
};
pub use privacy::{ClearLocalFaceCacheResult, FaceCachePurgeResult};
pub use store::{
    ActivityFaceJobProgress, AnalysisResetResult, CachedEnrolmentEmbedding, CachedPhotoFace,
    CachedPhotoState, DetectedFaceObservation, LocalFaceJob, RecordPhotoAnalysisInput,
    RecordPhotoAnalysisResult, StoreEnrolmentEmbeddingInput, StoreEnrolmentEmbeddingResult,
    UpsertLocalFaceJobInput,
};

use std::fs;
use std::path::{Component, Path, PathBuf};
use std::time::Duration;

use chrono::Utc;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

use crate::face_matcher::{l2_normalize, EMBEDDING_DIM};
use crate::vault::{Vault, VaultError};

/// Expected byte length of a serialized 128-d `f32` embedding (`128 * 4 = 512` bytes).
pub const EMBEDDING_BLOB_BYTES: usize = EMBEDDING_DIM * std::mem::size_of::<f32>();

const FACE_CACHE_BUSY_TIMEOUT: Duration = Duration::from_millis(5000);
const FACE_CACHE_SCHEMA_V1_SQL: &str = r#"
CREATE TABLE IF NOT EXISTS face_cache_meta (
    vault_id TEXT PRIMARY KEY,
    active_model_id TEXT,
    updated_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS cached_photo_faces (
    id TEXT PRIMARY KEY,
    vault_id TEXT NOT NULL,
    photo_id TEXT NOT NULL,
    content_sha256 TEXT NOT NULL,
    box_x REAL NOT NULL,
    box_y REAL NOT NULL,
    box_w REAL NOT NULL,
    box_h REAL NOT NULL,
    score REAL NOT NULL,
    sharpness REAL NOT NULL,
    frontal INTEGER NOT NULL CHECK (frontal IN (0, 1)),
    model_id TEXT NOT NULL,
    embedding BLOB NOT NULL CHECK (length(embedding) = 512),
    created_at TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_cached_photo_faces_vault_photo
    ON cached_photo_faces (vault_id, photo_id);

CREATE INDEX IF NOT EXISTS idx_cached_photo_faces_vault_model
    ON cached_photo_faces (vault_id, model_id);

CREATE TABLE IF NOT EXISTS cached_photo_face_students (
    face_id TEXT NOT NULL REFERENCES cached_photo_faces(id) ON DELETE CASCADE,
    vault_id TEXT NOT NULL,
    student_id TEXT NOT NULL,
    reference_id TEXT,
    PRIMARY KEY (face_id, student_id)
);

CREATE INDEX IF NOT EXISTS idx_cached_photo_face_students_vault_student
    ON cached_photo_face_students (vault_id, student_id);

CREATE INDEX IF NOT EXISTS idx_cached_photo_face_students_vault_ref
    ON cached_photo_face_students (vault_id, reference_id)
    WHERE reference_id IS NOT NULL;

CREATE TABLE IF NOT EXISTS cached_enrolment_embeddings (
    vault_id TEXT NOT NULL,
    face_reference_id TEXT NOT NULL,
    student_id TEXT NOT NULL,
    content_sha256 TEXT NOT NULL,
    model_id TEXT NOT NULL,
    embedding BLOB NOT NULL CHECK (length(embedding) = 512),
    created_at TEXT NOT NULL,
    PRIMARY KEY (vault_id, face_reference_id)
);

CREATE INDEX IF NOT EXISTS idx_cached_enrolment_embeddings_vault_student
    ON cached_enrolment_embeddings (vault_id, student_id);

CREATE INDEX IF NOT EXISTS idx_cached_enrolment_embeddings_vault_model
    ON cached_enrolment_embeddings (vault_id, model_id);

CREATE TABLE IF NOT EXISTS cached_photo_state (
    vault_id TEXT NOT NULL,
    photo_id TEXT NOT NULL,
    content_sha256 TEXT NOT NULL,
    face_state TEXT NOT NULL CHECK (face_state IN ('pending', 'analysed', 'unreadable')),
    unreadable_reason TEXT,
    analysed_model TEXT,
    updated_at TEXT NOT NULL,
    PRIMARY KEY (vault_id, photo_id)
);

CREATE INDEX IF NOT EXISTS idx_cached_photo_state_vault_state
    ON cached_photo_state (vault_id, face_state);

CREATE TABLE IF NOT EXISTS local_face_jobs (
    vault_id TEXT NOT NULL,
    activity_id TEXT NOT NULL,
    status TEXT NOT NULL CHECK (status IN ('pending', 'running', 'paused', 'completed', 'failed')),
    cursor_photo_id TEXT,
    message TEXT,
    updated_at TEXT NOT NULL,
    PRIMARY KEY (vault_id, activity_id)
);
"#;

/// Per-photo analysis state stored in device-local `cached_photo_state`.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum PhotoFaceState {
    Pending,
    Analysed,
    Unreadable,
}

impl PhotoFaceState {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Analysed => "analysed",
            Self::Unreadable => "unreadable",
        }
    }

    pub fn from_db(value: &str) -> Result<Self, VaultError> {
        match value {
            "pending" => Ok(Self::Pending),
            "analysed" => Ok(Self::Analysed),
            "unreadable" => Ok(Self::Unreadable),
            other => Err(VaultError::Validation(format!(
                "Invalid cached photo face_state: '{other}'."
            ))),
        }
    }
}

/// Resumable per-activity analysis job status stored in `local_face_jobs`.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum LocalFaceJobStatus {
    Pending,
    Running,
    Paused,
    Completed,
    Failed,
}

impl LocalFaceJobStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Running => "running",
            Self::Paused => "paused",
            Self::Completed => "completed",
            Self::Failed => "failed",
        }
    }

    pub fn from_db(value: &str) -> Result<Self, VaultError> {
        match value {
            "pending" => Ok(Self::Pending),
            "running" => Ok(Self::Running),
            "paused" => Ok(Self::Paused),
            "completed" => Ok(Self::Completed),
            "failed" => Ok(Self::Failed),
            other => Err(VaultError::Validation(format!(
                "Invalid local face job status: '{other}'."
            ))),
        }
    }
}

/// Standalone device-local SQLite biometric cache living strictly outside the **Vault** folder.
pub struct FaceCache {
    db_path: PathBuf,
    vault_id: String,
    conn: Connection,
}

impl FaceCache {
    /// Opens and migrates a dedicated SQLite `FaceCache` at `db_path`, strictly rejecting any
    /// path inside or equal to `vault_root` (`ADR-0019`).
    pub fn open(
        db_path: &Path,
        vault_root: &Path,
        vault_id: impl Into<String>,
    ) -> Result<Self, VaultError> {
        let vault_id = vault_id.into().trim().to_string();
        if vault_id.is_empty() {
            return Err(VaultError::Validation(
                "FaceCache requires a non-empty vault_id.".to_string(),
            ));
        }

        let resolved_db_path = ensure_outside_vault(db_path, vault_root)?;
        if resolved_db_path.is_dir() {
            return Err(VaultError::Validation(format!(
                "FaceCache path must be a SQLite file path, not a directory: {}",
                resolved_db_path.display()
            )));
        }

        if let Some(parent) = resolved_db_path.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent)?;
            }
        }

        // Re-verify after parent creation in case an intermediate component was a symlink.
        let verified_db_path = ensure_outside_vault(&resolved_db_path, vault_root)?;

        let mut conn = Connection::open(&verified_db_path)?;
        conn.busy_timeout(FACE_CACHE_BUSY_TIMEOUT)?;
        conn.pragma_update(None, "foreign_keys", "ON")?;
        let _mode: String = conn.query_row("PRAGMA journal_mode = WAL", [], |row| row.get(0))?;
        conn.pragma_update(None, "synchronous", "NORMAL")?;
        run_face_cache_migrations(&mut conn)?;

        Ok(Self {
            db_path: verified_db_path,
            vault_id,
            conn,
        })
    }

    /// Opens and migrates a dedicated SQLite `FaceCache` bound to `vault`'s `vault_id`, strictly
    /// rejecting any path inside `vault.root()`.
    pub fn open_for_vault(db_path: &Path, vault: &Vault) -> Result<Self, VaultError> {
        let meta = vault.sync_meta()?;
        Self::open(db_path, vault.root(), meta.vault_id)
    }

    pub fn db_path(&self) -> &Path {
        &self.db_path
    }

    pub fn vault_id(&self) -> &str {
        &self.vault_id
    }

    #[cfg(test)]
    pub(crate) fn migration_version(&self) -> Result<i64, VaultError> {
        let version = self.conn.query_row(
            "SELECT COALESCE(MAX(version), 0) FROM face_cache_migrations",
            [],
            |row| row.get(0),
        )?;
        Ok(version)
    }

    pub fn active_model_id(&self) -> Result<Option<String>, VaultError> {
        self.conn
            .query_row(
                "SELECT active_model_id FROM face_cache_meta WHERE vault_id = ?1",
                params![self.vault_id],
                |row| row.get::<_, Option<String>>(0),
            )
            .optional()
            .map(|opt| opt.flatten())
            .map_err(VaultError::from)
    }

    /// Returns total on-disk bytes for this `FaceCache` SQLite database (`face_cache.db` + `-wal` + `-shm`).
    pub fn disk_size_bytes(&self) -> Result<u64, VaultError> {
        Self::disk_size_bytes_at(&self.db_path)
    }

    /// Returns total on-disk bytes for a SQLite `FaceCache` at `db_path` (`<db>` + `-wal` + `-shm`),
    /// returning `0` if the file does not exist yet.
    pub fn disk_size_bytes_at(db_path: &Path) -> Result<u64, VaultError> {
        sqlite_files_disk_size_bytes(db_path)
    }
}

/// Sums on-disk byte lengths for a SQLite database file plus its optional `-wal` and `-shm` sidecars.
pub(crate) fn sqlite_files_disk_size_bytes(db_path: &Path) -> Result<u64, VaultError> {
    let mut total: u64 = 0;
    for suffix in ["", "-wal", "-shm"] {
        let path = if suffix.is_empty() {
            db_path.to_path_buf()
        } else {
            let mut os = db_path.as_os_str().to_os_string();
            os.push(suffix);
            PathBuf::from(os)
        };
        match fs::symlink_metadata(&path) {
            Ok(meta) if meta.is_file() => {
                total = total.saturating_add(meta.len());
            }
            Ok(_) => {}
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
            Err(err) => return Err(VaultError::Io(err)),
        }
    }
    Ok(total)
}

/// Validates that `candidate_path` resolves strictly outside `vault_root` (never equal to or
/// nested within `vault_root`, even via `..` traversal or symlinks).
pub(crate) fn ensure_outside_vault(
    candidate_path: &Path,
    vault_root: &Path,
) -> Result<PathBuf, VaultError> {
    if candidate_path.as_os_str().is_empty() {
        return Err(VaultError::Validation(
            "FaceCache path must not be empty.".to_string(),
        ));
    }
    if vault_root.as_os_str().is_empty() {
        return Err(VaultError::Validation(
            "Vault root path must not be empty when opening FaceCache.".to_string(),
        ));
    }

    let resolved_vault = resolve_path_for_containment(vault_root)?;
    let resolved_candidate = resolve_path_for_containment(candidate_path)?;

    // Explicitly reject symlink leaves (including dangling symlinks whose target points inside
    // `vault_root`, which `Path::exists()` would otherwise treat as non-existent).
    for path_to_check in [candidate_path, resolved_candidate.as_path()] {
        if let Ok(meta) = fs::symlink_metadata(path_to_check) {
            if meta.file_type().is_symlink() {
                return Err(VaultError::Validation(format!(
                    "FaceCache database path '{}' must not be a symlink (ADR-0019).",
                    candidate_path.display()
                )));
            }
        }
    }

    if resolved_candidate == resolved_vault || resolved_candidate.starts_with(&resolved_vault) {
        return Err(VaultError::Validation(format!(
            "FaceCache database path '{}' must live strictly outside the Vault folder '{}' (ADR-0019).",
            candidate_path.display(),
            vault_root.display()
        )));
    }

    Ok(resolved_candidate)
}

fn resolve_path_for_containment(path: &Path) -> Result<PathBuf, VaultError> {
    let abs = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()?.join(path)
    };
    let normalized = lexically_normalize(&abs);

    // Find the deepest existing ancestor (or the path itself if it exists), canonicalize it to
    // resolve OS-level and user symlinks (e.g. `/var` -> `/private/var`), and reattach any
    // non-existent tail components.
    let mut existing = normalized.as_path();
    let mut tail: Vec<std::ffi::OsString> = Vec::new();
    while !existing.exists() {
        if let Ok(meta) = fs::symlink_metadata(existing) {
            if meta.file_type().is_symlink() {
                return Err(VaultError::Validation(format!(
                    "Refusing to traverse dangling symlink in FaceCache path: '{}'.",
                    existing.display()
                )));
            }
        }
        let Some(name) = existing.file_name() else {
            break;
        };
        tail.push(name.to_os_string());
        let Some(parent) = existing.parent() else {
            break;
        };
        existing = parent;
    }

    let mut resolved = if existing.exists() {
        fs::canonicalize(existing)?
    } else {
        existing.to_path_buf()
    };
    for part in tail.into_iter().rev() {
        resolved.push(part);
    }
    Ok(lexically_normalize(&resolved))
}

fn lexically_normalize(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for comp in path.components() {
        match comp {
            Component::Prefix(prefix) => out.push(prefix.as_os_str()),
            Component::RootDir => out.push(comp.as_os_str()),
            Component::CurDir => {}
            Component::ParentDir => {
                if !matches!(
                    out.components().next_back(),
                    Some(Component::RootDir | Component::Prefix(_))
                ) {
                    out.pop();
                }
            }
            Component::Normal(part) => out.push(part),
        }
    }
    out
}

fn run_face_cache_migrations(conn: &mut Connection) -> Result<(), VaultError> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS face_cache_migrations (
             version INTEGER PRIMARY KEY,
             applied_at TEXT NOT NULL
         );",
    )?;
    let current_version: i64 = conn.query_row(
        "SELECT COALESCE(MAX(version), 0) FROM face_cache_migrations",
        [],
        |row| row.get(0),
    )?;
    if current_version < 1 {
        let tx = conn.transaction()?;
        tx.execute_batch(FACE_CACHE_SCHEMA_V1_SQL)?;
        let now = Utc::now().to_rfc3339();
        tx.execute(
            "INSERT INTO face_cache_migrations (version, applied_at) VALUES (1, ?1)",
            params![now],
        )?;
        tx.commit()?;
    }
    if current_version < 2 {
        let tx = conn.transaction()?;
        tx.execute_batch(
            "ALTER TABLE cached_photo_faces ADD COLUMN pixel_width REAL NOT NULL DEFAULT 0.0;",
        )?;
        let now = Utc::now().to_rfc3339();
        tx.execute(
            "INSERT INTO face_cache_migrations (version, applied_at) VALUES (2, ?1)",
            params![now],
        )?;
        tx.commit()?;
    }
    Ok(())
}

/// L2-normalizes a 128-d `f32` embedding and encodes it as a 512-byte little-endian `BLOB`.
pub(crate) fn encode_normalized_embedding(embedding: &[f32]) -> Result<(Vec<f32>, Vec<u8>), VaultError> {
    if embedding.len() != EMBEDDING_DIM {
        return Err(VaultError::Validation(format!(
            "Face embedding must have exactly {EMBEDDING_DIM} dimensions, got {}.",
            embedding.len()
        )));
    }
    let normalized = l2_normalize(embedding).ok_or_else(|| {
        VaultError::Validation(
            "Face embedding must contain only finite values and have non-zero L2 norm.".to_string(),
        )
    })?;
    let mut bytes = Vec::with_capacity(EMBEDDING_BLOB_BYTES);
    for &value in &normalized {
        bytes.extend_from_slice(&value.to_le_bytes());
    }
    Ok((normalized, bytes))
}

/// Decodes a 512-byte little-endian `BLOB` back into a 128-d `f32` vector.
pub(crate) fn decode_embedding(bytes: &[u8]) -> Result<Vec<f32>, VaultError> {
    if bytes.len() != EMBEDDING_BLOB_BYTES {
        return Err(VaultError::Validation(format!(
            "Corrupt face embedding BLOB: expected {EMBEDDING_BLOB_BYTES} bytes, got {}.",
            bytes.len()
        )));
    }
    let mut out = Vec::with_capacity(EMBEDDING_DIM);
    for chunk in bytes.chunks_exact(4) {
        let val = f32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]);
        if !val.is_finite() {
            return Err(VaultError::Validation(
                "Corrupt face embedding BLOB contains non-finite float values.".to_string(),
            ));
        }
        out.push(val);
    }
    Ok(out)
}
