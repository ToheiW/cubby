//! Transactional remote sync op apply engine (`ADR-0015`).
//!
//! Executes inside `BEGIN IMMEDIATE` with `sync_control.suppress_triggers = 1` and
//! `PRAGMA defer_foreign_keys = ON`, guaranteeing zero echo loops and enforcing
//! `PRAGMA foreign_key_check` before commit.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fs;
use std::path::{Component, Path, PathBuf};

use rusqlite::types::Value as SqlValue;
use rusqlite::{params, params_from_iter, OptionalExtension, Transaction};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::vault::classroom_media::prune_empty_classroom_media_dirs;
use crate::vault::sync::blobs::{
    resolve_existing_contained_blob, validate_classroom_photo_relative_path,
    verify_ancestors_no_symlinks, BlobKind, ClassroomMediaKind,
};
use crate::vault::sync::conflicts::{
    merge_concurrent_markdown_notes, merge_prep_completed_steps_json,
    reconcile_learning_domain_unique_name, reconcile_print_profile_unique_name,
    reconcile_tag_unique_name, reconcile_timetable_week_row_identity,
};
use crate::vault::sync::hlc::{current_wall_ms, HlcClock, HlcTimestamp};
use crate::vault::sync::schema::{
    build_canonical_pk_json, build_single_pk_json, table_schema, table_topo_rank, FkOnDelete,
    TableSchema,
};
use crate::vault::sync::SyncOutboxEntry;
use crate::vault::{Vault, VaultError, VAULT_ASSETS_DIRNAME, VAULT_CLASSROOM_PHOTOS_DIRNAME};

/// Context describing the remote peer whose ops are being applied.
#[derive(Debug, Clone)]
pub struct RemoteApplyContext {
    pub peer_device_id: String,
    pub peer_device_name: String,
    pub local_device_name: String,
    /// Optional explicit sequence watermark in local `sync_outbox` representing the highest local
    /// seq the remote peer had already observed prior to this sync round.
    /// When `None`, defaults to `sync_peers.last_pushed_seq` for `peer_device_id` (or `0`).
    pub local_pushed_seq_watermark: Option<i64>,
}

/// Summary returned by [`Vault::apply_remote_ops`].
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ApplySyncOpsResult {
    pub applied_upserts: usize,
    pub applied_deletes: usize,
    pub skipped_stale: usize,
    pub dropped_orphans: usize,
    pub note_conflicts_merged: usize,
    pub prep_unions_merged: usize,
    pub unique_names_remapped: usize,
    pub week_rows_remapped: usize,
    pub trashed_asset_files: usize,
    #[serde(default)]
    pub trashed_classroom_media_files: usize,
    #[serde(default)]
    pub permanently_unlinked_enrolment_files: usize,
    #[serde(default)]
    pub unlinked_pruned_photo_files: usize,
    #[serde(default)]
    pub face_purge_student_ids: Vec<String>,
    #[serde(default)]
    pub deleted_face_reference_ids: Vec<String>,
    #[serde(default)]
    pub face_opt_in_student_ids: Vec<String>,
    #[serde(default)]
    pub deleted_classroom_photo_ids: Vec<String>,
    #[serde(default)]
    pub pruned_classroom_photo_ids: Vec<String>,
    #[serde(default)]
    pub moved_classroom_photo_ids: Vec<(String, bool)>,
    pub converged_ops_emitted: usize,
    pub max_applied_seq: i64,
}

#[derive(Default)]
struct RemoteFaceSyncEvents {
    purge_student_ids: BTreeSet<String>,
    deleted_face_reference_ids: BTreeSet<String>,
    ref_deleted_student_ids: BTreeSet<String>,
    opt_in_student_ids: BTreeSet<String>,
    deleted_classroom_photo_ids: BTreeSet<String>,
    pruned_classroom_photo_ids: BTreeSet<String>,
    moved_classroom_photo_ids: BTreeMap<String, bool>,
    unconsented_check_student_ids: BTreeSet<String>,
}

#[derive(Default)]
struct RemoteMediaCleanup {
    seen_paths: HashSet<PathBuf>,
    asset_files_to_trash: Vec<(PathBuf, Option<PathBuf>)>,
    classroom_files_to_trash: Vec<(ClassroomMediaKind, PathBuf, Option<PathBuf>)>,
    enrolment_files_to_unlink: Vec<(PathBuf, Option<PathBuf>)>,
    pruned_photo_files: Vec<(PathBuf, Option<PathBuf>)>,
}

impl RemoteMediaCleanup {
    fn queue_asset_for_trash(&mut self, vault_root: &Path, relative_path: &str) {
        if let Some(full_path) = validate_contained_asset_path_for_trash(vault_root, relative_path) {
            if self.seen_paths.insert(full_path.clone()) {
                let parent_dir = full_path.parent().map(Path::to_path_buf);
                self.asset_files_to_trash.push((full_path, parent_dir));
            }
        }
    }

    fn queue_classroom_media_for_cleanup(&mut self, vault_root: &Path, relative_path: &str) {
        if let Some((media_kind, full_path)) =
            validate_contained_classroom_media_path(vault_root, relative_path)
        {
            if self.seen_paths.insert(full_path.clone()) {
                let parent_dir = full_path.parent().map(Path::to_path_buf);
                match media_kind {
                    ClassroomMediaKind::Photo
                    | ClassroomMediaKind::Avatar
                    | ClassroomMediaKind::Cover => {
                        self.classroom_files_to_trash
                            .push((media_kind, full_path, parent_dir));
                    }
                    ClassroomMediaKind::Enrolment => {
                        self.enrolment_files_to_unlink
                            .push((full_path, parent_dir));
                    }
                }
            }
        }
    }

    fn queue_pruned_photo_for_cleanup(&mut self, vault_root: &Path, relative_path: &str) {
        if let Some((ClassroomMediaKind::Photo, full_path)) =
            validate_contained_classroom_media_path(vault_root, relative_path)
        {
            if self.seen_paths.insert(full_path.clone()) {
                let parent_dir = full_path.parent().map(Path::to_path_buf);
                self.pruned_photo_files.push((full_path, parent_dir));
            }
        }
    }
}

#[derive(Default)]
struct BatchIdRemaps {
    tag_ids: HashMap<String, String>,
    learning_domain_ids: HashMap<String, String>,
    print_profile_ids: HashMap<String, String>,
    week_row_ids: HashMap<String, String>,
    /// Deferred post-batch convergence emissions when the local row was the loser of a
    /// deterministic canonicalization, so same-batch incoming child ops compare cleanly
    /// against original migrated local HLCs first.
    deferred_tag_remaps: Vec<(String, String)>,
    deferred_learning_domain_remaps: Vec<(String, String)>,
    deferred_profile_remaps: Vec<(String, String)>,
    deferred_week_row_remaps: Vec<(String, String, Vec<i64>, Vec<String>)>,
    /// Canonical `pk_json` keys for `timetable_week_slots` whose pre-migration local row had
    /// an unpushed local outbox edit (so concurrent note merges still trigger after remapping).
    migrated_unpushed_slot_pks: HashSet<String>,
}

struct ParsedOp {
    seq: i64,
    table_name: String,
    pk_json: String,
    op: String,
    row_json: Option<String>,
    hlc_raw: String,
    hlc: HlcTimestamp,
}

