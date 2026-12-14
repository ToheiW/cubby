//! Conflict-preserving Markdown note merging, Prep Checklist set-union merging,
//! deterministic UNIQUE `tags` / `print_profiles` / `learning_domains` canonicalization,
//! and legacy UUIDv4 `timetable_week_rows` reconciliation (`ADR-0015`).

use std::collections::BTreeSet;

use chrono::{DateTime, Utc};
use rusqlite::{params, OptionalExtension, Transaction};
use serde_json::{Map, Value};

use crate::vault::sync::hlc::HlcTimestamp;
use crate::vault::sync::schema::{build_canonical_pk_json, build_single_pk_json, table_schema};
use crate::vault::{deterministic_timetable_week_row_id, VaultError};

/// Formats the UTC calendar date (`YYYY-MM-DD`) derived from an HLC timestamp's `wall_ms`.
pub fn format_hlc_utc_date(hlc: &HlcTimestamp) -> String {
    let secs = (hlc.wall_ms / 1000) as i64;
    let nanos = ((hlc.wall_ms % 1000) * 1_000_000) as u32;
    DateTime::<Utc>::from_timestamp(secs, nanos)
        .map(|dt| dt.format("%Y-%m-%d").to_string())
        .unwrap_or_else(|| "1970-01-01".to_string())
}

/// Symmetrically merges two concurrent Markdown note edits so neither teacher note is ever
/// silently overwritten.
///
/// - If both sides are identical or one is empty/whitespace-only, returns the non-empty side cleanly.
/// - If either side already contains the other side verbatim (idempotence when applying a converged
///   merge op), returns the superset cleanly without nesting duplicate conflict blocks.
/// - Otherwise orders the higher-HLC text first and appends the lower-HLC text under a clearly
///   marked `--- Sync Conflict (<LoserDevice>, <LoserDate>) ---` block so BOTH peers compute the
///   exact same byte-for-byte merged result regardless of sync direction.
pub fn merge_concurrent_markdown_notes(
    local_text: &str,
    local_hlc: &HlcTimestamp,
    local_device_name: &str,
    incoming_text: &str,
    incoming_hlc: &HlcTimestamp,
    incoming_device_name: &str,
) -> String {
    let local_trimmed = local_text.trim();
    let incoming_trimmed = incoming_text.trim();

    if local_text == incoming_text {
        return incoming_text.to_string();
    }
    if local_trimmed.is_empty() {
        return incoming_text.to_string();
    }
    if incoming_trimmed.is_empty() {
        return local_text.to_string();
    }

    // Idempotence guard: only apply when one side is an existing conflict-merged note
    // (`--- Sync Conflict (...) ---`) whose trimmed sections already contain every trimmed section
    // of the other side verbatim (never drop ordinary concurrent edits that happen to be substrings).
    if is_conflict_superset(incoming_text, local_text) {
        return incoming_text.to_string();
    }
    if is_conflict_superset(local_text, incoming_text) {
        return local_text.to_string();
    }

    let (primary, secondary, loser_hlc, loser_device) = if incoming_hlc >= local_hlc {
        (incoming_text, local_text, local_hlc, local_device_name)
    } else {
        (local_text, incoming_text, incoming_hlc, incoming_device_name)
    };

    let device_label = if loser_device.trim().is_empty() {
        loser_hlc.device_id.as_str()
    } else {
        loser_device.trim()
    };
    let date_label = format_hlc_utc_date(loser_hlc);

    format!(
        "{}\n\n--- Sync Conflict ({device_label}, {date_label}) ---\n{}",
        primary.trim_end(),
        secondary.trim_start()
    )
}

fn is_conflict_header_line(line: &str) -> bool {
    let trimmed = line.trim();
    trimmed.starts_with("--- Sync Conflict (") && trimmed.ends_with(") ---")
}

fn split_conflict_sections(text: &str) -> (bool, Vec<String>) {
    let mut has_header = false;
    let mut sections = Vec::new();
    let mut current = Vec::new();
    for line in text.lines() {
        if is_conflict_header_line(line) {
            has_header = true;
            let section = current.join("\n").trim().to_string();
            if !section.is_empty() {
                sections.push(section);
            }
            current.clear();
        } else {
            current.push(line);
        }
    }
    let tail = current.join("\n").trim().to_string();
    if !tail.is_empty() {
        sections.push(tail);
    }
    (has_header, sections)
}

