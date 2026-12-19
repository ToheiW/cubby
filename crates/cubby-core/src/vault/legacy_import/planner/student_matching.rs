use std::collections::{HashMap, HashSet};
use std::path::Path;

use rusqlite::{params, OptionalExtension};
use uuid::Uuid;

use super::types::{PlannedClass, PlannedMediaCopy, PlannedStudent};
use crate::vault::classroom_roster::{
    normalize_optional_text, normalize_required_text, Student, DEFAULT_STUDENT_AVATAR_COLOR,
};
use crate::vault::legacy_import::readers::{
    resolve_legacy_relative_file, LoadedLegacySources, ResolvedLegacyFile,
};
use crate::vault::legacy_import::{
    deterministic_legacy_id, LegacyImportCounts, LegacyImportInput, LegacyImportTargetClass,
    LegacyImportWarning, LegacyImportWarningKind, StudentMappingTarget, StudentMatchPlanRow,
    StudentMatchResolution, LEGACY_IMPORT_UUID_NAMESPACE,
};
use crate::vault::{Vault, VaultError};

// ============================================================================
// Name Normalization & Shared DB Helpers
// ============================================================================

pub(super) fn normalize_match_key(raw: &str) -> String {
    raw.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_ascii_lowercase()
}

pub(in crate::vault::legacy_import) fn sanitize_single_filename(raw: &str, fallback: &str) -> String {
    let base = Path::new(raw)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or(raw)
        .trim();
    let cleaned: String = base
        .chars()
        .map(|ch| match ch {
            '/' | '\\' | '\0' => '_',
            c if c.is_control() => '_',
            c => c,
        })
        .collect();
    let trimmed = cleaned.trim();
    if trimmed.is_empty() || trimmed == "." || trimmed == ".." {
        fallback.to_string()
    } else {
        trimmed.to_string()
    }
}

pub(super) fn row_exists_by_id(vault: &Vault, table: &str, id: &str) -> Result<bool, VaultError> {
    let sql = format!("SELECT 1 FROM {table} WHERE id = ?1 LIMIT 1");
    Ok(vault
        .conn
        .query_row(&sql, params![id], |_| Ok(()))
        .optional()?
        .is_some())
}

pub(super) fn pair_exists(
    vault: &Vault,
    table: &str,
    col_a: &str,
    val_a: &str,
    col_b: &str,
    val_b: &str,
) -> Result<bool, VaultError> {
    let sql = format!("SELECT 1 FROM {table} WHERE {col_a} = ?1 AND {col_b} = ?2 LIMIT 1");
    Ok(vault
        .conn
        .query_row(&sql, params![val_a, val_b], |_| Ok(()))
        .optional()?
        .is_some())
}

// ============================================================================
// Class & Unified Student Match Resolution
// ============================================================================

pub(super) struct ClassAndStudentPlan {
    pub target_class_id: String,
    pub target_class_name: String,
    pub target_class_is_new: bool,
    pub planned_classes: Vec<PlannedClass>,
    pub fn_class_id_map: HashMap<String, String>,
    pub student_matches: Vec<StudentMatchPlanRow>,
    pub planned_students: Vec<PlannedStudent>,
    pub fn_student_id_map: HashMap<String, String>,
    pub pc_student_id_map: HashMap<String, String>,
    pub resolved_student_names: HashMap<String, String>,
    pub resolved_student_face_consent: HashMap<String, bool>,
}