impl Vault {
    /// Atomically applies a batch of remote peer sync ops inside a single `BEGIN IMMEDIATE`
    /// transaction with `sync_control.suppress_triggers = 1` and `PRAGMA defer_foreign_keys = ON`.
    ///
    /// - Enforces row-level HLC LWW for structured scalar fields and delete-vs-edit.
    /// - Preserves concurrent Markdown note edits with `--- Sync Conflict (<Device>, <Date>) ---`.
    /// - Merges concurrent **Prep Checklist** completions (`completed_steps_json`) by set-union.
    /// - Reconciles legacy UUIDv4 `timetable_week_rows` by `(week_start_date, source_template_row_id)`.
    /// - Deterministically canonicalizes duplicate `tags` and `print_profiles` names and remaps FKs.
    /// - Drops orphan child ops whose parent holds a newer tombstone or does not exist.
    /// - Routes remotely deleted file-backed Asset files through [`TrashAdapter`] after commit.
    /// - Verifies `PRAGMA foreign_key_check` passes with zero violations before committing.
    pub fn apply_remote_ops(
        &mut self,
        ctx: &RemoteApplyContext,
        ops: &[SyncOutboxEntry],
    ) -> Result<ApplySyncOpsResult, VaultError> {
        let mut result = ApplySyncOpsResult::default();
        if ops.is_empty() {
            return Ok(result);
        }

        // Parse, validate, and canonicalize `pk_json` upfront before opening the write transaction.
        let mut parsed_ops = Vec::with_capacity(ops.len());
        for entry in ops {
            result.max_applied_seq = result.max_applied_seq.max(entry.seq);
            let Some(schema) = table_schema(&entry.table_name) else {
                return Err(VaultError::Validation(format!(
                    "Unknown sync table '{}'",
                    entry.table_name
                )));
            };
            if !matches!(entry.op.as_str(), "insert" | "update" | "delete") {
                return Err(VaultError::Validation(format!(
                    "Unknown sync op '{}'",
                    entry.op
                )));
            }
            let hlc = HlcTimestamp::parse(&entry.hlc)
                .map_err(|err| VaultError::Validation(err.to_string()))?;
            let pk_map = parse_json_object(&entry.pk_json)?;
            let canonical_pk_json = build_canonical_pk_json(schema, &pk_map).ok_or_else(|| {
                VaultError::Validation(format!(
                    "Missing PK column(s) in pk_json for table '{}'",
                    entry.table_name
                ))
            })?;
            parsed_ops.push(ParsedOp {
                seq: entry.seq,
                table_name: entry.table_name.clone(),
                pk_json: canonical_pk_json,
                op: entry.op.clone(),
                row_json: entry.row_json.clone(),
                hlc_raw: entry.hlc.clone(),
                hlc,
            });
        }

        // Coalesce multiple ops in the same incoming batch for the exact same (table_name, pk_json),
        // keeping the highest-HLC (or later seq on tie) operation.
        let mut coalesced: HashMap<(String, String), ParsedOp> =
            HashMap::with_capacity(parsed_ops.len());
        for op in parsed_ops {
            let key = (op.table_name.clone(), op.pk_json.clone());
            match coalesced.get(&key) {
                Some(existing) if existing.hlc > op.hlc => {}
                Some(existing) if existing.hlc == op.hlc && existing.seq >= op.seq => {}
                _ => {
                    coalesced.insert(key, op);
                }
            }
        }

        let mut deletes: Vec<ParsedOp> = Vec::new();
        let mut upserts: Vec<ParsedOp> = Vec::new();
        for op in coalesced.into_values() {
            if op.op == "delete" {
                deletes.push(op);
            } else {
                upserts.push(op);
            }
        }

        // Deletes run in reverse topological order (children before parents); upserts run in
        // forward topological order (parents before children).
        deletes.sort_by(|a, b| {
            table_topo_rank(&b.table_name)
                .cmp(&table_topo_rank(&a.table_name))
                .then_with(|| a.hlc.cmp(&b.hlc))
                .then_with(|| a.seq.cmp(&b.seq))
        });
        upserts.sort_by(|a, b| {
            table_topo_rank(&a.table_name)
                .cmp(&table_topo_rank(&b.table_name))
                .then_with(|| a.hlc.cmp(&b.hlc))
                .then_with(|| a.seq.cmp(&b.seq))
        });

        let mut media_cleanup = RemoteMediaCleanup::default();
        let mut face_events = RemoteFaceSyncEvents::default();
        let vault_root = self.root.clone();

        {
            let tx = self
                .conn
                .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;

            // Suppress all domain sync triggers for the entire remote-apply transaction.
            tx.execute(
                "UPDATE sync_control SET suppress_triggers = 1 WHERE id = 1",
                [],
            )?;
            tx.execute_batch("PRAGMA defer_foreign_keys = ON;")?;

            let (local_device_id, last_hlc_raw): (String, String) = tx.query_row(
                "SELECT device_id, last_hlc FROM sync_meta WHERE id = 1",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )?;
            let last_hlc = HlcTimestamp::parse(&last_hlc_raw)
                .map_err(|err| VaultError::Validation(err.to_string()))?;
            let mut hlc_clock = HlcClock::new(local_device_id, last_hlc)
                .map_err(|err| VaultError::Validation(err.to_string()))?;

            // Absorb all incoming HLCs so local writes after sync are strictly greater.
            let physical_ms = current_wall_ms();
            for op in deletes.iter().chain(upserts.iter()) {
                hlc_clock.absorb_at(&op.hlc, physical_ms);
            }

            let pushed_watermark = match ctx.local_pushed_seq_watermark {
                Some(seq) => seq,
                None => tx
                    .query_row(
                        "SELECT last_pushed_seq FROM sync_peers WHERE peer_device_id = ?1",
                        params![ctx.peer_device_id],
                        |row| row.get::<_, i64>(0),
                    )
                    .optional()?
                    .unwrap_or(0),
            };

            let mut remaps = BatchIdRemaps::default();

            // Phase 1: Apply DELETE operations (reverse topological order).
            for op in &deletes {
                let schema = table_schema(&op.table_name).expect("validated table schema");
                apply_delete_op(
                    &tx,
                    &vault_root,
                    schema,
                    op,
                    &mut result,
                    &mut media_cleanup,
                    &mut face_events,
                )?;
            }

            // Phase 2: Apply INSERT / UPDATE operations (forward topological order).
            for op in &upserts {
                let schema = table_schema(&op.table_name).expect("validated table schema");
                apply_upsert_op(
                    &tx,
                    &vault_root,
                    schema,
                    op,
                    ctx,
                    pushed_watermark,
                    &mut hlc_clock,
                    &mut remaps,
                    &mut result,
                    &mut media_cleanup,
                    &mut face_events,
                )?;
            }

            // Phase 2.5: Emit deferred convergence ops for local-loser canonicalizations now that
            // all same-batch incoming child ops have been reconciled against original local HLCs.
            for (canonical_id, loser_id) in &remaps.deferred_tag_remaps {
                emit_remapped_tag_links(&tx, canonical_id, loser_id, &mut hlc_clock, &mut result)?;
            }
            for (canonical_id, loser_id) in &remaps.deferred_learning_domain_remaps {
                emit_remapped_learning_domain_links(
                    &tx,
                    canonical_id,
                    loser_id,
                    &mut hlc_clock,
                    &mut result,
                )?;
            }
            for (canonical_id, loser_id) in &remaps.deferred_profile_remaps {
                emit_remapped_profile_assets(
                    &tx,
                    canonical_id,
                    loser_id,
                    &mut hlc_clock,
                    &mut result,
                )?;
            }
            for (canonical_id, loser_id, migrated_weekdays, migrated_item_ids) in
                &remaps.deferred_week_row_remaps
            {
                emit_remapped_week_row_children(
                    &tx,
                    canonical_id,
                    loser_id,
                    migrated_weekdays,
                    migrated_item_ids,
                    &mut hlc_clock,
                    &mut result,
                )?;
            }

            // Phase 3: Scrub any dangling nullable `ON DELETE SET NULL` FKs (e.g. cover_asset_id,
            // group_id, print_profile_id, event_id pointing to a deleted/missing row) and remove
            // any child row whose parent was deleted in the same cycle.
            scrub_dangling_foreign_keys(&tx)?;

            // Enforce `face_consent = 0` invariant for concurrent offline revocations vs remote
            // `face_references` or face-bound `photo_tags` (`ADR-0019`): delete any remaining
            // `face_references`, queue enrolment files for permanent unlink, demote face-bound
            // `photo_tags` to `was a face tag`, and emit converged outbox ops.
            enforce_revoked_face_consent_in_tx(
                &tx,
                &vault_root,
                &mut face_events,
                &mut media_cleanup,
                &mut hlc_clock,
                &mut result,
            )?;

            // Any student whose synced `face_references` were all deleted (e.g. remote **Forget
            // face data**) must have their device-local FaceCache purged as well (`ADR-0019`).
            for student_id in &face_events.ref_deleted_student_ids {
                let remaining_refs: i64 = tx.query_row(
                    "SELECT COUNT(*) FROM face_references WHERE student_id = ?1",
                    params![student_id],
                    |row| row.get(0),
                )?;
                if remaining_refs == 0 {
                    face_events.purge_student_ids.insert(student_id.clone());
                }
            }
            result.face_purge_student_ids = face_events.purge_student_ids.into_iter().collect();
            result.deleted_face_reference_ids =
                face_events.deleted_face_reference_ids.into_iter().collect();
            result.face_opt_in_student_ids = face_events.opt_in_student_ids.into_iter().collect();
            result.deleted_classroom_photo_ids = face_events
                .deleted_classroom_photo_ids
                .into_iter()
                .collect();
            result.pruned_classroom_photo_ids = face_events
                .pruned_classroom_photo_ids
                .into_iter()
                .collect();
            result.moved_classroom_photo_ids = face_events
                .moved_classroom_photo_ids
                .into_iter()
                .collect();

            // Phase 4: Verify zero foreign-key violations before commit.
            verify_foreign_keys_in_tx(&tx)?;

            // Phase 5: Persist absorbed HLC clock and restore trigger capture.
            tx.execute(
                "UPDATE sync_meta SET last_hlc = ?1 WHERE id = 1",
                params![hlc_clock.last().to_string()],
            )?;
            tx.execute(
                "UPDATE sync_control SET suppress_triggers = 0 WHERE id = 1",
                [],
            )?;

            tx.commit()?;
        }

        // Phase 6: Post-commit file cleanup:
        // - Permanently unlink remotely deleted `face_references` enrolment files (`enrolments/`)
        //   FIRST, without EVER passing them to `TrashAdapter` (`ADR-0019`), so a Trash error on
        //   routine media cannot prevent biometric file deletion.
        // - Route remotely deleted Asset files and routine Classroom Hub media (`photos/`,
        //   `avatars/`, `covers/`) through `TrashAdapter` (reversible Trash).
        for (enrol_path, maybe_dir) in media_cleanup.enrolment_files_to_unlink {
            match fs::remove_file(&enrol_path) {
                Ok(()) => result.permanently_unlinked_enrolment_files += 1,
                Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
                Err(err) => return Err(VaultError::Io(err)),
            }
            if let Some(dir) = maybe_dir {
                prune_empty_classroom_media_dirs(
                    &vault_root,
                    ClassroomMediaKind::Enrolment,
                    &dir,
                );
            }
        }

        // - Route remotely pruned `classroom_photos` (`file_pruned = 1`): direct unlink on mobile
        //   (`SoftDeleteTrashAdapter`), or reversible Trash on desktop (`ADR-0020`), ignoring
        //   `NotFound` cleanly.
        if self.trash.direct_unlink_pruned_photos() {
            for (photo_path, maybe_dir) in media_cleanup.pruned_photo_files {
                match fs::remove_file(&photo_path) {
                    Ok(()) => result.unlinked_pruned_photo_files += 1,
                    Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
                    Err(err) => return Err(VaultError::Io(err)),
                }
                if let Some(dir) = maybe_dir {
                    prune_empty_classroom_media_dirs(&vault_root, ClassroomMediaKind::Photo, &dir);
                }
            }
        } else {
            for (photo_path, maybe_dir) in media_cleanup.pruned_photo_files {
                media_cleanup
                    .classroom_files_to_trash
                    .push((ClassroomMediaKind::Photo, photo_path, maybe_dir));
            }
        }

        if !media_cleanup.asset_files_to_trash.is_empty()
            || !media_cleanup.classroom_files_to_trash.is_empty()
        {
            let mut paths: Vec<PathBuf> = Vec::with_capacity(
                media_cleanup.asset_files_to_trash.len()
                    + media_cleanup.classroom_files_to_trash.len(),
            );
            paths.extend(
                media_cleanup
                    .asset_files_to_trash
                    .iter()
                    .map(|(p, _)| p.clone()),
            );
            paths.extend(
                media_cleanup
                    .classroom_files_to_trash
                    .iter()
                    .map(|(_, p, _)| p.clone()),
            );

            self.trash.trash_paths(&paths)?;
            result.trashed_asset_files = media_cleanup.asset_files_to_trash.len();
            result.trashed_classroom_media_files = media_cleanup.classroom_files_to_trash.len();

            let canonical_assets = fs::canonicalize(vault_root.join(VAULT_ASSETS_DIRNAME)).ok();
            for (_, maybe_dir) in media_cleanup.asset_files_to_trash {
                if let (Some(dir), Some(ref canon_assets)) = (maybe_dir, &canonical_assets) {
                    if let Ok(canon_dir) = fs::canonicalize(&dir) {
                        // Never remove `<vault_root>/assets` itself; only prune empty subdirectories strictly inside it.
                        if canon_dir != *canon_assets && canon_dir.starts_with(canon_assets) {
                            if let Ok(mut entries) = fs::read_dir(&canon_dir) {
                                if entries.next().is_none() {
                                    let _ = fs::remove_dir(&canon_dir);
                                }
                            }
                        }
                    }
                }
            }

            for (media_kind, _, maybe_dir) in media_cleanup.classroom_files_to_trash {
                if let Some(dir) = maybe_dir {
                    prune_empty_classroom_media_dirs(&vault_root, media_kind, &dir);
                }
            }
        }

        // Phase 7: Reconcile attached device-local `FaceCache` post-commit so remote `Forget face
        // data`, `face_consent = 0`, student/class deletes, and deleted references/photos purge
        // local embeddings automatically (`ADR-0019`).
        if let Some(ref cache_arc) = self.face_cache {
            let mut cache = cache_arc.lock().map_err(|_| VaultError::LockPoisoned)?;
            let _ = cache.reconcile_after_sync(self, &result)?;
        }

        Ok(result)
    }
}