fn is_conflict_superset(candidate: &str, other: &str) -> bool {
    let (candidate_has_header, candidate_sections) = split_conflict_sections(candidate);
    if !candidate_has_header {
        return false;
    }
    let (_, other_sections) = split_conflict_sections(other);
    !other_sections.is_empty()
        && other_sections
            .iter()
            .all(|sec| candidate_sections.iter().any(|cand| cand == sec))
}

/// Merges two `completed_steps_json` JSON arrays by deterministic sorted set-union so concurrent
/// Prep Checklist checkoffs (e.g. *Print* on MacBook + *Laminate* on iPhone) are never lost.
pub fn merge_prep_completed_steps_json(local_json: &str, incoming_json: &str) -> String {
    let mut union = BTreeSet::new();
    for raw in [local_json, incoming_json] {
        if let Ok(items) = serde_json::from_str::<Vec<String>>(raw) {
            for item in items {
                let trimmed = item.trim();
                if !trimmed.is_empty() {
                    union.insert(trimmed.to_string());
                }
            }
        }
    }
    let sorted: Vec<String> = union.into_iter().collect();
    serde_json::to_string(&sorted).unwrap_or_else(|_| "[]".to_string())
}

/// Result of canonicalizing a conflicting `tags`, `print_profiles`, or legacy `timetable_week_rows`
/// identity collision.
#[derive(Debug, Clone)]
pub struct UniqueNameResolution {
    /// Deterministic canonical winner ID (`min(local_id, incoming_id)` or deterministic UUIDv5).
    pub canonical_id: String,
    /// Loser ID that was merged into `canonical_id`, if different from `canonical_id`.
    pub remapped_loser_id: Option<String>,
    /// True if the local DB had a colliding row under a different ID that was replaced/remapped.
    pub local_was_loser: bool,
    /// True if the incoming row was the loser AND `incoming_id` also existed as a distinct local
    /// row whose join-table links were remapped into `canonical_id` and deleted locally.
    pub incoming_loser_existed_locally: bool,
    /// Original local row snapshot before deletion (populated when `local_was_loser == true`),
    /// allowing the caller to preserve newer local metadata under LWW.
    pub loser_local_row: Option<Map<String, Value>>,
    /// Original local row HLC from `sync_row_clock` before deletion (when `local_was_loser == true`).
    pub loser_local_hlc: Option<String>,
    /// Weekdays whose `timetable_week_slots` rows were migrated from `loser_id -> canonical_id`
    /// (populated for `timetable_week_rows` when `local_was_loser == true`).
    pub migrated_slot_weekdays: Vec<i64>,
    /// `timetable_slot_items.id` values migrated from `loser_id -> canonical_id`.
    pub migrated_slot_item_ids: Vec<String>,
}

impl UniqueNameResolution {
    fn unchanged(id: &str) -> Self {
        Self {
            canonical_id: id.to_string(),
            remapped_loser_id: None,
            local_was_loser: false,
            incoming_loser_existed_locally: false,
            loser_local_row: None,
            loser_local_hlc: None,
            migrated_slot_weekdays: Vec::new(),
            migrated_slot_item_ids: Vec::new(),
        }
    }

    fn incoming_was_loser(canonical_local_id: String, incoming_loser_id: &str) -> Self {
        Self {
            canonical_id: canonical_local_id,
            remapped_loser_id: Some(incoming_loser_id.to_string()),
            local_was_loser: false,
            incoming_loser_existed_locally: false,
            loser_local_row: None,
            loser_local_hlc: None,
            migrated_slot_weekdays: Vec::new(),
            migrated_slot_item_ids: Vec::new(),
        }
    }
}

