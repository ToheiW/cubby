use std::collections::HashSet;
use std::fs;
use std::path::{Component, Path, PathBuf};

use chrono::{DateTime, Utc};
use rusqlite::types::ValueRef;
use rusqlite::Connection;
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::vault::VaultError;

const SUPPORTED_IMAGE_EXTS: &[&str] = &[
    "jpg", "jpeg", "png", "webp", "heic", "heif", "gif", "bmp", "tif", "tiff",
];

/// Private temporary directory that is automatically removed on drop.
pub(super) struct TempDirGuard {
    path: PathBuf,
}

impl TempDirGuard {
    pub(super) fn new() -> Result<Self, VaultError> {
        let path = std::env::temp_dir().join(format!("cubby-legacy-import-{}", Uuid::new_v4()));
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            let mut builder = fs::DirBuilder::new();
            builder.recursive(true).mode(0o700);
            builder.create(&path)?;
        }
        #[cfg(not(unix))]
        {
            fs::create_dir_all(&path)?;
        }
        Ok(Self { path })
    }

    pub(super) fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

/// Copies a live SQLite database along with its `-wal` and `-shm` sidecar files (if present)
/// into `temp_dir` and opens the temporary copy. Never opens, locks, writes to, or checkpoints
/// the live source files.
fn ensure_writable(path: &Path) -> Result<(), VaultError> {
    let mut perms = fs::metadata(path)?.permissions();
    if perms.readonly() {
        perms.set_readonly(false);
        fs::set_permissions(path, perms)?;
    }
    Ok(())
}

pub(super) fn open_wal_safe_copy(
    source_db: &Path,
    temp_dir: &Path,
    copy_stem: &str,
) -> Result<Connection, VaultError> {
    let meta = fs::metadata(source_db).map_err(|_| {
        VaultError::Validation(format!(
            "Legacy database file does not exist: {}",
            source_db.display()
        ))
    })?;
    if !meta.is_file() {
        return Err(VaultError::Validation(format!(
            "Legacy database path is not a file: {}",
            source_db.display()
        )));
    }

    let dest_db = temp_dir.join(format!("{copy_stem}.db"));
    fs::copy(source_db, &dest_db)?;
    ensure_writable(&dest_db)?;

    for suffix in ["-wal", "-shm"] {
        let mut src_sidecar_os = source_db.as_os_str().to_os_string();
        src_sidecar_os.push(suffix);
        let src_sidecar = PathBuf::from(src_sidecar_os);
        if let Ok(sidecar_meta) = fs::metadata(&src_sidecar) {
            if sidecar_meta.is_file() {
                let dest_sidecar = temp_dir.join(format!("{copy_stem}.db{suffix}"));
                fs::copy(&src_sidecar, &dest_sidecar)?;
                ensure_writable(&dest_sidecar)?;
            }
        }
    }

    let conn = Connection::open(&dest_db).map_err(|err| {
        VaultError::Validation(format!(
            "Could not open legacy SQLite database '{}': {err}",
            source_db.display()
        ))
    })?;
    // Verify SQLite can actually read schema metadata (catches non-SQLite/corrupt files early).
    let _: i64 = conn
        .query_row("SELECT COUNT(*) FROM sqlite_master", [], |r| r.get(0))
        .map_err(|err| {
            VaultError::Validation(format!(
                "File '{}' is not a valid SQLite database: {err}",
                source_db.display()
            ))
        })?;
    Ok(conn)
}

pub(super) fn list_tables(conn: &Connection) -> Result<HashSet<String>, VaultError> {
    let mut stmt = conn.prepare("SELECT name FROM sqlite_master WHERE type = 'table'")?;
    let rows = stmt.query_map([], |row| row.get::<_, String>(0))?;
    let mut out = HashSet::new();
    for r in rows {
        out.insert(r?);
    }
    Ok(out)
}

pub(super) fn table_columns(conn: &Connection, table: &str) -> Result<HashSet<String>, VaultError> {
    let sql = format!("PRAGMA table_info(\"{}\")", table.replace('"', "\"\""));
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map([], |row| row.get::<_, String>(1))?;
    let mut cols = HashSet::new();
    for r in rows {
        cols.insert(r?);
    }
    Ok(cols)
}

pub(super) fn read_id_as_string(row: &rusqlite::Row<'_>, idx: usize) -> rusqlite::Result<String> {
    match row.get_ref(idx)? {
        ValueRef::Integer(i) => Ok(i.to_string()),
        ValueRef::Text(bytes) => Ok(String::from_utf8_lossy(bytes).into_owned()),
        ValueRef::Real(r) => Ok(r.to_string()),
        ValueRef::Null => Ok(String::new()),
        ValueRef::Blob(_) => Err(rusqlite::Error::InvalidColumnType(
            idx,
            "id".to_string(),
            rusqlite::types::Type::Blob,
        )),
    }
}

pub(super) fn read_opt_id_as_string(row: &rusqlite::Row<'_>, idx: usize) -> rusqlite::Result<Option<String>> {
    match row.get_ref(idx)? {
        ValueRef::Null => Ok(None),
        ValueRef::Integer(i) => Ok(Some(i.to_string())),
        ValueRef::Text(bytes) => {
            let s = String::from_utf8_lossy(bytes).trim().to_string();
            if s.is_empty() {
                Ok(None)
            } else {
                Ok(Some(s))
            }
        }
        ValueRef::Real(r) => Ok(Some(r.to_string())),
        ValueRef::Blob(_) => Err(rusqlite::Error::InvalidColumnType(
            idx,
            "opt_id".to_string(),
            rusqlite::types::Type::Blob,
        )),
    }
}

