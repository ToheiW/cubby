use std::collections::{BTreeMap, HashMap, HashSet};

use chrono::NaiveDate;

use super::student_matching::{normalize_match_key, pair_exists, row_exists_by_id};
use super::types::{
    PlannedCollationGroup, PlannedCollationOverride, PlannedLearningDomain, PlannedMonthlyReport,
    PlannedObservation, PlannedUnsortedNote,
};
use crate::vault::legacy_import::readers::LoadedFieldNotes;
use crate::vault::legacy_import::{
    deterministic_legacy_id, LegacyImportCounts, LegacyImportWarning, LegacyImportWarningKind,
};
use crate::vault::{Vault, VaultError};

// ============================================================================
// FieldNotes Planning
// ============================================================================

fn convert_month_to_period(
    raw_month: &str,
    warnings: &mut Vec<LegacyImportWarning>,
) -> (String, String, Option<String>) {
    let trimmed = raw_month.trim();
    if let Some((y_str, m_str)) = trimmed.split_once('-') {
        if y_str.len() == 4 && m_str.len() == 2 {
            if let (Ok(year), Ok(month)) = (y_str.parse::<i32>(), m_str.parse::<u32>()) {
                if (1..=12).contains(&month) {
                    if let Some(first) = NaiveDate::from_ymd_opt(year, month, 1) {
                        let next_first = if month == 12 {
                            NaiveDate::from_ymd_opt(year + 1, 1, 1)
                        } else {
                            NaiveDate::from_ymd_opt(year, month + 1, 1)
                        };
                        if let Some(last) = next_first.and_then(|d| d.pred_opt()) {
                            let month_name = match month {
                                1 => "January",
                                2 => "February",
                                3 => "March",
                                4 => "April",
                                5 => "May",
                                6 => "June",
                                7 => "July",
                                8 => "August",
                                9 => "September",
                                10 => "October",
                                11 => "November",
                                12 => "December",
                                _ => "",
                            };
                            return (
                                first.format("%Y-%m-%d").to_string(),
                                last.format("%Y-%m-%d").to_string(),
                                Some(format!("{month_name} {year:04}")),
                            );
                        }
                    }
                }
            }
        }
    }

    if NaiveDate::parse_from_str(trimmed, "%Y-%m-%d").is_ok() {
        warnings.push(LegacyImportWarning {
            kind: LegacyImportWarningKind::InvalidMonthFormat,
            message: format!(
                "Unexpected FieldNotes report month format '{trimmed}'; preserved as single-day window."
            ),
        });
        return (
            trimmed.to_string(),
            trimmed.to_string(),
            Some(trimmed.to_string()),
        );
    }

    warnings.push(LegacyImportWarning {
        kind: LegacyImportWarningKind::InvalidMonthFormat,
        message: format!(
            "Unrecognized FieldNotes report month '{trimmed}'; defaulted window to 2026-01-01."
        ),
    });
    let label = if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    };
    ("2026-01-01".to_string(), "2026-01-01".to_string(), label)
}