/// Resolves a case-insensitive UNIQUE name collision on `tags` (`LOWER(name)`).
///
/// Deterministic winner rule: lexicographically smallest `id` (`min(local_id, incoming_id)`).
/// When the local row is the loser, remaps `lesson_tags`, `asset_tags`, and `asset_group_tags`
/// onto `canonical_id` (using `INSERT OR IGNORE` to avoid composite PK duplicates), removes
/// the loser `tags` row + tombstones it in `sync_row_clock`, and returns the loser's pre-delete
/// row snapshot + HLC so LWW metadata is preserved.
pub fn reconcile_tag_unique_name(
    tx: &Transaction<'_>,
    incoming_id: &str,
    incoming_name: &str,
    op_hlc: &str,
) -> Result<UniqueNameResolution, VaultError> {
    let existing: Option<(String, String, String)> = tx
        .query_row(
            "SELECT id, name, created_at FROM tags WHERE LOWER(name) = LOWER(?1) AND id != ?2",
            params![incoming_name, incoming_id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .optional()?;

    let Some((local_id, local_name, local_created_at)) = existing else {
        return Ok(UniqueNameResolution::unchanged(incoming_id));
    };

    if local_id.as_str() < incoming_id {
        let incoming_exists_locally: bool = tx
            .query_row(
                "SELECT 1 FROM learning_domains WHERE id = ?1",
                params![incoming_id],
                |_| Ok(true),
            )
            .optional()?
            .unwrap_or(false);
        let mut res = UniqueNameResolution::incoming_was_loser(local_id.clone(), incoming_id);
        if incoming_exists_locally {
            tx.execute(
                "INSERT OR IGNORE INTO observation_domains (observation_id, domain_id)
                 SELECT observation_id, ?1 FROM observation_domains WHERE domain_id = ?2",
                params![local_id, incoming_id],
            )?;
            tx.execute(
                "INSERT OR IGNORE INTO report_section_domains (section_id, domain_id)
                 SELECT section_id, ?1 FROM report_section_domains WHERE domain_id = ?2",
                params![local_id, incoming_id],
            )?;
            tx.execute(
                "DELETE FROM learning_domains WHERE id = ?1",
                params![incoming_id],
            )?;
            res.incoming_loser_existed_locally = true;
        }
        return Ok(res);
    }

    // Incoming ID is lexicographically smaller -> incoming_id wins; remap local_id -> incoming_id.
    let local_pk = build_single_pk_json("id", Value::String(local_id.clone()));
    let local_hlc: Option<String> = tx
        .query_row(
            "SELECT hlc FROM sync_row_clock WHERE table_name = 'tags' AND pk_json = ?1",
            params![local_pk],
            |row| row.get(0),
        )
        .optional()?;

    let mut loser_row = Map::new();
    loser_row.insert("id".to_string(), Value::String(incoming_id.to_string()));
    loser_row.insert("name".to_string(), Value::String(local_name));
    loser_row.insert("created_at".to_string(), Value::String(local_created_at));

    // Remap all 3 tag join tables BEFORE deleting the loser `tags` row (because `ON DELETE CASCADE`
    // fires immediately on `DELETE FROM tags`, whereas `PRAGMA defer_foreign_keys = ON` allows
    // inserting the remapped `incoming_id` links before `incoming_id` is upserted right after).
    tx.execute(
        "INSERT OR IGNORE INTO lesson_tags (lesson_id, tag_id)
         SELECT lesson_id, ?1 FROM lesson_tags WHERE tag_id = ?2",
        params![incoming_id, local_id],
    )?;
    tx.execute("DELETE FROM lesson_tags WHERE tag_id = ?1", params![local_id])?;

    tx.execute(
        "INSERT OR IGNORE INTO asset_tags (asset_id, tag_id)
         SELECT asset_id, ?1 FROM asset_tags WHERE tag_id = ?2",
        params![incoming_id, local_id],
    )?;
    tx.execute("DELETE FROM asset_tags WHERE tag_id = ?1", params![local_id])?;

    tx.execute(
        "INSERT OR IGNORE INTO asset_group_tags (group_id, tag_id)
         SELECT group_id, ?1 FROM asset_group_tags WHERE tag_id = ?2",
        params![incoming_id, local_id],
    )?;
    tx.execute(
        "DELETE FROM asset_group_tags WHERE tag_id = ?1",
        params![local_id],
    )?;

    // Now free the UNIQUE(name COLLATE NOCASE) slot cleanly with all links already moved.
    tx.execute("DELETE FROM tags WHERE id = ?1", params![local_id])?;

    // Tombstone the remapped loser ID so stale references are never resurrected.
    tx.execute(
        "INSERT INTO sync_row_clock (table_name, pk_json, hlc, deleted)
         VALUES ('tags', ?1, ?2, 1)
         ON CONFLICT(table_name, pk_json) DO UPDATE SET
             hlc = CASE WHEN excluded.hlc > sync_row_clock.hlc THEN excluded.hlc ELSE sync_row_clock.hlc END,
             deleted = 1",
        params![local_pk, op_hlc],
    )?;

    Ok(UniqueNameResolution {
        canonical_id: incoming_id.to_string(),
        remapped_loser_id: Some(local_id),
        local_was_loser: true,
        incoming_loser_existed_locally: false,
        loser_local_row: Some(loser_row),
        loser_local_hlc: local_hlc,
        migrated_slot_weekdays: Vec::new(),
        migrated_slot_item_ids: Vec::new(),
    })
}

/// Resolves a case-insensitive UNIQUE name collision on `learning_domains` (`LOWER(name)`).
///
/// Deterministic winner rule: lexicographically smallest `id` (`min(local_id, incoming_id)`).
/// When the local row is the loser, remaps `observation_domains` and `report_section_domains`
/// onto `canonical_id` (using `INSERT OR IGNORE` to avoid composite PK duplicates), removes
/// the loser `learning_domains` row + tombstones it in `sync_row_clock`, and returns the loser's
/// pre-delete row snapshot + HLC so LWW metadata (`color_token`, display casing) is preserved.
pub fn reconcile_learning_domain_unique_name(
    tx: &Transaction<'_>,
    incoming_id: &str,
    incoming_name: &str,
    op_hlc: &str,
) -> Result<UniqueNameResolution, VaultError> {
    let existing: Option<(String, String, String, String)> = tx
        .query_row(
            "SELECT id, name, color_token, created_at
             FROM learning_domains
             WHERE LOWER(name) = LOWER(?1) AND id != ?2",
            params![incoming_name, incoming_id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        )
        .optional()?;

    let Some((local_id, local_name, local_color_token, local_created_at)) = existing else {
        return Ok(UniqueNameResolution::unchanged(incoming_id));
    };

    if local_id.as_str() < incoming_id {
        let incoming_exists_locally: bool = tx
            .query_row(
                "SELECT 1 FROM learning_domains WHERE id = ?1",
                params![incoming_id],
                |_| Ok(true),
            )
            .optional()?
            .unwrap_or(false);
        let mut res = UniqueNameResolution::incoming_was_loser(local_id.clone(), incoming_id);
        if incoming_exists_locally {
            tx.execute(
                "INSERT OR IGNORE INTO observation_domains (observation_id, domain_id)
                 SELECT observation_id, ?1 FROM observation_domains WHERE domain_id = ?2",
                params![local_id, incoming_id],
            )?;
            tx.execute(
                "INSERT OR IGNORE INTO report_section_domains (section_id, domain_id)
                 SELECT section_id, ?1 FROM report_section_domains WHERE domain_id = ?2",
                params![local_id, incoming_id],
            )?;
            tx.execute(
                "DELETE FROM learning_domains WHERE id = ?1",
                params![incoming_id],
            )?;
            res.incoming_loser_existed_locally = true;
        }
        return Ok(res);
    }

    // Incoming ID is lexicographically smaller -> incoming_id wins; remap local_id -> incoming_id.
    let local_pk = build_single_pk_json("id", Value::String(local_id.clone()));
    let local_hlc: Option<String> = tx
        .query_row(
            "SELECT hlc FROM sync_row_clock WHERE table_name = 'learning_domains' AND pk_json = ?1",
            params![local_pk],
            |row| row.get(0),
        )
        .optional()?;

    let mut loser_row = Map::new();
    loser_row.insert("id".to_string(), Value::String(incoming_id.to_string()));
    loser_row.insert("name".to_string(), Value::String(local_name));
    loser_row.insert("color_token".to_string(), Value::String(local_color_token));
    loser_row.insert("created_at".to_string(), Value::String(local_created_at));

    // Remap both join tables BEFORE deleting the loser `learning_domains` row (because
    // `ON DELETE CASCADE` fires immediately on `DELETE FROM learning_domains`, whereas
    // `PRAGMA defer_foreign_keys = ON` allows inserting the remapped `incoming_id` links
    // before `incoming_id` is upserted right after).
    tx.execute(
        "INSERT OR IGNORE INTO observation_domains (observation_id, domain_id)
         SELECT observation_id, ?1 FROM observation_domains WHERE domain_id = ?2",
        params![incoming_id, local_id],
    )?;
    tx.execute(
        "DELETE FROM observation_domains WHERE domain_id = ?1",
        params![local_id],
    )?;

    tx.execute(
        "INSERT OR IGNORE INTO report_section_domains (section_id, domain_id)
         SELECT section_id, ?1 FROM report_section_domains WHERE domain_id = ?2",
        params![incoming_id, local_id],
    )?;
    tx.execute(
        "DELETE FROM report_section_domains WHERE domain_id = ?1",
        params![local_id],
    )?;

    // Free the UNIQUE(name COLLATE NOCASE) slot cleanly with all links already moved.
    tx.execute(
        "DELETE FROM learning_domains WHERE id = ?1",
        params![local_id],
    )?;

    // Tombstone the remapped loser ID so stale references are never resurrected.
    tx.execute(
        "INSERT INTO sync_row_clock (table_name, pk_json, hlc, deleted)
         VALUES ('learning_domains', ?1, ?2, 1)
         ON CONFLICT(table_name, pk_json) DO UPDATE SET
             hlc = CASE WHEN excluded.hlc > sync_row_clock.hlc THEN excluded.hlc ELSE sync_row_clock.hlc END,
             deleted = 1",
        params![local_pk, op_hlc],
    )?;

    Ok(UniqueNameResolution {
        canonical_id: incoming_id.to_string(),
        remapped_loser_id: Some(local_id),
        local_was_loser: true,
        incoming_loser_existed_locally: false,
        loser_local_row: Some(loser_row),
        loser_local_hlc: local_hlc,
        migrated_slot_weekdays: Vec::new(),
        migrated_slot_item_ids: Vec::new(),
    })
}

/// Resolves a case-insensitive UNIQUE name collision on `print_profiles` (`LOWER(name)`).
///
/// Deterministic winner rule: lexicographically smallest `id` (`min(local_id, incoming_id)`).
/// When the local row is the loser, remaps `assets.print_profile_id` onto `canonical_id`,
/// deletes/tombstones the loser profile row, and returns the loser's pre-delete snapshot + HLC.
pub fn reconcile_print_profile_unique_name(
    tx: &Transaction<'_>,
    incoming_id: &str,
    incoming_name: &str,
    op_hlc: &str,
) -> Result<UniqueNameResolution, VaultError> {
    let existing_id: Option<String> = tx
        .query_row(
            "SELECT id FROM print_profiles WHERE LOWER(name) = LOWER(?1) AND id != ?2",
            params![incoming_name, incoming_id],
            |row| row.get(0),
        )
        .optional()?;

    let Some(local_id) = existing_id else {
        return Ok(UniqueNameResolution::unchanged(incoming_id));
    };

    if local_id.as_str() < incoming_id {
        let incoming_exists_locally: bool = tx
            .query_row(
                "SELECT 1 FROM learning_domains WHERE id = ?1",
                params![incoming_id],
                |_| Ok(true),
            )
            .optional()?
            .unwrap_or(false);
        let mut res = UniqueNameResolution::incoming_was_loser(local_id.clone(), incoming_id);
        if incoming_exists_locally {
            tx.execute(
                "INSERT OR IGNORE INTO observation_domains (observation_id, domain_id)
                 SELECT observation_id, ?1 FROM observation_domains WHERE domain_id = ?2",
                params![local_id, incoming_id],
            )?;
            tx.execute(
                "INSERT OR IGNORE INTO report_section_domains (section_id, domain_id)
                 SELECT section_id, ?1 FROM report_section_domains WHERE domain_id = ?2",
                params![local_id, incoming_id],
            )?;
            tx.execute(
                "DELETE FROM learning_domains WHERE id = ?1",
                params![incoming_id],
            )?;
            res.incoming_loser_existed_locally = true;
        }
        return Ok(res);
    }

    let local_pk = build_single_pk_json("id", Value::String(local_id.clone()));
    let local_hlc: Option<String> = tx
        .query_row(
            "SELECT hlc FROM sync_row_clock WHERE table_name = 'print_profiles' AND pk_json = ?1",
            params![local_pk],
            |row| row.get(0),
        )
        .optional()?;

    let mut loser_row = load_row_by_single_id(tx, "print_profiles", &local_id)?;
    if let Some(ref mut map) = loser_row {
        map.insert("id".to_string(), Value::String(incoming_id.to_string()));
    }

    // Incoming ID wins: remap assets.print_profile_id from local_id -> incoming_id and delete local_id.
    tx.execute(
        "UPDATE assets SET print_profile_id = ?1 WHERE print_profile_id = ?2",
        params![incoming_id, local_id],
    )?;
    tx.execute("DELETE FROM print_profiles WHERE id = ?1", params![local_id])?;

    tx.execute(
        "INSERT INTO sync_row_clock (table_name, pk_json, hlc, deleted)
         VALUES ('print_profiles', ?1, ?2, 1)
         ON CONFLICT(table_name, pk_json) DO UPDATE SET
             hlc = CASE WHEN excluded.hlc > sync_row_clock.hlc THEN excluded.hlc ELSE sync_row_clock.hlc END,
             deleted = 1",
        params![local_pk, op_hlc],
    )?;

    Ok(UniqueNameResolution {
        canonical_id: incoming_id.to_string(),
        remapped_loser_id: Some(local_id),
        local_was_loser: true,
        incoming_loser_existed_locally: false,
        loser_local_row: loser_row,
        loser_local_hlc: local_hlc,
        migrated_slot_weekdays: Vec::new(),
        migrated_slot_item_ids: Vec::new(),
    })
}

/// Resolves a legacy UUIDv4 `timetable_week_rows` collision where local and remote rows share
/// `(week_start_date, source_template_row_id)` under different row IDs (`ADR-0015`, `ADR-0009`).
///
/// Deterministic canonical winner rule:
/// - If either row already uses the deterministic UUIDv5 ID for `(week_start_date, source_template_row_id)`,
///   that UUIDv5 ID wins.
/// - Otherwise (both are legacy UUIDv4), the lexicographically smallest ID wins.
///
/// When the local row is the loser, remaps local `timetable_week_slots` (along with their
/// `sync_row_clock` entries!) and `timetable_slot_items` onto `canonical_id` and tombstones
/// the loser row so zero duplicate time rows appear and same-batch incoming slot ops compare
/// cleanly against the migrated slots' true HLCs.
pub fn reconcile_timetable_week_row_identity(
    tx: &Transaction<'_>,
    incoming_id: &str,
    week_start_date: &str,
    source_template_row_id: Option<&str>,
    op_hlc: &str,
) -> Result<UniqueNameResolution, VaultError> {
    let Some(source_tid) = source_template_row_id.filter(|s| !s.trim().is_empty()) else {
        return Ok(UniqueNameResolution::unchanged(incoming_id));
    };

    let existing_local_id: Option<String> = tx
        .query_row(
            "SELECT id FROM timetable_week_rows
             WHERE week_start_date = ?1 AND source_template_row_id = ?2 AND id != ?3
             ORDER BY id ASC
             LIMIT 1",
            params![week_start_date, source_tid, incoming_id],
            |row| row.get(0),
        )
        .optional()?;

    let Some(local_id) = existing_local_id else {
        return Ok(UniqueNameResolution::unchanged(incoming_id));
    };

    let v5_id = deterministic_timetable_week_row_id(week_start_date, source_tid);
    let canonical_is_local = if local_id == v5_id {
        true
    } else if incoming_id == v5_id {
        false
    } else {
        local_id.as_str() < incoming_id
    };

    if canonical_is_local {
        return Ok(UniqueNameResolution::incoming_was_loser(
            local_id,
            incoming_id,
        ));
    }

    let local_pk = build_single_pk_json("id", Value::String(local_id.clone()));
    let local_hlc: Option<String> = tx
        .query_row(
            "SELECT hlc FROM sync_row_clock WHERE table_name = 'timetable_week_rows' AND pk_json = ?1",
            params![local_pk],
            |row| row.get(0),
        )
        .optional()?;
    let mut loser_row = load_row_by_single_id(tx, "timetable_week_rows", &local_id)?;
    if let Some(ref mut map) = loser_row {
        map.insert("id".to_string(), Value::String(incoming_id.to_string()));
    }

    // Record exact migrated slot items and slot weekdays before mutating.
    let migrated_slot_item_ids: Vec<String> = {
        let mut stmt =
            tx.prepare("SELECT id FROM timetable_slot_items WHERE week_row_id = ?1")?;
        let mapped = stmt.query_map(params![local_id], |row| row.get(0))?;
        mapped.collect::<Result<_, _>>()?
    };
    let migrated_slot_weekdays: Vec<i64> = {
        let mut stmt =
            tx.prepare("SELECT weekday FROM timetable_week_slots WHERE week_row_id = ?1")?;
        let mapped = stmt.query_map(params![local_id], |row| row.get(0))?;
        mapped.collect::<Result<_, _>>()?
    };

    // Migrate local slot items & slots from local_id -> incoming_id.
    // Note: `PRAGMA defer_foreign_keys = ON` is active, and the caller upserts `incoming_id` immediately after.
    tx.execute(
        "UPDATE timetable_slot_items SET week_row_id = ?1 WHERE week_row_id = ?2",
        params![incoming_id, local_id],
    )?;

    tx.execute(
        "INSERT OR IGNORE INTO timetable_week_slots (
            week_row_id, weekday, base_label, label_override, time_override,
            base_no_plan_needed, no_plan_needed_override, freeform_note
         )
         SELECT ?1, weekday, base_label, label_override, time_override,
                base_no_plan_needed, no_plan_needed_override, freeform_note
         FROM timetable_week_slots
         WHERE week_row_id = ?2",
        params![incoming_id, local_id],
    )?;

    // Preserve each migrated slot's original `sync_row_clock` under the canonical `week_row_id`
    // so same-batch incoming slot ops compare cleanly against the true local HLC.
    let slot_schema = table_schema("timetable_week_slots").expect("timetable_week_slots schema");
    for &weekday in &migrated_slot_weekdays {
        let mut old_pk_map = Map::new();
        old_pk_map.insert("week_row_id".to_string(), Value::String(local_id.clone()));
        old_pk_map.insert("weekday".to_string(), Value::from(weekday));
        let old_pk = build_canonical_pk_json(slot_schema, &old_pk_map).expect("old slot pk");

        let mut new_pk_map = Map::new();
        new_pk_map.insert(
            "week_row_id".to_string(),
            Value::String(incoming_id.to_string()),
        );
        new_pk_map.insert("weekday".to_string(), Value::from(weekday));
        let new_pk = build_canonical_pk_json(slot_schema, &new_pk_map).expect("new slot pk");

        let old_slot_hlc: Option<String> = tx
            .query_row(
                "SELECT hlc FROM sync_row_clock WHERE table_name = 'timetable_week_slots' AND pk_json = ?1",
                params![old_pk],
                |row| row.get(0),
            )
            .optional()?;
        if let Some(hlc) = old_slot_hlc {
            tx.execute(
                "INSERT INTO sync_row_clock (table_name, pk_json, hlc, deleted)
                 VALUES ('timetable_week_slots', ?1, ?2, 0)
                 ON CONFLICT(table_name, pk_json) DO UPDATE SET
                     hlc = CASE WHEN excluded.hlc > sync_row_clock.hlc THEN excluded.hlc ELSE sync_row_clock.hlc END,
                     deleted = 0",
                params![new_pk, hlc],
            )?;
        }
        tx.execute(
            "INSERT INTO sync_row_clock (table_name, pk_json, hlc, deleted)
             VALUES ('timetable_week_slots', ?1, ?2, 1)
             ON CONFLICT(table_name, pk_json) DO UPDATE SET
                 hlc = CASE WHEN excluded.hlc > sync_row_clock.hlc THEN excluded.hlc ELSE sync_row_clock.hlc END,
                 deleted = 1",
            params![old_pk, op_hlc],
        )?;
    }

    tx.execute(
        "DELETE FROM timetable_week_slots WHERE week_row_id = ?1",
        params![local_id],
    )?;
    tx.execute(
        "DELETE FROM timetable_week_rows WHERE id = ?1",
        params![local_id],
    )?;

    tx.execute(
        "INSERT INTO sync_row_clock (table_name, pk_json, hlc, deleted)
         VALUES ('timetable_week_rows', ?1, ?2, 1)
         ON CONFLICT(table_name, pk_json) DO UPDATE SET
             hlc = CASE WHEN excluded.hlc > sync_row_clock.hlc THEN excluded.hlc ELSE sync_row_clock.hlc END,
             deleted = 1",
        params![local_pk, op_hlc],
    )?;

    Ok(UniqueNameResolution {
        canonical_id: incoming_id.to_string(),
        remapped_loser_id: Some(local_id),
        local_was_loser: true,
        incoming_loser_existed_locally: false,
        loser_local_row: loser_row,
        loser_local_hlc: local_hlc,
        migrated_slot_weekdays,
        migrated_slot_item_ids,
    })
}

fn load_row_by_single_id(
    tx: &Transaction<'_>,
    table_name: &str,
    id: &str,
) -> Result<Option<Map<String, Value>>, VaultError> {
    let schema = table_schema(table_name).expect("known sync table");
    let sql = format!(
        "SELECT {} FROM {} WHERE id = ?1",
        schema.columns.join(", "),
        schema.name
    );
    let mut stmt = tx.prepare(&sql)?;
    let row = stmt
        .query_row(params![id], |row| {
            let mut map = Map::new();
            for (idx, &col) in schema.columns.iter().enumerate() {
                let sql_val: rusqlite::types::Value = row.get(idx)?;
                let json_val = match sql_val {
                    rusqlite::types::Value::Null => Value::Null,
                    rusqlite::types::Value::Integer(i) => Value::from(i),
                    rusqlite::types::Value::Real(f) => Value::from(f),
                    rusqlite::types::Value::Text(s) => Value::String(s),
                    rusqlite::types::Value::Blob(b) => {
                        Value::String(String::from_utf8_lossy(&b).into_owned())
                    }
                };
                map.insert(col.to_string(), json_val);
            }
            Ok(map)
        })
        .optional()?;
    Ok(row)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn markdown_note_merge_is_symmetric_idempotent_and_preserves_both_edits() {
        let hlc_mac = HlcTimestamp::new(1_773_100_800_000, 1, "mac-dev").expect("mac hlc"); // 2026-03-10
        let hlc_ios = HlcTimestamp::new(1_773_100_900_000, 0, "ios-dev").expect("ios hlc");

        let mac_view = merge_concurrent_markdown_notes(
            "Mac morning notes",
            &hlc_mac,
            "MacBook",
            "iPhone bus reflection",
            &hlc_ios,
            "iPhone",
        );
        let ios_view = merge_concurrent_markdown_notes(
            "iPhone bus reflection",
            &hlc_ios,
            "iPhone",
            "Mac morning notes",
            &hlc_mac,
            "MacBook",
        );

        assert_eq!(mac_view, ios_view, "both devices must converge byte-for-byte");
        assert!(mac_view.starts_with("iPhone bus reflection"));
        assert!(mac_view.contains("--- Sync Conflict (MacBook, 2026-03-10) ---"));
        assert!(mac_view.ends_with("Mac morning notes"));

        // Re-applying converged text against either original edit is idempotent (no nested conflict blocks).
        let hlc_merged = HlcTimestamp::new(1_773_100_950_000, 0, "mac-dev").expect("merged");
        let reapplied = merge_concurrent_markdown_notes(
            "iPhone bus reflection",
            &hlc_ios,
            "iPhone",
            &mac_view,
            &hlc_merged,
            "MacBook",
        );
        assert_eq!(reapplied, mac_view);
        assert_eq!(reapplied.matches("--- Sync Conflict (").count(), 1);
    }

    #[test]
    fn markdown_note_merge_preserves_concurrent_edit_that_is_substring_of_other_note() {
        let hlc_mac = HlcTimestamp::new(1_773_100_900_000, 0, "mac-dev").expect("mac hlc");
        let hlc_ios = HlcTimestamp::new(1_773_100_800_000, 0, "ios-dev").expect("ios hlc");

        let mac_text = "Review A-F";
        let ios_text = "Don't Review A-F today, focus on G-L";

        let merged_ab = merge_concurrent_markdown_notes(
            mac_text, &hlc_mac, "MacBook", ios_text, &hlc_ios, "iPhone",
        );
        let merged_ba = merge_concurrent_markdown_notes(
            ios_text, &hlc_ios, "iPhone", mac_text, &hlc_mac, "MacBook",
        );

        assert_eq!(merged_ab, merged_ba);
        assert!(
            merged_ab.contains("--- Sync Conflict (iPhone, 2026-03-10) ---"),
            "substring concurrent edit must NOT be silently dropped; got: {merged_ab}"
        );
        assert!(merged_ab.starts_with("Review A-F\n"));
        assert!(merged_ab.ends_with("Don't Review A-F today, focus on G-L"));

        // Re-applying the converged conflict note against either original edit remains idempotent.
        let hlc_merged = HlcTimestamp::new(1_773_100_950_000, 0, "mac-dev").expect("merged");
        assert_eq!(
            merge_concurrent_markdown_notes(
                ios_text, &hlc_ios, "iPhone", &merged_ab, &hlc_merged, "MacBook",
            ),
            merged_ab
        );
        assert_eq!(
            merge_concurrent_markdown_notes(
                mac_text, &hlc_mac, "MacBook", &merged_ab, &hlc_merged, "iPhone",
            ),
            merged_ab
        );
    }

    #[test]
    fn prep_checklist_union_merge_is_sorted_and_preserves_all_checkoffs() {
        let merged_ab = merge_prep_completed_steps_json(r#"["print"]"#, r#"["laminate","print"]"#);
        let merged_ba = merge_prep_completed_steps_json(r#"["laminate","print"]"#, r#"["print"]"#);
        assert_eq!(merged_ab, r#"["laminate","print"]"#);
        assert_eq!(merged_ab, merged_ba);
    }
}
