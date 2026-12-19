//! **Class Pulse**: one short, teacher-editable planning snapshot per **Class** with an optional
//! pinned **Active Theme** (`ADR-0021`). Synced domain data (`class_pulses`, `ADR-0015`).

use chrono::{DateTime, Utc};
use rusqlite::{params, OptionalExtension, TransactionBehavior};
use serde::{Deserialize, Serialize};

use crate::vault::lesson_reflections::parse_planning_instant;
use crate::vault::{Vault, VaultError};

/// A non-empty **Class Pulse** is stale once this many days pass since its last refresh.
pub const CLASS_PULSE_STALE_AFTER_DAYS: i64 = 21;
/// Sanity cap on the Markdown body (UI guidance is ~150 words / 5–8 bullets).
pub const CLASS_PULSE_BODY_MAX_CHARS: usize = 4_000;
/// Cap on the single-line theme focus note.
pub const CLASS_PULSE_FOCUS_NOTE_MAX_CHARS: usize = 280;

/// Lightweight **Theme** reference embedded in planning payloads.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct PlanningThemeRef {
    pub id: String,
    pub name: String,
    pub icon: String,
    pub color: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct ClassPulse {
    pub class_id: String,
    pub current_theme_id: Option<String>,
    pub active_theme: Option<PlanningThemeRef>,
    pub theme_focus_note: Option<String>,
    pub body_markdown: String,
    pub teacher_edited: bool,
    pub last_refreshed_at: Option<String>,
    pub created_at: String,
    pub updated_at: String,
    /// Whole days since `COALESCE(last_refreshed_at, updated_at)`.
    pub age_days: i64,
    /// `true` when `body_markdown` is non-empty and `age_days >= 21`.
    pub is_stale: bool,
}

/// Who is writing the **Class Pulse**: a direct teacher edit, or an AI refresh the teacher accepted.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum ClassPulseEditSource {
    #[default]
    Teacher,
    AiRefresh,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct UpsertClassPulseInput {
    pub class_id: String,
    /// New Markdown body; `None` keeps the current body. Required for `ai_refresh`.
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub body_markdown: Option<String>,
    /// New pinned **Active Theme**; `None` preserves the current pin unless `clear_current_theme`.
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub current_theme_id: Option<String>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub clear_current_theme: bool,
    /// New focus line; `None` preserves the current note unless `clear_theme_focus_note`.
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub theme_focus_note: Option<String>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub clear_theme_focus_note: bool,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub source: ClassPulseEditSource,
    /// AI refreshes refuse to replace a teacher-edited pulse unless this is `true`
    /// (passed only after explicit teacher confirmation).
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub overwrite_teacher_edited: bool,
}

struct ClassPulseRow {
    class_id: String,
    current_theme_id: Option<String>,
    theme_focus_note: Option<String>,
    body_markdown: String,
    teacher_edited: bool,
    last_refreshed_at: Option<String>,
    created_at: String,
    updated_at: String,
}

fn normalize_body(raw: &str) -> Result<String, VaultError> {
    let body = raw.trim().to_string();
    let chars = body.chars().count();
    if chars > CLASS_PULSE_BODY_MAX_CHARS {
        return Err(VaultError::Validation(format!(
            "Class Pulse is too long ({chars} characters); keep it under {CLASS_PULSE_BODY_MAX_CHARS} (aim for ~150 words / 5–8 bullets)."
        )));
    }
    Ok(body)
}

fn normalize_focus_note(raw: &str) -> Result<Option<String>, VaultError> {
    let single_line = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    if single_line.is_empty() {
        return Ok(None);
    }
    let chars = single_line.chars().count();
    if chars > CLASS_PULSE_FOCUS_NOTE_MAX_CHARS {
        return Err(VaultError::Validation(format!(
            "Theme focus note is too long ({chars} characters); keep it to one line under {CLASS_PULSE_FOCUS_NOTE_MAX_CHARS}."
        )));
    }
    Ok(Some(single_line))
}

fn age_days_since(reference: &str, now: DateTime<Utc>) -> i64 {
    parse_planning_instant(reference)
        .map(|at| (now - at).num_days().max(0))
        .unwrap_or(0)
}

