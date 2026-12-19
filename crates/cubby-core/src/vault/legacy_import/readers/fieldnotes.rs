use std::collections::HashMap;
use std::path::Path;

use chrono::Utc;
use rusqlite::OptionalExtension;

use super::sqlite_util::{
    list_tables, open_wal_safe_copy, read_bool_flag, read_id_as_string, read_opt_id_as_string,
    read_opt_text, sha256_hex, table_columns,
};
use crate::vault::classroom_roster::{DEFAULT_COVERAGE_RADAR_TARGET, DEFAULT_STUDENT_AVATAR_COLOR};
use crate::vault::fieldnotes::DEFAULT_LEARNING_DOMAIN_COLOR;
use crate::vault::VaultError;

// ============================================================================
// Loaded FieldNotes Data Model
// ============================================================================

#[derive(Debug, Clone)]
pub(in crate::vault::legacy_import) struct LegacyFieldNotesClass {
    pub id: String,
    pub name: String,
    pub academic_year: Option<String>,
    pub archived: bool,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone)]
pub(in crate::vault::legacy_import) struct LegacyFieldNotesStudent {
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
pub(in crate::vault::legacy_import) struct LegacyFieldNotesDomain {
    pub id: String,
    pub name: String,
    pub color_token: String,
    pub created_at: String,
}

#[derive(Debug, Clone)]
pub(in crate::vault::legacy_import) struct LegacyFieldNotesObservation {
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
pub(in crate::vault::legacy_import) struct LegacyFieldNotesInboxItem {
    pub id: String,
    pub class_id: String,
    pub raw_text: String,
    pub source: String,
    pub captured_at: String,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone)]
pub(in crate::vault::legacy_import) struct LegacyFieldNotesReport {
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
pub(in crate::vault::legacy_import) struct LegacyFieldNotesCollationGroup {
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
pub(in crate::vault::legacy_import) struct LegacyFieldNotesCollationOverride {
    pub student_id: String,
    pub month: String,
    pub observation_id: String,
}

#[derive(Debug, Clone)]
pub(in crate::vault::legacy_import) struct LoadedFieldNotes {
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
// FieldNotes Reader
// ============================================================================

pub(super) fn read_fieldnotes(db_path: &Path, temp_dir: &Path) -> Result<LoadedFieldNotes, VaultError> {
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
