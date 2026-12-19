use std::collections::HashSet;

use chrono::Utc;
use rusqlite::{params, OptionalExtension, Row, TransactionBehavior};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::vault::classroom_roster::{normalize_optional_text, normalize_required_text};
use crate::vault::{Vault, VaultError};

pub const DEFAULT_LEARNING_DOMAIN_COLOR: &str = "slate";

pub(crate) const STARTER_DOMAIN_SELF_HELP_ID: &str = "5f537db0-0c29-5563-8456-6cda29b3ed8a";
pub(crate) const STARTER_DOMAIN_SOCIAL_ID: &str = "5805aa54-5897-5ae9-8eb3-113501d1e441";
pub(crate) const STARTER_DOMAIN_INQUIRY_ID: &str = "3753e9ee-a2a0-5690-bfdc-e5e00c0d731a";
pub(crate) const STARTER_DOMAIN_LANGUAGE_ID: &str = "a9862a85-2085-585c-9df7-d4165a7f718d";
pub(crate) const STARTER_DOMAIN_MOTOR_ID: &str = "42125dc2-8947-5a05-ad23-a18a4bfec547";
pub(crate) const STARTER_DOMAIN_NUMERACY_ID: &str = "763eda1b-1f76-59d8-a136-92abe6c7d7e8";

const STARTER_REPORT_SECTIONS: &[(&str, &[(&str, &str)])] = &[
    ("Overview", &[]),
    (
        "Social & Self-Help",
        &[
            (STARTER_DOMAIN_SOCIAL_ID, "Social"),
            (STARTER_DOMAIN_SELF_HELP_ID, "Self-Help"),
        ],
    ),
    ("Motor Skills", &[(STARTER_DOMAIN_MOTOR_ID, "Motor")]),
    (
        "Language & Inquiry",
        &[
            (STARTER_DOMAIN_LANGUAGE_ID, "Language"),
            (STARTER_DOMAIN_INQUIRY_ID, "Inquiry"),
            (STARTER_DOMAIN_NUMERACY_ID, "Numeracy"),
        ],
    ),
];

fn resolve_starter_domain_id(
    conn: &rusqlite::Connection,
    canonical_id: &str,
    fallback_name: &str,
) -> Result<Option<String>, VaultError> {
    if let Some(id) = conn
        .query_row(
            "SELECT id FROM learning_domains WHERE id = ?1",
            params![canonical_id],
            |row| row.get::<_, String>(0),
        )
        .optional()?
    {
        return Ok(Some(id));
    }
    conn.query_row(
        "SELECT id FROM learning_domains WHERE LOWER(TRIM(name)) = LOWER(?1) LIMIT 1",
        params![fallback_name],
        |row| row.get::<_, String>(0),
    )
    .optional()
    .map_err(VaultError::from)
}