impl Vault {
    fn load_class_pulse_row(
        conn: &rusqlite::Connection,
        class_id: &str,
    ) -> Result<Option<ClassPulseRow>, VaultError> {
        conn.query_row(
            "SELECT class_id, current_theme_id, theme_focus_note, body_markdown, teacher_edited,
                    last_refreshed_at, created_at, updated_at
             FROM class_pulses
             WHERE class_id = ?1",
            params![class_id],
            |row| {
                Ok(ClassPulseRow {
                    class_id: row.get(0)?,
                    current_theme_id: row.get(1)?,
                    theme_focus_note: row.get(2)?,
                    body_markdown: row.get(3)?,
                    teacher_edited: row.get::<_, i64>(4)? != 0,
                    last_refreshed_at: row.get(5)?,
                    created_at: row.get(6)?,
                    updated_at: row.get(7)?,
                })
            },
        )
        .optional()
        .map_err(VaultError::from)
    }

    pub(crate) fn load_planning_theme_ref(
        &self,
        theme_id: &str,
    ) -> Result<Option<PlanningThemeRef>, VaultError> {
        self.conn
            .query_row(
                "SELECT id, name, icon, color FROM themes WHERE id = ?1",
                params![theme_id],
                |row| {
                    Ok(PlanningThemeRef {
                        id: row.get(0)?,
                        name: row.get(1)?,
                        icon: row.get(2)?,
                        color: row.get(3)?,
                    })
                },
            )
            .optional()
            .map_err(VaultError::from)
    }

    /// Loads the **Class Pulse** for `class_id` (if any), computing age and staleness at `now`.
    pub fn get_class_pulse_at(
        &self,
        class_id: &str,
        now: DateTime<Utc>,
    ) -> Result<Option<ClassPulse>, VaultError> {
        let Some(row) = Self::load_class_pulse_row(&self.conn, class_id)? else {
            return Ok(None);
        };
        let active_theme = match row.current_theme_id.as_deref() {
            Some(theme_id) => self.load_planning_theme_ref(theme_id)?,
            None => None,
        };
        let reference = row.last_refreshed_at.as_deref().unwrap_or(&row.updated_at);
        let age_days = age_days_since(reference, now);
        let is_stale =
            !row.body_markdown.trim().is_empty() && age_days >= CLASS_PULSE_STALE_AFTER_DAYS;
        Ok(Some(ClassPulse {
            class_id: row.class_id,
            current_theme_id: row.current_theme_id,
            active_theme,
            theme_focus_note: row.theme_focus_note,
            body_markdown: row.body_markdown,
            teacher_edited: row.teacher_edited,
            last_refreshed_at: row.last_refreshed_at,
            created_at: row.created_at,
            updated_at: row.updated_at,
            age_days,
            is_stale,
        }))
    }

    pub fn get_class_pulse(&self, class_id: &str) -> Result<Option<ClassPulse>, VaultError> {
        let _ = self.get_class(class_id)?;
        self.get_class_pulse_at(class_id, Utc::now())
    }

