use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use chrono::Utc;

use super::sqlite_util::{
    is_supported_image_path, list_tables, open_wal_safe_copy, read_bool_flag, read_id_as_string,
    read_opt_f64, read_opt_id_as_string, read_opt_text, sha256_hex, system_time_to_rfc3339,
    table_columns,
};
use crate::vault::legacy_import::{LegacyImportWarning, LegacyImportWarningKind};
use crate::vault::VaultError;

// ============================================================================
// Loaded Photo Coverage Data Model (NEVER reads faces.embedding!)
// ============================================================================

#[derive(Debug, Clone)]
pub(in crate::vault::legacy_import) struct LegacyPhotoSemester {
    pub id: String,
    pub name: String,
    pub start_date: Option<String>,
    pub end_date: Option<String>,
    pub archived: bool,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone)]
pub(in crate::vault::legacy_import) struct LegacyPhotoStudent {
    pub id: String,
    pub name: String,
    pub picture_path: Option<String>,
    pub face_consent: bool,
    pub active: bool,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone)]
pub(in crate::vault::legacy_import) struct LegacyPhotoActivity {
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
pub(in crate::vault::legacy_import) struct LegacyPhotoRosterRow {
    pub activity_id: String,
    pub student_id: String,
    pub photo_count: i64,
}

#[derive(Debug, Clone)]
pub(in crate::vault::legacy_import) struct LegacyPhotoRecord {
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
pub(in crate::vault::legacy_import) struct LegacyFaceRow {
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
pub(in crate::vault::legacy_import) struct LegacyPhotoTagRow {
    pub photo_id: String,
    pub student_id: String,
    pub source: String,
    pub face_id: Option<String>,
    pub direct_box: Option<(f64, f64, f64, f64)>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone)]
pub(in crate::vault::legacy_import) struct LegacyFaceReferenceRow {
    pub legacy_key: String,
    pub student_id: String,
    pub face_id: String,
    pub added_at: String,
}

#[derive(Debug, Clone)]
pub(in crate::vault::legacy_import) struct LegacyFaceRejectionRow {
    pub legacy_key: String,
    pub face_id: String,
    pub student_id: String,
    pub created_at: String,
}

#[derive(Debug, Clone)]
pub(in crate::vault::legacy_import) struct LegacyReportSelectionRow {
    pub student_id: String,
    pub photo_id: String,
    pub created_at: String,
}

#[derive(Debug, Clone)]
pub(in crate::vault::legacy_import) struct LegacyReportDoneRow {
    pub student_id: String,
    pub semester_id: String,
    pub signed_off_at: String,
}

#[derive(Debug, Clone)]
pub(in crate::vault::legacy_import) struct LegacyReportNoticeRow {
    pub id: String,
    pub message: String,
    pub created_at: String,
}

#[derive(Debug, Clone)]
pub(in crate::vault::legacy_import) struct LegacyInboxImage {
    pub relative_path: String,
    pub absolute_path: PathBuf,
    pub filename: String,
    pub size_bytes: u64,
    pub mtime_iso: Option<String>,
}

#[derive(Debug, Clone)]
pub(in crate::vault::legacy_import) struct LoadedPhotoCoverage {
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

// ============================================================================
// Photo Coverage Reader (NEVER reads faces.embedding!)
// ============================================================================

pub(super) fn read_photo_coverage(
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