pub(crate) fn seed_starter_report_sections_in_tx(
    conn: &rusqlite::Connection,
    class_id: &str,
    now: &str,
) -> Result<(), VaultError> {
    for (idx, (section_name, domain_specs)) in STARTER_REPORT_SECTIONS.iter().enumerate() {
        let section_id = Uuid::new_v4().to_string();
        conn.execute(
            "INSERT INTO class_report_sections (id, class_id, name, sort_order, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![section_id, class_id, section_name, idx as i64, now, now],
        )?;
        let mut seen_domains = HashSet::new();
        for (canonical_id, fallback_name) in *domain_specs {
            if let Some(domain_id) = resolve_starter_domain_id(conn, canonical_id, fallback_name)? {
                if seen_domains.insert(domain_id.clone()) {
                    conn.execute(
                        "INSERT INTO report_section_domains (section_id, domain_id) VALUES (?1, ?2)",
                        params![section_id, domain_id],
                    )?;
                }
            }
        }
    }
    Ok(())
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct LearningDomain {
    pub id: String,
    pub name: String,
    pub color_token: String,
    /// Whether **Observations** tagged with this domain feed AI planning (`ADR-0021`).
    /// Defaults to `true`; the starter `Self-Help` domain is seeded `false`.
    pub include_in_planning: bool,
    pub created_at: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct CreateLearningDomainInput {
    pub name: String,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub color_token: Option<String>,
    /// Defaults to `true` when omitted.
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub include_in_planning: Option<bool>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct UpdateLearningDomainInput {
    pub id: String,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub name: Option<String>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub color_token: Option<String>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub include_in_planning: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct ReportSection {
    pub id: String,
    pub class_id: String,
    pub name: String,
    pub sort_order: i64,
    pub domain_ids: Vec<String>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct CreateReportSectionInput {
    pub class_id: String,
    pub name: String,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub sort_order: Option<i64>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub domain_ids: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct UpdateReportSectionInput {
    pub id: String,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub name: Option<String>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub sort_order: Option<i64>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub domain_ids: Option<Vec<String>>,
}

fn map_learning_domain_row(row: &Row<'_>) -> rusqlite::Result<LearningDomain> {
    Ok(LearningDomain {
        id: row.get(0)?,
        name: row.get(1)?,
        color_token: row.get(2)?,
        include_in_planning: row.get::<_, i64>(3)? != 0,
        created_at: row.get(4)?,
    })
}

fn ensure_unique_learning_domain_name(
    conn: &rusqlite::Connection,
    name: &str,
    exclude_id: Option<&str>,
) -> Result<(), VaultError> {
    let needle = name.to_lowercase();
    let mut stmt = conn.prepare("SELECT id, name FROM learning_domains")?;
    let rows = stmt.query_map([], |row| {
        Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
    })?;
    for row in rows {
        let (existing_id, existing_name) = row?;
        if exclude_id.is_some_and(|ex| ex == existing_id) {
            continue;
        }
        if existing_name.trim().to_lowercase() == needle {
            return Err(VaultError::Validation(format!(
                "A learning domain named '{name}' already exists."
            )));
        }
    }
    Ok(())
}

pub(super) fn dedupe_ids(ids: &[String]) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for raw in ids {
        let trimmed = raw.trim();
        if !trimmed.is_empty() && seen.insert(trimmed.to_string()) {
            out.push(trimmed.to_string());
        }
    }
    out
}

pub(super) fn validate_domain_ids_exist(
    conn: &rusqlite::Connection,
    domain_ids: &[String],
) -> Result<(), VaultError> {
    for domain_id in domain_ids {
        let exists: bool = conn
            .query_row(
                "SELECT 1 FROM learning_domains WHERE id = ?1",
                params![domain_id],
                |_| Ok(true),
            )
            .optional()?
            .unwrap_or(false);
        if !exists {
            return Err(VaultError::NotFound(format!(
                "Learning domain not found: {domain_id}"
            )));
        }
    }
    Ok(())
}

fn load_section_domain_ids(
    conn: &rusqlite::Connection,
    section_id: &str,
) -> Result<Vec<String>, VaultError> {
    let mut stmt = conn.prepare(
        "SELECT rsd.domain_id
         FROM report_section_domains rsd
         INNER JOIN learning_domains ld ON ld.id = rsd.domain_id
         WHERE rsd.section_id = ?1
         ORDER BY ld.name COLLATE NOCASE ASC, ld.id ASC",
    )?;
    let rows = stmt.query_map(params![section_id], |row| row.get::<_, String>(0))?;
    rows.collect::<Result<Vec<_>, _>>()
        .map_err(VaultError::from)
}

impl Vault {
    // ========================================================================
    // Learning Domains
    // ========================================================================

    pub fn list_learning_domains(&self) -> Result<Vec<LearningDomain>, VaultError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, name, color_token, include_in_planning, created_at
             FROM learning_domains
             ORDER BY name COLLATE NOCASE ASC, created_at ASC, id ASC",
        )?;
        let rows = stmt.query_map([], map_learning_domain_row)?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(VaultError::from)
    }

    pub fn get_learning_domain(&self, domain_id: &str) -> Result<LearningDomain, VaultError> {
        self.conn
            .query_row(
                "SELECT id, name, color_token, include_in_planning, created_at
                 FROM learning_domains
                 WHERE id = ?1",
                params![domain_id],
                map_learning_domain_row,
            )
            .optional()?
            .ok_or_else(|| {
                VaultError::NotFound(format!("Learning domain not found: {domain_id}"))
            })
    }

    pub fn create_learning_domain(
        &mut self,
        input: CreateLearningDomainInput,
    ) -> Result<LearningDomain, VaultError> {
        let name = normalize_required_text("Learning domain name", &input.name)?;
        let color_token = normalize_optional_text(input.color_token)
            .unwrap_or_else(|| DEFAULT_LEARNING_DOMAIN_COLOR.to_string());
        let include_in_planning = input.include_in_planning.unwrap_or(true);
        let id = Uuid::new_v4().to_string();
        let now = Utc::now().to_rfc3339();

        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        ensure_unique_learning_domain_name(&tx, &name, None)?;
        tx.execute(
            "INSERT INTO learning_domains (id, name, color_token, include_in_planning, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![id, name, color_token, include_in_planning as i64, now],
        )?;
        tx.commit()?;

        self.get_learning_domain(&id)
    }

    pub fn update_learning_domain(
        &mut self,
        input: UpdateLearningDomainInput,
    ) -> Result<LearningDomain, VaultError> {
        let existing = self.get_learning_domain(&input.id)?;
        let name = match input.name {
            Some(raw) => normalize_required_text("Learning domain name", &raw)?,
            None => existing.name,
        };
        let color_token = match input.color_token {
            Some(raw) => normalize_optional_text(Some(raw))
                .unwrap_or_else(|| DEFAULT_LEARNING_DOMAIN_COLOR.to_string()),
            None => existing.color_token,
        };
        let include_in_planning = input
            .include_in_planning
            .unwrap_or(existing.include_in_planning);

        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        ensure_unique_learning_domain_name(&tx, &name, Some(&existing.id))?;
        tx.execute(
            "UPDATE learning_domains
             SET name = ?2, color_token = ?3, include_in_planning = ?4
             WHERE id = ?1",
            params![existing.id, name, color_token, include_in_planning as i64],
        )?;
        tx.commit()?;

        self.get_learning_domain(&existing.id)
    }

    pub fn delete_learning_domain(&mut self, domain_id: &str) -> Result<(), VaultError> {
        let _ = self.get_learning_domain(domain_id)?;
        self.conn.execute(
            "DELETE FROM learning_domains WHERE id = ?1",
            params![domain_id],
        )?;
        Ok(())
    }

    // ========================================================================
    // Per-Class Report Sections & Domain Mappings
    // ========================================================================

    pub fn list_report_sections(&self, class_id: &str) -> Result<Vec<ReportSection>, VaultError> {
        let _ = self.get_class(class_id)?;
        let mut stmt = self.conn.prepare(
            "SELECT id, class_id, name, sort_order, created_at, updated_at
             FROM class_report_sections
             WHERE class_id = ?1
             ORDER BY sort_order ASC, created_at ASC, id ASC",
        )?;
        let base_rows = stmt
            .query_map(params![class_id], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, i64>(3)?,
                    row.get::<_, String>(4)?,
                    row.get::<_, String>(5)?,
                ))
            })?
            .collect::<Result<Vec<_>, _>>()?;

        let mut sections = Vec::with_capacity(base_rows.len());
        for (id, class_id, name, sort_order, created_at, updated_at) in base_rows {
            let domain_ids = load_section_domain_ids(&self.conn, &id)?;
            sections.push(ReportSection {
                id,
                class_id,
                name,
                sort_order,
                domain_ids,
                created_at,
                updated_at,
            });
        }
        Ok(sections)
    }

    pub fn get_report_section(&self, section_id: &str) -> Result<ReportSection, VaultError> {
        let base = self
            .conn
            .query_row(
                "SELECT id, class_id, name, sort_order, created_at, updated_at
                 FROM class_report_sections
                 WHERE id = ?1",
                params![section_id],
                |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, String>(2)?,
                        row.get::<_, i64>(3)?,
                        row.get::<_, String>(4)?,
                        row.get::<_, String>(5)?,
                    ))
                },
            )
            .optional()?
            .ok_or_else(|| {
                VaultError::NotFound(format!("Report section not found: {section_id}"))
            })?;
        let domain_ids = load_section_domain_ids(&self.conn, &base.0)?;
        Ok(ReportSection {
            id: base.0,
            class_id: base.1,
            name: base.2,
            sort_order: base.3,
            domain_ids,
            created_at: base.4,
            updated_at: base.5,
        })
    }

    pub fn create_report_section(
        &mut self,
        input: CreateReportSectionInput,
    ) -> Result<ReportSection, VaultError> {
        let _ = self.get_class(&input.class_id)?;
        let name = normalize_required_text("Report section name", &input.name)?;
        let domain_ids = dedupe_ids(&input.domain_ids);
        let id = Uuid::new_v4().to_string();
        let now = Utc::now().to_rfc3339();

        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        validate_domain_ids_exist(&tx, &domain_ids)?;

        let sort_order = match input.sort_order {
            Some(order) => order,
            None => tx.query_row(
                "SELECT COALESCE(MAX(sort_order) + 1, 0) FROM class_report_sections WHERE class_id = ?1",
                params![input.class_id],
                |row| row.get(0),
            )?,
        };

        tx.execute(
            "INSERT INTO class_report_sections (id, class_id, name, sort_order, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![id, input.class_id, name, sort_order, now, now],
        )?;
        for domain_id in &domain_ids {
            tx.execute(
                "INSERT INTO report_section_domains (section_id, domain_id) VALUES (?1, ?2)",
                params![id, domain_id],
            )?;
        }
        tx.commit()?;

        self.get_report_section(&id)
    }

    pub fn update_report_section(
        &mut self,
        input: UpdateReportSectionInput,
    ) -> Result<ReportSection, VaultError> {
        let existing = self.get_report_section(&input.id)?;
        let name = match input.name {
            Some(raw) => normalize_required_text("Report section name", &raw)?,
            None => existing.name,
        };
        let sort_order = input.sort_order.unwrap_or(existing.sort_order);
        let now = Utc::now().to_rfc3339();

        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute(
            "UPDATE class_report_sections
             SET name = ?2, sort_order = ?3, updated_at = ?4
             WHERE id = ?1",
            params![existing.id, name, sort_order, now],
        )?;
        if let Some(new_domains) = input.domain_ids {
            let deduped = dedupe_ids(&new_domains);
            validate_domain_ids_exist(&tx, &deduped)?;
            tx.execute(
                "DELETE FROM report_section_domains WHERE section_id = ?1",
                params![existing.id],
            )?;
            for domain_id in &deduped {
                tx.execute(
                    "INSERT INTO report_section_domains (section_id, domain_id) VALUES (?1, ?2)",
                    params![existing.id, domain_id],
                )?;
            }
        }
        tx.commit()?;

        self.get_report_section(&existing.id)
    }

    pub fn set_report_section_domains(
        &mut self,
        section_id: &str,
        domain_ids: &[String],
    ) -> Result<ReportSection, VaultError> {
        self.update_report_section(UpdateReportSectionInput {
            id: section_id.to_string(),
            domain_ids: Some(domain_ids.to_vec()),
            ..Default::default()
        })
    }

    pub fn reorder_report_sections(
        &mut self,
        class_id: &str,
        ordered_section_ids: &[String],
    ) -> Result<Vec<ReportSection>, VaultError> {
        let existing = self.list_report_sections(class_id)?;
        let existing_ids: HashSet<String> = existing.iter().map(|s| s.id.clone()).collect();
        let deduped = dedupe_ids(ordered_section_ids);
        if deduped.len() != ordered_section_ids.len()
            || deduped.len() != existing_ids.len()
            || !deduped.iter().all(|id| existing_ids.contains(id))
        {
            return Err(VaultError::Validation(
                "ordered_section_ids must contain every report section for the class exactly once."
                    .to_string(),
            ));
        }

        let now = Utc::now().to_rfc3339();
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        for (idx, section_id) in deduped.iter().enumerate() {
            tx.execute(
                "UPDATE class_report_sections
                 SET sort_order = ?2, updated_at = ?3
                 WHERE id = ?1 AND class_id = ?4",
                params![section_id, idx as i64, now, class_id],
            )?;
        }
        tx.commit()?;

        self.list_report_sections(class_id)
    }

    pub fn delete_report_section(&mut self, section_id: &str) -> Result<(), VaultError> {
        let _ = self.get_report_section(section_id)?;
        self.conn.execute(
            "DELETE FROM class_report_sections WHERE id = ?1",
            params![section_id],
        )?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use tempfile::TempDir;

    use super::*;
    use crate::vault::CreateClassInput;

    #[test]
    fn learning_domains_and_report_sections_crud_ordering_and_mappings() {
        let dir = TempDir::new().expect("temp dir");
        let vault_root = dir.path().join("Vault");
        let mut vault = Vault::create(&vault_root).expect("create vault");

        // 6 starter domains pre-seeded
        let starters = vault.list_learning_domains().expect("list starters");
        assert_eq!(starters.len(), 6);
        let social = starters
            .iter()
            .find(|d| d.name == "Social")
            .expect("Social starter")
            .clone();
        let motor = starters
            .iter()
            .find(|d| d.name == "Motor")
            .expect("Motor starter")
            .clone();

        // Duplicate name (case-insensitive) refused
        assert!(matches!(
            vault.create_learning_domain(CreateLearningDomainInput {
                name: "social".to_string(),
                ..Default::default()
            }),
            Err(VaultError::Validation(_))
        ));

        let phonics = vault
            .create_learning_domain(CreateLearningDomainInput {
                name: "Phonics".to_string(),
                color_token: Some("indigo".to_string()),
                ..Default::default()
            })
            .expect("create Phonics");
        assert_eq!(phonics.color_token, "indigo");
        assert!(phonics.include_in_planning, "new domains default to planning");

        // Starter Self-Help is seeded out of planning; others are in.
        let self_help = starters
            .iter()
            .find(|d| d.name == "Self-Help")
            .expect("Self-Help starter");
        assert_eq!(self_help.id, STARTER_DOMAIN_SELF_HELP_ID);
        assert!(!self_help.include_in_planning);
        assert!(starters
            .iter()
            .filter(|d| d.name != "Self-Help")
            .all(|d| d.include_in_planning));

        let naps = vault
            .create_learning_domain(CreateLearningDomainInput {
                name: "Naps".to_string(),
                include_in_planning: Some(false),
                ..Default::default()
            })
            .expect("create Naps");
        assert!(!naps.include_in_planning);
        let naps = vault
            .update_learning_domain(UpdateLearningDomainInput {
                id: naps.id.clone(),
                color_token: Some("amber".to_string()),
                ..Default::default()
            })
            .expect("recolor Naps");
        assert!(!naps.include_in_planning, "omitted flag is preserved");
        let naps = vault
            .update_learning_domain(UpdateLearningDomainInput {
                id: naps.id.clone(),
                include_in_planning: Some(true),
                ..Default::default()
            })
            .expect("include Naps");
        assert!(naps.include_in_planning);

        let phonics = vault
            .update_learning_domain(UpdateLearningDomainInput {
                id: phonics.id.clone(),
                name: Some("Phonics & Reading".to_string()),
                ..Default::default()
            })
            .expect("rename Phonics");
        assert_eq!(phonics.name, "Phonics & Reading");

        // Per-class Report Sections with many-to-many domain mappings & ordering
        let class = vault
            .create_class(CreateClassInput {
                name: "Nursery Rabbits".to_string(),
                ..Default::default()
            })
            .expect("create class");

        let overview = vault
            .create_report_section(CreateReportSectionInput {
                class_id: class.id.clone(),
                name: "Overview".to_string(),
                sort_order: None,
                domain_ids: vec![],
            })
            .expect("create Overview");
        let social_sec = vault
            .create_report_section(CreateReportSectionInput {
                class_id: class.id.clone(),
                name: "Social & Motor".to_string(),
                sort_order: None,
                domain_ids: vec![social.id.clone(), motor.id.clone(), social.id.clone()],
            })
            .expect("create Social & Motor");
        assert_eq!(social_sec.domain_ids.len(), 2);

        // Unknown domain_id fails cleanly
        assert!(matches!(
            vault.create_report_section(CreateReportSectionInput {
                class_id: class.id.clone(),
                name: "Bad".to_string(),
                sort_order: None,
                domain_ids: vec!["missing-domain".to_string()],
            }),
            Err(VaultError::NotFound(_))
        ));

        // Reorder sections
        let reordered = vault
            .reorder_report_sections(&class.id, &[social_sec.id.clone(), overview.id.clone()])
            .expect("reorder sections");
        assert_eq!(reordered[0].id, social_sec.id);
        assert_eq!(reordered[0].sort_order, 0);
        assert_eq!(reordered[1].id, overview.id);
        assert_eq!(reordered[1].sort_order, 1);

        // Update mapped domains
        let updated = vault
            .set_report_section_domains(&social_sec.id, &[phonics.id.clone()])
            .expect("remap domains");
        assert_eq!(updated.domain_ids, vec![phonics.id.clone()]);

        // Deleting a learning domain cascades from report_section_domains cleanly
        vault
            .delete_learning_domain(&phonics.id)
            .expect("delete Phonics");
        let after_delete = vault
            .get_report_section(&social_sec.id)
            .expect("get section");
        assert!(after_delete.domain_ids.is_empty());
    }
}