    /// Creates or updates the **Class Pulse** for a **Class**.
    ///
    /// - Omitted `current_theme_id` / `theme_focus_note` preserve the pinned **Active Theme**.
    /// - A teacher body edit sets `teacher_edited = 1`; an accepted AI refresh clears it.
    /// - AI refreshes refuse to overwrite a teacher-edited pulse unless `overwrite_teacher_edited`.
    /// - Any body change (or AI refresh) bumps `last_refreshed_at`, which drives staleness and
    ///   the planning-insights delta cutoff.
    pub fn upsert_class_pulse(
        &mut self,
        input: UpsertClassPulseInput,
    ) -> Result<ClassPulse, VaultError> {
        let class_id = input.class_id.trim().to_string();
        let new_body = input.body_markdown.as_deref().map(normalize_body).transpose()?;
        if input.source == ClassPulseEditSource::AiRefresh && new_body.is_none() {
            return Err(VaultError::Validation(
                "An AI Class Pulse refresh must supply body_markdown.".to_string(),
            ));
        }
        let new_focus = if input.clear_theme_focus_note {
            Some(None)
        } else {
            input
                .theme_focus_note
                .as_deref()
                .map(normalize_focus_note)
                .transpose()?
        };
        let new_theme_id = if input.clear_current_theme {
            Some(None)
        } else {
            input
                .current_theme_id
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .map(Some)
        };

        let now = Utc::now();
        let now_str = now.to_rfc3339();
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let class_exists = tx
            .query_row(
                "SELECT 1 FROM classes WHERE id = ?1",
                params![class_id],
                |_| Ok(()),
            )
            .optional()?
            .is_some();
        if !class_exists {
            return Err(VaultError::NotFound(format!("Class not found: {class_id}")));
        }
        if let Some(Some(ref theme_id)) = new_theme_id {
            let theme_exists = tx
                .query_row(
                    "SELECT 1 FROM themes WHERE id = ?1",
                    params![theme_id],
                    |_| Ok(()),
                )
                .optional()?
                .is_some();
            if !theme_exists {
                return Err(VaultError::NotFound(format!("Theme not found: {theme_id}")));
            }
        }

        let existing = Self::load_class_pulse_row(&tx, &class_id)?;
        if input.source == ClassPulseEditSource::AiRefresh
            && existing.as_ref().is_some_and(|row| row.teacher_edited)
            && !input.overwrite_teacher_edited
        {
            return Err(VaultError::Validation(
                "This Class Pulse was edited by the teacher. Confirm with the teacher, then retry with overwrite_teacher_edited = true."
                    .to_string(),
            ));
        }

        let current_body = existing
            .as_ref()
            .map(|row| row.body_markdown.clone())
            .unwrap_or_default();
        let body_changed = new_body.as_ref().is_some_and(|b| *b != current_body);
        let body_markdown = new_body.unwrap_or(current_body);
        let current_theme_id = match new_theme_id {
            Some(next) => next,
            None => existing.as_ref().and_then(|row| row.current_theme_id.clone()),
        };
        let theme_focus_note = match new_focus {
            Some(next) => next,
            None => existing.as_ref().and_then(|row| row.theme_focus_note.clone()),
        };
        let previous_teacher_edited = existing.as_ref().is_some_and(|row| row.teacher_edited);
        let teacher_edited = match input.source {
            ClassPulseEditSource::AiRefresh => false,
            ClassPulseEditSource::Teacher => previous_teacher_edited || body_changed,
        };
        let previous_refreshed = existing.as_ref().and_then(|row| row.last_refreshed_at.clone());
        let last_refreshed_at = if input.source == ClassPulseEditSource::AiRefresh || body_changed {
            Some(now_str.clone())
        } else {
            previous_refreshed
        };

        match existing {
            Some(_) => {
                tx.execute(
                    "UPDATE class_pulses
                     SET current_theme_id = ?2, theme_focus_note = ?3, body_markdown = ?4,
                         teacher_edited = ?5, last_refreshed_at = ?6, updated_at = ?7
                     WHERE class_id = ?1",
                    params![
                        class_id,
                        current_theme_id,
                        theme_focus_note,
                        body_markdown,
                        teacher_edited as i64,
                        last_refreshed_at,
                        now_str
                    ],
                )?;
            }
            None => {
                tx.execute(
                    "INSERT INTO class_pulses (class_id, current_theme_id, theme_focus_note, body_markdown,
                                               teacher_edited, last_refreshed_at, created_at, updated_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?7)",
                    params![
                        class_id,
                        current_theme_id,
                        theme_focus_note,
                        body_markdown,
                        teacher_edited as i64,
                        last_refreshed_at,
                        now_str
                    ],
                )?;
            }
        }
        tx.commit()?;

        self.get_class_pulse_at(&class_id, now)?
            .ok_or_else(|| VaultError::NotFound(format!("Class Pulse not found: {class_id}")))
    }
}

#[cfg(test)]
mod tests {
    use chrono::Duration;
    use tempfile::TempDir;

    use super::*;
    use crate::vault::{CreateClassInput, CreateThemeInput};

    fn setup() -> (TempDir, Vault, String, String, String) {
        let dir = TempDir::new().expect("temp dir");
        let mut vault = Vault::create(&dir.path().join("Vault")).expect("vault");
        let class = vault
            .create_class(CreateClassInput {
                name: "K2 Bears".to_string(),
                ..Default::default()
            })
            .expect("class");
        let insects = vault
            .create_theme(CreateThemeInput {
                name: "Insects".to_string(),
                icon: "bug".to_string(),
                color: "emerald".to_string(),
            })
            .expect("theme");
        let weather = vault
            .create_theme(CreateThemeInput {
                name: "Weather".to_string(),
                ..Default::default()
            })
            .expect("theme");
        (dir, vault, class.id, insects.id, weather.id)
    }