#[allow(clippy::too_many_arguments)]
pub(super) fn plan_fieldnotes(
    vault: &Vault,
    fn_data: &LoadedFieldNotes,
    class_id_map: &HashMap<String, String>,
    student_id_map: &HashMap<String, String>,
    now: &str,
    counts: &mut LegacyImportCounts,
    warnings: &mut Vec<LegacyImportWarning>,
    planned_domains: &mut Vec<PlannedLearningDomain>,
    planned_observations: &mut Vec<PlannedObservation>,
    planned_unsorted_notes: &mut Vec<PlannedUnsortedNote>,
    planned_monthly_reports: &mut Vec<PlannedMonthlyReport>,
    planned_collation_groups: &mut Vec<PlannedCollationGroup>,
    planned_collation_overrides: &mut Vec<PlannedCollationOverride>,
) -> Result<(), VaultError> {
    // 1. Learning Domains (case-insensitive merge against Vault learning_domains)
    let existing_domains = vault.list_learning_domains()?;
    let mut existing_domain_by_key: HashMap<String, String> = existing_domains
        .into_iter()
        .map(|d| (normalize_match_key(&d.name), d.id))
        .collect();
    let mut fn_domain_id_map: HashMap<String, String> = HashMap::new();
    let mut planned_domain_keys: HashMap<String, String> = HashMap::new();

    for dom in &fn_data.domains {
        let key = normalize_match_key(&dom.name);
        if let Some(existing_id) = existing_domain_by_key.get(&key) {
            fn_domain_id_map.insert(dom.id.clone(), existing_id.clone());
            counts.learning_domains.already_imported_skipped += 1;
        } else if let Some(planned_id) = planned_domain_keys.get(&key) {
            fn_domain_id_map.insert(dom.id.clone(), planned_id.clone());
        } else {
            let mapped_id = deterministic_legacy_id(
                "fieldnotes",
                &fn_data.fingerprint,
                "domain_tags",
                &dom.id,
            );
            let exists = row_exists_by_id(vault, "learning_domains", &mapped_id)?;
            if exists {
                counts.learning_domains.already_imported_skipped += 1;
            } else {
                counts.learning_domains.new_count += 1;
            }
            existing_domain_by_key.insert(key.clone(), mapped_id.clone());
            planned_domain_keys.insert(key, mapped_id.clone());
            fn_domain_id_map.insert(dom.id.clone(), mapped_id.clone());
            planned_domains.push(PlannedLearningDomain {
                id: mapped_id,
                name: dom.name.clone(),
                color_token: dom.color_token.clone(),
                created_at: dom.created_at.clone(),
                already_exists: exists,
            });
        }
    }

    // Map legacy student -> mapped class_id for report synthesis
    let mut legacy_student_class_id: HashMap<String, String> = HashMap::new();
    for stu in &fn_data.students {
        if let Some(mapped_cls) = class_id_map.get(&stu.class_id) {
            legacy_student_class_id.insert(stu.id.clone(), mapped_cls.clone());
        }
    }

    // 2. Observations (preserving multi-student and 0-student whole-class links)
    let mut fn_obs_id_map: HashMap<String, String> = HashMap::new();
    for obs in &fn_data.observations {
        let Some(mapped_class_id) = class_id_map.get(&obs.class_id).cloned() else {
            continue;
        };
        let mapped_id =
            deterministic_legacy_id("fieldnotes", &fn_data.fingerprint, "observations", &obs.id);
        let already_exists = row_exists_by_id(vault, "observations", &mapped_id)?;
        if already_exists {
            counts.observations.already_imported_skipped += 1;
        } else {
            counts.observations.new_count += 1;
        }
        fn_obs_id_map.insert(obs.id.clone(), mapped_id.clone());

        let mut student_ids = Vec::new();
        let mut seen_s = HashSet::new();
        for sid in &obs.student_ids {
            if let Some(mapped_s) = student_id_map.get(sid) {
                if seen_s.insert(mapped_s.clone()) {
                    student_ids.push(mapped_s.clone());
                }
            }
        }
        let mut domain_ids = Vec::new();
        let mut seen_d = HashSet::new();
        for did in &obs.domain_ids {
            if let Some(mapped_d) = fn_domain_id_map.get(did) {
                if seen_d.insert(mapped_d.clone()) {
                    domain_ids.push(mapped_d.clone());
                }
            }
        }

        planned_observations.push(PlannedObservation {
            id: mapped_id,
            class_id: mapped_class_id,
            raw_text: obs.raw_text.clone(),
            is_quote: obs.is_quote,
            is_milestone: obs.is_milestone,
            starred: obs.starred,
            context_text: obs.context_text.clone(),
            observed_at: obs.observed_at.clone(),
            created_at: obs.created_at.clone(),
            updated_at: obs.updated_at.clone(),
            student_ids,
            domain_ids,
            already_exists,
        });
    }

    // 3. Unsorted Notes (unresolved inbox_items only; reader already filtered resolved_at IS NULL)
    for item in &fn_data.unsorted_notes {
        let Some(mapped_class_id) = class_id_map.get(&item.class_id).cloned() else {
            continue;
        };
        let mapped_id =
            deterministic_legacy_id("fieldnotes", &fn_data.fingerprint, "inbox_items", &item.id);
        let already_exists = row_exists_by_id(vault, "unsorted_notes", &mapped_id)?;
        if already_exists {
            counts.unsorted_notes.already_imported_skipped += 1;
        } else {
            counts.unsorted_notes.new_count += 1;
        }
        planned_unsorted_notes.push(PlannedUnsortedNote {
            id: mapped_id,
            class_id: mapped_class_id,
            raw_text: item.raw_text.clone(),
            source: item.source.clone(),
            captured_at: item.captured_at.clone(),
            created_at: item.created_at.clone(),
            updated_at: item.updated_at.clone(),
            already_exists,
        });
    }

    // 4. Monthly Reports + Orphan Collation Report Synthesis
    // Keyed by (legacy_student_id, month_trimmed) -> mapped monthly_report_id
    let mut report_id_by_student_month: HashMap<(String, String), String> = HashMap::new();

    for rep in &fn_data.reports {
        let Some(mapped_student_id) = student_id_map.get(&rep.student_id).cloned() else {
            continue;
        };
        let Some(mapped_class_id) = legacy_student_class_id.get(&rep.student_id).cloned() else {
            continue;
        };
        let mapped_id =
            deterministic_legacy_id("fieldnotes", &fn_data.fingerprint, "reports", &rep.id);
        let already_exists = row_exists_by_id(vault, "monthly_reports", &mapped_id)?;
        if already_exists {
            counts.monthly_reports.already_imported_skipped += 1;
        } else {
            counts.monthly_reports.new_count += 1;
        }
        let (period_start, period_end, period_label) =
            convert_month_to_period(&rep.month, warnings);
        report_id_by_student_month
            .insert((rep.student_id.clone(), rep.month.trim().to_string()), mapped_id.clone());

        let mut observation_ids = Vec::new();
        let mut seen_o = HashSet::new();
        for oid in &rep.observation_ids {
            if let Some(mapped_o) = fn_obs_id_map.get(oid) {
                if seen_o.insert(mapped_o.clone()) {
                    observation_ids.push(mapped_o.clone());
                }
            }
        }

        planned_monthly_reports.push(PlannedMonthlyReport {
            id: mapped_id,
            class_id: mapped_class_id,
            student_id: mapped_student_id,
            period_start,
            period_end,
            period_label,
            status: rep.status.clone(),
            draft_text: rep.draft_text.clone(),
            teacher_edited: rep.teacher_edited,
            created_at: rep.created_at.clone(),
            updated_at: rep.updated_at.clone(),
            observation_ids,
            already_exists,
        });
    }

    // Scan collation_groups & collation_observation_overrides for orphan (student_id, month) keys
    let mut orphan_keys: BTreeMap<(String, String), String> = BTreeMap::new();
    for cg in &fn_data.collation_groups {
        let key = (cg.student_id.clone(), cg.month.trim().to_string());
        if !report_id_by_student_month.contains_key(&key) {
            orphan_keys.entry(key).or_insert_with(|| cg.created_at.clone());
        }
    }
    for ov in &fn_data.collation_overrides {
        let key = (ov.student_id.clone(), ov.month.trim().to_string());
        if !report_id_by_student_month.contains_key(&key) {
            orphan_keys.entry(key).or_insert_with(|| now.to_string());
        }
    }

    for ((legacy_student_id, month), ts) in orphan_keys {
        let Some(mapped_student_id) = student_id_map.get(&legacy_student_id).cloned() else {
            continue;
        };
        let Some(mapped_class_id) = legacy_student_class_id.get(&legacy_student_id).cloned() else {
            continue;
        };
        let synth_key = format!("{legacy_student_id}:{month}");
        let mapped_id = deterministic_legacy_id(
            "fieldnotes",
            &fn_data.fingerprint,
            "synthesized_reports",
            &synth_key,
        );
        let already_exists = row_exists_by_id(vault, "monthly_reports", &mapped_id)?;
        if already_exists {
            counts.synthesized_monthly_reports.already_imported_skipped += 1;
        } else {
            counts.synthesized_monthly_reports.new_count += 1;
        }
        let (period_start, period_end, period_label) = convert_month_to_period(&month, warnings);
        report_id_by_student_month
            .insert((legacy_student_id, month), mapped_id.clone());

        planned_monthly_reports.push(PlannedMonthlyReport {
            id: mapped_id,
            class_id: mapped_class_id,
            student_id: mapped_student_id,
            period_start,
            period_end,
            period_label,
            status: "todo".to_string(),
            draft_text: String::new(),
            teacher_edited: false,
            created_at: ts.clone(),
            updated_at: ts,
            observation_ids: Vec::new(),
            already_exists,
        });
    }

    // 5. Collation Groups
    for cg in &fn_data.collation_groups {
        let Some(mapped_student_id) = student_id_map.get(&cg.student_id).cloned() else {
            continue;
        };
        let Some(mapped_report_id) = report_id_by_student_month
            .get(&(cg.student_id.clone(), cg.month.trim().to_string()))
            .cloned()
        else {
            continue;
        };
        let mapped_id = deterministic_legacy_id(
            "fieldnotes",
            &fn_data.fingerprint,
            "collation_groups",
            &cg.id,
        );
        let already_exists = row_exists_by_id(vault, "collation_groups", &mapped_id)?;
        if already_exists {
            counts.collation_groups.already_imported_skipped += 1;
        } else {
            counts.collation_groups.new_count += 1;
        }

        let mut observation_ids = Vec::new();
        let mut seen_o = HashSet::new();
        for oid in &cg.observation_ids {
            if let Some(mapped_o) = fn_obs_id_map.get(oid) {
                if seen_o.insert(mapped_o.clone()) {
                    observation_ids.push(mapped_o.clone());
                }
            }
        }

        planned_collation_groups.push(PlannedCollationGroup {
            id: mapped_id,
            monthly_report_id: mapped_report_id,
            student_id: mapped_student_id,
            group_type: cg.group_type.clone(),
            summary_text: cg.summary_text.clone(),
            teacher_edited: cg.teacher_edited,
            created_at: cg.created_at.clone(),
            updated_at: cg.updated_at.clone(),
            observation_ids,
            already_exists,
        });
    }

    // 6. Durable Collation Observation Overrides
    let mut seen_overrides: HashSet<(String, String)> = HashSet::new();
    for ov in &fn_data.collation_overrides {
        let Some(mapped_report_id) = report_id_by_student_month
            .get(&(ov.student_id.clone(), ov.month.trim().to_string()))
            .cloned()
        else {
            continue;
        };
        let Some(mapped_obs_id) = fn_obs_id_map.get(&ov.observation_id).cloned() else {
            continue;
        };
        if !seen_overrides.insert((mapped_report_id.clone(), mapped_obs_id.clone())) {
            continue;
        }
        let already_exists = pair_exists(
            vault,
            "collation_observation_overrides",
            "monthly_report_id",
            &mapped_report_id,
            "observation_id",
            &mapped_obs_id,
        )?;
        if already_exists {
            counts.collation_overrides.already_imported_skipped += 1;
        } else {
            counts.collation_overrides.new_count += 1;
        }
        planned_collation_overrides.push(PlannedCollationOverride {
            monthly_report_id: mapped_report_id,
            observation_id: mapped_obs_id,
            already_exists,
        });
    }

    Ok(())
}
