use chrono::Utc;
use rusqlite::{params, OptionalExtension, Transaction};
use uuid::Uuid;

use super::slots::{
    apply_slot_patch_in_tx, ensure_item_target_exists_in_tx, ensure_week_day_exists_in_tx,
    list_slot_item_ids_in_tx, resolve_week_row_id_in_tx, write_slot_sort_orders_in_tx,
};
use super::tray::{
    apply_move_located_placement_in_tx, list_unscheduled_item_ids_in_tx, locate_placement_in_tx,
    write_unscheduled_sort_orders_in_tx, LocatedPlacement, SourceLocation,
};
use super::weeks::ensure_week_materialized_in_tx;
use super::{
    format_iso_date, normalize_optional_text, normalize_week_start_date, validate_time_override,
    validate_weekday, weekday_name, ScheduleTimetableItemsBatchInput, TimetableBatchMutationResult,
    TimetableBatchOperation, TimetableItemKind, TimetablePlacementDestination,
    TimetableWriteWarning, TimetableWriteWarningCode, UpdateTimetableSlotsBatchInput,
};
use crate::vault::{Vault, VaultError};

pub(super) fn collect_slot_target_warnings_in_tx(
    tx: &Transaction<'_>,
    week_start_iso: &str,
    resolved_row_id: &str,
    weekday: u8,
    operation_index: usize,
    include_no_plan_needed: bool,
    warnings: &mut Vec<TimetableWriteWarning>,
) -> Result<(), VaultError> {
    let day_label = weekday_name(weekday);

    if include_no_plan_needed {
        let no_plan_row: Option<(i64, Option<i64>)> = tx
            .query_row(
                "SELECT base_no_plan_needed, no_plan_needed_override
                 FROM timetable_week_slots
                 WHERE week_row_id = ?1 AND weekday = ?2",
                params![resolved_row_id, weekday],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?;
        let effective_no_plan_needed = no_plan_row
            .map(|(base, override_val)| override_val.unwrap_or(base) != 0)
            .unwrap_or(false);
        if effective_no_plan_needed {
            warnings.push(TimetableWriteWarning {
                code: TimetableWriteWarningCode::NoPlanNeededSlot,
                message: format!(
                    "Slot on {day_label} (row {resolved_row_id}) is marked noPlanNeeded (soft planning hint)."
                ),
                operation_index,
                week_row_id: Some(resolved_row_id.to_string()),
                weekday: Some(weekday),
                day_name: Some(day_label.to_string()),
                item_kind: None,
                item_id: None,
            });
        }
    }

    let day_off_row: Option<(i64, Option<String>)> = tx
        .query_row(
            "SELECT is_day_off, day_off_reason
             FROM timetable_week_days
             WHERE week_start_date = ?1 AND weekday = ?2",
            params![week_start_iso, weekday],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?;
    if let Some((is_day_off, reason)) = day_off_row {
        if is_day_off != 0 {
            let reason_suffix = reason
                .as_deref()
                .map(|r| format!(" ({r})"))
                .unwrap_or_default();
            warnings.push(TimetableWriteWarning {
                code: TimetableWriteWarningCode::DayOff,
                message: format!(
                    "{day_label} in week {week_start_iso} is marked as a Day Off{reason_suffix}; items on Days Off are excluded from active prep until cleared."
                ),
                operation_index,
                week_row_id: Some(resolved_row_id.to_string()),
                weekday: Some(weekday),
                day_name: Some(day_label.to_string()),
                item_kind: None,
                item_id: None,
            });
        }
    }

    let is_hidden: bool = tx
        .query_row(
            "SELECT is_hidden FROM timetable_week_rows WHERE week_start_date = ?1 AND id = ?2",
            params![week_start_iso, resolved_row_id],
            |row| row.get::<_, i64>(0).map(|v| v != 0),
        )
        .optional()?
        .unwrap_or(false);
    if is_hidden {
        warnings.push(TimetableWriteWarning {
            code: TimetableWriteWarningCode::HiddenRow,
            message: format!(
                "Row {resolved_row_id} in week {week_start_iso} is hidden; items on hidden rows are excluded from active prep until restored."
            ),
            operation_index,
            week_row_id: Some(resolved_row_id.to_string()),
            weekday: Some(weekday),
            day_name: Some(day_label.to_string()),
            item_kind: None,
            item_id: None,
        });
    }

    Ok(())
}

fn slot_has_duplicate_item_in_tx(
    tx: &Transaction<'_>,
    week_start_iso: &str,
    week_row_id: &str,
    weekday: u8,
    item_kind: TimetableItemKind,
    item_id: &str,
    exclude_placement_id: Option<&str>,
) -> Result<bool, VaultError> {
    let col = match item_kind {
        TimetableItemKind::Lesson => "lesson_id",
        TimetableItemKind::Asset => "asset_id",
        TimetableItemKind::AssetGroup => "asset_group_id",
    };
    let sql = if exclude_placement_id.is_some() {
        format!(
            "SELECT EXISTS(
                SELECT 1 FROM timetable_slot_items
                WHERE week_start_date = ?1
                  AND week_row_id = ?2
                  AND weekday = ?3
                  AND item_kind = ?4
                  AND {col} = ?5
                  AND id <> ?6
            )"
        )
    } else {
        format!(
            "SELECT EXISTS(
                SELECT 1 FROM timetable_slot_items
                WHERE week_start_date = ?1
                  AND week_row_id = ?2
                  AND weekday = ?3
                  AND item_kind = ?4
                  AND {col} = ?5
            )"
        )
    };
    let exists: bool = match exclude_placement_id {
        Some(excluded) => tx.query_row(
            &sql,
            params![
                week_start_iso,
                week_row_id,
                weekday,
                item_kind.as_db_str(),
                item_id,
                excluded
            ],
            |row| row.get::<_, i64>(0).map(|v| v != 0),
        )?,
        None => tx.query_row(
            &sql,
            params![
                week_start_iso,
                week_row_id,
                weekday,
                item_kind.as_db_str(),
                item_id
            ],
            |row| row.get::<_, i64>(0).map(|v| v != 0),
        )?,
    };
    Ok(exists)
}