pub(super) fn read_opt_text(row: &rusqlite::Row<'_>, idx: usize) -> rusqlite::Result<Option<String>> {
    match row.get_ref(idx)? {
        ValueRef::Null => Ok(None),
        ValueRef::Text(bytes) => {
            let s = String::from_utf8_lossy(bytes).trim().to_string();
            if s.is_empty() {
                Ok(None)
            } else {
                Ok(Some(s))
            }
        }
        ValueRef::Integer(i) => Ok(Some(i.to_string())),
        ValueRef::Real(r) => Ok(Some(r.to_string())),
        ValueRef::Blob(_) => Ok(None),
    }
}

pub(super) fn read_bool_flag(row: &rusqlite::Row<'_>, idx: usize, default: bool) -> rusqlite::Result<bool> {
    match row.get_ref(idx)? {
        ValueRef::Null => Ok(default),
        ValueRef::Integer(i) => Ok(i != 0),
        ValueRef::Text(bytes) => {
            let s = String::from_utf8_lossy(bytes).trim().to_ascii_lowercase();
            Ok(matches!(s.as_str(), "1" | "true" | "yes"))
        }
        _ => Ok(default),
    }
}

pub(super) fn read_opt_f64(row: &rusqlite::Row<'_>, idx: usize) -> rusqlite::Result<Option<f64>> {
    match row.get_ref(idx)? {
        ValueRef::Null => Ok(None),
        ValueRef::Real(v) => Ok(Some(v)),
        ValueRef::Integer(i) => Ok(Some(i as f64)),
        ValueRef::Text(bytes) => {
            let s = String::from_utf8_lossy(bytes);
            Ok(s.trim().parse::<f64>().ok())
        }
        ValueRef::Blob(_) => Ok(None),
    }
}

pub(super) fn sha256_hex(input: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(input.as_bytes());
    let digest = hasher.finalize();
    let mut hex = String::with_capacity(digest.len() * 2);
    for byte in digest {
        use std::fmt::Write;
        let _ = write!(&mut hex, "{byte:02x}");
    }
    hex
}

pub(super) fn is_supported_image_path(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase())
        .is_some_and(|e| SUPPORTED_IMAGE_EXTS.contains(&e.as_str()))
}

pub(super) fn system_time_to_rfc3339(time: std::time::SystemTime) -> String {
    let dt: DateTime<Utc> = time.into();
    dt.to_rfc3339()
}

// ============================================================================
// Safe relative path resolution inside PhotoVault
// ============================================================================

#[derive(Debug, Clone)]
pub(in crate::vault::legacy_import) enum ResolvedLegacyFile {
    Present {
        absolute_path: PathBuf,
        size_bytes: u64,
        mtime_iso: Option<String>,
    },
    Missing,
    UnsafePath(String),
}

pub(in crate::vault::legacy_import) fn resolve_legacy_relative_file(
    photo_vault_dir: &Path,
    relative_path: &str,
) -> ResolvedLegacyFile {
    let trimmed = relative_path.trim();
    if trimmed.is_empty()
        || trimmed.contains('\0')
        || trimmed.contains('\\')
        || trimmed.starts_with('/')
    {
        return ResolvedLegacyFile::UnsafePath(format!(
            "Invalid or non-relative legacy media path: '{relative_path}'"
        ));
    }

    let rel = Path::new(trimmed);
    let mut components = Vec::new();
    for comp in rel.components() {
        match comp {
            Component::Normal(seg) => {
                let s = seg.to_string_lossy();
                if s.is_empty() || s == "." || s == ".." {
                    return ResolvedLegacyFile::UnsafePath(format!(
                        "Unsafe path segment in legacy media path: '{relative_path}'"
                    ));
                }
                components.push(seg);
            }
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                return ResolvedLegacyFile::UnsafePath(format!(
                    "Path traversal rejected for legacy media path: '{relative_path}'"
                ));
            }
        }
    }
    if components.is_empty() {
        return ResolvedLegacyFile::UnsafePath(format!(
            "Empty legacy media path: '{relative_path}'"
        ));
    }

    let Ok(canon_root) = fs::canonicalize(photo_vault_dir) else {
        return ResolvedLegacyFile::Missing;
    };

    let mut cur = photo_vault_dir.to_path_buf();
    for seg in &components {
        cur.push(seg);
        match fs::symlink_metadata(&cur) {
            Ok(meta) => {
                if meta.file_type().is_symlink() {
                    return ResolvedLegacyFile::UnsafePath(format!(
                        "Symlink rejected in legacy media path: '{relative_path}'"
                    ));
                }
            }
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                return ResolvedLegacyFile::Missing;
            }
            Err(err) => {
                return ResolvedLegacyFile::UnsafePath(format!(
                    "Unable to inspect legacy media path '{relative_path}': {err}"
                ));
            }
        }
    }

    let Ok(meta) = fs::symlink_metadata(&cur) else {
        return ResolvedLegacyFile::Missing;
    };
    if !meta.is_file() {
        return ResolvedLegacyFile::Missing;
    }

    let Ok(canon_file) = fs::canonicalize(&cur) else {
        return ResolvedLegacyFile::Missing;
    };
    if !canon_file.starts_with(&canon_root) || canon_file == canon_root {
        return ResolvedLegacyFile::UnsafePath(format!(
            "Legacy media path escapes PhotoVault root: '{relative_path}'"
        ));
    }

    let mtime_iso = meta.modified().ok().map(system_time_to_rfc3339);
    ResolvedLegacyFile::Present {
        absolute_path: canon_file,
        size_bytes: meta.len(),
        mtime_iso,
    }
}