fn apply_delete_op(
    tx: &Transaction<'_>,
    vault_root: &Path,
    schema: &TableSchema,
    op: &ParsedOp,
    result: &mut ApplySyncOpsResult,
    media_cleanup: &mut RemoteMediaCleanup,
    face_events: &mut RemoteFaceSyncEvents,
) -> Result<(), VaultError> {
    let local_clock = load_row_clock(tx, schema.name, &op.pk_json)?;
    if let Some((ref local_hlc, _local_deleted)) = local_clock {
        if op.hlc_raw <= *local_hlc {
            result.skipped_stale += 1;
            return Ok(());
        }
    }

    let pk_map = parse_json_object(&op.pk_json)?;

    // Capture backing file path(s) before deleting rows so routine media routes to Trash and
    // enrolment faces permanently unlink post-commit (`ADR-0015`, `ADR-0019`).
    match schema.name {
        "assets" => {
            if let Some(asset_id) = pk_map.get("id").and_then(Value::as_str) {
                let rel_path: Option<String> = tx
                    .query_row(
                        "SELECT relative_path FROM assets WHERE id = ?1",
                        params![asset_id],
                        |row| row.get::<_, Option<String>>(0),
                    )
                    .optional()?
                    .flatten();
                if let Some(rel) = rel_path {
                    media_cleanup.queue_asset_for_trash(vault_root, &rel);
                }
            }
        }
        "classroom_photos" => {
            if let Some(photo_id) = pk_map.get("id").and_then(Value::as_str) {
                face_events
                    .deleted_classroom_photo_ids
                    .insert(photo_id.to_string());
                let rel_path: Option<String> = tx
                    .query_row(
                        "SELECT relative_path FROM classroom_photos WHERE id = ?1",
                        params![photo_id],
                        |row| row.get::<_, String>(0),
                    )
                    .optional()?;
                if let Some(rel) = rel_path {
                    media_cleanup.queue_classroom_media_for_cleanup(vault_root, &rel);
                }
            }
        }
        "face_references" => {
            if let Some(face_ref_id) = pk_map.get("id").and_then(Value::as_str) {
                face_events
                    .deleted_face_reference_ids
                    .insert(face_ref_id.to_string());
                let ref_row: Option<(String, Option<String>)> = tx
                    .query_row(
                        "SELECT student_id, enrolment_relative_path FROM face_references WHERE id = ?1",
                        params![face_ref_id],
                        |row| Ok((row.get::<_, String>(0)?, row.get::<_, Option<String>>(1)?)),
                    )
                    .optional()?;
                if let Some((student_id, rel_path)) = ref_row {
                    face_events.ref_deleted_student_ids.insert(student_id);
                    if let Some(rel) = rel_path {
                        media_cleanup.queue_classroom_media_for_cleanup(vault_root, &rel);
                    }
                }
            }
        }
        "photo_activities" => {
            if let Some(activity_id) = pk_map.get("id").and_then(Value::as_str) {
                let rel_path: Option<String> = tx
                    .query_row(
                        "SELECT cover_relative_path FROM photo_activities WHERE id = ?1",
                        params![activity_id],
                        |row| row.get::<_, Option<String>>(0),
                    )
                    .optional()?
                    .flatten();
                if let Some(rel) = rel_path {
                    media_cleanup.queue_classroom_media_for_cleanup(vault_root, &rel);
                }
            }
        }
        "students" => {
            if let Some(student_id) = pk_map.get("id").and_then(Value::as_str) {
                face_events
                    .purge_student_ids
                    .insert(student_id.to_string());
                let avatar_rel: Option<String> = tx
                    .query_row(
                        "SELECT avatar_relative_path FROM students WHERE id = ?1",
                        params![student_id],
                        |row| row.get::<_, Option<String>>(0),
                    )
                    .optional()?
                    .flatten();
                if let Some(rel) = avatar_rel {
                    media_cleanup.queue_classroom_media_for_cleanup(vault_root, &rel);
                }
                // Deleting a student cascades to `face_references` in SQLite; capture enrolment
                // files so they are permanently unlinked (never trashed) post-commit.
                let mut stmt = tx.prepare(
                    "SELECT enrolment_relative_path FROM face_references
                     WHERE student_id = ?1 AND enrolment_relative_path IS NOT NULL",
                )?;
                let enrol_paths: Vec<String> = stmt
                    .query_map(params![student_id], |row| row.get(0))?
                    .collect::<Result<_, _>>()?;
                for rel in enrol_paths {
                    media_cleanup.queue_classroom_media_for_cleanup(vault_root, &rel);
                }
            }
        }
        "classes" => {
            if let Some(class_id) = pk_map.get("id").and_then(Value::as_str) {
                let mut student_stmt =
                    tx.prepare("SELECT id FROM students WHERE class_id = ?1")?;
                let student_ids: Vec<String> = student_stmt
                    .query_map(params![class_id], |row| row.get(0))?
                    .collect::<Result<_, _>>()?;
                for sid in student_ids {
                    face_events.purge_student_ids.insert(sid);
                }

                let mut avatar_stmt = tx.prepare(
                    "SELECT avatar_relative_path FROM students
                     WHERE class_id = ?1 AND avatar_relative_path IS NOT NULL",
                )?;
                let avatar_paths: Vec<String> = avatar_stmt
                    .query_map(params![class_id], |row| row.get(0))?
                    .collect::<Result<_, _>>()?;
                for rel in avatar_paths {
                    media_cleanup.queue_classroom_media_for_cleanup(vault_root, &rel);
                }

                let mut cover_stmt = tx.prepare(
                    "SELECT cover_relative_path FROM photo_activities
                     WHERE class_id = ?1 AND cover_relative_path IS NOT NULL",
                )?;
                let cover_paths: Vec<String> = cover_stmt
                    .query_map(params![class_id], |row| row.get(0))?
                    .collect::<Result<_, _>>()?;
                for rel in cover_paths {
                    media_cleanup.queue_classroom_media_for_cleanup(vault_root, &rel);
                }

                let mut enrol_stmt = tx.prepare(
                    "SELECT fr.enrolment_relative_path
                     FROM face_references fr
                     JOIN students s ON s.id = fr.student_id
                     WHERE s.class_id = ?1 AND fr.enrolment_relative_path IS NOT NULL",
                )?;
                let enrol_paths: Vec<String> = enrol_stmt
                    .query_map(params![class_id], |row| row.get(0))?
                    .collect::<Result<_, _>>()?;
                for rel in enrol_paths {
                    media_cleanup.queue_classroom_media_for_cleanup(vault_root, &rel);
                }
            }
        }
        "semesters" => {
            if let Some(semester_id) = pk_map.get("id").and_then(Value::as_str) {
                let mut cover_stmt = tx.prepare(
                    "SELECT cover_relative_path FROM photo_activities
                     WHERE semester_id = ?1 AND cover_relative_path IS NOT NULL",
                )?;
                let cover_paths: Vec<String> = cover_stmt
                    .query_map(params![semester_id], |row| row.get(0))?
                    .collect::<Result<_, _>>()?;
                for rel in cover_paths {
                    media_cleanup.queue_classroom_media_for_cleanup(vault_root, &rel);
                }
            }
        }
        _ => {}
    }

    // Execute parameterized DELETE by canonical PK columns.
    let mut where_parts = Vec::with_capacity(schema.pk_columns.len());
    let mut bind_values = Vec::with_capacity(schema.pk_columns.len());
    for (idx, &col) in schema.pk_columns.iter().enumerate() {
        let val = pk_map.get(col).ok_or_else(|| {
            VaultError::Validation(format!(
                "Missing PK column '{col}' in pk_json for delete on {}",
                schema.name
            ))
        })?;
        where_parts.push(format!("{col} = ?{}", idx + 1));
        bind_values.push(json_to_sql(val));
    }

    let sql = format!(
        "DELETE FROM {} WHERE {}",
        schema.name,
        where_parts.join(" AND ")
    );
    tx.execute(&sql, params_from_iter(bind_values.iter()))?;

    upsert_row_clock(tx, schema.name, &op.pk_json, &op.hlc_raw, true)?;
    result.applied_deletes += 1;
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn apply_upsert_op(
    tx: &Transaction<'_>,
    vault_root: &Path,
    schema: &TableSchema,
    op: &ParsedOp,
    ctx: &RemoteApplyContext,
    pushed_watermark: i64,
    hlc_clock: &mut HlcClock,
    remaps: &mut BatchIdRemaps,
    result: &mut ApplySyncOpsResult,
    media_cleanup: &mut RemoteMediaCleanup,
    face_events: &mut RemoteFaceSyncEvents,
) -> Result<(), VaultError> {
    let raw_row = op.row_json.as_deref().ok_or_else(|| {
        VaultError::Validation(format!(
            "Missing row_json for {} op on {}",
            op.op, schema.name
        ))
    })?;
    let mut row_map = parse_json_object(raw_row)?;

    // Apply any in-batch ID remaps (from canonicalized tags, print_profiles, or legacy week rows).
    apply_in_batch_remaps(schema.name, &mut row_map, remaps);

    let has_mergeable_fields =
        !schema.note_columns.is_empty() || schema.name == "timetable_week_asset_prep";

    // Pre-canonicalization staleness guard: if the incoming PK itself is already tombstoned or
    // strictly newer in `sync_row_clock` (and has no mergeable fields), reject as stale BEFORE
    // running any UNIQUE-name or legacy week-row canonicalization that mutates/deletes live rows.
    let raw_pk_json = build_canonical_pk_json(schema, &row_map).ok_or_else(|| {
        VaultError::Validation(format!(
            "Failed to build canonical pk_json for {}",
            schema.name
        ))
    })?;
    if let Some((ref raw_local_hlc, raw_local_deleted)) =
        load_row_clock(tx, schema.name, &raw_pk_json)?
    {
        if op.hlc_raw <= *raw_local_hlc && (raw_local_deleted || !has_mergeable_fields) {
            result.skipped_stale += 1;
            return Ok(());
        }
    }

    // For `timetable_week_rows`, enforce orphan FK guard BEFORE reconciling legacy row identity
    // so an orphaned op (parent week missing or tombstoned) never mutates or deletes a live row.
    if schema.name == "timetable_week_rows"
        && !check_orphan_fk_guard(tx, schema, &mut row_map, &op.hlc_raw)?
    {
        result.dropped_orphans += 1;
        return Ok(());
    }

    // Handle UNIQUE name canonicalization & legacy UUIDv4 timetable_week_rows reconciliation.
    let mut remapped_loser_override: Option<(Map<String, Value>, Option<String>)> = None;
    match schema.name {
        "tags" => {
            let incoming_id = row_map
                .get("id")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            let incoming_name = row_map
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            let resolution =
                reconcile_tag_unique_name(tx, &incoming_id, &incoming_name, &op.hlc_raw)?;
            if let Some(loser_id) = resolution.remapped_loser_id {
                remaps
                    .tag_ids
                    .insert(loser_id.clone(), resolution.canonical_id.clone());
                result.unique_names_remapped += 1;
                if resolution.local_was_loser {
                    remaps
                        .deferred_tag_remaps
                        .push((resolution.canonical_id, loser_id));
                    if let Some(loser_row) = resolution.loser_local_row {
                        remapped_loser_override = Some((loser_row, resolution.loser_local_hlc));
                    }
                } else {
                    // Incoming loser remaps to existing canonical local ID.
                    row_map.insert("id".to_string(), Value::String(resolution.canonical_id));
                    let loser_pk = build_single_pk_json("id", Value::String(loser_id));
                    upsert_row_clock(tx, "tags", &loser_pk, &op.hlc_raw, true)?;
                }
            }
        }
        "learning_domains" => {
            let incoming_id = row_map
                .get("id")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            let incoming_name = row_map
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            let resolution =
                reconcile_learning_domain_unique_name(tx, &incoming_id, &incoming_name, &op.hlc_raw)?;
            if let Some(loser_id) = resolution.remapped_loser_id {
                remaps
                    .learning_domain_ids
                    .insert(loser_id.clone(), resolution.canonical_id.clone());
                result.unique_names_remapped += 1;
                if resolution.local_was_loser {
                    remaps
                        .deferred_learning_domain_remaps
                        .push((resolution.canonical_id, loser_id));
                    if let Some(loser_row) = resolution.loser_local_row {
                        remapped_loser_override = Some((loser_row, resolution.loser_local_hlc));
                    }
                } else {
                    if resolution.incoming_loser_existed_locally {
                        remaps
                            .deferred_learning_domain_remaps
                            .push((resolution.canonical_id.clone(), loser_id.clone()));
                    }
                    row_map.insert("id".to_string(), Value::String(resolution.canonical_id));
                    let loser_pk = build_single_pk_json("id", Value::String(loser_id));
                    upsert_row_clock(tx, "learning_domains", &loser_pk, &op.hlc_raw, true)?;
                }
            }
        }
        "print_profiles" => {
            let incoming_id = row_map
                .get("id")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            let incoming_name = row_map
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            let resolution =
                reconcile_print_profile_unique_name(tx, &incoming_id, &incoming_name, &op.hlc_raw)?;
            if let Some(loser_id) = resolution.remapped_loser_id {
                remaps
                    .print_profile_ids
                    .insert(loser_id.clone(), resolution.canonical_id.clone());
                result.unique_names_remapped += 1;
                if resolution.local_was_loser {
                    remaps
                        .deferred_profile_remaps
                        .push((resolution.canonical_id, loser_id));
                    if let Some(loser_row) = resolution.loser_local_row {
                        remapped_loser_override = Some((loser_row, resolution.loser_local_hlc));
                    }
                } else {
                    row_map.insert("id".to_string(), Value::String(resolution.canonical_id));
                    let loser_pk = build_single_pk_json("id", Value::String(loser_id));
                    upsert_row_clock(tx, "print_profiles", &loser_pk, &op.hlc_raw, true)?;
                }
            }
        }
        "timetable_week_rows" => {
            let incoming_id = row_map
                .get("id")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            let week_start_date = row_map
                .get("week_start_date")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            let source_tid = row_map
                .get("source_template_row_id")
                .and_then(Value::as_str)
                .map(ToOwned::to_owned);
            let resolution = reconcile_timetable_week_row_identity(
                tx,
                &incoming_id,
                &week_start_date,
                source_tid.as_deref(),
                &op.hlc_raw,
            )?;
            if let Some(loser_id) = resolution.remapped_loser_id {
                remaps
                    .week_row_ids
                    .insert(loser_id.clone(), resolution.canonical_id.clone());
                result.week_rows_remapped += 1;
                if resolution.local_was_loser {
                    // Track any migrated slot that had unpushed local edits so same-batch
                    // incoming slot ops still trigger concurrent Markdown note merges.
                    let slot_schema =
                        table_schema("timetable_week_slots").expect("timetable_week_slots schema");
                    for &weekday in &resolution.migrated_slot_weekdays {
                        let mut old_pk_map = Map::new();
                        old_pk_map
                            .insert("week_row_id".to_string(), Value::String(loser_id.clone()));
                        old_pk_map.insert("weekday".to_string(), Value::from(weekday));
                        let old_pk =
                            build_canonical_pk_json(slot_schema, &old_pk_map).expect("old pk");
                        let unpushed: i64 = tx.query_row(
                            "SELECT COUNT(*) FROM sync_outbox
                             WHERE table_name = 'timetable_week_slots' AND pk_json = ?1 AND seq > ?2 AND op != 'delete'",
                            params![old_pk, pushed_watermark],
                            |row| row.get(0),
                        )?;
                        if unpushed > 0 {
                            let mut new_pk_map = Map::new();
                            new_pk_map.insert(
                                "week_row_id".to_string(),
                                Value::String(resolution.canonical_id.clone()),
                            );
                            new_pk_map.insert("weekday".to_string(), Value::from(weekday));
                            let new_pk =
                                build_canonical_pk_json(slot_schema, &new_pk_map).expect("new pk");
                            remaps.migrated_unpushed_slot_pks.insert(new_pk);
                        }
                    }

                    remaps.deferred_week_row_remaps.push((
                        resolution.canonical_id,
                        loser_id,
                        resolution.migrated_slot_weekdays,
                        resolution.migrated_slot_item_ids,
                    ));
                    if let Some(loser_row) = resolution.loser_local_row {
                        remapped_loser_override = Some((loser_row, resolution.loser_local_hlc));
                    }
                } else {
                    row_map.insert("id".to_string(), Value::String(resolution.canonical_id));
                    let loser_pk = build_single_pk_json("id", Value::String(loser_id));
                    upsert_row_clock(tx, "timetable_week_rows", &loser_pk, &op.hlc_raw, true)?;
                }
            }
        }
        _ => {}
    }

    let effective_pk_json = build_canonical_pk_json(schema, &row_map).ok_or_else(|| {
        VaultError::Validation(format!(
            "Failed to build canonical pk_json for {}",
            schema.name
        ))
    })?;

    // Orphan FK guard: check all parent FKs against tombstones and existence.
    if !check_orphan_fk_guard(tx, schema, &mut row_map, &op.hlc_raw)? {
        result.dropped_orphans += 1;
        return Ok(());
    }

    let local_clock = load_row_clock(tx, schema.name, &effective_pk_json)?;
    let existing_local_row = load_existing_row(tx, schema, &row_map)?;

    // If a local loser row was just replaced by `canonical_id` and had a strictly newer HLC than
    // the incoming canonical op, preserve the newer local metadata under `canonical_id` and emit
    // a converged update so both peers agree on the winning metadata.
    if let Some((loser_row, Some(ref loser_hlc))) = remapped_loser_override {
        if loser_hlc.as_str() > op.hlc_raw.as_str() {
            upsert_row(tx, schema, &loser_row)?;
            let next_hlc = hlc_clock.tick().to_string();
            upsert_row_clock(tx, schema.name, &effective_pk_json, &next_hlc, false)?;
            let row_json_str = serde_json::to_string(&Value::Object(loser_row))?;
            tx.execute(
                "INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
                 VALUES (?1, ?2, 'update', ?3, ?4)",
                params![schema.name, effective_pk_json, row_json_str, next_hlc],
            )?;
            result.converged_ops_emitted += 1;
            result.applied_upserts += 1;
            return Ok(());
        }
    }

    // If local row holds a newer tombstone (`deleted = 1`), delete wins (newer timestamp wins).
    if let Some((ref local_hlc, true)) = local_clock {
        if op.hlc_raw <= *local_hlc {
            result.skipped_stale += 1;
            return Ok(());
        }
    }

    // Detect true concurrent offline edits via unpushed local outbox entries for this row.
    let has_unpushed_local_edit = if existing_local_row.is_some() && has_mergeable_fields {
        let migrated_unpushed = schema.name == "timetable_week_slots"
            && remaps.migrated_unpushed_slot_pks.contains(&effective_pk_json);
        if migrated_unpushed {
            true
        } else {
            let count: i64 = tx.query_row(
                "SELECT COUNT(*) FROM sync_outbox
                 WHERE table_name = ?1 AND pk_json = ?2 AND seq > ?3 AND op != 'delete'",
                params![schema.name, effective_pk_json, pushed_watermark],
                |row| row.get(0),
            )?;
            count > 0
        }
    } else {
        false
    };

    let local_hlc_str = local_clock
        .as_ref()
        .map(|(hlc, _)| hlc.clone())
        .unwrap_or_default();
    let incoming_wins_lww = local_clock
        .as_ref()
        .map(|(local_hlc, _)| op.hlc_raw > *local_hlc)
        .unwrap_or(true);

    if !incoming_wins_lww && !has_unpushed_local_edit {
        // Local row is strictly newer and there is no concurrent mergeable field -> skip cleanly.
        result.skipped_stale += 1;
        return Ok(());
    }

    // Build the final merged row to write into SQLite.
    let mut final_row = if incoming_wins_lww {
        row_map.clone()
    } else {
        existing_local_row
            .clone()
            .unwrap_or_else(|| row_map.clone())
    };

    let mut emitted_convergence_needed = false;

    if has_unpushed_local_edit {
        if let Some(ref local_row) = existing_local_row {
            let local_ts = HlcTimestamp::parse(&local_hlc_str).unwrap_or_else(|_| {
                HlcTimestamp::new(0, 0, "local").expect("fallback hlc")
            });

            // 1. Conflict-preserving Markdown note merge.
            for &note_col in schema.note_columns {
                let local_val = local_row.get(note_col).and_then(Value::as_str).unwrap_or("");
                let incoming_val = row_map.get(note_col).and_then(Value::as_str).unwrap_or("");
                let merged = merge_concurrent_markdown_notes(
                    local_val,
                    &local_ts,
                    &ctx.local_device_name,
                    incoming_val,
                    &op.hlc,
                    &ctx.peer_device_name,
                );
                let final_json_val = if merged.is_empty()
                    && local_row.get(note_col).is_some_and(Value::is_null)
                    && row_map.get(note_col).is_some_and(Value::is_null)
                {
                    Value::Null
                } else {
                    Value::String(merged.clone())
                };
                if merged != incoming_val {
                    emitted_convergence_needed = true;
                }
                if merged != local_val && merged != incoming_val {
                    result.note_conflicts_merged += 1;
                }
                final_row.insert(note_col.to_string(), final_json_val);
            }

            // 2. Prep Checklist set-union merge on `completed_steps_json`.
            if schema.name == "timetable_week_asset_prep" {
                let local_steps = local_row
                    .get("completed_steps_json")
                    .and_then(Value::as_str)
                    .unwrap_or("[]");
                let incoming_steps = row_map
                    .get("completed_steps_json")
                    .and_then(Value::as_str)
                    .unwrap_or("[]");
                let merged_steps = merge_prep_completed_steps_json(local_steps, incoming_steps);
                if merged_steps != incoming_steps {
                    emitted_convergence_needed = true;
                }
                if merged_steps != local_steps || merged_steps != incoming_steps {
                    result.prep_unions_merged += 1;
                }
                final_row.insert(
                    "completed_steps_json".to_string(),
                    Value::String(merged_steps),
                );
            }
        }
    }

    // If local won LWW on a mergeable row, AND merged notes/prep equaled local without changing
    // anything, no DB write is needed (unless we need to emit convergence to propagate the merged state).
    if !incoming_wins_lww && existing_local_row.as_ref() == Some(&final_row) && !emitted_convergence_needed {
        result.skipped_stale += 1;
        return Ok(());
    }

    // If a winning remote update replaced or cleared a managed Classroom Hub media path
    // (e.g. avatar/cover swap or removal), clean up the superseded local file post-commit.
    if let Some(ref local_row) = existing_local_row {
        let media_col = match schema.name {
            "students" => Some("avatar_relative_path"),
            "photo_activities" => Some("cover_relative_path"),
            "classroom_photos" => Some("relative_path"),
            "face_references" => Some("enrolment_relative_path"),
            _ => None,
        };
        if let Some(col) = media_col {
            if let Some(old_rel) = local_row.get(col).and_then(Value::as_str) {
                let new_rel = final_row.get(col).and_then(Value::as_str);
                if new_rel != Some(old_rel) {
                    media_cleanup.queue_classroom_media_for_cleanup(vault_root, old_rel);
                }
            }
        }
    }

    // Track remote student `face_consent` transitions and concurrent unconsented artifacts for
    // post-sync FaceCache purge/reset (`ADR-0019`).
    if schema.name == "students" {
        if let Some(student_id) = final_row.get("id").and_then(Value::as_str) {
            let new_consent = final_row
                .get("face_consent")
                .and_then(Value::as_i64)
                .unwrap_or(0)
                != 0;
            let old_consent = existing_local_row
                .as_ref()
                .and_then(|r| r.get("face_consent"))
                .and_then(Value::as_i64)
                .unwrap_or(0)
                != 0;
            if old_consent && !new_consent {
                face_events
                    .purge_student_ids
                    .insert(student_id.to_string());
            } else if !old_consent && new_consent {
                face_events
                    .opt_in_student_ids
                    .insert(student_id.to_string());
            }
            if !new_consent {
                face_events
                    .unconsented_check_student_ids
                    .insert(student_id.to_string());
            }
        }
    } else if matches!(schema.name, "face_references" | "photo_tags") {
        if let Some(student_id) = final_row.get("student_id").and_then(Value::as_str) {
            face_events
                .unconsented_check_student_ids
                .insert(student_id.to_string());
        }
    } else if schema.name == "classroom_photos" {
        if let Some(photo_id) = final_row.get("id").and_then(Value::as_str) {
            let is_pruned = final_row
                .get("file_pruned")
                .and_then(Value::as_i64)
                .unwrap_or(0)
                != 0;
            if is_pruned {
                face_events
                    .pruned_classroom_photo_ids
                    .insert(photo_id.to_string());
                if let Some(rel) = final_row.get("relative_path").and_then(Value::as_str) {
                    media_cleanup.queue_pruned_photo_for_cleanup(vault_root, rel);
                }
            } else if let Some(ref local_row) = existing_local_row {
                let old_activity = local_row.get("activity_id").and_then(Value::as_str);
                let new_activity = final_row.get("activity_id").and_then(Value::as_str);
                if old_activity != new_activity {
                    face_events
                        .moved_classroom_photo_ids
                        .insert(photo_id.to_string(), new_activity.is_none());
                }
            }
        }
    }

    // Write the final row via `INSERT INTO ... ON CONFLICT(pk...) DO UPDATE SET ...`.
    upsert_row(tx, schema, &final_row)?;

    let final_hlc = if emitted_convergence_needed {
        let next_hlc = hlc_clock.tick().to_string();
        upsert_row_clock(tx, schema.name, &effective_pk_json, &next_hlc, false)?;
        let row_json_str = serde_json::to_string(&Value::Object(final_row))?;
        tx.execute(
            "INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
             VALUES (?1, ?2, 'update', ?3, ?4)",
            params![schema.name, effective_pk_json, row_json_str, next_hlc],
        )?;
        result.converged_ops_emitted += 1;
        next_hlc
    } else if incoming_wins_lww {
        upsert_row_clock(tx, schema.name, &effective_pk_json, &op.hlc_raw, false)?;
        op.hlc_raw.clone()
    } else {
        local_hlc_str
    };
    let _ = final_hlc;

    result.applied_upserts += 1;
    Ok(())
}

fn apply_in_batch_remaps(
    table_name: &str,
    row_map: &mut Map<String, Value>,
    remaps: &BatchIdRemaps,
) {
    match table_name {
        "lesson_tags" | "asset_tags" | "asset_group_tags" => {
            remap_field(row_map, "tag_id", &remaps.tag_ids);
        }
        "observation_domains" | "report_section_domains" => {
            remap_field(row_map, "domain_id", &remaps.learning_domain_ids);
        }
        "assets" => {
            remap_field(row_map, "print_profile_id", &remaps.print_profile_ids);
        }
        "timetable_week_slots" | "timetable_slot_items" => {
            remap_field(row_map, "week_row_id", &remaps.week_row_ids);
        }
        _ => {}
    }
}

fn remap_field(row_map: &mut Map<String, Value>, field: &str, mapping: &HashMap<String, String>) {
    if mapping.is_empty() {
        return;
    }
    if let Some(current) = row_map.get(field).and_then(Value::as_str) {
        if let Some(canonical) = mapping.get(current) {
            row_map.insert(field.to_string(), Value::String(canonical.clone()));
        }
    }
}

/// Checks every non-null FK parent of `row_map`:
/// - For `ON DELETE CASCADE` FKs: returns `Ok(false)` (drop orphan) if parent has a tombstone
///   at `>= op_hlc` OR does not exist in SQLite.
/// - For `ON DELETE SET NULL` FKs: if parent holds a newer tombstone (`>= op_hlc`), nullifies the
///   FK column so the row itself is preserved without violating FKs. (Forward references like
///   `asset_groups.cover_asset_id -> assets.id` are validated by `scrub_dangling_foreign_keys`
///   after all batch upserts finish!)
fn check_orphan_fk_guard(
    tx: &Transaction<'_>,
    schema: &TableSchema,
    row_map: &mut Map<String, Value>,
    op_hlc: &str,
) -> Result<bool, VaultError> {
    for fk in schema.foreign_keys {
        let Some(fk_val) = row_map.get(fk.column) else {
            continue;
        };
        if fk_val.is_null() {
            continue;
        }

        let parent_pk_json = build_single_pk_json(fk.parent_pk_column, fk_val.clone());
        let parent_clock = load_row_clock(tx, fk.parent_table, &parent_pk_json)?;

        let parent_tombstoned_newer = matches!(
            parent_clock,
            Some((ref tomb_hlc, true)) if tomb_hlc.as_str() >= op_hlc
        );

        match fk.on_delete {
            FkOnDelete::Cascade => {
                if parent_tombstoned_newer {
                    return Ok(false);
                }
                let exists: bool = tx.query_row(
                    &format!(
                        "SELECT EXISTS(SELECT 1 FROM {} WHERE {} = ?1)",
                        fk.parent_table, fk.parent_pk_column
                    ),
                    params![json_to_sql(fk_val)],
                    |row| row.get::<_, i64>(0).map(|v| v != 0),
                )?;
                if !exists {
                    return Ok(false);
                }
            }
            FkOnDelete::SetNull => {
                if parent_tombstoned_newer {
                    row_map.insert(fk.column.to_string(), Value::Null);
                }
            }
        }
    }
    Ok(true)
}

/// Nullifies any dangling `ON DELETE SET NULL` foreign keys after all upserts and deletes settle
/// (handles forward/cyclic references such as `asset_groups.cover_asset_id <-> assets.group_id`).
fn scrub_dangling_foreign_keys(tx: &Transaction<'_>) -> Result<(), VaultError> {
    tx.execute_batch(
        "UPDATE lessons SET cover_asset_id = NULL
         WHERE cover_asset_id IS NOT NULL
           AND NOT EXISTS (SELECT 1 FROM assets WHERE id = lessons.cover_asset_id);

         UPDATE asset_groups SET cover_asset_id = NULL
         WHERE cover_asset_id IS NOT NULL
           AND NOT EXISTS (SELECT 1 FROM assets WHERE id = asset_groups.cover_asset_id);

         UPDATE assets SET group_id = NULL
         WHERE group_id IS NOT NULL
           AND NOT EXISTS (SELECT 1 FROM asset_groups WHERE id = assets.group_id);

         UPDATE assets SET print_profile_id = NULL
         WHERE print_profile_id IS NOT NULL
           AND NOT EXISTS (SELECT 1 FROM print_profiles WHERE id = assets.print_profile_id);

         UPDATE calendar_todos SET event_id = NULL
         WHERE event_id IS NOT NULL
           AND NOT EXISTS (SELECT 1 FROM calendar_events WHERE id = calendar_todos.event_id);

         UPDATE classroom_photos SET activity_id = NULL
         WHERE activity_id IS NOT NULL
           AND NOT EXISTS (SELECT 1 FROM photo_activities WHERE id = classroom_photos.activity_id);

         UPDATE class_pulses SET current_theme_id = NULL
         WHERE current_theme_id IS NOT NULL
           AND NOT EXISTS (SELECT 1 FROM themes WHERE id = class_pulses.current_theme_id);",
    )?;
    Ok(())
}

fn verify_foreign_keys_in_tx(tx: &Transaction<'_>) -> Result<(), VaultError> {
    let mut stmt = tx.prepare("PRAGMA foreign_key_check")?;
    let mut rows = stmt.query([])?;
    if let Some(row) = rows.next()? {
        let table: String = row.get(0)?;
        let rowid: Option<i64> = row.get(1)?;
        let parent: String = row.get(2)?;
        return Err(VaultError::Validation(format!(
            "Foreign key violation after remote sync apply in table '{table}' (rowid {rowid:?}, parent '{parent}')."
        )));
    }
    Ok(())
}

fn emit_remapped_tag_links(
    tx: &Transaction<'_>,
    canonical_tag_id: &str,
    loser_tag_id: &str,
    hlc_clock: &mut HlcClock,
    result: &mut ApplySyncOpsResult,
) -> Result<(), VaultError> {
    let loser_pk = build_single_pk_json("id", Value::String(loser_tag_id.to_string()));
    let del_hlc = hlc_clock.tick().to_string();
    upsert_row_clock(tx, "tags", &loser_pk, &del_hlc, true)?;
    tx.execute(
        "INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
         VALUES ('tags', ?1, 'delete', NULL, ?2)",
        params![loser_pk, del_hlc],
    )?;
    result.converged_ops_emitted += 1;

    for (table, parent_col) in [
        ("lesson_tags", "lesson_id"),
        ("asset_tags", "asset_id"),
        ("asset_group_tags", "group_id"),
    ] {
        let mut stmt = tx.prepare(&format!(
            "SELECT {parent_col} FROM {table} WHERE tag_id = ?1"
        ))?;
        let ids: Vec<String> = stmt
            .query_map(params![canonical_tag_id], |row| row.get(0))?
            .collect::<Result<_, _>>()?;
        for parent_id in ids {
            let mut row = Map::new();
            row.insert(parent_col.to_string(), Value::String(parent_id));
            row.insert("tag_id".to_string(), Value::String(canonical_tag_id.to_string()));
            let schema = table_schema(table).expect("tag join table");
            let pk_json = build_canonical_pk_json(schema, &row).expect("pk_json");
            let hlc = hlc_clock.tick().to_string();
            upsert_row_clock(tx, table, &pk_json, &hlc, false)?;
            tx.execute(
                "INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
                 VALUES (?1, ?2, 'insert', ?3, ?4)",
                params![table, pk_json, serde_json::to_string(&Value::Object(row))?, hlc],
            )?;
            result.converged_ops_emitted += 1;
        }
    }
    Ok(())
}

fn emit_remapped_learning_domain_links(
    tx: &Transaction<'_>,
    canonical_domain_id: &str,
    loser_domain_id: &str,
    hlc_clock: &mut HlcClock,
    result: &mut ApplySyncOpsResult,
) -> Result<(), VaultError> {
    let loser_pk = build_single_pk_json("id", Value::String(loser_domain_id.to_string()));
    let del_hlc = hlc_clock.tick().to_string();
    upsert_row_clock(tx, "learning_domains", &loser_pk, &del_hlc, true)?;
    tx.execute(
        "INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
         VALUES ('learning_domains', ?1, 'delete', NULL, ?2)",
        params![loser_pk, del_hlc],
    )?;
    result.converged_ops_emitted += 1;

    for (table, parent_col) in [
        ("observation_domains", "observation_id"),
        ("report_section_domains", "section_id"),
    ] {
        let mut stmt = tx.prepare(&format!(
            "SELECT {parent_col} FROM {table} WHERE domain_id = ?1"
        ))?;
        let ids: Vec<String> = stmt
            .query_map(params![canonical_domain_id], |row| row.get(0))?
            .collect::<Result<_, _>>()?;
        for parent_id in ids {
            let mut row = Map::new();
            row.insert(parent_col.to_string(), Value::String(parent_id));
            row.insert(
                "domain_id".to_string(),
                Value::String(canonical_domain_id.to_string()),
            );
            let schema = table_schema(table).expect("learning domain join table");
            let pk_json = build_canonical_pk_json(schema, &row).expect("pk_json");
            let hlc = hlc_clock.tick().to_string();
            upsert_row_clock(tx, table, &pk_json, &hlc, false)?;
            tx.execute(
                "INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
                 VALUES (?1, ?2, 'insert', ?3, ?4)",
                params![
                    table,
                    pk_json,
                    serde_json::to_string(&Value::Object(row))?,
                    hlc
                ],
            )?;
            result.converged_ops_emitted += 1;
        }
    }
    Ok(())
}

fn emit_remapped_profile_assets(
    tx: &Transaction<'_>,
    canonical_profile_id: &str,
    loser_profile_id: &str,
    hlc_clock: &mut HlcClock,
    result: &mut ApplySyncOpsResult,
) -> Result<(), VaultError> {
    let loser_pk = build_single_pk_json("id", Value::String(loser_profile_id.to_string()));
    let del_hlc = hlc_clock.tick().to_string();
    upsert_row_clock(tx, "print_profiles", &loser_pk, &del_hlc, true)?;
    tx.execute(
        "INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
         VALUES ('print_profiles', ?1, 'delete', NULL, ?2)",
        params![loser_pk, del_hlc],
    )?;
    result.converged_ops_emitted += 1;

    let schema = table_schema("assets").expect("assets schema");
    let mut stmt = tx.prepare("SELECT id FROM assets WHERE print_profile_id = ?1")?;
    let asset_ids: Vec<String> = stmt
        .query_map(params![canonical_profile_id], |row| row.get(0))?
        .collect::<Result<_, _>>()?;
    for asset_id in asset_ids {
        let mut pk_probe = Map::new();
        pk_probe.insert("id".to_string(), Value::String(asset_id.clone()));
        if let Some(row_map) = load_existing_row(tx, schema, &pk_probe)? {
            let pk_json = build_single_pk_json("id", Value::String(asset_id));
            let hlc = hlc_clock.tick().to_string();
            upsert_row_clock(tx, "assets", &pk_json, &hlc, false)?;
            tx.execute(
                "INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
                 VALUES ('assets', ?1, 'update', ?2, ?3)",
                params![pk_json, serde_json::to_string(&Value::Object(row_map))?, hlc],
            )?;
            result.converged_ops_emitted += 1;
        }
    }
    Ok(())
}

fn emit_remapped_week_row_children(
    tx: &Transaction<'_>,
    canonical_row_id: &str,
    loser_row_id: &str,
    migrated_weekdays: &[i64],
    migrated_item_ids: &[String],
    hlc_clock: &mut HlcClock,
    result: &mut ApplySyncOpsResult,
) -> Result<(), VaultError> {
    let loser_pk = build_single_pk_json("id", Value::String(loser_row_id.to_string()));
    let del_hlc = hlc_clock.tick().to_string();
    upsert_row_clock(tx, "timetable_week_rows", &loser_pk, &del_hlc, true)?;
    tx.execute(
        "INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
         VALUES ('timetable_week_rows', ?1, 'delete', NULL, ?2)",
        params![loser_pk, del_hlc],
    )?;
    result.converged_ops_emitted += 1;

    // Emit remapped timetable_slot_items that belonged to loser_row_id.
    let item_schema = table_schema("timetable_slot_items").expect("slot items schema");
    for item_id in migrated_item_ids {
        let mut pk_probe = Map::new();
        pk_probe.insert("id".to_string(), Value::String(item_id.clone()));
        if let Some(row_map) = load_existing_row(tx, item_schema, &pk_probe)? {
            let pk_json = build_single_pk_json("id", Value::String(item_id.clone()));
            let hlc = hlc_clock.tick().to_string();
            upsert_row_clock(tx, "timetable_slot_items", &pk_json, &hlc, false)?;
            tx.execute(
                "INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
                 VALUES ('timetable_slot_items', ?1, 'update', ?2, ?3)",
                params![pk_json, serde_json::to_string(&Value::Object(row_map))?, hlc],
            )?;
            result.converged_ops_emitted += 1;
        }
    }

    // Emit remapped timetable_week_slots that belonged to loser_row_id (now merged with same-batch
    // remote edits under canonical_row_id).
    let slot_schema = table_schema("timetable_week_slots").expect("week slots schema");
    for &weekday in migrated_weekdays {
        let mut pk_probe = Map::new();
        pk_probe.insert(
            "week_row_id".to_string(),
            Value::String(canonical_row_id.to_string()),
        );
        pk_probe.insert("weekday".to_string(), Value::from(weekday));
        if let Some(row_map) = load_existing_row(tx, slot_schema, &pk_probe)? {
            let pk_json = build_canonical_pk_json(slot_schema, &row_map).expect("slot pk_json");
            let hlc = hlc_clock.tick().to_string();
            upsert_row_clock(tx, "timetable_week_slots", &pk_json, &hlc, false)?;
            tx.execute(
                "INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
                 VALUES ('timetable_week_slots', ?1, 'update', ?2, ?3)",
                params![pk_json, serde_json::to_string(&Value::Object(row_map))?, hlc],
            )?;
            result.converged_ops_emitted += 1;
        }
    }
    Ok(())
}

fn load_row_clock(
    tx: &Transaction<'_>,
    table_name: &str,
    pk_json: &str,
) -> Result<Option<(String, bool)>, VaultError> {
    let row = tx
        .query_row(
            "SELECT hlc, deleted FROM sync_row_clock WHERE table_name = ?1 AND pk_json = ?2",
            params![table_name, pk_json],
            |row| {
                let hlc: String = row.get(0)?;
                let deleted: i64 = row.get(1)?;
                Ok((hlc, deleted != 0))
            },
        )
        .optional()?;
    Ok(row)
}

fn upsert_row_clock(
    tx: &Transaction<'_>,
    table_name: &str,
    pk_json: &str,
    hlc: &str,
    deleted: bool,
) -> Result<(), VaultError> {
    tx.execute(
        "INSERT INTO sync_row_clock (table_name, pk_json, hlc, deleted)
         VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT(table_name, pk_json) DO UPDATE SET
             hlc = excluded.hlc,
             deleted = excluded.deleted",
        params![table_name, pk_json, hlc, i64::from(deleted)],
    )?;
    Ok(())
}

fn load_existing_row(
    tx: &Transaction<'_>,
    schema: &TableSchema,
    pk_source: &Map<String, Value>,
) -> Result<Option<Map<String, Value>>, VaultError> {
    let cols_sql = schema.columns.join(", ");
    let mut where_parts = Vec::with_capacity(schema.pk_columns.len());
    let mut bind_values = Vec::with_capacity(schema.pk_columns.len());
    for (idx, &col) in schema.pk_columns.iter().enumerate() {
        let Some(val) = pk_source.get(col) else {
            return Ok(None);
        };
        where_parts.push(format!("{col} = ?{}", idx + 1));
        bind_values.push(json_to_sql(val));
    }

    let sql = format!(
        "SELECT {cols_sql} FROM {} WHERE {}",
        schema.name,
        where_parts.join(" AND ")
    );
    let mut stmt = tx.prepare(&sql)?;
    let row = stmt
        .query_row(params_from_iter(bind_values.iter()), |row| {
            let mut map = Map::new();
            for (idx, &col) in schema.columns.iter().enumerate() {
                let sql_val: SqlValue = row.get(idx)?;
                map.insert(col.to_string(), sql_to_json(sql_val));
            }
            Ok(map)
        })
        .optional()?;
    Ok(row)
}

fn upsert_row(
    tx: &Transaction<'_>,
    schema: &TableSchema,
    row_map: &Map<String, Value>,
) -> Result<(), VaultError> {
    let mut cols = Vec::with_capacity(schema.columns.len());
    let mut placeholders = Vec::with_capacity(schema.columns.len());
    let mut bind_values = Vec::with_capacity(schema.columns.len());

    for &col in schema.columns {
        if let Some(val) = row_map.get(col) {
            cols.push(col);
            placeholders.push(format!("?{}", bind_values.len() + 1));
            bind_values.push(json_to_sql(val));
        }
    }

    let non_pk_updates: Vec<String> = cols
        .iter()
        .copied()
        .filter(|c| !schema.pk_columns.contains(c))
        .map(|c| format!("{c} = excluded.{c}"))
        .collect();

    let conflict_clause = if non_pk_updates.is_empty() {
        format!("ON CONFLICT({}) DO NOTHING", schema.pk_columns.join(", "))
    } else {
        format!(
            "ON CONFLICT({}) DO UPDATE SET {}",
            schema.pk_columns.join(", "),
            non_pk_updates.join(", ")
        )
    };

    let sql = format!(
        "INSERT INTO {} ({}) VALUES ({}) {conflict_clause}",
        schema.name,
        cols.join(", "),
        placeholders.join(", ")
    );

    tx.execute(&sql, params_from_iter(bind_values.iter()))?;
    Ok(())
}

fn parse_json_object(raw: &str) -> Result<Map<String, Value>, VaultError> {
    let val: Value = serde_json::from_str(raw)?;
    val.as_object()
        .cloned()
        .ok_or_else(|| VaultError::Validation("Expected JSON object in sync payload".to_string()))
}

fn json_to_sql(val: &Value) -> SqlValue {
    match val {
        Value::Null => SqlValue::Null,
        Value::Bool(b) => SqlValue::Integer(i64::from(*b)),
        Value::Number(n) => {
            if let Some(i) = n.as_i64() {
                SqlValue::Integer(i)
            } else if let Some(u) = n.as_u64() {
                SqlValue::Integer(u.min(i64::MAX as u64) as i64)
            } else if let Some(f) = n.as_f64() {
                SqlValue::Real(f)
            } else {
                SqlValue::Null
            }
        }
        Value::String(s) => SqlValue::Text(s.clone()),
        Value::Array(_) | Value::Object(_) => SqlValue::Text(val.to_string()),
    }
}

fn sql_to_json(val: SqlValue) -> Value {
    match val {
        SqlValue::Null => Value::Null,
        SqlValue::Integer(i) => Value::from(i),
        SqlValue::Real(f) => Value::from(f),
        SqlValue::Text(s) => Value::String(s),
        SqlValue::Blob(b) => Value::String(String::from_utf8_lossy(&b).into_owned()),
    }
}

fn validate_contained_asset_path_for_trash(vault_root: &Path, relative_path: &str) -> Option<PathBuf> {
    if relative_path.is_empty()
        || relative_path.trim().is_empty()
        || relative_path.contains('\\')
        || relative_path.contains('\0')
        || relative_path
            .split('/')
            .any(|seg| seg.is_empty() || seg == "." || seg == "..")
    {
        return None;
    }
    let mut clean = PathBuf::new();
    let mut first = true;
    let mut sub_count = 0usize;
    for comp in Path::new(relative_path).components() {
        match comp {
            Component::Normal(part) => {
                if first {
                    if part != VAULT_ASSETS_DIRNAME {
                        return None;
                    }
                    first = false;
                } else {
                    sub_count += 1;
                }
                clean.push(part);
            }
            _ => return None,
        }
    }
    if first || sub_count == 0 {
        return None;
    }

    // Reject any symlink in ancestor directories or at the leaf file itself so an internal symlink
    // (`assets/A1/link.pdf -> assets/A2/real.pdf`) can never cause remote delete of A1 to trash A2.
    if verify_ancestors_no_symlinks(vault_root, &clean).is_err() {
        return None;
    }

    let assets_dir = vault_root.join(VAULT_ASSETS_DIRNAME);
    let candidate = vault_root.join(&clean);
    let leaf_meta = fs::symlink_metadata(&candidate).ok()?;
    if leaf_meta.file_type().is_symlink() || !leaf_meta.is_file() {
        return None;
    }

    let canonical_assets = fs::canonicalize(&assets_dir).ok()?;
    let canonical_candidate = fs::canonicalize(&candidate).ok()?;
    if canonical_candidate.starts_with(&canonical_assets) && canonical_candidate != canonical_assets
    {
        Some(canonical_candidate)
    } else {
        None
    }
}

fn validate_contained_classroom_media_path(
    vault_root: &Path,
    relative_path: &str,
) -> Option<(ClassroomMediaKind, PathBuf)> {
    let (media_kind, _) = validate_classroom_photo_relative_path(relative_path).ok()?;
    let classroom_root = vault_root.join(VAULT_CLASSROOM_PHOTOS_DIRNAME);
    let canonical_candidate = resolve_existing_contained_blob(
        vault_root,
        &classroom_root,
        BlobKind::ClassroomPhoto,
        relative_path,
    )?;
    Some((media_kind, canonical_candidate))
}

fn enforce_revoked_face_consent_in_tx(
    tx: &Transaction<'_>,
    vault_root: &Path,
    face_events: &mut RemoteFaceSyncEvents,
    media_cleanup: &mut RemoteMediaCleanup,
    hlc_clock: &mut HlcClock,
    result: &mut ApplySyncOpsResult,
) -> Result<(), VaultError> {
    if face_events.unconsented_check_student_ids.is_empty() {
        return Ok(());
    }
    let photo_tags_schema = table_schema("photo_tags").expect("photo_tags schema");
    let check_ids: Vec<String> = face_events
        .unconsented_check_student_ids
        .iter()
        .cloned()
        .collect();

    for student_id in check_ids {
        let consent: Option<i64> = tx
            .query_row(
                "SELECT face_consent FROM students WHERE id = ?1",
                params![student_id],
                |row| row.get(0),
            )
            .optional()?;
        if consent != Some(0) {
            continue;
        }

        // 1. Delete any remaining `face_references`, queue enrolment files for permanent unlink,
        //    and emit converged delete ops.
        let refs: Vec<(String, Option<String>)> = {
            let mut stmt = tx.prepare(
                "SELECT id, enrolment_relative_path FROM face_references WHERE student_id = ?1",
            )?;
            let rows = stmt.query_map(params![student_id], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, Option<String>>(1)?))
            })?;
            rows.collect::<Result<Vec<_>, _>>()?
        };
        for (ref_id, maybe_enrol_rel) in refs {
            if let Some(rel) = maybe_enrol_rel {
                media_cleanup.queue_classroom_media_for_cleanup(vault_root, &rel);
            }
            tx.execute(
                "DELETE FROM face_references WHERE id = ?1",
                params![ref_id],
            )?;
            let ref_pk = build_single_pk_json("id", Value::String(ref_id.clone()));
            let del_hlc = hlc_clock.tick().to_string();
            upsert_row_clock(tx, "face_references", &ref_pk, &del_hlc, true)?;
            tx.execute(
                "INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
                 VALUES ('face_references', ?1, 'delete', NULL, ?2)",
                params![ref_pk, del_hlc],
            )?;
            result.converged_ops_emitted += 1;
            face_events.deleted_face_reference_ids.insert(ref_id);
            face_events.purge_student_ids.insert(student_id.clone());
        }

        // 2. Demote any remaining face-bound `photo_tags` to `was a face tag` and emit converged
        //    update ops.
        let face_tag_photo_ids: Vec<String> = {
            let mut stmt = tx.prepare(
                "SELECT photo_id FROM photo_tags
                 WHERE student_id = ?1
                   AND (source IN ('face chip', 'review queue', 'backfill')
                        OR face_box_x IS NOT NULL
                        OR face_box_y IS NOT NULL
                        OR face_box_w IS NOT NULL
                        OR face_box_h IS NOT NULL)",
            )?;
            let rows = stmt.query_map(params![student_id], |row| row.get::<_, String>(0))?;
            rows.collect::<Result<Vec<_>, _>>()?
        };
        if !face_tag_photo_ids.is_empty() {
            let now = chrono::Utc::now().to_rfc3339();
            for photo_id in face_tag_photo_ids {
                tx.execute(
                    "UPDATE photo_tags
                     SET source = 'was a face tag',
                         face_box_x = NULL,
                         face_box_y = NULL,
                         face_box_w = NULL,
                         face_box_h = NULL,
                         updated_at = ?3
                     WHERE photo_id = ?1 AND student_id = ?2",
                    params![photo_id, student_id, now],
                )?;
                let mut pk_map = Map::new();
                pk_map.insert("photo_id".to_string(), Value::String(photo_id));
                pk_map.insert("student_id".to_string(), Value::String(student_id.clone()));
                if let Some(updated_row) = load_existing_row(tx, photo_tags_schema, &pk_map)? {
                    let pk_json = build_canonical_pk_json(photo_tags_schema, &updated_row)
                        .expect("photo_tags pk_json");
                    let upd_hlc = hlc_clock.tick().to_string();
                    upsert_row_clock(tx, "photo_tags", &pk_json, &upd_hlc, false)?;
                    tx.execute(
                        "INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
                         VALUES ('photo_tags', ?1, 'update', ?2, ?3)",
                        params![
                            pk_json,
                            serde_json::to_string(&Value::Object(updated_row))?,
                            upd_hlc
                        ],
                    )?;
                    result.converged_ops_emitted += 1;
                }
            }
            face_events.purge_student_ids.insert(student_id.clone());
        }
    }

    Ok(())
}

/// Helper to build a deterministic `BTreeMap` of canonical PK JSONs for testing/diagnostics.
#[allow(dead_code)]
pub fn canonicalize_pk_json(raw: &str) -> Result<String, VaultError> {
    let obj = parse_json_object(raw)?;
    let ordered: BTreeMap<String, Value> = obj.into_iter().collect();
    Ok(serde_json::to_string(&ordered)?)
}