    #[test]
    fn teacher_edit_sets_flag_ai_refresh_guard_and_theme_preservation() {
        let (dir, mut vault, class_id, insects, weather) = setup();
        assert!(vault.get_class_pulse(&class_id).expect("get").is_none());
        assert!(matches!(
            vault.get_class_pulse("missing"),
            Err(VaultError::NotFound(_))
        ));

        // Teacher pins a Theme only: no body change, so not teacher_edited and not refreshed.
        let pinned = vault
            .upsert_class_pulse(UpsertClassPulseInput {
                class_id: class_id.clone(),
                current_theme_id: Some(insects.clone()),
                theme_focus_note: Some("Week 3 of 8 —\n insects & garden habitats".to_string()),
                ..Default::default()
            })
            .expect("pin theme");
        assert_eq!(pinned.active_theme.as_ref().map(|t| t.name.as_str()), Some("Insects"));
        assert_eq!(pinned.active_theme.as_ref().map(|t| t.icon.as_str()), Some("bug"));
        assert_eq!(
            pinned.theme_focus_note.as_deref(),
            Some("Week 3 of 8 — insects & garden habitats")
        );
        assert!(!pinned.teacher_edited);
        assert_eq!(pinned.last_refreshed_at, None);
        assert!(!pinned.is_stale, "empty body is never stale");

        // AI refresh without a body is rejected.
        assert!(matches!(
            vault.upsert_class_pulse(UpsertClassPulseInput {
                class_id: class_id.clone(),
                source: ClassPulseEditSource::AiRefresh,
                ..Default::default()
            }),
            Err(VaultError::Validation(_))
        ));

        // AI refresh writes body, keeps the pinned Theme + focus, sets last_refreshed_at.
        let refreshed = vault
            .upsert_class_pulse(UpsertClassPulseInput {
                class_id: class_id.clone(),
                body_markdown: Some("- Loves bugs\n- 10-minute sweet spot".to_string()),
                source: ClassPulseEditSource::AiRefresh,
                ..Default::default()
            })
            .expect("ai refresh");
        assert_eq!(refreshed.current_theme_id.as_deref(), Some(insects.as_str()));
        assert_eq!(
            refreshed.theme_focus_note.as_deref(),
            Some("Week 3 of 8 — insects & garden habitats")
        );
        assert!(!refreshed.teacher_edited);
        assert!(refreshed.last_refreshed_at.is_some());
        assert_eq!(refreshed.age_days, 0);

        // Teacher edits body -> teacher_edited.
        let edited = vault
            .upsert_class_pulse(UpsertClassPulseInput {
                class_id: class_id.clone(),
                body_markdown: Some("- Loves bugs\n- 8-minute sweet spot".to_string()),
                ..Default::default()
            })
            .expect("teacher edit");
        assert!(edited.teacher_edited);

        // AI refresh now refused without overwrite flag; body untouched.
        assert!(matches!(
            vault.upsert_class_pulse(UpsertClassPulseInput {
                class_id: class_id.clone(),
                body_markdown: Some("- AI rewrite".to_string()),
                source: ClassPulseEditSource::AiRefresh,
                ..Default::default()
            }),
            Err(VaultError::Validation(_))
        ));
        assert_eq!(
            vault.get_class_pulse(&class_id).unwrap().unwrap().body_markdown,
            "- Loves bugs\n- 8-minute sweet spot"
        );

        // With confirmation it overwrites, clears teacher_edited, and may switch the Theme.
        let overwritten = vault
            .upsert_class_pulse(UpsertClassPulseInput {
                class_id: class_id.clone(),
                body_markdown: Some("- AI rewrite".to_string()),
                current_theme_id: Some(weather.clone()),
                source: ClassPulseEditSource::AiRefresh,
                overwrite_teacher_edited: true,
                ..Default::default()
            })
            .expect("overwrite");
        assert!(!overwritten.teacher_edited);
        assert_eq!(overwritten.current_theme_id.as_deref(), Some(weather.as_str()));
        assert_eq!(
            overwritten.theme_focus_note.as_deref(),
            Some("Week 3 of 8 — insects & garden habitats"),
            "focus note preserved when omitted"
        );

        // Clearing flags.
        let cleared = vault
            .upsert_class_pulse(UpsertClassPulseInput {
                class_id: class_id.clone(),
                clear_current_theme: true,
                clear_theme_focus_note: true,
                ..Default::default()
            })
            .expect("clear");
        assert_eq!(cleared.current_theme_id, None);
        assert_eq!(cleared.active_theme, None);
        assert_eq!(cleared.theme_focus_note, None);
        assert!(!cleared.teacher_edited, "theme-only edits leave teacher_edited untouched");

        // Validation: unknown theme, unknown class, too-long body/focus.
        assert!(matches!(
            vault.upsert_class_pulse(UpsertClassPulseInput {
                class_id: class_id.clone(),
                current_theme_id: Some("missing".to_string()),
                ..Default::default()
            }),
            Err(VaultError::NotFound(_))
        ));
        assert!(matches!(
            vault.upsert_class_pulse(UpsertClassPulseInput {
                class_id: "missing".to_string(),
                body_markdown: Some("x".to_string()),
                ..Default::default()
            }),
            Err(VaultError::NotFound(_))
        ));
        assert!(matches!(
            vault.upsert_class_pulse(UpsertClassPulseInput {
                class_id: class_id.clone(),
                body_markdown: Some("x".repeat(CLASS_PULSE_BODY_MAX_CHARS + 1)),
                ..Default::default()
            }),
            Err(VaultError::Validation(_))
        ));
        assert!(matches!(
            vault.upsert_class_pulse(UpsertClassPulseInput {
                class_id: class_id.clone(),
                theme_focus_note: Some("y".repeat(CLASS_PULSE_FOCUS_NOTE_MAX_CHARS + 1)),
                ..Default::default()
            }),
            Err(VaultError::Validation(_))
        ));

        // Deleting the pinned Theme sets current_theme_id to NULL (pulse survives).
        vault
            .upsert_class_pulse(UpsertClassPulseInput {
                class_id: class_id.clone(),
                current_theme_id: Some(insects.clone()),
                ..Default::default()
            })
            .expect("re-pin");
        vault.delete_theme(&insects).expect("delete theme");
        let after_theme_delete = vault.get_class_pulse(&class_id).unwrap().unwrap();
        assert_eq!(after_theme_delete.current_theme_id, None);
        assert_eq!(after_theme_delete.body_markdown, "- AI rewrite");

        // Reopen persists; deleting the Class cascades the pulse.
        let root = dir.path().join("Vault");
        drop(vault);
        let mut vault = Vault::open(&root).expect("reopen");
        assert_eq!(
            vault.get_class_pulse(&class_id).unwrap().unwrap().body_markdown,
            "- AI rewrite"
        );
        vault.delete_class(&class_id).expect("delete class");
        let remaining: i64 = vault
            .conn
            .query_row("SELECT COUNT(*) FROM class_pulses", [], |r| r.get(0))
            .unwrap();
        assert_eq!(remaining, 0);
    }