fn unscheduled_has_duplicate_item_in_tx(
    tx: &Transaction<'_>,
    week_start_iso: &str,
    item_kind: TimetableItemKind,
    item_id: &str,
    exclude_placement_id: Option<&str>,
) -> Result<bool, VaultError> {
    let col = match item_kind {
        TimetableItemKind::Lesson => "lesson_id",
        TimetableItemKind::Asset => "asset_id",
        TimetableItemKind::AssetGroup => "asset_group_id",
    };
    let sql = if exclude_placement_id.is_some() {
        format!(
            "SELECT EXISTS(
                SELECT 1 FROM timetable_unscheduled_items
                WHERE week_start_date = ?1
                  AND item_kind = ?2
                  AND {col} = ?3
                  AND id <> ?4
            )"
        )
    } else {
        format!(
            "SELECT EXISTS(
                SELECT 1 FROM timetable_unscheduled_items
                WHERE week_start_date = ?1
                  AND item_kind = ?2
                  AND {col} = ?3
            )"
        )
    };
    let exists: bool = match exclude_placement_id {
        Some(excluded) => tx.query_row(
            &sql,
            params![week_start_iso, item_kind.as_db_str(), item_id, excluded],
            |row| row.get::<_, i64>(0).map(|v| v != 0),
        )?,
        None => tx.query_row(
            &sql,
            params![week_start_iso, item_kind.as_db_str(), item_id],
            |row| row.get::<_, i64>(0).map(|v| v != 0),
        )?,
    };
    Ok(exists)
}

fn located_item_ref(located: &LocatedPlacement) -> Result<(TimetableItemKind, String), VaultError> {
    let kind = TimetableItemKind::from_db_str(&located.item_kind)?;
    let id = match kind {
        TimetableItemKind::Lesson => located.lesson_id.clone(),
        TimetableItemKind::Asset => located.asset_id.clone(),
        TimetableItemKind::AssetGroup => located.asset_group_id.clone(),
    }
    .ok_or_else(|| {
        VaultError::Validation(format!(
            "Timetable placement '{}' is missing its referenced item ID.",
            located.id
        ))
    })?;
    Ok((kind, id))
}

