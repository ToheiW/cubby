use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Component, Path, PathBuf};

use chrono::{DateTime, Utc};
use rusqlite::types::ValueRef;
use rusqlite::{Connection, OptionalExtension};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::vault::classroom_roster::{DEFAULT_COVERAGE_RADAR_TARGET, DEFAULT_STUDENT_AVATAR_COLOR};
use crate::vault::fieldnotes::DEFAULT_LEARNING_DOMAIN_COLOR;
use crate::vault::legacy_import::{LegacyImportInput, LegacyImportWarning, LegacyImportWarningKind};
use crate::vault::VaultError;

const SUPPORTED_IMAGE_EXTS: &[&str] = &[
    "jpg", "jpeg", "png", "webp", "heic", "heif", "gif", "bmp", "tif", "tiff",
];

/// Private temporary directory that is automatically removed on drop.
struct TempDirGuard {
    path: PathBuf,
}

impl TempDirGuard {
    fn new() -> Result<Self, VaultError> {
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

    fn path(&self) -> &Path {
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

fn open_wal_safe_copy(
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

fn list_tables(conn: &Connection) -> Result<HashSet<String>, VaultError> {
    let mut stmt = conn.prepare("SELECT name FROM sqlite_master WHERE type = 'table'")?;
    let rows = stmt.query_map([], |row| row.get::<_, String>(0))?;
    let mut out = HashSet::new();
    for r in rows {
        out.insert(r?);
    }
    Ok(out)
}

fn table_columns(conn: &Connection, table: &str) -> Result<HashSet<String>, VaultError> {
    let sql = format!("PRAGMA table_info(\"{}\")", table.replace('"', "\"\""));
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map([], |row| row.get::<_, String>(1))?;
    let mut cols = HashSet::new();
    for r in rows {
        cols.insert(r?);
    }
    Ok(cols)
}

fn read_id_as_string(row: &rusqlite::Row<'_>, idx: usize) -> rusqlite::Result<String> {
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

fn read_opt_id_as_string(row: &rusqlite::Row<'_>, idx: usize) -> rusqlite::Result<Option<String>> {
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

fn read_opt_text(row: &rusqlite::Row<'_>, idx: usize) -> rusqlite::Result<Option<String>> {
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

fn read_bool_flag(row: &rusqlite::Row<'_>, idx: usize, default: bool) -> rusqlite::Result<bool> {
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

fn read_opt_f64(row: &rusqlite::Row<'_>, idx: usize) -> rusqlite::Result<Option<f64>> {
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

fn sha256_hex(input: &str) -> String {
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

fn is_supported_image_path(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase())
        .is_some_and(|e| SUPPORTED_IMAGE_EXTS.contains(&e.as_str()))
}

fn system_time_to_rfc3339(time: std::time::SystemTime) -> String {
    let dt: DateTime<Utc> = time.into();
    dt.to_rfc3339()
}

// ============================================================================
// Safe relative path resolution inside PhotoVault
// ============================================================================

#[derive(Debug, Clone)]
pub(super) enum ResolvedLegacyFile {
    Present {
        absolute_path: PathBuf,
        size_bytes: u64,
        mtime_iso: Option<String>,
    },
    Missing,
    UnsafePath(String),
}

pub(super) fn resolve_legacy_relative_file(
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

// ============================================================================
// Loaded FieldNotes Data Model
// ============================================================================

#[derive(Debug, Clone)]
pub(super) struct LegacyFieldNotesClass {
    pub id: String,
    pub name: String,
    pub academic_year: Option<String>,
    pub archived: bool,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone)]
pub(super) struct LegacyFieldNotesStudent {
    pub id: String,
    pub class_id: String,
    pub full_name: String,
    pub short_name: String,
    pub nickname: Option<String>,
    pub pronouns: Option<String>,
    pub avatar_color: String,
    pub active: bool,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone)]
pub(super) struct LegacyFieldNotesDomain {
    pub id: String,
    pub name: String,
    pub color_token: String,
    pub created_at: String,
}

#[derive(Debug, Clone)]
pub(super) struct LegacyFieldNotesObservation {
    pub id: String,
    pub class_id: String,
    pub raw_text: String,
    pub is_quote: bool,
    pub is_milestone: bool,
    pub starred: bool,
    pub context_text: Option<String>,
    pub observed_at: String,
    pub created_at: String,
    pub updated_at: String,
    pub student_ids: Vec<String>,
    pub domain_ids: Vec<String>,
}

#[derive(Debug, Clone)]
pub(super) struct LegacyFieldNotesInboxItem {
    pub id: String,
    pub class_id: String,
    pub raw_text: String,
    pub source: String,
    pub captured_at: String,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone)]
pub(super) struct LegacyFieldNotesReport {
    pub id: String,
    pub student_id: String,
    pub month: String,
    pub status: String,
    pub draft_text: String,
    pub teacher_edited: bool,
    pub created_at: String,
    pub updated_at: String,
    pub observation_ids: Vec<String>,
}

#[derive(Debug, Clone)]
pub(super) struct LegacyFieldNotesCollationGroup {
    pub id: String,
    pub student_id: String,
    pub month: String,
    pub group_type: String,
    pub summary_text: Option<String>,
    pub teacher_edited: bool,
    pub created_at: String,
    pub updated_at: String,
    pub observation_ids: Vec<String>,
}

#[derive(Debug, Clone)]
pub(super) struct LegacyFieldNotesCollationOverride {
    pub student_id: String,
    pub month: String,
    pub observation_id: String,
}

#[derive(Debug, Clone)]
pub(super) struct LoadedFieldNotes {
    pub fingerprint: String,
    pub coverage_radar_target: i64,
    pub active_class_id: String,
    pub classes: Vec<LegacyFieldNotesClass>,
    pub students: Vec<LegacyFieldNotesStudent>,
    pub domains: Vec<LegacyFieldNotesDomain>,
    pub observations: Vec<LegacyFieldNotesObservation>,
    pub unsorted_notes: Vec<LegacyFieldNotesInboxItem>,
    pub reports: Vec<LegacyFieldNotesReport>,
    pub collation_groups: Vec<LegacyFieldNotesCollationGroup>,
    pub collation_overrides: Vec<LegacyFieldNotesCollationOverride>,
}

// ============================================================================
// Loaded Photo Coverage Data Model (NEVER reads faces.embedding!)
// ============================================================================

#[derive(Debug, Clone)]
pub(super) struct LegacyPhotoSemester {
    pub id: String,
    pub name: String,
    pub start_date: Option<String>,
    pub end_date: Option<String>,
    pub archived: bool,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone)]
pub(super) struct LegacyPhotoStudent {
    pub id: String,
    pub name: String,
    pub picture_path: Option<String>,
    pub face_consent: bool,
    pub active: bool,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone)]
pub(super) struct LegacyPhotoActivity {
    pub id: String,
    pub semester_id: String,
    pub name: String,
    pub description: Option<String>,
    pub date: String,
    pub category_name: Option<String>,
    pub picture_path: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone)]
pub(super) struct LegacyPhotoRosterRow {
    pub activity_id: String,
    pub student_id: String,
    pub photo_count: i64,
}

#[derive(Debug, Clone)]
pub(super) struct LegacyPhotoRecord {
    pub id: String,
    pub activity_id: Option<String>,
    pub relative_path: String,
    pub original_filename: String,
    pub content_hash: Option<String>,
    pub captured_at: Option<String>,
    pub created_at: Option<String>,
    pub updated_at: Option<String>,
}

#[derive(Debug, Clone)]
pub(super) struct LegacyFaceRow {
    pub id: String,
    pub photo_id: Option<String>,
    pub student_id: Option<String>,
    pub source_path: Option<String>,
    pub box_x: Option<f64>,
    pub box_y: Option<f64>,
    pub box_w: Option<f64>,
    pub box_h: Option<f64>,
    pub dismissed: bool,
    pub created_at: String,
}

#[derive(Debug, Clone)]
pub(super) struct LegacyPhotoTagRow {
    pub photo_id: String,
    pub student_id: String,
    pub source: String,
    pub face_id: Option<String>,
    pub direct_box: Option<(f64, f64, f64, f64)>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone)]
pub(super) struct LegacyFaceReferenceRow {
    pub legacy_key: String,
    pub student_id: String,
    pub face_id: String,
    pub added_at: String,
}

#[derive(Debug, Clone)]
pub(super) struct LegacyFaceRejectionRow {
    pub legacy_key: String,
    pub face_id: String,
    pub student_id: String,
    pub created_at: String,
}

#[derive(Debug, Clone)]
pub(super) struct LegacyReportSelectionRow {
    pub student_id: String,
    pub photo_id: String,
    pub created_at: String,
}

#[derive(Debug, Clone)]
pub(super) struct LegacyReportDoneRow {
    pub student_id: String,
    pub semester_id: String,
    pub signed_off_at: String,
}

#[derive(Debug, Clone)]
pub(super) struct LegacyReportNoticeRow {
    pub id: String,
    pub message: String,
    pub created_at: String,
}

#[derive(Debug, Clone)]
pub(super) struct LegacyInboxImage {
    pub relative_path: String,
    pub absolute_path: PathBuf,
    pub filename: String,
    pub size_bytes: u64,
    pub mtime_iso: Option<String>,
}

#[derive(Debug, Clone)]
pub(super) struct LoadedPhotoCoverage {
    pub photo_vault_dir: PathBuf,
    pub fingerprint: String,
    pub semesters: Vec<LegacyPhotoSemester>,
    pub students: Vec<LegacyPhotoStudent>,
    pub activities: Vec<LegacyPhotoActivity>,
    pub roster: Vec<LegacyPhotoRosterRow>,
    pub photos: Vec<LegacyPhotoRecord>,
    pub faces: HashMap<String, LegacyFaceRow>,
    pub faces_ordered: Vec<LegacyFaceRow>,
    pub photo_tags: Vec<LegacyPhotoTagRow>,
    pub face_references: Vec<LegacyFaceReferenceRow>,
    pub face_rejections: Vec<LegacyFaceRejectionRow>,
    pub report_selections: Vec<LegacyReportSelectionRow>,
    pub report_done: Vec<LegacyReportDoneRow>,
    pub report_notices: Vec<LegacyReportNoticeRow>,
    pub inbox_images: Vec<LegacyInboxImage>,
    pub inbox_warnings: Vec<LegacyImportWarning>,
}

pub(super) struct LoadedLegacySources {
    pub fieldnotes: Option<LoadedFieldNotes>,
    pub photo_coverage: Option<LoadedPhotoCoverage>,
}

pub(super) fn load_legacy_sources(
    input: &LegacyImportInput,
) -> Result<LoadedLegacySources, VaultError> {
    if input.fieldnotes_db_path.is_none() && input.photo_vault_dir.is_none() {
        return Err(VaultError::Validation(
            "Select at least one legacy source (FieldNotes database or Photo Coverage folder)."
                .to_string(),
        ));
    }

    let temp_guard = TempDirGuard::new()?;

    let fieldnotes = if let Some(ref db_path) = input.fieldnotes_db_path {
        Some(read_fieldnotes(db_path, temp_guard.path())?)
    } else {
        None
    };

    let photo_coverage = if let Some(ref dir_path) = input.photo_vault_dir {
        Some(read_photo_coverage(dir_path, temp_guard.path())?)
    } else {
        None
    };

    Ok(LoadedLegacySources {
        fieldnotes,
        photo_coverage,
    })
}

// ============================================================================
// FieldNotes Reader
// ============================================================================

fn read_fieldnotes(db_path: &Path, temp_dir: &Path) -> Result<LoadedFieldNotes, VaultError> {
    let conn = open_wal_safe_copy(db_path, temp_dir, "fieldnotes")?;
    let tables = list_tables(&conn)?;

    // Reject Cubby Vault DBs cleanly
    if tables.contains("sync_meta") || tables.contains("schema_migrations") && tables.contains("unsorted_notes") {
        return Err(VaultError::Validation(format!(
            "'{}' is a Cubby Vault database, not a standalone FieldNotes database.",
            db_path.display()
        )));
    }

    for required in ["classes", "students", "observations"] {
        if !tables.contains(required) {
            return Err(VaultError::Validation(format!(
                "'{}' is not a valid standalone FieldNotes database (missing '{}' table).",
                db_path.display(),
                required
            )));
        }
    }

    let student_cols = table_columns(&conn, "students")?;
    if !student_cols.contains("class_id") {
        return Err(VaultError::Validation(format!(
            "'{}' is not a valid standalone FieldNotes database (students table missing 'class_id').",
            db_path.display()
        )));
    }

    let now = Utc::now().to_rfc3339();

    // 1. app_settings: coverage_radar_target & active_class_id
    let mut coverage_radar_target = DEFAULT_COVERAGE_RADAR_TARGET;
    let mut settings_active_class_id: Option<String> = None;
    if tables.contains("app_settings") {
        let cols = table_columns(&conn, "app_settings")?;
        if cols.contains("key") && cols.contains("value") {
            if let Some(raw_val) = conn
                .query_row(
                    "SELECT value FROM app_settings WHERE key = 'coverage_radar_target' LIMIT 1",
                    [],
                    |r| read_opt_text(r, 0),
                )
                .optional()?
                .flatten()
            {
                if let Ok(parsed) = raw_val.parse::<i64>() {
                    if parsed >= 1 {
                        coverage_radar_target = parsed;
                    }
                }
            }
            settings_active_class_id = conn
                .query_row(
                    "SELECT value FROM app_settings WHERE key = 'active_class_id' LIMIT 1",
                    [],
                    |r| read_opt_text(r, 0),
                )
                .optional()?
                .flatten();
        } else {
            if cols.contains("coverage_radar_target") {
                if let Some(raw_val) = conn
                    .query_row(
                        "SELECT coverage_radar_target FROM app_settings LIMIT 1",
                        [],
                        |r| read_opt_text(r, 0),
                    )
                    .optional()?
                    .flatten()
                {
                    if let Ok(parsed) = raw_val.parse::<i64>() {
                        if parsed >= 1 {
                            coverage_radar_target = parsed;
                        }
                    }
                }
            }
            if cols.contains("active_class_id") {
                settings_active_class_id = conn
                    .query_row("SELECT active_class_id FROM app_settings LIMIT 1", [], |r| {
                        read_opt_id_as_string(r, 0)
                    })
                    .optional()?
                    .flatten();
            }
        }
    }

    // 2. classes
    let class_cols = table_columns(&conn, "classes")?;
    let academic_year_expr = if class_cols.contains("academic_year") {
        "academic_year"
    } else {
        "NULL"
    };
    let archived_expr = if class_cols.contains("archived") {
        "archived"
    } else if class_cols.contains("is_archived") {
        "is_archived"
    } else {
        "0"
    };
    let created_expr = if class_cols.contains("created_at") {
        "created_at"
    } else {
        "NULL"
    };
    let updated_expr = if class_cols.contains("updated_at") {
        "updated_at"
    } else {
        created_expr
    };
    let is_active_expr = if class_cols.contains("is_active") {
        "is_active"
    } else {
        "0"
    };

    let mut classes = Vec::new();
    let mut raw_class_keys: Vec<(String, String)> = Vec::new();
    let mut active_marked_class_id: Option<String> = None;
    {
        let sql = format!(
            "SELECT id, name, {academic_year_expr}, {archived_expr}, {created_expr}, {updated_expr}, {is_active_expr}
             FROM classes
             ORDER BY id ASC"
        );
        let mut stmt = conn.prepare(&sql)?;
        let rows = stmt.query_map([], |row| {
            let id = read_id_as_string(row, 0)?;
            let name = read_opt_text(row, 1)?.unwrap_or_else(|| format!("Class {id}"));
            let academic_year = read_opt_text(row, 2)?;
            let archived = read_bool_flag(row, 3, false)?;
            let raw_created_at = read_opt_text(row, 4)?;
            let created_at = raw_created_at.clone().unwrap_or_else(|| now.clone());
            let updated_at = read_opt_text(row, 5)?.unwrap_or_else(|| created_at.clone());
            let is_active = read_bool_flag(row, 6, false)?;
            Ok((
                LegacyFieldNotesClass {
                    id,
                    name,
                    academic_year,
                    archived,
                    created_at,
                    updated_at,
                },
                is_active,
                raw_created_at.unwrap_or_default(),
            ))
        })?;
        for r in rows {
            let (cls, is_active, raw_created_at) = r?;
            if is_active && active_marked_class_id.is_none() {
                active_marked_class_id = Some(cls.id.clone());
            }
            raw_class_keys.push((cls.name.trim().to_ascii_lowercase(), raw_created_at));
            classes.push(cls);
        }
    }

    if classes.is_empty() {
        return Err(VaultError::Validation(format!(
            "FieldNotes database '{}' contains no classes to import.",
            db_path.display()
        )));
    }

    let active_class_id = settings_active_class_id
        .filter(|id| classes.iter().any(|c| &c.id == id))
        .or_else(|| active_marked_class_id.filter(|id| classes.iter().any(|c| &c.id == id)))
        .or_else(|| classes.iter().find(|c| !c.archived).map(|c| c.id.clone()))
        .unwrap_or_else(|| classes[0].id.clone());

    // 3. students
    let full_name_expr = if student_cols.contains("full_name") {
        "full_name"
    } else if student_cols.contains("name") {
        "name"
    } else {
        "short_name"
    };
    let short_name_expr = if student_cols.contains("short_name") {
        "short_name"
    } else {
        full_name_expr
    };
    let nickname_expr = if student_cols.contains("nickname") {
        "nickname"
    } else {
        "NULL"
    };
    let pronouns_expr = if student_cols.contains("pronouns") {
        "pronouns"
    } else {
        "NULL"
    };
    let avatar_color_expr = if student_cols.contains("avatar_color") {
        "avatar_color"
    } else {
        "NULL"
    };
    let active_expr = if student_cols.contains("active") {
        "active"
    } else {
        "1"
    };
    let st_created_expr = if student_cols.contains("created_at") {
        "created_at"
    } else {
        "NULL"
    };
    let st_updated_expr = if student_cols.contains("updated_at") {
        "updated_at"
    } else {
        st_created_expr
    };

    let mut students = Vec::new();
    let mut raw_student_created_ats: Vec<String> = Vec::new();
    {
        let sql = format!(
            "SELECT id, class_id, {full_name_expr}, {short_name_expr}, {nickname_expr},
                    {pronouns_expr}, {avatar_color_expr}, {active_expr}, {st_created_expr}, {st_updated_expr}
             FROM students
             ORDER BY id ASC"
        );
        let mut stmt = conn.prepare(&sql)?;
        let rows = stmt.query_map([], |row| {
            let id = read_id_as_string(row, 0)?;
            let class_id = read_id_as_string(row, 1)?;
            let full_name = read_opt_text(row, 2)?.unwrap_or_else(|| format!("Student {id}"));
            let short_name = read_opt_text(row, 3)?.unwrap_or_else(|| full_name.clone());
            let nickname = read_opt_text(row, 4)?;
            let pronouns = read_opt_text(row, 5)?;
            let avatar_color = read_opt_text(row, 6)?
                .unwrap_or_else(|| DEFAULT_STUDENT_AVATAR_COLOR.to_string());
            let active = read_bool_flag(row, 7, true)?;
            let raw_created_at = read_opt_text(row, 8)?;
            let created_at = raw_created_at.clone().unwrap_or_else(|| now.clone());
            let updated_at = read_opt_text(row, 9)?.unwrap_or_else(|| created_at.clone());
            Ok((
                LegacyFieldNotesStudent {
                    id,
                    class_id,
                    full_name,
                    short_name,
                    nickname,
                    pronouns,
                    avatar_color,
                    active,
                    created_at,
                    updated_at,
                },
                raw_created_at.unwrap_or_default(),
            ))
        })?;
        for r in rows {
            let (stu, raw_created_at) = r?;
            raw_student_created_ats.push(raw_created_at);
            students.push(stu);
        }
    }

    // 4. domain_tags
    let mut domains = Vec::new();
    if tables.contains("domain_tags") {
        let cols = table_columns(&conn, "domain_tags")?;
        let color_expr = if cols.contains("color_token") {
            "color_token"
        } else if cols.contains("color") {
            "color"
        } else {
            "NULL"
        };
        let created_expr = if cols.contains("created_at") {
            "created_at"
        } else {
            "NULL"
        };
        let sql = format!(
            "SELECT id, name, {color_expr}, {created_expr} FROM domain_tags ORDER BY id ASC"
        );
        let mut stmt = conn.prepare(&sql)?;
        let rows = stmt.query_map([], |row| {
            let id = read_id_as_string(row, 0)?;
            let name = read_opt_text(row, 1)?.unwrap_or_default();
            let color_token = read_opt_text(row, 2)?
                .unwrap_or_else(|| DEFAULT_LEARNING_DOMAIN_COLOR.to_string());
            let created_at = read_opt_text(row, 3)?.unwrap_or_else(|| now.clone());
            Ok(LegacyFieldNotesDomain {
                id,
                name,
                color_token,
                created_at,
            })
        })?;
        for r in rows {
            let dom = r?;
            if !dom.name.is_empty() {
                domains.push(dom);
            }
        }
    }

    // 5. observation links
    let mut obs_students_map: HashMap<String, Vec<String>> = HashMap::new();
    if tables.contains("observation_students") {
        let mut stmt = conn.prepare(
            "SELECT observation_id, student_id FROM observation_students ORDER BY observation_id, student_id",
        )?;
        let rows = stmt.query_map([], |row| {
            Ok((read_id_as_string(row, 0)?, read_id_as_string(row, 1)?))
        })?;
        for r in rows {
            let (obs_id, stu_id) = r?;
            obs_students_map.entry(obs_id).or_default().push(stu_id);
        }
    }

    let mut obs_domains_map: HashMap<String, Vec<String>> = HashMap::new();
    if tables.contains("observation_domains") {
        let cols = table_columns(&conn, "observation_domains")?;
        let dom_col = if cols.contains("domain_id") {
            "domain_id"
        } else if cols.contains("domain_tag_id") {
            "domain_tag_id"
        } else {
            "domain_id"
        };
        let sql = format!(
            "SELECT observation_id, {dom_col} FROM observation_domains ORDER BY observation_id, {dom_col}"
        );
        let mut stmt = conn.prepare(&sql)?;
        let rows = stmt.query_map([], |row| {
            Ok((read_id_as_string(row, 0)?, read_id_as_string(row, 1)?))
        })?;
        for r in rows {
            let (obs_id, dom_id) = r?;
            obs_domains_map.entry(obs_id).or_default().push(dom_id);
        }
    }

    // 6. observations
    let obs_cols = table_columns(&conn, "observations")?;
    let obs_class_expr = if obs_cols.contains("class_id") {
        "class_id"
    } else {
        "NULL"
    };
    let is_quote_expr = if obs_cols.contains("is_quote") {
        "is_quote"
    } else {
        "0"
    };
    let is_milestone_expr = if obs_cols.contains("is_milestone") {
        "is_milestone"
    } else {
        "0"
    };
    let starred_expr = if obs_cols.contains("starred") {
        "starred"
    } else {
        "0"
    };
    let context_expr = if obs_cols.contains("context_text") {
        "context_text"
    } else {
        "NULL"
    };
    let observed_expr = if obs_cols.contains("observed_at") {
        "observed_at"
    } else if obs_cols.contains("created_at") {
        "created_at"
    } else {
        "NULL"
    };
    let obs_created_expr = if obs_cols.contains("created_at") {
        "created_at"
    } else {
        observed_expr
    };
    let obs_updated_expr = if obs_cols.contains("updated_at") {
        "updated_at"
    } else {
        obs_created_expr
    };

    let mut observations = Vec::new();
    let mut raw_obs_observed_ats: Vec<String> = Vec::new();
    {
        let sql = format!(
            "SELECT id, {obs_class_expr}, raw_text, {is_quote_expr}, {is_milestone_expr},
                    {starred_expr}, {context_expr}, {observed_expr}, {obs_created_expr}, {obs_updated_expr}
             FROM observations
             ORDER BY id ASC"
        );
        let mut stmt = conn.prepare(&sql)?;
        let rows = stmt.query_map([], |row| {
            let id = read_id_as_string(row, 0)?;
            let class_id =
                read_opt_id_as_string(row, 1)?.unwrap_or_else(|| active_class_id.clone());
            let raw_text: String = row.get::<_, Option<String>>(2)?.unwrap_or_default();
            let is_quote = read_bool_flag(row, 3, false)?;
            let is_milestone = read_bool_flag(row, 4, false)?;
            let starred = read_bool_flag(row, 5, false)?;
            let context_text = read_opt_text(row, 6)?;
            let raw_observed_at = read_opt_text(row, 7)?;
            let observed_at = raw_observed_at.clone().unwrap_or_else(|| now.clone());
            let created_at = read_opt_text(row, 8)?.unwrap_or_else(|| observed_at.clone());
            let updated_at = read_opt_text(row, 9)?.unwrap_or_else(|| created_at.clone());
            let student_ids = obs_students_map.remove(&id).unwrap_or_default();
            let domain_ids = obs_domains_map.remove(&id).unwrap_or_default();
            Ok((
                LegacyFieldNotesObservation {
                    id,
                    class_id,
                    raw_text,
                    is_quote,
                    is_milestone,
                    starred,
                    context_text,
                    observed_at,
                    created_at,
                    updated_at,
                    student_ids,
                    domain_ids,
                },
                raw_observed_at.unwrap_or_default(),
            ))
        })?;
        for r in rows {
            let (obs, raw_observed_at) = r?;
            raw_obs_observed_ats.push(raw_observed_at);
            observations.push(obs);
        }
    }

    // 7. inbox_items (ONLY unresolved: resolved_at IS NULL)
    let mut unsorted_notes = Vec::new();
    if tables.contains("inbox_items") {
        let cols = table_columns(&conn, "inbox_items")?;
        let class_expr = if cols.contains("class_id") {
            "class_id"
        } else {
            "NULL"
        };
        let source_expr = if cols.contains("source") {
            "source"
        } else {
            "'quick_capture'"
        };
        let captured_expr = if cols.contains("captured_at") {
            "captured_at"
        } else if cols.contains("created_at") {
            "created_at"
        } else {
            "NULL"
        };
        let created_expr = if cols.contains("created_at") {
            "created_at"
        } else {
            captured_expr
        };
        let updated_expr = if cols.contains("updated_at") {
            "updated_at"
        } else {
            created_expr
        };
        let where_clause = if cols.contains("resolved_at") {
            "WHERE resolved_at IS NULL"
        } else {
            ""
        };
        let sql = format!(
            "SELECT id, {class_expr}, raw_text, {source_expr}, {captured_expr}, {created_expr}, {updated_expr}
             FROM inbox_items
             {where_clause}
             ORDER BY id ASC"
        );
        let mut stmt = conn.prepare(&sql)?;
        let rows = stmt.query_map([], |row| {
            let id = read_id_as_string(row, 0)?;
            let class_id =
                read_opt_id_as_string(row, 1)?.unwrap_or_else(|| active_class_id.clone());
            let raw_text: String = row.get::<_, Option<String>>(2)?.unwrap_or_default();
            let raw_source = read_opt_text(row, 3)?.unwrap_or_else(|| "quick_capture".to_string());
            let source = match raw_source.as_str() {
                "quick_capture" | "manual_paste" | "mcp" => raw_source,
                _ => "quick_capture".to_string(),
            };
            let captured_at = read_opt_text(row, 4)?.unwrap_or_else(|| now.clone());
            let created_at = read_opt_text(row, 5)?.unwrap_or_else(|| captured_at.clone());
            let updated_at = read_opt_text(row, 6)?.unwrap_or_else(|| created_at.clone());
            Ok(LegacyFieldNotesInboxItem {
                id,
                class_id,
                raw_text,
                source,
                captured_at,
                created_at,
                updated_at,
            })
        })?;
        for r in rows {
            unsorted_notes.push(r?);
        }
    }

    // 8. reports + report_observations
    let mut report_obs_map: HashMap<String, Vec<String>> = HashMap::new();
    if tables.contains("report_observations") {
        let mut stmt = conn.prepare(
            "SELECT report_id, observation_id FROM report_observations ORDER BY report_id, observation_id",
        )?;
        let rows = stmt.query_map([], |row| {
            Ok((read_id_as_string(row, 0)?, read_id_as_string(row, 1)?))
        })?;
        for r in rows {
            let (rep_id, obs_id) = r?;
            report_obs_map.entry(rep_id).or_default().push(obs_id);
        }
    }

    let mut reports = Vec::new();
    if tables.contains("reports") {
        let cols = table_columns(&conn, "reports")?;
        let status_expr = if cols.contains("status") {
            "status"
        } else {
            "'todo'"
        };
        let draft_expr = if cols.contains("draft_text") {
            "draft_text"
        } else {
            "''"
        };
        let edited_expr = if cols.contains("teacher_edited") {
            "teacher_edited"
        } else {
            "0"
        };
        let created_expr = if cols.contains("created_at") {
            "created_at"
        } else if cols.contains("updated_at") {
            "updated_at"
        } else {
            "NULL"
        };
        let updated_expr = if cols.contains("updated_at") {
            "updated_at"
        } else {
            created_expr
        };
        let sql = format!(
            "SELECT id, student_id, month, {status_expr}, {draft_expr}, {edited_expr}, {created_expr}, {updated_expr}
             FROM reports
             ORDER BY id ASC"
        );
        let mut stmt = conn.prepare(&sql)?;
        let rows = stmt.query_map([], |row| {
            let id = read_id_as_string(row, 0)?;
            let student_id = read_id_as_string(row, 1)?;
            let month = read_opt_text(row, 2)?.unwrap_or_default();
            let raw_status = read_opt_text(row, 3)?.unwrap_or_else(|| "todo".to_string());
            let status = match raw_status.as_str() {
                "todo" | "draft" | "done" => raw_status,
                _ => "todo".to_string(),
            };
            let draft_text: String = row.get::<_, Option<String>>(4)?.unwrap_or_default();
            let teacher_edited = read_bool_flag(row, 5, false)?;
            let created_at = read_opt_text(row, 6)?.unwrap_or_else(|| now.clone());
            let updated_at = read_opt_text(row, 7)?.unwrap_or_else(|| created_at.clone());
            let observation_ids = report_obs_map.remove(&id).unwrap_or_default();
            Ok(LegacyFieldNotesReport {
                id,
                student_id,
                month,
                status,
                draft_text,
                teacher_edited,
                created_at,
                updated_at,
                observation_ids,
            })
        })?;
        for r in rows {
            reports.push(r?);
        }
    }

    // 9. collation_groups + collation_group_observations
    let mut cg_obs_map: HashMap<String, Vec<String>> = HashMap::new();
    if tables.contains("collation_group_observations") {
        let cols = table_columns(&conn, "collation_group_observations")?;
        let group_col = if cols.contains("group_id") {
            "group_id"
        } else {
            "collation_group_id"
        };
        let sql = format!(
            "SELECT {group_col}, observation_id FROM collation_group_observations ORDER BY {group_col}, observation_id"
        );
        let mut stmt = conn.prepare(&sql)?;
        let rows = stmt.query_map([], |row| {
            Ok((read_id_as_string(row, 0)?, read_id_as_string(row, 1)?))
        })?;
        for r in rows {
            let (grp_id, obs_id) = r?;
            cg_obs_map.entry(grp_id).or_default().push(obs_id);
        }
    }

    let mut collation_groups = Vec::new();
    if tables.contains("collation_groups") {
        let cols = table_columns(&conn, "collation_groups")?;
        let summary_expr = if cols.contains("summary_text") {
            "summary_text"
        } else {
            "NULL"
        };
        let edited_expr = if cols.contains("teacher_edited") {
            "teacher_edited"
        } else {
            "0"
        };
        let created_expr = if cols.contains("created_at") {
            "created_at"
        } else {
            "NULL"
        };
        let updated_expr = if cols.contains("updated_at") {
            "updated_at"
        } else {
            created_expr
        };
        let sql = format!(
            "SELECT id, student_id, month, group_type, {summary_expr}, {edited_expr}, {created_expr}, {updated_expr}
             FROM collation_groups
             ORDER BY id ASC"
        );
        let mut stmt = conn.prepare(&sql)?;
        let rows = stmt.query_map([], |row| {
            let id = read_id_as_string(row, 0)?;
            let student_id = read_id_as_string(row, 1)?;
            let month = read_opt_text(row, 2)?.unwrap_or_default();
            let raw_type = read_opt_text(row, 3)?.unwrap_or_else(|| "progression".to_string());
            let group_type = match raw_type.as_str() {
                "progression" | "duplicate_cluster" => raw_type,
                _ => "progression".to_string(),
            };
            let summary_text = read_opt_text(row, 4)?;
            let teacher_edited = read_bool_flag(row, 5, false)?;
            let created_at = read_opt_text(row, 6)?.unwrap_or_else(|| now.clone());
            let updated_at = read_opt_text(row, 7)?.unwrap_or_else(|| created_at.clone());
            let observation_ids = cg_obs_map.remove(&id).unwrap_or_default();
            Ok(LegacyFieldNotesCollationGroup {
                id,
                student_id,
                month,
                group_type,
                summary_text,
                teacher_edited,
                created_at,
                updated_at,
                observation_ids,
            })
        })?;
        for r in rows {
            collation_groups.push(r?);
        }
    }

    // 10. collation_observation_overrides
    let mut collation_overrides = Vec::new();
    if tables.contains("collation_observation_overrides") {
        let mut stmt = conn.prepare(
            "SELECT student_id, month, observation_id
             FROM collation_observation_overrides
             ORDER BY student_id, month, observation_id",
        )?;
        let rows = stmt.query_map([], |row| {
            Ok(LegacyFieldNotesCollationOverride {
                student_id: read_id_as_string(row, 0)?,
                month: read_opt_text(row, 1)?.unwrap_or_default(),
                observation_id: read_id_as_string(row, 2)?,
            })
        })?;
        for r in rows {
            collation_overrides.push(r?);
        }
    }

    // Compute canonical FieldNotes fingerprint from raw nullable timestamps BEFORE fallback
    raw_class_keys.sort();
    let earliest_student_ts = raw_student_created_ats
        .iter()
        .map(String::as_str)
        .min()
        .unwrap_or("");
    let earliest_obs_ts = raw_obs_observed_ats
        .iter()
        .map(String::as_str)
        .min()
        .unwrap_or("");
    let mut fp_buf = String::from("fieldnotes-v1\n");
    for (name, created_at) in &raw_class_keys {
        fp_buf.push_str("class:");
        fp_buf.push_str(name);
        fp_buf.push('|');
        fp_buf.push_str(created_at);
        fp_buf.push('\n');
    }
    fp_buf.push_str("first_student:");
    fp_buf.push_str(earliest_student_ts);
    fp_buf.push('\n');
    fp_buf.push_str("first_obs:");
    fp_buf.push_str(earliest_obs_ts);
    fp_buf.push('\n');
    let fingerprint = sha256_hex(&fp_buf);

    Ok(LoadedFieldNotes {
        fingerprint,
        coverage_radar_target,
        active_class_id,
        classes,
        students,
        domains,
        observations,
        unsorted_notes,
        reports,
        collation_groups,
        collation_overrides,
    })
}

// ============================================================================
// Photo Coverage Reader (NEVER reads faces.embedding!)
// ============================================================================

fn read_photo_coverage(
    photo_vault_dir: &Path,
    temp_dir: &Path,
) -> Result<LoadedPhotoCoverage, VaultError> {
    if !photo_vault_dir.exists() || !photo_vault_dir.is_dir() {
        return Err(VaultError::Validation(format!(
            "Photo Coverage folder does not exist or is not a directory: {}",
            photo_vault_dir.display()
        )));
    }
    let db_path = photo_vault_dir.join("vault.db");
    if !db_path.is_file() {
        return Err(VaultError::Validation(format!(
            "Selected Photo Coverage folder is missing vault.db: {}",
            photo_vault_dir.display()
        )));
    }

    let conn = open_wal_safe_copy(&db_path, temp_dir, "photocoverage")?;
    let tables = list_tables(&conn)?;

    // Reject Cubby Vault DBs cleanly
    if tables.contains("sync_meta") || tables.contains("photo_activities") {
        return Err(VaultError::Validation(format!(
            "'{}' is a Cubby Vault, not a standalone Photo Coverage folder.",
            photo_vault_dir.display()
        )));
    }

    for required in ["semesters", "activities", "photos", "roster", "students"] {
        if !tables.contains(required) {
            return Err(VaultError::Validation(format!(
                "'{}' is not a valid standalone Photo Coverage database (missing '{}' table).",
                db_path.display(),
                required
            )));
        }
    }

    let now = Utc::now().to_rfc3339();

    // 1. categories lookup
    let mut category_names: HashMap<String, String> = HashMap::new();
    if tables.contains("categories") {
        let mut stmt = conn.prepare("SELECT id, name FROM categories ORDER BY id ASC")?;
        let rows = stmt.query_map([], |row| {
            Ok((
                read_id_as_string(row, 0)?,
                read_opt_text(row, 1)?.unwrap_or_default(),
            ))
        })?;
        for r in rows {
            let (id, name) = r?;
            if !name.is_empty() {
                category_names.insert(id, name);
            }
        }
    }

    // 2. semesters
    let sem_cols = table_columns(&conn, "semesters")?;
    let start_expr = if sem_cols.contains("start_date") {
        "start_date"
    } else {
        "NULL"
    };
    let end_expr = if sem_cols.contains("end_date") {
        "end_date"
    } else {
        "NULL"
    };
    let arch_expr = if sem_cols.contains("archived") {
        "archived"
    } else {
        "0"
    };
    let sem_created_expr = if sem_cols.contains("created_at") {
        "created_at"
    } else {
        "NULL"
    };
    let sem_updated_expr = if sem_cols.contains("updated_at") {
        "updated_at"
    } else {
        sem_created_expr
    };

    let mut semesters = Vec::new();
    {
        let sql = format!(
            "SELECT id, name, {start_expr}, {end_expr}, {arch_expr}, {sem_created_expr}, {sem_updated_expr}
             FROM semesters
             ORDER BY id ASC"
        );
        let mut stmt = conn.prepare(&sql)?;
        let rows = stmt.query_map([], |row| {
            let id = read_id_as_string(row, 0)?;
            let name = read_opt_text(row, 1)?.unwrap_or_else(|| format!("Semester {id}"));
            let start_date = read_opt_text(row, 2)?;
            let end_date = read_opt_text(row, 3)?;
            let archived = read_bool_flag(row, 4, false)?;
            let created_at = read_opt_text(row, 5)?.unwrap_or_else(|| now.clone());
            let updated_at = read_opt_text(row, 6)?.unwrap_or_else(|| created_at.clone());
            Ok(LegacyPhotoSemester {
                id,
                name,
                start_date,
                end_date,
                archived,
                created_at,
                updated_at,
            })
        })?;
        for r in rows {
            semesters.push(r?);
        }
    }

    // 3. students
    let st_cols = table_columns(&conn, "students")?;
    let name_expr = if st_cols.contains("name") {
        "name"
    } else if st_cols.contains("full_name") {
        "full_name"
    } else {
        "short_name"
    };
    let pic_expr = if st_cols.contains("picture_path") {
        "picture_path"
    } else {
        "NULL"
    };
    let consent_expr = if st_cols.contains("face_consent") {
        "face_consent"
    } else {
        "0"
    };
    let active_expr = if st_cols.contains("active") {
        "active"
    } else if st_cols.contains("archived") {
        "CASE WHEN archived = 0 THEN 1 ELSE 0 END"
    } else {
        "1"
    };
    let st_created_expr = if st_cols.contains("created_at") {
        "created_at"
    } else {
        "NULL"
    };
    let st_updated_expr = if st_cols.contains("updated_at") {
        "updated_at"
    } else {
        st_created_expr
    };

    let mut students = Vec::new();
    {
        let sql = format!(
            "SELECT id, {name_expr}, {pic_expr}, {consent_expr}, {active_expr}, {st_created_expr}, {st_updated_expr}
             FROM students
             ORDER BY id ASC"
        );
        let mut stmt = conn.prepare(&sql)?;
        let rows = stmt.query_map([], |row| {
            let id = read_id_as_string(row, 0)?;
            let name = read_opt_text(row, 1)?.unwrap_or_else(|| format!("Student {id}"));
            let picture_path = read_opt_text(row, 2)?;
            let face_consent = read_bool_flag(row, 3, false)?;
            let active = read_bool_flag(row, 4, true)?;
            let created_at = read_opt_text(row, 5)?.unwrap_or_else(|| now.clone());
            let updated_at = read_opt_text(row, 6)?.unwrap_or_else(|| created_at.clone());
            Ok(LegacyPhotoStudent {
                id,
                name,
                picture_path,
                face_consent,
                active,
                created_at,
                updated_at,
            })
        })?;
        for r in rows {
            students.push(r?);
        }
    }

    // 4. activities
    let act_cols = table_columns(&conn, "activities")?;
    let desc_expr = if act_cols.contains("description") {
        "description"
    } else {
        "NULL"
    };
    let date_expr = if act_cols.contains("date") {
        "date"
    } else if act_cols.contains("activity_date") {
        "activity_date"
    } else {
        "NULL"
    };
    let cat_id_expr = if act_cols.contains("category_id") {
        "category_id"
    } else {
        "NULL"
    };
    let cat_text_expr = if act_cols.contains("category") {
        "category"
    } else {
        "NULL"
    };
    let act_pic_expr = if act_cols.contains("picture_path") {
        "picture_path"
    } else {
        "NULL"
    };
    let act_created_expr = if act_cols.contains("created_at") {
        "created_at"
    } else {
        "NULL"
    };
    let act_updated_expr = if act_cols.contains("updated_at") {
        "updated_at"
    } else {
        act_created_expr
    };

    let mut activities = Vec::new();
    {
        let sql = format!(
            "SELECT id, semester_id, name, {desc_expr}, {date_expr}, {cat_id_expr}, {cat_text_expr},
                    {act_pic_expr}, {act_created_expr}, {act_updated_expr}
             FROM activities
             ORDER BY id ASC"
        );
        let mut stmt = conn.prepare(&sql)?;
        let rows = stmt.query_map([], |row| {
            let id = read_id_as_string(row, 0)?;
            let semester_id = read_id_as_string(row, 1)?;
            let name = read_opt_text(row, 2)?.unwrap_or_else(|| format!("Activity {id}"));
            let description = read_opt_text(row, 3)?;
            let date = read_opt_text(row, 4)?.unwrap_or_else(|| "2026-01-01".to_string());
            let cat_id = read_opt_id_as_string(row, 5)?;
            let cat_text = read_opt_text(row, 6)?;
            let category_name = cat_id
                .and_then(|cid| category_names.get(&cid).cloned())
                .or(cat_text);
            let picture_path = read_opt_text(row, 7)?;
            let created_at =
                read_opt_text(row, 8)?.unwrap_or_else(|| format!("{date}T00:00:00Z"));
            let updated_at = read_opt_text(row, 9)?.unwrap_or_else(|| created_at.clone());
            Ok(LegacyPhotoActivity {
                id,
                semester_id,
                name,
                description,
                date,
                category_name,
                picture_path,
                created_at,
                updated_at,
            })
        })?;
        for r in rows {
            activities.push(r?);
        }
    }

    // 5. roster
    let mut roster = Vec::new();
    {
        let mut stmt = conn.prepare(
            "SELECT activity_id, student_id, photo_count FROM roster ORDER BY activity_id, student_id",
        )?;
        let rows = stmt.query_map([], |row| {
            let count: i64 = row.get::<_, Option<i64>>(2)?.unwrap_or(0).max(0);
            Ok(LegacyPhotoRosterRow {
                activity_id: read_id_as_string(row, 0)?,
                student_id: read_id_as_string(row, 1)?,
                photo_count: count,
            })
        })?;
        for r in rows {
            roster.push(r?);
        }
    }

    // 6. photos
    let photo_cols = table_columns(&conn, "photos")?;
    let path_expr = if photo_cols.contains("file_path") {
        "file_path"
    } else if photo_cols.contains("relative_path") {
        "relative_path"
    } else if photo_cols.contains("path") {
        "path"
    } else {
        return Err(VaultError::Validation(format!(
            "Photo Coverage photos table in '{}' is missing file_path / relative_path column.",
            db_path.display()
        )));
    };
    let orig_name_expr = if photo_cols.contains("original_filename") {
        "original_filename"
    } else if photo_cols.contains("filename") {
        "filename"
    } else {
        "NULL"
    };
    let hash_expr = if photo_cols.contains("content_hash") {
        "content_hash"
    } else if photo_cols.contains("content_sha256") {
        "content_sha256"
    } else {
        "NULL"
    };
    let cap_expr = if photo_cols.contains("captured_at") {
        "captured_at"
    } else {
        "NULL"
    };
    let ph_created_expr = if photo_cols.contains("created_at") {
        "created_at"
    } else {
        "NULL"
    };
    let ph_updated_expr = if photo_cols.contains("updated_at") {
        "updated_at"
    } else {
        ph_created_expr
    };

    let mut photos = Vec::new();
    {
        let sql = format!(
            "SELECT id, activity_id, {path_expr}, {orig_name_expr}, {hash_expr}, {cap_expr}, {ph_created_expr}, {ph_updated_expr}
             FROM photos
             ORDER BY id ASC"
        );
        let mut stmt = conn.prepare(&sql)?;
        let rows = stmt.query_map([], |row| {
            let id = read_id_as_string(row, 0)?;
            let activity_id = read_opt_id_as_string(row, 1)?;
            let relative_path = read_opt_text(row, 2)?.unwrap_or_default();
            let fallback_name = Path::new(&relative_path)
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("photo.jpg")
                .to_string();
            let original_filename = read_opt_text(row, 3)?.unwrap_or(fallback_name);
            let content_hash = read_opt_text(row, 4)?;
            let captured_at = read_opt_text(row, 5)?;
            let created_at = read_opt_text(row, 6)?;
            let updated_at = read_opt_text(row, 7)?;
            Ok(LegacyPhotoRecord {
                id,
                activity_id,
                relative_path,
                original_filename,
                content_hash,
                captured_at,
                created_at,
                updated_at,
            })
        })?;
        for r in rows {
            photos.push(r?);
        }
    }

    // 7. faces — STRICT ADR-0019 RULE: NEVER select `embedding` column!
    let mut faces: HashMap<String, LegacyFaceRow> = HashMap::new();
    let mut faces_ordered = Vec::new();
    if tables.contains("faces") {
        let fcols = table_columns(&conn, "faces")?;
        let f_photo_expr = if fcols.contains("photo_id") {
            "photo_id"
        } else {
            "NULL"
        };
        let f_student_expr = if fcols.contains("student_id") {
            "student_id"
        } else {
            "NULL"
        };
        let f_source_expr = if fcols.contains("source_path") {
            "source_path"
        } else {
            "NULL"
        };
        let bx = if fcols.contains("box_x") { "box_x" } else { "NULL" };
        let by = if fcols.contains("box_y") { "box_y" } else { "NULL" };
        let bw = if fcols.contains("box_w") { "box_w" } else { "NULL" };
        let bh = if fcols.contains("box_h") { "box_h" } else { "NULL" };
        let dism = if fcols.contains("dismissed") {
            "dismissed"
        } else {
            "0"
        };
        let f_created = if fcols.contains("created_at") {
            "created_at"
        } else {
            "NULL"
        };
        let sql = format!(
            "SELECT id, {f_photo_expr}, {f_student_expr}, {f_source_expr}, {bx}, {by}, {bw}, {bh}, {dism}, {f_created}
             FROM faces
             ORDER BY id ASC"
        );
        let mut stmt = conn.prepare(&sql)?;
        let rows = stmt.query_map([], |row| {
            let id = read_id_as_string(row, 0)?;
            Ok(LegacyFaceRow {
                id,
                photo_id: read_opt_id_as_string(row, 1)?,
                student_id: read_opt_id_as_string(row, 2)?,
                source_path: read_opt_text(row, 3)?,
                box_x: read_opt_f64(row, 4)?,
                box_y: read_opt_f64(row, 5)?,
                box_w: read_opt_f64(row, 6)?,
                box_h: read_opt_f64(row, 7)?,
                dismissed: read_bool_flag(row, 8, false)?,
                created_at: read_opt_text(row, 9)?.unwrap_or_else(|| now.clone()),
            })
        })?;
        for r in rows {
            let face = r?;
            faces.insert(face.id.clone(), face.clone());
            faces_ordered.push(face);
        }
    }

    // 8. photo_tags
    let mut photo_tags = Vec::new();
    if tables.contains("photo_tags") {
        let tcols = table_columns(&conn, "photo_tags")?;
        let src_expr = if tcols.contains("source") {
            "source"
        } else {
            "'manual'"
        };
        let fid_expr = if tcols.contains("face_id") {
            "face_id"
        } else {
            "NULL"
        };
        let bx = if tcols.contains("face_box_x") {
            "face_box_x"
        } else {
            "NULL"
        };
        let by = if tcols.contains("face_box_y") {
            "face_box_y"
        } else {
            "NULL"
        };
        let bw = if tcols.contains("face_box_w") {
            "face_box_w"
        } else {
            "NULL"
        };
        let bh = if tcols.contains("face_box_h") {
            "face_box_h"
        } else {
            "NULL"
        };
        let t_created = if tcols.contains("created_at") {
            "created_at"
        } else {
            "NULL"
        };
        let t_updated = if tcols.contains("updated_at") {
            "updated_at"
        } else {
            t_created
        };
        let sql = format!(
            "SELECT photo_id, student_id, {src_expr}, {fid_expr}, {bx}, {by}, {bw}, {bh}, {t_created}, {t_updated}
             FROM photo_tags
             ORDER BY photo_id, student_id"
        );
        let mut stmt = conn.prepare(&sql)?;
        let rows = stmt.query_map([], |row| {
            let direct_box = match (
                read_opt_f64(row, 4)?,
                read_opt_f64(row, 5)?,
                read_opt_f64(row, 6)?,
                read_opt_f64(row, 7)?,
            ) {
                (Some(x), Some(y), Some(w), Some(h)) => Some((x, y, w, h)),
                _ => None,
            };
            let created_at = read_opt_text(row, 8)?.unwrap_or_else(|| now.clone());
            let updated_at = read_opt_text(row, 9)?.unwrap_or_else(|| created_at.clone());
            Ok(LegacyPhotoTagRow {
                photo_id: read_id_as_string(row, 0)?,
                student_id: read_id_as_string(row, 1)?,
                source: read_opt_text(row, 2)?.unwrap_or_else(|| "manual".to_string()),
                face_id: read_opt_id_as_string(row, 3)?,
                direct_box,
                created_at,
                updated_at,
            })
        })?;
        for r in rows {
            photo_tags.push(r?);
        }
    }

    // 9. face_references
    let mut face_references = Vec::new();
    if tables.contains("face_references") {
        let rcols = table_columns(&conn, "face_references")?;
        let id_expr = if rcols.contains("id") { "id" } else { "NULL" };
        let added_expr = if rcols.contains("added_at") {
            "added_at"
        } else if rcols.contains("created_at") {
            "created_at"
        } else {
            "NULL"
        };
        let sql = format!(
            "SELECT {id_expr}, student_id, face_id, {added_expr}
             FROM face_references
             ORDER BY student_id, face_id"
        );
        let mut stmt = conn.prepare(&sql)?;
        let rows = stmt.query_map([], |row| {
            let maybe_id = read_opt_id_as_string(row, 0)?;
            let student_id = read_id_as_string(row, 1)?;
            let face_id = read_id_as_string(row, 2)?;
            let added_at = read_opt_text(row, 3)?.unwrap_or_else(|| now.clone());
            let legacy_key = maybe_id.unwrap_or_else(|| format!("{student_id}:{face_id}"));
            Ok(LegacyFaceReferenceRow {
                legacy_key,
                student_id,
                face_id,
                added_at,
            })
        })?;
        for r in rows {
            face_references.push(r?);
        }
    }

    // 10. face_rejections
    let mut face_rejections = Vec::new();
    if tables.contains("face_rejections") {
        let jcols = table_columns(&conn, "face_rejections")?;
        let id_expr = if jcols.contains("id") { "id" } else { "NULL" };
        let created_expr = if jcols.contains("created_at") {
            "created_at"
        } else {
            "NULL"
        };
        let sql = format!(
            "SELECT {id_expr}, face_id, student_id, {created_expr}
             FROM face_rejections
             ORDER BY face_id, student_id"
        );
        let mut stmt = conn.prepare(&sql)?;
        let rows = stmt.query_map([], |row| {
            let maybe_id = read_opt_id_as_string(row, 0)?;
            let face_id = read_id_as_string(row, 1)?;
            let student_id = read_id_as_string(row, 2)?;
            let created_at = read_opt_text(row, 3)?.unwrap_or_else(|| now.clone());
            let legacy_key = maybe_id.unwrap_or_else(|| format!("{face_id}:{student_id}"));
            Ok(LegacyFaceRejectionRow {
                legacy_key,
                face_id,
                student_id,
                created_at,
            })
        })?;
        for r in rows {
            face_rejections.push(r?);
        }
    }

    // 11. report_selections
    let mut report_selections = Vec::new();
    if tables.contains("report_selections") {
        let cols = table_columns(&conn, "report_selections")?;
        let created_expr = if cols.contains("created_at") {
            "created_at"
        } else {
            "NULL"
        };
        let sql = format!(
            "SELECT student_id, photo_id, {created_expr}
             FROM report_selections
             ORDER BY student_id, photo_id"
        );
        let mut stmt = conn.prepare(&sql)?;
        let rows = stmt.query_map([], |row| {
            Ok(LegacyReportSelectionRow {
                student_id: read_id_as_string(row, 0)?,
                photo_id: read_id_as_string(row, 1)?,
                created_at: read_opt_text(row, 2)?.unwrap_or_else(|| now.clone()),
            })
        })?;
        for r in rows {
            report_selections.push(r?);
        }
    }

    // 12. report_done
    let mut report_done = Vec::new();
    if tables.contains("report_done") {
        let cols = table_columns(&conn, "report_done")?;
        let ts_expr = if cols.contains("signed_off_at") {
            "signed_off_at"
        } else if cols.contains("done_at") {
            "done_at"
        } else if cols.contains("created_at") {
            "created_at"
        } else {
            "NULL"
        };
        let sql = format!(
            "SELECT student_id, semester_id, {ts_expr}
             FROM report_done
             ORDER BY student_id, semester_id"
        );
        let mut stmt = conn.prepare(&sql)?;
        let rows = stmt.query_map([], |row| {
            Ok(LegacyReportDoneRow {
                student_id: read_id_as_string(row, 0)?,
                semester_id: read_id_as_string(row, 1)?,
                signed_off_at: read_opt_text(row, 2)?.unwrap_or_else(|| now.clone()),
            })
        })?;
        for r in rows {
            report_done.push(r?);
        }
    }

    // 13. report_notices
    let mut report_notices = Vec::new();
    if tables.contains("report_notices") {
        let cols = table_columns(&conn, "report_notices")?;
        let created_expr = if cols.contains("created_at") {
            "created_at"
        } else {
            "NULL"
        };
        let sql = format!("SELECT id, message, {created_expr} FROM report_notices ORDER BY id ASC");
        let mut stmt = conn.prepare(&sql)?;
        let rows = stmt.query_map([], |row| {
            Ok(LegacyReportNoticeRow {
                id: read_id_as_string(row, 0)?,
                message: read_opt_text(row, 1)?.unwrap_or_default(),
                created_at: read_opt_text(row, 2)?.unwrap_or_else(|| now.clone()),
            })
        })?;
        for r in rows {
            let notice = r?;
            if !notice.message.is_empty() {
                report_notices.push(notice);
            }
        }
    }

    // 14. Optional PhotoVault/inbox/ scan
    let mut inbox_images = Vec::new();
    let mut inbox_warnings = Vec::new();
    let inbox_dir = photo_vault_dir.join("inbox");
    if let Ok(meta) = fs::symlink_metadata(&inbox_dir) {
        if meta.file_type().is_symlink() {
            inbox_warnings.push(LegacyImportWarning {
                kind: LegacyImportWarningKind::SkippedInboxEntry,
                message: "Skipped symlinked PhotoVault/inbox directory.".to_string(),
            });
        } else if meta.is_dir() {
            scan_photovault_inbox(&inbox_dir, "", &mut inbox_images, &mut inbox_warnings)?;
            inbox_images.sort_by(|a, b| a.relative_path.cmp(&b.relative_path));
        }
    }

    // Compute canonical Photo Coverage fingerprint
    let mut sem_keys: Vec<String> = semesters
        .iter()
        .map(|s| s.name.trim().to_ascii_lowercase())
        .collect();
    sem_keys.sort();
    let mut act_keys: Vec<(String, String)> = activities
        .iter()
        .map(|a| (a.date.clone(), a.name.trim().to_ascii_lowercase()))
        .collect();
    act_keys.sort();
    let earliest_photo_key = photos
        .iter()
        .filter_map(|p| p.content_hash.as_deref())
        .min()
        .or_else(|| photos.iter().map(|p| p.relative_path.as_str()).min())
        .unwrap_or("");
    let mut fp_buf = String::from("photocoverage-v1\n");
    for s in &sem_keys {
        fp_buf.push_str("sem:");
        fp_buf.push_str(s);
        fp_buf.push('\n');
    }
    for (d, n) in &act_keys {
        fp_buf.push_str("act:");
        fp_buf.push_str(d);
        fp_buf.push('|');
        fp_buf.push_str(n);
        fp_buf.push('\n');
    }
    fp_buf.push_str("first_photo:");
    fp_buf.push_str(earliest_photo_key);
    fp_buf.push('\n');
    if sem_keys.is_empty() && act_keys.is_empty() && earliest_photo_key.is_empty() {
        let mut stu_names: Vec<String> = students
            .iter()
            .map(|s| s.name.trim().to_ascii_lowercase())
            .collect();
        stu_names.sort();
        for name in stu_names {
            fp_buf.push_str("stu:");
            fp_buf.push_str(&name);
            fp_buf.push('\n');
        }
    }
    let fingerprint = sha256_hex(&fp_buf);

    Ok(LoadedPhotoCoverage {
        photo_vault_dir: photo_vault_dir.to_path_buf(),
        fingerprint,
        semesters,
        students,
        activities,
        roster,
        photos,
        faces,
        faces_ordered,
        photo_tags,
        face_references,
        face_rejections,
        report_selections,
        report_done,
        report_notices,
        inbox_images,
        inbox_warnings,
    })
}

fn scan_photovault_inbox(
    dir: &Path,
    rel_prefix: &str,
    out: &mut Vec<LegacyInboxImage>,
    warnings: &mut Vec<LegacyImportWarning>,
) -> Result<(), VaultError> {
    let mut entries: Vec<_> = fs::read_dir(dir)?.collect::<Result<Vec<_>, _>>()?;
    entries.sort_by_key(|e| e.file_name());

    for entry in entries {
        let name_os = entry.file_name();
        let Some(name) = name_os.to_str() else {
            continue;
        };
        if name.starts_with('.') {
            continue;
        }
        let path = entry.path();
        let rel = if rel_prefix.is_empty() {
            name.to_string()
        } else {
            format!("{rel_prefix}/{name}")
        };
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        if meta.file_type().is_symlink() {
            warnings.push(LegacyImportWarning {
                kind: LegacyImportWarningKind::SkippedInboxEntry,
                message: format!("Skipped symlink in PhotoVault/inbox/: '{rel}'."),
            });
            continue;
        }
        if meta.is_dir() {
            scan_photovault_inbox(&path, &rel, out, warnings)?;
        } else if meta.is_file() && is_supported_image_path(&path) {
            let mtime_iso = meta.modified().ok().map(system_time_to_rfc3339);
            out.push(LegacyInboxImage {
                relative_path: rel,
                absolute_path: path,
                filename: name.to_string(),
                size_bytes: meta.len(),
                mtime_iso,
            });
        }
    }
    Ok(())
}