    #[test]
    fn staleness_uses_last_refreshed_or_updated_at_with_21_day_threshold() {
        let (_dir, mut vault, class_id, _insects, _weather) = setup();
        vault
            .upsert_class_pulse(UpsertClassPulseInput {
                class_id: class_id.clone(),
                body_markdown: Some("- Loves bugs".to_string()),
                ..Default::default()
            })
            .expect("pulse");
        let now = Utc::now();
        let at = |days: i64| {
            vault
                .get_class_pulse_at(&class_id, now + Duration::days(days))
                .unwrap()
                .unwrap()
        };
        assert!(!at(20).is_stale);
        assert_eq!(at(20).age_days, 20);
        assert!(at(21).is_stale);
        assert_eq!(at(21).age_days, 21);

        // Without last_refreshed_at, staleness falls back to updated_at.
        vault
            .conn
            .execute(
                "UPDATE class_pulses SET last_refreshed_at = NULL, updated_at = '2026-01-01T00:00:00Z' WHERE class_id = ?1",
                params![class_id],
            )
            .unwrap();
        let fallback = vault
            .get_class_pulse_at(&class_id, "2026-01-25T00:00:00Z".parse().unwrap())
            .unwrap()
            .unwrap();
        assert_eq!(fallback.age_days, 24);
        assert!(fallback.is_stale);
    }
}