impl Vault {
    pub fn schedule_timetable_items_batch(
        &mut self,
        input: ScheduleTimetableItemsBatchInput,
    ) -> Result<TimetableBatchMutationResult, VaultError> {
        if input.operations.is_empty() {
            return Err(VaultError::Validation(
                "At least one scheduling operation is required.".to_string(),
            ));
        }

        let monday = normalize_week_start_date(&input.week_start_date)?;
        let week_start_iso = format_iso_date(monday);
        let now = Utc::now().to_rfc3339();
        let mut warnings: Vec<TimetableWriteWarning> = Vec::new();

        let tx = self.conn.transaction()?;
        ensure_week_materialized_in_tx(&tx, &week_start_iso)?;

        for (op_index, op) in input.operations.into_iter().enumerate() {
            match op {
                TimetableBatchOperation::Add {
                    destination,
                    item_kind,
                    item_id,
                    target_index,
                } => {
                    let trimmed_item_id = item_id.trim();
                    if trimmed_item_id.is_empty() {
                        return Err(VaultError::Validation("item_id cannot be empty.".to_string()));
                    }
                    ensure_item_target_exists_in_tx(&tx, item_kind, trimmed_item_id)?;

                    let placement_id = Uuid::new_v4().to_string();
                    let (lesson_id, asset_id, asset_group_id) = match item_kind {
                        TimetableItemKind::Lesson => (Some(trimmed_item_id), None, None),
                        TimetableItemKind::Asset => (None, Some(trimmed_item_id), None),
                        TimetableItemKind::AssetGroup => (None, None, Some(trimmed_item_id)),
                    };

                    match destination {
                        TimetablePlacementDestination::Slot {
                            week_row_id,
                            weekday,
                        } => {
                            let weekday = validate_weekday(weekday)?;
                            let resolved_row_id =
                                resolve_week_row_id_in_tx(&tx, &week_start_iso, &week_row_id)?;
                            ensure_week_day_exists_in_tx(&tx, &week_start_iso, weekday)?;

                            collect_slot_target_warnings_in_tx(
                                &tx,
                                &week_start_iso,
                                &resolved_row_id,
                                weekday,
                                op_index,
                                true,
                                &mut warnings,
                            )?;
                            if slot_has_duplicate_item_in_tx(
                                &tx,
                                &week_start_iso,
                                &resolved_row_id,
                                weekday,
                                item_kind,
                                trimmed_item_id,
                                None,
                            )? {
                                let day_label = weekday_name(weekday);
                                warnings.push(TimetableWriteWarning {
                                    code: TimetableWriteWarningCode::DuplicateInSlot,
                                    message: format!(
                                        "Item {trimmed_item_id} is already scheduled in the {day_label} Slot (row {resolved_row_id})."
                                    ),
                                    operation_index: op_index,
                                    week_row_id: Some(resolved_row_id.clone()),
                                    weekday: Some(weekday),
                                    day_name: Some(day_label.to_string()),
                                    item_kind: Some(item_kind),
                                    item_id: Some(trimmed_item_id.to_string()),
                                });
                            }

                            let mut existing_ids = list_slot_item_ids_in_tx(
                                &tx,
                                &week_start_iso,
                                &resolved_row_id,
                                weekday,
                            )?;
                            let insert_at = target_index
                                .map(|idx| idx.min(existing_ids.len()))
                                .unwrap_or(existing_ids.len());

                            tx.execute(
                                "INSERT INTO timetable_slot_items
                                 (id, week_start_date, week_row_id, weekday, item_kind, lesson_id, asset_id, asset_group_id, sort_order, created_at)
                                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
                                params![
                                    placement_id,
                                    week_start_iso,
                                    resolved_row_id,
                                    weekday,
                                    item_kind.as_db_str(),
                                    lesson_id,
                                    asset_id,
                                    asset_group_id,
                                    insert_at as i64,
                                    now
                                ],
                            )?;

                            existing_ids.insert(insert_at, placement_id);
                            write_slot_sort_orders_in_tx(&tx, &existing_ids)?;
                        }
                        TimetablePlacementDestination::Unscheduled => {
                            if unscheduled_has_duplicate_item_in_tx(
                                &tx,
                                &week_start_iso,
                                item_kind,
                                trimmed_item_id,
                                None,
                            )? {
                                warnings.push(TimetableWriteWarning {
                                    code: TimetableWriteWarningCode::DuplicateInUnscheduledTray,
                                    message: format!(
                                        "Item {trimmed_item_id} is already in the Unscheduled Tray for week {week_start_iso}."
                                    ),
                                    operation_index: op_index,
                                    week_row_id: None,
                                    weekday: None,
                                    day_name: None,
                                    item_kind: Some(item_kind),
                                    item_id: Some(trimmed_item_id.to_string()),
                                });
                            }

                            let mut existing_ids =
                                list_unscheduled_item_ids_in_tx(&tx, &week_start_iso)?;
                            let insert_at = target_index
                                .map(|idx| idx.min(existing_ids.len()))
                                .unwrap_or(existing_ids.len());

                            tx.execute(
                                "INSERT INTO timetable_unscheduled_items
                                 (id, week_start_date, item_kind, lesson_id, asset_id, asset_group_id, sort_order, created_at)
                                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                                params![
                                    placement_id,
                                    week_start_iso,
                                    item_kind.as_db_str(),
                                    lesson_id,
                                    asset_id,
                                    asset_group_id,
                                    insert_at as i64,
                                    now
                                ],
                            )?;

                            existing_ids.insert(insert_at, placement_id);
                            write_unscheduled_sort_orders_in_tx(&tx, &existing_ids)?;
                        }
                    }
                }
                TimetableBatchOperation::Move {
                    placement_id,
                    destination,
                    target_index,
                } => {
                    let trimmed_id = placement_id.trim();
                    if trimmed_id.is_empty() {
                        return Err(VaultError::Validation(
                            "placement_id cannot be empty.".to_string(),
                        ));
                    }
                    let located = locate_placement_in_tx(&tx, trimmed_id)?;
                    if located.week_start_date != week_start_iso {
                        return Err(VaultError::Validation(format!(
                            "Timetable placement '{trimmed_id}' belongs to week {}, not {week_start_iso}.",
                            located.week_start_date
                        )));
                    }
                    let (item_kind, item_id) = located_item_ref(&located)?;
                    let resolved_destination = match destination {
                        TimetablePlacementDestination::Slot {
                            week_row_id,
                            weekday,
                        } => {
                            let dest_weekday = validate_weekday(weekday)?;
                            let dest_row_id =
                                resolve_week_row_id_in_tx(&tx, &week_start_iso, &week_row_id)?;
                            ensure_week_day_exists_in_tx(&tx, &week_start_iso, dest_weekday)?;

                            collect_slot_target_warnings_in_tx(
                                &tx,
                                &week_start_iso,
                                &dest_row_id,
                                dest_weekday,
                                op_index,
                                true,
                                &mut warnings,
                            )?;
                            if slot_has_duplicate_item_in_tx(
                                &tx,
                                &week_start_iso,
                                &dest_row_id,
                                dest_weekday,
                                item_kind,
                                &item_id,
                                Some(&located.id),
                            )? {
                                let day_label = weekday_name(dest_weekday);
                                warnings.push(TimetableWriteWarning {
                                    code: TimetableWriteWarningCode::DuplicateInSlot,
                                    message: format!(
                                        "Item {item_id} is already scheduled in the {day_label} Slot (row {dest_row_id})."
                                    ),
                                    operation_index: op_index,
                                    week_row_id: Some(dest_row_id.clone()),
                                    weekday: Some(dest_weekday),
                                    day_name: Some(day_label.to_string()),
                                    item_kind: Some(item_kind),
                                    item_id: Some(item_id),
                                });
                            }

                            TimetablePlacementDestination::Slot {
                                week_row_id: dest_row_id,
                                weekday: dest_weekday,
                            }
                        }
                        TimetablePlacementDestination::Unscheduled => {
                            if unscheduled_has_duplicate_item_in_tx(
                                &tx,
                                &week_start_iso,
                                item_kind,
                                &item_id,
                                Some(&located.id),
                            )? {
                                warnings.push(TimetableWriteWarning {
                                    code: TimetableWriteWarningCode::DuplicateInUnscheduledTray,
                                    message: format!(
                                        "Item {item_id} is already in the Unscheduled Tray for week {week_start_iso}."
                                    ),
                                    operation_index: op_index,
                                    week_row_id: None,
                                    weekday: None,
                                    day_name: None,
                                    item_kind: Some(item_kind),
                                    item_id: Some(item_id),
                                });
                            }
                            TimetablePlacementDestination::Unscheduled
                        }
                    };

                    apply_move_located_placement_in_tx(
                        &tx,
                        located,
                        resolved_destination,
                        target_index,
                    )?;
                }
                TimetableBatchOperation::Remove { placement_id } => {
                    let trimmed_id = placement_id.trim();
                    if trimmed_id.is_empty() {
                        return Err(VaultError::Validation(
                            "placement_id cannot be empty.".to_string(),
                        ));
                    }
                    let located = locate_placement_in_tx(&tx, trimmed_id)?;
                    if located.week_start_date != week_start_iso {
                        return Err(VaultError::Validation(format!(
                            "Timetable placement '{trimmed_id}' belongs to week {}, not {week_start_iso}.",
                            located.week_start_date
                        )));
                    }
                    match located.source {
                        SourceLocation::Slot {
                            week_row_id,
                            weekday,
                        } => {
                            tx.execute(
                                "DELETE FROM timetable_slot_items WHERE id = ?1",
                                params![located.id],
                            )?;
                            let remaining = list_slot_item_ids_in_tx(
                                &tx,
                                &week_start_iso,
                                &week_row_id,
                                weekday,
                            )?;
                            write_slot_sort_orders_in_tx(&tx, &remaining)?;
                        }
                        SourceLocation::Unscheduled => {
                            tx.execute(
                                "DELETE FROM timetable_unscheduled_items WHERE id = ?1",
                                params![located.id],
                            )?;
                            let remaining =
                                list_unscheduled_item_ids_in_tx(&tx, &week_start_iso)?;
                            write_unscheduled_sort_orders_in_tx(&tx, &remaining)?;
                        }
                    }
                }
            }
        }

        tx.execute(
            "UPDATE timetable_weeks SET updated_at = ?1 WHERE week_start_date = ?2",
            params![now, week_start_iso],
        )?;

        tx.commit()?;
        let (week, template_differs) =
            self.get_timetable_week_with_template_differs(Some(&week_start_iso))?;
        Ok(TimetableBatchMutationResult {
            week,
            template_differs,
            warnings,
        })
    }