#[allow(clippy::too_many_arguments)]
pub(super) fn resolve_classes_and_students(
    vault: &Vault,
    input: &LegacyImportInput,
    loaded: &LoadedLegacySources,
    effective_preserve_face_consent: bool,
    now: &str,
    counts: &mut LegacyImportCounts,
    estimated_copied_media_bytes: &mut u64,
    warnings: &mut Vec<LegacyImportWarning>,
) -> Result<ClassAndStudentPlan, VaultError> {
    // ------------------------------------------------------------------------
    // 1. Target Class & FieldNotes Classes Resolution
    // ------------------------------------------------------------------------
    let mut planned_classes: Vec<PlannedClass> = Vec::new();
    let mut fn_class_id_map: HashMap<String, String> = HashMap::new();

    let (target_class_id, target_class_name, target_class_is_new) = match &input.target_class {
        LegacyImportTargetClass::CreateFromFieldNotes => {
            let Some(ref fn_data) = loaded.fieldnotes else {
                return Err(VaultError::Validation(
                    "Target class 'CreateFromFieldNotes' requires a FieldNotes database."
                        .to_string(),
                ));
            };
            let mut active_target: Option<(String, String, bool)> = None;
            for cls in &fn_data.classes {
                let mapped_id =
                    deterministic_legacy_id("fieldnotes", &fn_data.fingerprint, "classes", &cls.id);
                let already_exists = row_exists_by_id(vault, "classes", &mapped_id)?;
                if already_exists {
                    counts.classes.already_imported_skipped += 1;
                } else {
                    counts.classes.new_count += 1;
                }
                fn_class_id_map.insert(cls.id.clone(), mapped_id.clone());
                if cls.id == fn_data.active_class_id {
                    active_target = Some((mapped_id.clone(), cls.name.clone(), !already_exists));
                }
                planned_classes.push(PlannedClass {
                    id: mapped_id,
                    name: cls.name.clone(),
                    academic_year: cls.academic_year.clone(),
                    coverage_radar_target: fn_data.coverage_radar_target,
                    archived: cls.archived,
                    created_at: cls.created_at.clone(),
                    updated_at: cls.updated_at.clone(),
                    already_exists,
                    seed_starter_sections: !already_exists,
                });
            }
            active_target.ok_or_else(|| {
                VaultError::Validation("FieldNotes database has no active class.".to_string())
            })?
        }
        LegacyImportTargetClass::CreateNew {
            name,
            academic_year,
        } => {
            let clean_name = normalize_required_text("Target class name", name)?;
            let clean_year = normalize_optional_text(academic_year.clone());
            let fp_seed = format!(
                "{}:{}",
                loaded
                    .fieldnotes
                    .as_ref()
                    .map(|f| f.fingerprint.as_str())
                    .unwrap_or(""),
                loaded
                    .photo_coverage
                    .as_ref()
                    .map(|p| p.fingerprint.as_str())
                    .unwrap_or("")
            );
            let target_id = Uuid::new_v5(
                &LEGACY_IMPORT_UUID_NAMESPACE,
                format!("legacy-target-class:{fp_seed}:{}", normalize_match_key(&clean_name))
                    .as_bytes(),
            )
            .to_string();
            let already_exists = row_exists_by_id(vault, "classes", &target_id)?;
            if already_exists {
                counts.classes.already_imported_skipped += 1;
            } else {
                counts.classes.new_count += 1;
            }
            let radar_target = loaded
                .fieldnotes
                .as_ref()
                .map(|f| f.coverage_radar_target)
                .unwrap_or(crate::vault::DEFAULT_COVERAGE_RADAR_TARGET);
            planned_classes.push(PlannedClass {
                id: target_id.clone(),
                name: clean_name.clone(),
                academic_year: clean_year,
                coverage_radar_target: radar_target,
                archived: false,
                created_at: now.to_string(),
                updated_at: now.to_string(),
                already_exists,
                seed_starter_sections: !already_exists,
            });

            if let Some(ref fn_data) = loaded.fieldnotes {
                for cls in &fn_data.classes {
                    if cls.id == fn_data.active_class_id {
                        fn_class_id_map.insert(cls.id.clone(), target_id.clone());
                    } else {
                        let mapped_id = deterministic_legacy_id(
                            "fieldnotes",
                            &fn_data.fingerprint,
                            "classes",
                            &cls.id,
                        );
                        let exists = row_exists_by_id(vault, "classes", &mapped_id)?;
                        if exists {
                            counts.classes.already_imported_skipped += 1;
                        } else {
                            counts.classes.new_count += 1;
                        }
                        fn_class_id_map.insert(cls.id.clone(), mapped_id.clone());
                        planned_classes.push(PlannedClass {
                            id: mapped_id,
                            name: cls.name.clone(),
                            academic_year: cls.academic_year.clone(),
                            coverage_radar_target: fn_data.coverage_radar_target,
                            archived: cls.archived,
                            created_at: cls.created_at.clone(),
                            updated_at: cls.updated_at.clone(),
                            already_exists: exists,
                            seed_starter_sections: !exists,
                        });
                    }
                }
            }
            (target_id, clean_name, !already_exists)
        }
        LegacyImportTargetClass::ExistingClass { class_id } => {
            let existing_class = vault.get_class(class_id)?;
            counts.classes.already_imported_skipped += 1;
            if let Some(ref fn_data) = loaded.fieldnotes {
                for cls in &fn_data.classes {
                    if cls.id == fn_data.active_class_id {
                        fn_class_id_map.insert(cls.id.clone(), existing_class.id.clone());
                    } else {
                        let mapped_id = deterministic_legacy_id(
                            "fieldnotes",
                            &fn_data.fingerprint,
                            "classes",
                            &cls.id,
                        );
                        let exists = row_exists_by_id(vault, "classes", &mapped_id)?;
                        if exists {
                            counts.classes.already_imported_skipped += 1;
                        } else {
                            counts.classes.new_count += 1;
                        }
                        fn_class_id_map.insert(cls.id.clone(), mapped_id.clone());
                        planned_classes.push(PlannedClass {
                            id: mapped_id,
                            name: cls.name.clone(),
                            academic_year: cls.academic_year.clone(),
                            coverage_radar_target: fn_data.coverage_radar_target,
                            archived: cls.archived,
                            created_at: cls.created_at.clone(),
                            updated_at: cls.updated_at.clone(),
                            already_exists: exists,
                            seed_starter_sections: !exists,
                        });
                    }
                }
            }
            (existing_class.id, existing_class.name, false)
        }
    };

    // Detect whether Photo Coverage has already been imported before so re-runs do not overwrite
    // post-import edits (such as cleared avatars or revoked face_consent) on existing students.
    let pc_already_partially_imported = if let Some(ref pc) = loaded.photo_coverage {
        let mut found = false;
        for act in &pc.activities {
            let act_id = deterministic_legacy_id("photocoverage", &pc.fingerprint, "activities", &act.id);
            if row_exists_by_id(vault, "photo_activities", &act_id)? {
                found = true;
                break;
            }
        }
        if !found {
            for photo in &pc.photos {
                let ph_id = deterministic_legacy_id("photocoverage", &pc.fingerprint, "photos", &photo.id);
                if row_exists_by_id(vault, "classroom_photos", &ph_id)? {
                    found = true;
                    break;
                }
            }
        }
        if !found {
            for stu in &pc.students {
                let st_id = deterministic_legacy_id("photocoverage", &pc.fingerprint, "students", &stu.id);
                if row_exists_by_id(vault, "students", &st_id)? {
                    found = true;
                    break;
                }
            }
        }
        found
    } else {
        false
    };

    // ------------------------------------------------------------------------
    // 2. Unified Student Match Review (Target Class) + Secondary FieldNotes Classes
    // ------------------------------------------------------------------------
    let existing_target_students: Vec<Student> = if !target_class_is_new {
        vault.list_students(&target_class_id, true)?
    } else {
        Vec::new()
    };
    let existing_target_student_by_id: HashMap<String, Student> = existing_target_students
        .iter()
        .cloned()
        .map(|s| (s.id.clone(), s))
        .collect();

    let fn_target_students: Vec<&_> = loaded
        .fieldnotes
        .as_ref()
        .map(|fn_data| {
            fn_data
                .students
                .iter()
                .filter(|s| s.class_id == fn_data.active_class_id)
                .collect()
        })
        .unwrap_or_default();
    let fn_secondary_students: Vec<&_> = loaded
        .fieldnotes
        .as_ref()
        .map(|fn_data| {
            fn_data
                .students
                .iter()
                .filter(|s| s.class_id != fn_data.active_class_id)
                .collect()
        })
        .unwrap_or_default();

    let pc_students: Vec<&_> = loaded
        .photo_coverage
        .as_ref()
        .map(|pc| pc.students.iter().collect())
        .unwrap_or_default();

    // Validate manual StudentMappingOverrides
    let fn_target_by_id: HashMap<&str, &_> = fn_target_students
        .iter()
        .map(|s| (s.id.as_str(), *s))
        .collect();
    let pc_by_id: HashMap<&str, &_> = pc_students.iter().map(|s| (s.id.as_str(), *s)).collect();

    let mut seen_override_fn: HashSet<String> = HashSet::new();
    let mut seen_override_pc: HashSet<String> = HashSet::new();
    let mut seen_override_existing: HashSet<String> = HashSet::new();
    for ov in &input.student_mappings {
        if ov.fieldnotes_student_id.is_none() && ov.photo_coverage_student_id.is_none() {
            return Err(VaultError::Validation(
                "StudentMappingOverride must specify fieldnotes_student_id and/or photo_coverage_student_id."
                    .to_string(),
            ));
        }
        if let Some(ref fid) = ov.fieldnotes_student_id {
            if !fn_target_by_id.contains_key(fid.as_str()) {
                return Err(VaultError::Validation(format!(
                    "StudentMappingOverride references unknown FieldNotes target-class student ID '{fid}'."
                )));
            }
            if !seen_override_fn.insert(fid.clone()) {
                return Err(VaultError::Validation(format!(
                    "Duplicate StudentMappingOverride for FieldNotes student ID '{fid}'."
                )));
            }
        }
        if let Some(ref pid) = ov.photo_coverage_student_id {
            if !pc_by_id.contains_key(pid.as_str()) {
                return Err(VaultError::Validation(format!(
                    "StudentMappingOverride references unknown Photo Coverage student ID '{pid}'."
                )));
            }
            if !seen_override_pc.insert(pid.clone()) {
                return Err(VaultError::Validation(format!(
                    "Duplicate StudentMappingOverride for Photo Coverage student ID '{pid}'."
                )));
            }
        }
        if let Some(StudentMappingTarget::ExistingStudent { ref student_id }) = ov.target {
            if !existing_target_student_by_id.contains_key(student_id) {
                return Err(VaultError::Validation(format!(
                    "StudentMappingOverride targets student '{student_id}' which does not belong to target Class '{target_class_id}'."
                )));
            }
            if !seen_override_existing.insert(student_id.clone()) {
                return Err(VaultError::Validation(format!(
                    "Duplicate StudentMappingOverride targeting existing student ID '{student_id}'."
                )));
            }
        }
    }

    // Build unified rows: (Option<fn_id>, Option<pc_id>, Option<StudentMappingTarget>, auto_matched, collision_warning)
    struct UnifiedPair {
        fn_id: Option<String>,
        pc_id: Option<String>,
        explicit_target: Option<StudentMappingTarget>,
        auto_matched: bool,
        collision_warning: Option<String>,
    }

    let mut unified_pairs: Vec<UnifiedPair> = Vec::new();
    let mut claimed_fn: HashSet<String> = HashSet::new();
    let mut claimed_pc: HashSet<String> = HashSet::new();

    // 2a. Apply explicit manual overrides first
    for ov in &input.student_mappings {
        if let Some(ref fid) = ov.fieldnotes_student_id {
            claimed_fn.insert(fid.clone());
        }
        if let Some(ref pid) = ov.photo_coverage_student_id {
            claimed_pc.insert(pid.clone());
        }
        unified_pairs.push(UnifiedPair {
            fn_id: ov.fieldnotes_student_id.clone(),
            pc_id: ov.photo_coverage_student_id.clone(),
            explicit_target: ov.target.clone(),
            auto_matched: false,
            collision_warning: None,
        });
    }

    // 2b. Auto-match remaining FieldNotes students with remaining Photo Coverage students
    // Build Photo Coverage key index over unclaimed students
    let mut pc_by_key: HashMap<String, Vec<String>> = HashMap::new();
    for pc_stu in &pc_students {
        if claimed_pc.contains(&pc_stu.id) {
            continue;
        }
        let key = normalize_match_key(&pc_stu.name);
        if !key.is_empty() {
            pc_by_key.entry(key).or_default().push(pc_stu.id.clone());
        }
    }

    // Also detect duplicate keys among unclaimed FieldNotes students
    let mut fn_key_counts: HashMap<String, usize> = HashMap::new();
    for fn_stu in &fn_target_students {
        if claimed_fn.contains(&fn_stu.id) {
            continue;
        }
        let mut keys = HashSet::new();
        keys.insert(normalize_match_key(&fn_stu.short_name));
        keys.insert(normalize_match_key(&fn_stu.full_name));
        if let Some(ref nick) = fn_stu.nickname {
            let nk = normalize_match_key(nick);
            if !nk.is_empty() {
                keys.insert(nk);
            }
        }
        for k in keys {
            if !k.is_empty() {
                *fn_key_counts.entry(k).or_insert(0) += 1;
            }
        }
    }

    for fn_stu in &fn_target_students {
        if claimed_fn.contains(&fn_stu.id) {
            continue;
        }
        let mut candidate_keys = Vec::new();
        let sk = normalize_match_key(&fn_stu.short_name);
        let fk = normalize_match_key(&fn_stu.full_name);
        if !sk.is_empty() {
            candidate_keys.push(sk);
        }
        if !fk.is_empty() && !candidate_keys.contains(&fk) {
            candidate_keys.push(fk);
        }
        if let Some(ref nick) = fn_stu.nickname {
            let nk = normalize_match_key(nick);
            if !nk.is_empty() && !candidate_keys.contains(&nk) {
                candidate_keys.push(nk);
            }
        }

        let mut matched_pc_id: Option<String> = None;
        let mut collision_warning: Option<String> = None;

        for key in &candidate_keys {
            if let Some(pc_candidates) = pc_by_key.get(key) {
                let available: Vec<&String> = pc_candidates
                    .iter()
                    .filter(|pid| !claimed_pc.contains(*pid))
                    .collect();
                if available.is_empty() {
                    continue;
                }
                let fn_ambiguous = fn_key_counts.get(key).copied().unwrap_or(0) > 1;
                if available.len() > 1 || fn_ambiguous {
                    let msg = format!(
                        "Ambiguous name match for FieldNotes student '{}' ('{}'); review and pair manually.",
                        fn_stu.full_name, fn_stu.short_name
                    );
                    collision_warning = Some(msg.clone());
                    warnings.push(LegacyImportWarning {
                        kind: LegacyImportWarningKind::NameCollision,
                        message: msg,
                    });
                    break;
                }
                matched_pc_id = Some(available[0].clone());
                break;
            }
        }

        claimed_fn.insert(fn_stu.id.clone());
        if let Some(ref pid) = matched_pc_id {
            claimed_pc.insert(pid.clone());
        }
        let is_auto = matched_pc_id.is_some();
        unified_pairs.push(UnifiedPair {
            fn_id: Some(fn_stu.id.clone()),
            pc_id: matched_pc_id,
            explicit_target: None,
            auto_matched: is_auto,
            collision_warning,
        });
    }

    // 2c. Remaining unmatched Photo Coverage students
    for pc_stu in &pc_students {
        if claimed_pc.contains(&pc_stu.id) {
            continue;
        }
        claimed_pc.insert(pc_stu.id.clone());
        unified_pairs.push(UnifiedPair {
            fn_id: None,
            pc_id: Some(pc_stu.id.clone()),
            explicit_target: None,
            auto_matched: false,
            collision_warning: None,
        });
    }

    // 2d. Resolve each UnifiedPair against existing Target Class Cubby students
    let mut existing_by_key: HashMap<String, Vec<String>> = HashMap::new();
    for stu in &existing_target_students {
        let mut keys = HashSet::new();
        keys.insert(normalize_match_key(&stu.short_name));
        keys.insert(normalize_match_key(&stu.full_name));
        for alias in &stu.aliases {
            let ak = normalize_match_key(alias);
            if !ak.is_empty() {
                keys.insert(ak);
            }
        }
        for k in keys {
            if !k.is_empty() {
                existing_by_key.entry(k).or_default().push(stu.id.clone());
            }
        }
    }

    let mut claimed_existing_student_ids: HashSet<String> = HashSet::new();
    let mut student_matches: Vec<StudentMatchPlanRow> = Vec::new();
    let mut planned_students: Vec<PlannedStudent> = Vec::new();
    let mut fn_student_id_map: HashMap<String, String> = HashMap::new();
    let mut pc_student_id_map: HashMap<String, String> = HashMap::new();
    let mut resolved_student_names: HashMap<String, String> = HashMap::new();
    let mut resolved_student_face_consent: HashMap<String, bool> = HashMap::new();

    for pair in unified_pairs {
        let fn_stu = pair
            .fn_id
            .as_deref()
            .and_then(|id| fn_target_by_id.get(id).copied());
        let pc_stu = pair
            .pc_id
            .as_deref()
            .and_then(|id| pc_by_id.get(id).copied());

        // Deterministic fallback UUID for this pair
        let deterministic_id = if let (Some(fn_data), Some(fs)) = (&loaded.fieldnotes, fn_stu) {
            deterministic_legacy_id("fieldnotes", &fn_data.fingerprint, "students", &fs.id)
        } else if let (Some(pc_data), Some(ps)) = (&loaded.photo_coverage, pc_stu) {
            deterministic_legacy_id("photocoverage", &pc_data.fingerprint, "students", &ps.id)
        } else {
            return Err(VaultError::Validation(
                "Internal import plan invariant violated: student match row has neither a FieldNotes nor a Photo Coverage source student."
                    .to_string(),
            ));
        };

        let student_label = fn_stu
            .map(|s| s.full_name.as_str())
            .or_else(|| pc_stu.map(|s| s.name.as_str()))
            .unwrap_or("Unknown");

        // Also check secondary deterministic ID (PC ID when both exist) in case PC was imported first
        let pc_deterministic_id = match (&loaded.photo_coverage, pc_stu) {
            (Some(pc_data), Some(ps)) => Some(deterministic_legacy_id(
                "photocoverage",
                &pc_data.fingerprint,
                "students",
                &ps.id,
            )),
            _ => None,
        };

        let mut collision_warning = pair.collision_warning;
        let mut auto_matched = pair.auto_matched;

        let (resolved_student_id, resolution, existing_student) = match &pair.explicit_target {
            Some(StudentMappingTarget::CreateNew) => {
                // Force create-new with a deterministic disambiguated ID if the base deterministic ID already exists in target Class
                if existing_target_student_by_id.contains_key(&deterministic_id) {
                    let candidate_id = Uuid::new_v5(
                        &LEGACY_IMPORT_UUID_NAMESPACE,
                        format!("create-new:{deterministic_id}").as_bytes(),
                    )
                    .to_string();
                    if let Some(existing) = existing_target_student_by_id.get(&candidate_id) {
                        (
                            existing.id.clone(),
                            StudentMatchResolution::AlreadyImported,
                            Some(existing.clone()),
                        )
                    } else if row_exists_by_id(vault, "students", &candidate_id)? {
                        return Err(VaultError::Validation(format!(
                            "Student '{student_label}' from this legacy database was already imported into a different Class. Select that Class as the import target instead."
                        )));
                    } else {
                        (candidate_id, StudentMatchResolution::CreateNew, None)
                    }
                } else if row_exists_by_id(vault, "students", &deterministic_id)? {
                    return Err(VaultError::Validation(format!(
                        "Student '{student_label}' from this legacy database was already imported into a different Class. Select that Class as the import target instead."
                    )));
                } else {
                    (
                        deterministic_id.clone(),
                        StudentMatchResolution::CreateNew,
                        None,
                    )
                }
            }
            Some(StudentMappingTarget::ExistingStudent { student_id }) => {
                let existing = existing_target_student_by_id
                    .get(student_id)
                    .ok_or_else(|| {
                        VaultError::Validation(format!(
                            "StudentMappingOverride targets student '{student_id}' which does not belong to target Class '{target_class_id}'."
                        ))
                    })?
                    .clone();
                claimed_existing_student_ids.insert(existing.id.clone());
                (
                    existing.id.clone(),
                    StudentMatchResolution::MatchExisting,
                    Some(existing),
                )
            }
            None => {
                // 1. Exact deterministic UUID match (idempotent re-run!)
                if let Some(existing) = existing_target_student_by_id.get(&deterministic_id) {
                    claimed_existing_student_ids.insert(existing.id.clone());
                    (
                        existing.id.clone(),
                        StudentMatchResolution::AlreadyImported,
                        Some(existing.clone()),
                    )
                } else if let Some(existing) = pc_deterministic_id
                    .as_deref()
                    .and_then(|pid| existing_target_student_by_id.get(pid))
                {
                    claimed_existing_student_ids.insert(existing.id.clone());
                    (
                        existing.id.clone(),
                        StudentMatchResolution::AlreadyImported,
                        Some(existing.clone()),
                    )
                } else {
                    // 2. Auto-match case-insensitively against existing Target Class Cubby students
                    let mut lookup_keys = Vec::new();
                    if let Some(fs) = fn_stu {
                        let sk = normalize_match_key(&fs.short_name);
                        let fk = normalize_match_key(&fs.full_name);
                        if !sk.is_empty() {
                            lookup_keys.push(sk);
                        }
                        if !fk.is_empty() && !lookup_keys.contains(&fk) {
                            lookup_keys.push(fk);
                        }
                        if let Some(ref nick) = fs.nickname {
                            let nk = normalize_match_key(nick);
                            if !nk.is_empty() && !lookup_keys.contains(&nk) {
                                lookup_keys.push(nk);
                            }
                        }
                    }
                    if let Some(ps) = pc_stu {
                        let pk = normalize_match_key(&ps.name);
                        if !pk.is_empty() && !lookup_keys.contains(&pk) {
                            lookup_keys.push(pk);
                        }
                    }

                    let mut found_existing: Option<Student> = None;
                    for key in &lookup_keys {
                        if let Some(cands) = existing_by_key.get(key) {
                            let avail: Vec<&String> = cands
                                .iter()
                                .filter(|id| !claimed_existing_student_ids.contains(*id))
                                .collect();
                            if avail.is_empty() {
                                continue;
                            }
                            if avail.len() > 1 {
                                let msg = format!(
                                    "Ambiguous match against existing Cubby students for key '{key}'; review manually."
                                );
                                collision_warning = Some(msg.clone());
                                warnings.push(LegacyImportWarning {
                                    kind: LegacyImportWarningKind::NameCollision,
                                    message: msg,
                                });
                                break;
                            }
                            if let Some(stu) = existing_target_student_by_id.get(avail[0]) {
                                found_existing = Some(stu.clone());
                                break;
                            }
                        }
                    }

                    if let Some(existing) = found_existing {
                        claimed_existing_student_ids.insert(existing.id.clone());
                        auto_matched = true;
                        (
                            existing.id.clone(),
                            StudentMatchResolution::MatchExisting,
                            Some(existing),
                        )
                    } else if row_exists_by_id(vault, "students", &deterministic_id)? {
                        return Err(VaultError::Validation(format!(
                            "Student '{student_label}' from this legacy database was already imported into a different Class. Select that Class as the import target instead."
                        )));
                    } else {
                        (
                            deterministic_id.clone(),
                            StudentMatchResolution::CreateNew,
                            None,
                        )
                    }
                }
            }
        };

        // Compute merged attributes
        let full_name = fn_stu
            .map(|s| s.full_name.clone())
            .or_else(|| pc_stu.map(|s| s.name.clone()))
            .unwrap_or_default();
        let short_name = fn_stu
            .map(|s| s.short_name.clone())
            .or_else(|| pc_stu.map(|s| s.name.clone()))
            .unwrap_or_default();
        let aliases: Vec<String> = fn_stu
            .and_then(|s| s.nickname.as_ref())
            .map(|n| n.trim().to_string())
            .filter(|n| !n.is_empty())
            .into_iter()
            .collect();
        let pronouns = fn_stu.and_then(|s| s.pronouns.clone());
        let avatar_color = fn_stu
            .map(|s| s.avatar_color.clone())
            .unwrap_or_else(|| DEFAULT_STUDENT_AVATAR_COLOR.to_string());
        // Active status: prefer FieldNotes if present (explicit archive respected), else Photo Coverage
        let active = fn_stu
            .map(|s| s.active)
            .or_else(|| pc_stu.map(|s| s.active))
            .unwrap_or(true);
        let pc_face_consent = pc_stu.map(|s| s.face_consent).unwrap_or(false);
        let already_exists = existing_student.is_some();

        let (resolved_face_consent, upgrade_existing_face_consent) =
            if let Some(ref existing) = existing_student {
                if existing.face_consent {
                    // Never downgrade an already-consented Cubby student
                    (true, false)
                } else if effective_preserve_face_consent
                    && pc_face_consent
                    && !pc_already_partially_imported
                {
                    (true, true)
                } else {
                    (false, false)
                }
            } else {
                (effective_preserve_face_consent && pc_face_consent, false)
            };

        let created_at = fn_stu
            .map(|s| s.created_at.clone())
            .or_else(|| pc_stu.map(|s| s.created_at.clone()))
            .unwrap_or_else(|| now.to_string());
        let updated_at = fn_stu
            .map(|s| s.updated_at.clone())
            .or_else(|| pc_stu.map(|s| s.updated_at.clone()))
            .unwrap_or_else(|| created_at.clone());

        // Resolve optional student avatar from Photo Coverage (only if Cubby student doesn't already have one)
        let mut avatar_to_copy: Option<PlannedMediaCopy> = None;
        let mut pc_has_avatar = false;
        if let (Some(pc_data), Some(ps)) = (&loaded.photo_coverage, pc_stu) {
            if let Some(ref pic_rel) = ps.picture_path {
                match resolve_legacy_relative_file(&pc_data.photo_vault_dir, pic_rel) {
                    ResolvedLegacyFile::Present {
                        absolute_path,
                        size_bytes,
                        ..
                    } => {
                        pc_has_avatar = true;
                        let existing_has_avatar = existing_student
                            .as_ref()
                            .and_then(|s| s.avatar_relative_path.as_ref())
                            .is_some();
                        if existing_has_avatar || (already_exists && pc_already_partially_imported) {
                            counts.student_avatars.already_imported_skipped += 1;
                        } else {
                            let safe_filename = sanitize_single_filename(pic_rel, "avatar.jpg");
                            let token = deterministic_legacy_id(
                                "photocoverage",
                                &pc_data.fingerprint,
                                "avatar_token",
                                &ps.id,
                            );
                            counts.student_avatars.new_count += 1;
                            *estimated_copied_media_bytes += size_bytes;
                            avatar_to_copy = Some(PlannedMediaCopy {
                                source_path: absolute_path,
                                safe_filename,
                                token,
                            });
                        }
                    }
                    ResolvedLegacyFile::Missing => {
                        warnings.push(LegacyImportWarning {
                            kind: LegacyImportWarningKind::MissingSourceFile,
                            message: format!(
                                "Missing legacy avatar file '{}' for student '{}'; skipped avatar.",
                                pic_rel, ps.name
                            ),
                        });
                    }
                    ResolvedLegacyFile::UnsafePath(reason) => {
                        warnings.push(LegacyImportWarning {
                            kind: LegacyImportWarningKind::UnsafeSourcePath,
                            message: format!(
                                "Unsafe legacy avatar path for student '{}': {reason}",
                                ps.name
                            ),
                        });
                    }
                }
            }
        }

        if already_exists {
            counts.students.already_imported_skipped += 1;
        } else {
            counts.students.new_count += 1;
        }

        if let Some(fs) = fn_stu {
            fn_student_id_map.insert(fs.id.clone(), resolved_student_id.clone());
        }
        if let Some(ps) = pc_stu {
            pc_student_id_map.insert(ps.id.clone(), resolved_student_id.clone());
        }
        resolved_student_names.insert(
            resolved_student_id.clone(),
            existing_student
                .as_ref()
                .map(|s| s.full_name.clone())
                .unwrap_or_else(|| full_name.clone()),
        );
        resolved_student_face_consent.insert(resolved_student_id.clone(), resolved_face_consent);

        let aliases_json = serde_json::to_string(&aliases)?;
        let display_full_name = existing_student
            .as_ref()
            .map(|s| s.full_name.clone())
            .unwrap_or_else(|| full_name.clone());
        let display_short_name = existing_student
            .as_ref()
            .map(|s| s.short_name.clone())
            .unwrap_or_else(|| short_name.clone());
        let display_aliases = existing_student
            .as_ref()
            .map(|s| s.aliases.clone())
            .unwrap_or_else(|| aliases.clone());
        let display_pronouns = existing_student
            .as_ref()
            .map(|s| s.pronouns.clone())
            .unwrap_or_else(|| pronouns.clone());
        let display_avatar_color = existing_student
            .as_ref()
            .map(|s| s.avatar_color.clone())
            .unwrap_or_else(|| avatar_color.clone());
        let display_active = existing_student
            .as_ref()
            .map(|s| s.active)
            .unwrap_or(active);

        student_matches.push(StudentMatchPlanRow {
            fieldnotes_student_id: pair.fn_id,
            fieldnotes_full_name: fn_stu.map(|s| s.full_name.clone()),
            fieldnotes_short_name: fn_stu.map(|s| s.short_name.clone()),
            fieldnotes_pronouns: fn_stu.and_then(|s| s.pronouns.clone()),
            photo_coverage_student_id: pair.pc_id,
            photo_coverage_name: pc_stu.map(|s| s.name.clone()),
            photo_coverage_has_avatar: pc_has_avatar,
            photo_coverage_face_consent: pc_face_consent,
            resolved_student_id: resolved_student_id.clone(),
            resolved_full_name: display_full_name,
            resolved_short_name: display_short_name,
            resolved_aliases: display_aliases,
            resolved_pronouns: display_pronouns,
            resolved_avatar_color: display_avatar_color,
            resolved_active: display_active,
            resolved_face_consent,
            resolution,
            matched_existing_name: existing_student.as_ref().map(|s| s.full_name.clone()),
            auto_matched,
            collision_warning,
        });

        planned_students.push(PlannedStudent {
            id: resolved_student_id,
            class_id: target_class_id.clone(),
            full_name,
            short_name,
            aliases_json,
            pronouns,
            avatar_color,
            active,
            face_consent: resolved_face_consent,
            created_at,
            updated_at,
            already_exists,
            upgrade_existing_face_consent,
            avatar_to_copy,
        });
    }

    // 2e. Secondary (non-target) FieldNotes classes' students
    if let Some(ref fn_data) = loaded.fieldnotes {
        for fs in fn_secondary_students {
            let Some(mapped_class_id) = fn_class_id_map.get(&fs.class_id).cloned() else {
                continue;
            };
            let mapped_id =
                deterministic_legacy_id("fieldnotes", &fn_data.fingerprint, "students", &fs.id);
            let already_exists = row_exists_by_id(vault, "students", &mapped_id)?;
            if already_exists {
                counts.students.already_imported_skipped += 1;
            } else {
                counts.students.new_count += 1;
            }
            let aliases: Vec<String> = fs
                .nickname
                .as_ref()
                .map(|n| n.trim().to_string())
                .filter(|n| !n.is_empty())
                .into_iter()
                .collect();
            let aliases_json = serde_json::to_string(&aliases)?;
            fn_student_id_map.insert(fs.id.clone(), mapped_id.clone());
            resolved_student_names.insert(mapped_id.clone(), fs.full_name.clone());
            planned_students.push(PlannedStudent {
                id: mapped_id,
                class_id: mapped_class_id,
                full_name: fs.full_name.clone(),
                short_name: fs.short_name.clone(),
                aliases_json,
                pronouns: fs.pronouns.clone(),
                avatar_color: fs.avatar_color.clone(),
                active: fs.active,
                face_consent: false,
                created_at: fs.created_at.clone(),
                updated_at: fs.updated_at.clone(),
                already_exists,
                upgrade_existing_face_consent: false,
                avatar_to_copy: None,
            });
        }
    }


    Ok(ClassAndStudentPlan {
        target_class_id,
        target_class_name,
        target_class_is_new,
        planned_classes,
        fn_class_id_map,
        student_matches,
        planned_students,
        fn_student_id_map,
        pc_student_id_map,
        resolved_student_names,
        resolved_student_face_consent,
    })
}