    pub fn update_timetable_slots_batch(
        &mut self,
        input: UpdateTimetableSlotsBatchInput,
    ) -> Result<TimetableBatchMutationResult, VaultError> {
        if input.updates.is_empty() {
            return Err(VaultError::Validation(
                "At least one Slot update is required.".to_string(),
            ));
        }

        let monday = normalize_week_start_date(&input.week_start_date)?;
        let week_start_iso = format_iso_date(monday);
        let now = Utc::now().to_rfc3339();
        let mut warnings: Vec<TimetableWriteWarning> = Vec::new();

        let tx = self.conn.transaction()?;
        ensure_week_materialized_in_tx(&tx, &week_start_iso)?;

        for (op_index, patch) in input.updates.into_iter().enumerate() {
            let trimmed_row_id = patch.week_row_id.trim();
            if trimmed_row_id.is_empty() {
                return Err(VaultError::Validation(format!(
                    "Update {op_index}: week_row_id cannot be empty."
                )));
            }
            if patch.clear_no_plan_needed_override && patch.no_plan_needed_override.is_some() {
                return Err(VaultError::Validation(format!(
                    "Update {op_index}: cannot specify both no_plan_needed_override and clear_no_plan_needed_override: true."
                )));
            }

            let weekday = validate_weekday(patch.weekday)?;
            let validated_time_override = match patch.time_override {
                Some(raw) => match normalize_optional_text(Some(raw)) {
                    Some(t) => Some(Some(validate_time_override(&t, "Slot time override")?)),
                    None => Some(None),
                },
                None => None,
            };

            let resolved_row_id =
                resolve_week_row_id_in_tx(&tx, &week_start_iso, trimmed_row_id)?;
            ensure_week_day_exists_in_tx(&tx, &week_start_iso, weekday)?;

            collect_slot_target_warnings_in_tx(
                &tx,
                &week_start_iso,
                &resolved_row_id,
                weekday,
                op_index,
                false,
                &mut warnings,
            )?;

            apply_slot_patch_in_tx(
                &tx,
                &resolved_row_id,
                weekday,
                patch.freeform_note,
                patch.label_override,
                validated_time_override,
                patch.no_plan_needed_override,
                patch.clear_no_plan_needed_override,
            )?;
        }

        tx.execute(
            "UPDATE timetable_weeks SET updated_at = ?1 WHERE week_start_date = ?2",
            params![now, week_start_iso],
        )?;

        tx.commit()?;
        let (week, template_differs) =
            self.get_timetable_week_with_template_differs(Some(&week_start_iso))?;
        Ok(TimetableBatchMutationResult {
            week,
            template_differs,
            warnings,
        })
    }
}
