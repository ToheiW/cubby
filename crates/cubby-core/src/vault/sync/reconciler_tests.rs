//! Two-`TempDir` real `Vault` integration tests for Ticket 03 (`ADR-0015`):
//! - Bidirectional offline divergence & exact state convergence with zero echo loops
//! - `--- Sync Conflict (<Device>, <Date>) ---` concurrent Markdown note merging vs sequential LWW
//! - **Prep Checklist** concurrent set-union merge & sequential uncheck
//! - Deterministic UUIDv5 **Timetable Week** materialization & legacy UUIDv4 reconciliation
//! - Offline **Schedule Template** sync preserving edited-week snapshots while updating untouched future weeks (`ADR-0009`)
//! - Deterministic UNIQUE `tags` / `print_profiles` canonicalization & FK remapping
//! - Delete-vs-edit LWW + orphan FK guard + `PRAGMA foreign_key_check`
//! - Reversible remote deletions routing **Assets** & **Inbox** through `FakeTrashAdapter` (Mac) and `SoftDeleteTrashAdapter` (iOS)
//! - Bidirectional **Inbox** intake/update/triage/trash, > 250 MB soft warning, and SHA-256 blob tamper rejection
//! - Fast `VACUUM INTO` **bootstrap** snapshot & paired-device installation with distinct `sync_meta.device_id`

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use rusqlite::params;
use tempfile::TempDir;

use crate::vault::sync::{
    compute_bytes_sha256, install_bootstrap_snapshot_with_trash, ApplySyncOpsResult,
    RemoteApplyContext, OVERSIZED_INBOX_WARNING_BYTES,
};
use crate::vault::trash::{SoftDeleteTrashAdapter, TrashAdapter, TrashError};
use crate::vault::{
    AddTimetableSlotItemInput, CreateCalendarEventInput, CreateCalendarTodoInput,
    CreateFileAssetFromBytesInput, CreateLessonInput, CreatePrintProfileInput,
    CreateTextAssetInput, CreateThemeInput, FileInboxItemsInput, ListAssetsInput,
    ListLessonsInput, SaveScheduleTemplateInput, ScheduleTemplateRowInput,
    ScheduleTemplateSlotInput, SetTimetableWeekNoteInput, SetWeekAssetPrepStepInput,
    TimetableItemKind, TimetableItemTarget, UpdateAssetInput, UpdateAssetPrintSettingsInput,
    UpdateCalendarEventInput, UpdateCalendarTodoInput, UpdateLessonInput, UpdateTimetableSlotInput,
    Vault,
};

#[derive(Default)]
struct FakeTrashAdapter {
    trashed: Mutex<Vec<PathBuf>>,
}

impl FakeTrashAdapter {
    fn recorded_paths(&self) -> Vec<PathBuf> {
        self.trashed.lock().expect("trash lock").clone()
    }
}

impl TrashAdapter for FakeTrashAdapter {
    fn trash_paths(&self, paths: &[PathBuf]) -> Result<(), TrashError> {
        let mut guard = self.trashed.lock().expect("trash lock");
        for path in paths {
            guard.push(path.clone());
            if path.is_file() {
                fs::remove_file(path).map_err(|e| TrashError::Failed {
                    path: path.clone(),
                    message: e.to_string(),
                })?;
            }
        }
        Ok(())
    }
}

struct BidirectionalSyncStats {
    mac_apply: ApplySyncOpsResult,
    ios_apply: ApplySyncOpsResult,
    mac_ops_sent: usize,
    ios_ops_sent: usize,
    blobs_copied_to_mac: usize,
    blobs_copied_to_ios: usize,
}

/// Drives a complete bidirectional peer sync round between two independent `Vault` instances
/// using only public `cubby-core` sync APIs (outbox, apply, inbox manifest, blobs, peer cursors).
fn sync_pair(mac: &mut Vault, ios: &mut Vault) -> BidirectionalSyncStats {
    let mac_meta = mac.sync_meta().expect("mac sync_meta");
    let ios_meta = ios.sync_meta().expect("ios sync_meta");

    mac.upsert_sync_peer(&ios_meta.device_id, "iPhone")
        .expect("upsert ios on mac");
    ios.upsert_sync_peer(&mac_meta.device_id, "MacBook")
        .expect("upsert mac on ios");

    // 1. Refresh local Inbox manifests on both devices before exchanging.
    mac.refresh_local_inbox_manifest()
        .expect("mac refresh inbox");
    ios.refresh_local_inbox_manifest()
        .expect("ios refresh inbox");

    let mac_peer_on_ios = ios
        .get_sync_peer(&mac_meta.device_id)
        .expect("get mac peer")
        .expect("mac peer exists");
    let ios_peer_on_mac = mac
        .get_sync_peer(&ios_meta.device_id)
        .expect("get ios peer")
        .expect("ios peer exists");

    // 2. Capture pending outbox ops on both sides BEFORE either side applies (simulating
    //    real concurrent pull/push before cursor advance).
    let mac_ops = mac
        .list_sync_outbox_since(mac_peer_on_ios.last_pulled_seq)
        .expect("mac outbox");
    let ios_ops = ios
        .list_sync_outbox_since(ios_peer_on_mac.last_pulled_seq)
        .expect("ios outbox");
    let mac_ops_sent = mac_ops.len();
    let ios_ops_sent = ios_ops.len();
    let mac_max_seq = mac_ops.last().map(|o| o.seq);
    let ios_max_seq = ios_ops.last().map(|o| o.seq);

    // 3. Apply remote ops on both sides (preserving each side's pre-round `last_pushed_seq`
    //    watermark so concurrent offline edits are accurately detected on BOTH peers!).
    let ios_apply = ios
        .apply_remote_ops(
            &RemoteApplyContext {
                peer_device_id: mac_meta.device_id.clone(),
                peer_device_name: "MacBook".to_string(),
                local_device_name: "iPhone".to_string(),
                local_pushed_seq_watermark: None,
            },
            &mac_ops,
        )
        .expect("ios apply mac ops");

    let mac_apply = mac
        .apply_remote_ops(
            &RemoteApplyContext {
                peer_device_id: ios_meta.device_id.clone(),
                peer_device_name: "iPhone".to_string(),
                local_device_name: "MacBook".to_string(),
                local_pushed_seq_watermark: None,
            },
            &ios_ops,
        )
        .expect("mac apply ios ops");

    // 4. Advance peer cursors for ops exchanged so far.
    if let Some(seq) = mac_max_seq {
        ios.update_sync_peer_cursors(&mac_meta.device_id, Some(seq), None)
            .expect("ios update pulled");
        mac.update_sync_peer_cursors(&ios_meta.device_id, None, Some(seq))
            .expect("mac update pushed");
    }
    if let Some(seq) = ios_max_seq {
        mac.update_sync_peer_cursors(&ios_meta.device_id, Some(seq), None)
            .expect("mac update pulled");
        ios.update_sync_peer_cursors(&mac_meta.device_id, None, Some(seq))
            .expect("ios update pushed");
    }

    // 5. If either side emitted converged merge/remap ops during apply, propagate them right away
    //    so a single logical sync session settles converged state on both devices.
    for _ in 0..2 {
        let mac_p = ios
            .get_sync_peer(&mac_meta.device_id)
            .expect("get mac peer")
            .expect("mac peer");
        let ios_p = mac
            .get_sync_peer(&ios_meta.device_id)
            .expect("get ios peer")
            .expect("ios peer");
        let extra_mac = mac
            .list_sync_outbox_since(mac_p.last_pulled_seq)
            .expect("extra mac");
        let extra_ios = ios
            .list_sync_outbox_since(ios_p.last_pulled_seq)
            .expect("extra ios");
        if extra_mac.is_empty() && extra_ios.is_empty() {
            break;
        }
        if !extra_mac.is_empty() {
            let max_s = extra_mac.last().map(|o| o.seq);
            ios.apply_remote_ops(
                &RemoteApplyContext {
                    peer_device_id: mac_meta.device_id.clone(),
                    peer_device_name: "MacBook".to_string(),
                    local_device_name: "iPhone".to_string(),
                    local_pushed_seq_watermark: None,
                },
                &extra_mac,
            )
            .expect("ios apply converged");
            if let Some(s) = max_s {
                ios.update_sync_peer_cursors(&mac_meta.device_id, Some(s), None)
                    .expect("ios cursor");
                mac.update_sync_peer_cursors(&ios_meta.device_id, None, Some(s))
                    .expect("mac cursor");
            }
        }
        if !extra_ios.is_empty() {
            let max_s = extra_ios.last().map(|o| o.seq);
            mac.apply_remote_ops(
                &RemoteApplyContext {
                    peer_device_id: ios_meta.device_id.clone(),
                    peer_device_name: "iPhone".to_string(),
                    local_device_name: "MacBook".to_string(),
                    local_pushed_seq_watermark: None,
                },
                &extra_ios,
            )
            .expect("mac apply converged");
            if let Some(s) = max_s {
                mac.update_sync_peer_cursors(&ios_meta.device_id, Some(s), None)
                    .expect("mac cursor");
                ios.update_sync_peer_cursors(&mac_meta.device_id, None, Some(s))
                    .expect("ios cursor");
            }
        }
    }

    // 6. Exchange Inbox manifests bidirectionally.
    let mac_inbox = mac
        .list_inbox_manifest_entries()
        .expect("mac inbox manifest");
    let ios_inbox = ios
        .list_inbox_manifest_entries()
        .expect("ios inbox manifest");
    ios.reconcile_remote_inbox_manifest(&mac_inbox)
        .expect("ios reconcile inbox");
    mac.reconcile_remote_inbox_manifest(&ios_inbox)
        .expect("mac reconcile inbox");

    // 7. Transfer any missing Asset and Inbox blobs with SHA-256 verification.
    let mut blobs_copied_to_ios = 0usize;
    for missing in ios.missing_blob_entries().expect("ios missing blobs") {
        if let Some(src_path) = mac
            .find_blob_path_by_sha256(&missing.sha256)
            .expect("mac find blob")
        {
            let bytes = fs::read(&src_path).expect("read mac blob");
            ios.install_verified_blob(&missing.relative_path, &missing.sha256, &bytes)
                .expect("install blob on ios");
            blobs_copied_to_ios += 1;
        }
    }
    let mut blobs_copied_to_mac = 0usize;
    for missing in mac.missing_blob_entries().expect("mac missing blobs") {
        if let Some(src_path) = ios
            .find_blob_path_by_sha256(&missing.sha256)
            .expect("ios find blob")
        {
            let bytes = fs::read(&src_path).expect("read ios blob");
            mac.install_verified_blob(&missing.relative_path, &missing.sha256, &bytes)
                .expect("install blob on mac");
            blobs_copied_to_mac += 1;
        }
    }

    assert_foreign_keys_clean(mac);
    assert_foreign_keys_clean(ios);

    BidirectionalSyncStats {
        mac_apply,
        ios_apply,
        mac_ops_sent,
        ios_ops_sent,
        blobs_copied_to_mac,
        blobs_copied_to_ios,
    }
}

fn bootstrap_ios_from_mac(
    mac: &mut Vault,
    ios_root: &Path,
    snap_dir: &Path,
) -> (Vault, crate::vault::sync::BootstrapSnapshotMetadata) {
    let snap_path = snap_dir.join("bootstrap.db");
    let meta = mac
        .create_bootstrap_snapshot(&snap_path)
        .expect("create bootstrap snapshot");

    let ios_trash: Arc<dyn TrashAdapter> = Arc::new(SoftDeleteTrashAdapter::for_vault(ios_root));
    let ios = install_bootstrap_snapshot_with_trash(
        ios_root,
        &snap_path,
        &meta.source_device_id,
        "MacBook",
        meta.outbox_seq,
        ios_trash,
    )
    .expect("install bootstrap snapshot");

    for blob in &meta.blobs {
        let src = mac
            .find_blob_path_by_sha256(&blob.sha256)
            .expect("find bootstrap blob")
            .expect("bootstrap blob exists on mac");
        let bytes = fs::read(&src).expect("read bootstrap blob");
        ios.install_verified_blob(&blob.relative_path, &blob.sha256, &bytes)
            .expect("install bootstrap blob");
    }

    // Register iPhone peer on MacBook at the bootstrap outbox watermark so MacBook won't
    // redundantly re-push pre-bootstrap history to iPhone.
    let ios_device_id = ios.sync_meta().expect("ios meta").device_id;
    mac.upsert_sync_peer(&ios_device_id, "iPhone")
        .expect("register ios peer on mac");
    mac.update_sync_peer_cursors(&ios_device_id, Some(0), Some(meta.outbox_seq))
        .expect("set mac pushed watermark");

    (ios, meta)
}

fn seed_schedule_template(vault: &mut Vault) {
    vault
        .save_schedule_template(SaveScheduleTemplateInput {
            active_weekdays: vec![1, 2, 3, 4, 5],
            rows: vec![
                ScheduleTemplateRowInput {
                    id: None,
                    start_time: "09:00".to_string(),
                    end_time: Some("10:00".to_string()),
                    default_label: Some("Morning Circle".to_string()),
                    slots: (1..=5)
                        .map(|weekday| ScheduleTemplateSlotInput {
                            weekday,
                            label_override: None,
                            no_plan_needed: false,
                        })
                        .collect(),
                },
                ScheduleTemplateRowInput {
                    id: None,
                    start_time: "10:30".to_string(),
                    end_time: Some("11:30".to_string()),
                    default_label: Some("Literacy".to_string()),
                    slots: (1..=5)
                        .map(|weekday| ScheduleTemplateSlotInput {
                            weekday,
                            label_override: None,
                            no_plan_needed: false,
                        })
                        .collect(),
                },
            ],
        })
        .expect("seed schedule template");
}

fn placed_item_id(target: &TimetableItemTarget) -> &str {
    match target {
        TimetableItemTarget::Lesson { lesson, .. } => &lesson.id,
        TimetableItemTarget::Asset { asset } => &asset.id,
        TimetableItemTarget::AssetGroup { group } => &group.id,
    }
}

fn assert_foreign_keys_clean(vault: &Vault) {
    let mut stmt = vault
        .conn
        .prepare("PRAGMA foreign_key_check")
        .expect("prepare fk check");
    let mut rows = stmt.query([]).expect("query fk check");
    assert!(
        rows.next().expect("fk row").is_none(),
        "PRAGMA foreign_key_check must return zero violations"
    );
}

#[test]
fn bootstrap_seeds_distinct_device_id_and_bidirectional_sync_converges_cleanly_with_zero_echo() {
    let dir = TempDir::new().expect("temp dir");
    let mac_root = dir.path().join("MacVault");
    let ios_root = dir.path().join("IosVault");
    let mac_trash = Arc::new(FakeTrashAdapter::default());

    let mut mac = Vault::create(&mac_root)
        .expect("create mac vault")
        .with_trash_adapter(mac_trash);
    let theme = mac
        .create_theme(CreateThemeInput {
            name: "Autumn".to_string(),
            icon: "leaf".to_string(),
            color: "amber".to_string(),
        })
        .expect("theme");
    let lesson = mac
        .create_lesson(CreateLessonInput {
            title: "Leaf Counting".to_string(),
            theme_ids: vec![theme.id.clone()],
        })
        .expect("lesson");
    let pdf_asset = mac
        .create_file_asset_from_bytes(CreateFileAssetFromBytesInput {
            filename: "leaves.pdf".to_string(),
            bytes: b"%PDF-1.4 autumn leaves".to_vec(),
            title: Some("Autumn Leaves PDF".to_string()),
            theme_ids: vec![theme.id.clone()],
            lesson_id: Some(lesson.summary.id.clone()),
            ..Default::default()
        })
        .expect("pdf asset");
    fs::write(mac.inbox_dir().join("drop.txt"), b"hello inbox").expect("inbox drop");

    let (mut ios, boot_meta) = bootstrap_ios_from_mac(&mut mac, &ios_root, dir.path());

    let mac_meta = mac.sync_meta().expect("mac meta");
    let ios_meta = ios.sync_meta().expect("ios meta");
    assert_eq!(mac_meta.vault_id, ios_meta.vault_id);
    assert_ne!(
        mac_meta.device_id, ios_meta.device_id,
        "bootstrapped device MUST have a distinct local device_id"
    );
    assert!(
        ios.list_sync_outbox_since(0).expect("ios outbox").is_empty(),
        "bootstrapped vault must not echo inherited source outbox"
    );
    assert_eq!(
        ios.get_sync_peer(&mac_meta.device_id)
            .expect("peer")
            .expect("peer exists")
            .last_pulled_seq,
        boot_meta.outbox_seq
    );
    assert!(ios.missing_blob_entries().expect("missing").is_empty());
    assert!(ios_root.join(pdf_asset.relative_path.as_deref().unwrap()).is_file());
    assert!(ios.inbox_dir().join("drop.txt").is_file());

    // Diverge offline on both devices.
    let mac_event = mac
        .create_calendar_event(CreateCalendarEventInput {
            title: "Parent Night".to_string(),
            start_date: "2026-10-15".to_string(),
            end_date: Some("2026-10-15".to_string()),
            start_time: Some("18:00".to_string()),
            end_time: Some("19:30".to_string()),
            color: Some("emerald".to_string()),
            notes: Some("Bring folders".to_string()),
        })
        .expect("mac event");
    let ios_todo = ios
        .create_calendar_todo(CreateCalendarTodoInput {
            title: "Order glue sticks".to_string(),
            due_date: Some("2026-10-14".to_string()),
            event_id: None,
            notes: Some("24 pack".to_string()),
        })
        .expect("ios todo");

    assert!(mac.pending_unsynced_edit_count(Some(&ios_meta.device_id)).expect("pending") > 0);
    assert!(ios.pending_unsynced_edit_count(Some(&mac_meta.device_id)).expect("pending") > 0);

    // Sync round 1: both devices converge.
    let round1 = sync_pair(&mut mac, &mut ios);
    assert!(round1.mac_ops_sent > 0);
    assert!(round1.ios_ops_sent > 0);

    let ios_events = ios
        .list_calendar_events()
        .expect("ios events");
    assert!(ios_events.iter().any(|e| e.id == mac_event.id && e.title == "Parent Night"));
    let mac_todos = mac
        .list_calendar_todos()
        .expect("mac todos");
    assert!(mac_todos.iter().any(|t| t.id == ios_todo.id && t.title == "Order glue sticks"));

    // Sync round 2: zero ops in either direction (zero echo loops!).
    let round2 = sync_pair(&mut mac, &mut ios);
    assert_eq!(round2.mac_ops_sent, 0);
    assert_eq!(round2.ios_ops_sent, 0);
    assert_eq!(
        mac.pending_unsynced_edit_count(Some(&ios_meta.device_id))
            .expect("mac pending"),
        0
    );
    assert_eq!(
        ios.pending_unsynced_edit_count(Some(&mac_meta.device_id))
            .expect("ios pending"),
        0
    );
}

#[test]
fn markdown_note_conflicts_preserve_both_edits_while_sequential_edits_use_clean_lww() {
    let dir = TempDir::new().expect("temp dir");
    let mut mac = Vault::create(&dir.path().join("Mac")).expect("mac");

    let theme = mac
        .create_theme(CreateThemeInput {
            name: "Space".to_string(),
            icon: "rocket".to_string(),
            color: "indigo".to_string(),
        })
        .expect("theme");
    let lesson = mac
        .create_lesson(CreateLessonInput {
            title: "Planets".to_string(),
            theme_ids: vec![theme.id.clone()],
        })
        .expect("lesson");
    let asset = mac
        .create_text_asset(CreateTextAssetInput {
            title: "Planet Song".to_string(),
            notes_markdown: "Initial verse".to_string(),
            theme_ids: Some(vec![theme.id.clone()]),
            ..Default::default()
        })
        .expect("asset");
    let event = mac
        .create_calendar_event(CreateCalendarEventInput {
            title: "Science Fair".to_string(),
            start_date: "2026-06-02".to_string(),
            end_date: Some("2026-06-02".to_string()),
            start_time: None,
            end_time: None,
            color: None,
            notes: Some("Base plan".to_string()),
        })
        .expect("event");
    let todo = mac
        .create_calendar_todo(CreateCalendarTodoInput {
            title: "Prep posters".to_string(),
            due_date: Some("2026-06-01".to_string()),
            event_id: Some(event.id.clone()),
            notes: Some("Base todo".to_string()),
        })
        .expect("todo");
    mac.set_timetable_week_note(SetTimetableWeekNoteInput {
        week_start_date: "2026-06-01".to_string(),
        note: Some("Base week note".to_string()),
    })
    .expect("week note");

    let (mut ios, _) = bootstrap_ios_from_mac(&mut mac, &dir.path().join("Ios"), dir.path());

    // Offline concurrent edits to all 4 note fields on MacBook & iPhone.
    mac.update_lesson(UpdateLessonInput {
        id: lesson.summary.id.clone(),
        aims_markdown: Some("Mac aims: memorize planets".to_string()),
        ..Default::default()
    })
    .expect("mac lesson edit");
    ios.update_lesson(UpdateLessonInput {
        id: lesson.summary.id.clone(),
        aims_markdown: Some("iPhone aims: build solar mobile".to_string()),
        ..Default::default()
    })
    .expect("ios lesson edit");

    mac.update_asset(UpdateAssetInput {
        id: asset.id.clone(),
        notes_markdown: Some("Mac chorus rewrite".to_string()),
        ..Default::default()
    })
    .expect("mac asset edit");
    ios.update_asset(UpdateAssetInput {
        id: asset.id.clone(),
        notes_markdown: Some("iPhone bridge ideas".to_string()),
        ..Default::default()
    })
    .expect("ios asset edit");

    mac.set_timetable_week_note(SetTimetableWeekNoteInput {
        week_start_date: "2026-06-01".to_string(),
        note: Some("Mac week reminder".to_string()),
    })
    .expect("mac week note");
    ios.set_timetable_week_note(SetTimetableWeekNoteInput {
        week_start_date: "2026-06-01".to_string(),
        note: Some("iPhone week reflection".to_string()),
    })
    .expect("ios week note");

    mac.update_calendar_event(UpdateCalendarEventInput {
        id: event.id.clone(),
        notes: Some("Mac table layout".to_string()),
        ..Default::default()
    })
    .expect("mac event edit");
    ios.update_calendar_event(UpdateCalendarEventInput {
        id: event.id.clone(),
        notes: Some("iPhone projector checklist".to_string()),
        ..Default::default()
    })
    .expect("ios event edit");

    mac.update_calendar_todo(UpdateCalendarTodoInput {
        id: todo.id.clone(),
        notes: Some("Mac poster board sizes".to_string()),
        ..Default::default()
    })
    .expect("mac todo edit");
    ios.update_calendar_todo(UpdateCalendarTodoInput {
        id: todo.id.clone(),
        notes: Some("iPhone marker colors".to_string()),
        ..Default::default()
    })
    .expect("ios todo edit");

    sync_pair(&mut mac, &mut ios);

    let mac_lesson = mac.get_lesson(&lesson.summary.id).expect("mac lesson");
    let ios_lesson = ios.get_lesson(&lesson.summary.id).expect("ios lesson");
    assert_eq!(mac_lesson.summary.aims_markdown, ios_lesson.summary.aims_markdown);
    assert!(mac_lesson.summary.aims_markdown.contains("Mac aims: memorize planets"));
    assert!(mac_lesson.summary.aims_markdown.contains("iPhone aims: build solar mobile"));
    assert!(mac_lesson.summary.aims_markdown.contains("--- Sync Conflict ("));

    let mac_asset = mac.get_asset(&asset.id).expect("mac asset");
    let ios_asset = ios.get_asset(&asset.id).expect("ios asset");
    assert_eq!(mac_asset.notes_markdown, ios_asset.notes_markdown);
    assert!(mac_asset.notes_markdown.contains("Mac chorus rewrite"));
    assert!(mac_asset.notes_markdown.contains("iPhone bridge ideas"));
    assert!(mac_asset.notes_markdown.contains("--- Sync Conflict ("));

    let mac_week = mac.get_timetable_week("2026-06-01").expect("mac week");
    let ios_week = ios.get_timetable_week("2026-06-01").expect("ios week");
    assert_eq!(mac_week.note, ios_week.note);
    assert!(mac_week.note.as_deref().unwrap().contains("Mac week reminder"));
    assert!(mac_week.note.as_deref().unwrap().contains("iPhone week reflection"));

    let mac_ev = mac
        .list_calendar_events()
        .expect("mac evs")
        .into_iter()
        .find(|e| e.id == event.id)
        .unwrap();
    let ios_ev = ios
        .list_calendar_events()
        .expect("ios evs")
        .into_iter()
        .find(|e| e.id == event.id)
        .unwrap();
    assert_eq!(mac_ev.notes, ios_ev.notes);
    assert!(mac_ev.notes.as_deref().unwrap().contains("--- Sync Conflict ("));

    let mac_td = mac
        .list_calendar_todos()
        .expect("mac tds")
        .into_iter()
        .find(|t| t.id == todo.id)
        .unwrap();
    let ios_td = ios
        .list_calendar_todos()
        .expect("ios tds")
        .into_iter()
        .find(|t| t.id == todo.id)
        .unwrap();
    assert_eq!(mac_td.notes, ios_td.notes);
    assert!(mac_td.notes.as_deref().unwrap().contains("--- Sync Conflict ("));

    // Sequential edit after sync must overwrite cleanly via LWW with NO conflict block.
    mac.update_lesson(UpdateLessonInput {
        id: lesson.summary.id.clone(),
        aims_markdown: Some("Final cleaned aims".to_string()),
        ..Default::default()
    })
    .expect("sequential edit");
    sync_pair(&mut mac, &mut ios);
    assert_eq!(
        ios.get_lesson(&lesson.summary.id)
            .expect("ios after seq")
            .summary
            .aims_markdown,
        "Final cleaned aims"
    );
}

#[test]
fn prep_checklist_concurrent_completions_merge_by_set_union_and_sequential_uncheck_works() {
    let dir = TempDir::new().expect("temp dir");
    let mut mac = Vault::create(&dir.path().join("Mac")).expect("mac");
    seed_schedule_template(&mut mac);

    let theme = mac
        .create_theme(CreateThemeInput {
            name: "Phonics".to_string(),
            icon: "book".to_string(),
            color: "sky".to_string(),
        })
        .expect("theme");
    let asset = mac
        .create_file_asset_from_bytes(CreateFileAssetFromBytesInput {
            filename: "cards.pdf".to_string(),
            bytes: b"%PDF-1.4 flashcards".to_vec(),
            title: Some("Phonics Cards".to_string()),
            theme_ids: vec![theme.id],
            ..Default::default()
        })
        .expect("asset");

    // Schedule the asset on Monday of 2026-04-06 so it appears in the Prep Checklist.
    let week = mac.get_timetable_week("2026-04-06").expect("week");
    let row_id = week.rows[0].id.clone();
    mac.add_timetable_slot_item(AddTimetableSlotItemInput {
        week_start_date: "2026-04-06".to_string(),
        week_row_id: row_id,
        weekday: 1,
        item_kind: TimetableItemKind::Asset,
        item_id: asset.id.clone(),
        target_index: None,
    })
    .expect("schedule asset");

    let (mut ios, _) = bootstrap_ios_from_mac(&mut mac, &dir.path().join("Ios"), dir.path());

    // Offline concurrent checkoffs: Mac checks "print", iPhone checks "laminate".
    mac.set_week_asset_prep_step(SetWeekAssetPrepStepInput {
        week_start_date: "2026-04-06".to_string(),
        asset_id: asset.id.clone(),
        step: "print".to_string(),
        completed: true,
    })
    .expect("mac print");
    ios.set_week_asset_prep_step(SetWeekAssetPrepStepInput {
        week_start_date: "2026-04-06".to_string(),
        asset_id: asset.id.clone(),
        step: "laminate".to_string(),
        completed: true,
    })
    .expect("ios laminate");

    sync_pair(&mut mac, &mut ios);

    let mac_steps: String = mac
        .conn
        .query_row(
            "SELECT completed_steps_json FROM timetable_week_asset_prep
             WHERE week_start_date = '2026-04-06' AND asset_id = ?1",
            params![asset.id],
            |row| row.get(0),
        )
        .expect("mac prep");
    let ios_steps: String = ios
        .conn
        .query_row(
            "SELECT completed_steps_json FROM timetable_week_asset_prep
             WHERE week_start_date = '2026-04-06' AND asset_id = ?1",
            params![asset.id],
            |row| row.get(0),
        )
        .expect("ios prep");
    assert_eq!(mac_steps, r#"["laminate","print"]"#);
    assert_eq!(ios_steps, r#"["laminate","print"]"#);

    // Sequential uncheck on MacBook must propagate cleanly via LWW (not re-union!).
    mac.set_week_asset_prep_step(SetWeekAssetPrepStepInput {
        week_start_date: "2026-04-06".to_string(),
        asset_id: asset.id.clone(),
        step: "print".to_string(),
        completed: false,
    })
    .expect("mac uncheck print");
    sync_pair(&mut mac, &mut ios);

    let ios_steps_after: String = ios
        .conn
        .query_row(
            "SELECT completed_steps_json FROM timetable_week_asset_prep
             WHERE week_start_date = '2026-04-06' AND asset_id = ?1",
            params![asset.id],
            |row| row.get(0),
        )
        .expect("ios prep after uncheck");
    assert_eq!(ios_steps_after, r#"["laminate"]"#);
}

#[test]
fn deterministic_uuidv5_timetable_week_and_legacy_v4_reconciliation_merge_without_duplicates() {
    let dir = TempDir::new().expect("temp dir");
    let mut mac = Vault::create(&dir.path().join("Mac")).expect("mac");
    seed_schedule_template(&mut mac);

    let theme = mac
        .create_theme(CreateThemeInput {
            name: "Circle Time".to_string(),
            icon: "sun".to_string(),
            color: "yellow".to_string(),
        })
        .expect("theme");
    let lesson_a = mac
        .create_lesson(CreateLessonInput {
            title: "Monday Welcome".to_string(),
            theme_ids: vec![theme.id.clone()],
        })
        .expect("lesson a");
    let lesson_b = mac
        .create_lesson(CreateLessonInput {
            title: "Tuesday Music".to_string(),
            theme_ids: vec![theme.id.clone()],
        })
        .expect("lesson b");

    let template = mac.get_schedule_template().expect("template");
    let template_row_count = template.rows.len();
    let first_template_row_id = template.rows[0].id.clone();

    let (mut ios, _) = bootstrap_ios_from_mac(&mut mac, &dir.path().join("Ios"), dir.path());

    // Part A: Untouched week 2026-04-06 — concurrent offline scheduling on Monday (Mac) & Tuesday (iPhone).
    mac.add_timetable_slot_item(AddTimetableSlotItemInput {
        week_start_date: "2026-04-06".to_string(),
        week_row_id: first_template_row_id.clone(),
        weekday: 1,
        item_kind: TimetableItemKind::Lesson,
        item_id: lesson_a.summary.id.clone(),
        target_index: None,
    })
    .expect("mac schedule mon");
    ios.add_timetable_slot_item(AddTimetableSlotItemInput {
        week_start_date: "2026-04-06".to_string(),
        week_row_id: first_template_row_id.clone(),
        weekday: 2,
        item_kind: TimetableItemKind::Lesson,
        item_id: lesson_b.summary.id.clone(),
        target_index: None,
    })
    .expect("ios schedule tue");

    sync_pair(&mut mac, &mut ios);

    let mac_week = mac.get_timetable_week("2026-04-06").expect("mac week");
    let ios_week = ios.get_timetable_week("2026-04-06").expect("ios week");
    assert_eq!(mac_week.rows.len(), template_row_count);
    assert_eq!(ios_week.rows.len(), template_row_count);
    assert_eq!(mac_week.rows[0].id, ios_week.rows[0].id);

    for week in [&mac_week, &ios_week] {
        let mon_slot = week.rows[0].slots.iter().find(|s| s.weekday == 1).unwrap();
        let tue_slot = week.rows[0].slots.iter().find(|s| s.weekday == 2).unwrap();
        assert_eq!(mon_slot.items.len(), 1);
        assert_eq!(placed_item_id(&mon_slot.items[0].target), lesson_a.summary.id);
        assert_eq!(tue_slot.items.len(), 1);
        assert_eq!(placed_item_id(&tue_slot.items[0].target), lesson_b.summary.id);
    }

    // Part B: Legacy UUIDv4 `timetable_week_rows` collision on week 2026-04-13 where Mac and iPhone
    // have distinct non-UUIDv5 row IDs sharing `(week_start_date, source_template_row_id)`.
    let week_iso = "2026-04-13";
    let mac_legacy_id = "11111111-1111-4111-8111-111111111111";
    let ios_legacy_id = "99999999-9999-4999-8999-999999999999";

    for (vault, legacy_id) in [(&mut mac, mac_legacy_id), (&mut ios, ios_legacy_id)] {
        vault
            .conn
            .execute(
                "INSERT INTO timetable_weeks (week_start_date, note, template_fingerprint, created_at, updated_at)
                 VALUES (?1, NULL, 'legacy-fp', '2026-04-01T00:00:00Z', '2026-04-01T00:00:00Z')",
                params![week_iso],
            )
            .expect("insert week");
        for weekday in 1..=5 {
            vault
                .conn
                .execute(
                    "INSERT INTO timetable_week_days (week_start_date, weekday, is_extra_day, is_day_off, day_off_reason)
                     VALUES (?1, ?2, 0, 0, NULL)",
                    params![week_iso, weekday],
                )
                .expect("insert day");
        }
        vault
            .conn
            .execute(
                "INSERT INTO timetable_week_rows (
                    id, week_start_date, source_template_row_id, start_time, end_time,
                    default_label, sort_order, is_hidden, created_at, updated_at
                 ) VALUES (
                    ?1, ?2, ?3, '09:00', '10:00', 'Morning Circle', 0, 0,
                    '2026-04-01T00:00:00Z', '2026-04-01T00:00:00Z'
                 )",
                params![legacy_id, week_iso, first_template_row_id],
            )
            .expect("insert legacy week row");
        for weekday in 1..=5 {
            vault
                .conn
                .execute(
                    "INSERT INTO timetable_week_slots (
                        week_row_id, weekday, base_label, label_override, time_override,
                        base_no_plan_needed, no_plan_needed_override, freeform_note
                     ) VALUES (?1, ?2, NULL, NULL, NULL, 0, NULL, NULL)",
                    params![legacy_id, weekday],
                )
                .expect("insert legacy slot");
        }
    }

    // Diverge on the legacy rows: both edit Monday's note, Mac schedules Mon, iPhone schedules Tue.
    mac.update_timetable_slot(UpdateTimetableSlotInput {
        week_start_date: week_iso.to_string(),
        week_row_id: mac_legacy_id.to_string(),
        weekday: 1,
        label_override: None,
        time_override: None,
        no_plan_needed_override: None,
        clear_no_plan_needed_override: false,
        freeform_note: Some("Mac legacy Mon note".to_string()),
    })
    .expect("mac legacy note");
    mac.add_timetable_slot_item(AddTimetableSlotItemInput {
        week_start_date: week_iso.to_string(),
        week_row_id: mac_legacy_id.to_string(),
        weekday: 1,
        item_kind: TimetableItemKind::Lesson,
        item_id: lesson_a.summary.id.clone(),
        target_index: None,
    })
    .expect("mac legacy item");

    ios.update_timetable_slot(UpdateTimetableSlotInput {
        week_start_date: week_iso.to_string(),
        week_row_id: ios_legacy_id.to_string(),
        weekday: 1,
        label_override: None,
        time_override: None,
        no_plan_needed_override: None,
        clear_no_plan_needed_override: false,
        freeform_note: Some("iPhone legacy Mon note".to_string()),
    })
    .expect("ios legacy note");
    ios.add_timetable_slot_item(AddTimetableSlotItemInput {
        week_start_date: week_iso.to_string(),
        week_row_id: ios_legacy_id.to_string(),
        weekday: 2,
        item_kind: TimetableItemKind::Lesson,
        item_id: lesson_b.summary.id.clone(),
        target_index: None,
    })
    .expect("ios legacy item");

    sync_pair(&mut mac, &mut ios);

    let mac_legacy_week = mac.get_timetable_week(week_iso).expect("mac legacy");
    let ios_legacy_week = ios.get_timetable_week(week_iso).expect("ios legacy");
    assert_eq!(
        mac_legacy_week.rows.len(),
        1,
        "legacy v4 rows must reconcile into a single canonical row"
    );
    assert_eq!(ios_legacy_week.rows.len(), 1);
    assert_eq!(mac_legacy_week.rows[0].id, mac_legacy_id);
    assert_eq!(ios_legacy_week.rows[0].id, mac_legacy_id);

    for week in [&mac_legacy_week, &ios_legacy_week] {
        let mon = week.rows[0].slots.iter().find(|s| s.weekday == 1).unwrap();
        let tue = week.rows[0].slots.iter().find(|s| s.weekday == 2).unwrap();
        assert_eq!(mon.items.len(), 1);
        assert_eq!(placed_item_id(&mon.items[0].target), lesson_a.summary.id);
        assert_eq!(tue.items.len(), 1);
        assert_eq!(placed_item_id(&tue.items[0].target), lesson_b.summary.id);
        let note = mon.freeform_note.as_deref().unwrap_or("");
        assert!(note.contains("Mac legacy Mon note"));
        assert!(note.contains("iPhone legacy Mon note"));
        assert!(note.contains("--- Sync Conflict ("));
    }
}

#[test]
fn offline_schedule_template_sync_updates_untouched_future_weeks_while_preserving_edited_week_snapshots() {
    let dir = TempDir::new().expect("temp dir");
    let mut mac = Vault::create(&dir.path().join("Mac")).expect("mac");
    seed_schedule_template(&mut mac);

    let theme = mac
        .create_theme(CreateThemeInput {
            name: "Music".to_string(),
            icon: "music".to_string(),
            color: "violet".to_string(),
        })
        .expect("theme");
    let lesson = mac
        .create_lesson(CreateLessonInput {
            title: "Rhythm Clap".to_string(),
            theme_ids: vec![theme.id],
        })
        .expect("lesson");

    let (mut ios, _) = bootstrap_ios_from_mac(&mut mac, &dir.path().join("Ios"), dir.path());

    // On iPhone, edit/materialize week 2026-05-04 (so it freezes its snapshot under old template).
    let old_template = ios.get_schedule_template().expect("old template");
    let old_row_count = old_template.rows.len();
    ios.add_timetable_slot_item(AddTimetableSlotItemInput {
        week_start_date: "2026-05-04".to_string(),
        week_row_id: old_template.rows[0].id.clone(),
        weekday: 1,
        item_kind: TimetableItemKind::Lesson,
        item_id: lesson.summary.id.clone(),
        target_index: None,
    })
    .expect("ios materialize edited week");

    // Offline on MacBook, update the Schedule Template with a renamed row + brand-new extra row.
    let mut new_rows: Vec<ScheduleTemplateRowInput> = old_template
        .rows
        .iter()
        .map(|r| ScheduleTemplateRowInput {
            id: Some(r.id.clone()),
            start_time: r.start_time.clone(),
            end_time: r.end_time.clone(),
            default_label: Some("Updated Morning Block".to_string()),
            slots: r
                .slots
                .iter()
                .map(|s| ScheduleTemplateSlotInput {
                    weekday: s.weekday,
                    label_override: s.label_override.clone(),
                    no_plan_needed: s.no_plan_needed,
                })
                .collect(),
        })
        .collect();
    new_rows.push(ScheduleTemplateRowInput {
        id: None,
        start_time: "15:30".to_string(),
        end_time: Some("16:15".to_string()),
        default_label: Some("After-School Club".to_string()),
        slots: (1..=5)
            .map(|weekday| ScheduleTemplateSlotInput {
                weekday,
                label_override: None,
                no_plan_needed: false,
            })
            .collect(),
    });

    mac.save_schedule_template(SaveScheduleTemplateInput {
        active_weekdays: old_template.active_weekdays.clone(),
        rows: new_rows,
    })
    .expect("mac update schedule template");

    sync_pair(&mut mac, &mut ios);

    // Already-edited week (2026-05-04) preserves its historical snapshot (old row count & labels).
    let ios_edited_week = ios.get_timetable_week("2026-05-04").expect("edited");
    let mac_edited_week = mac.get_timetable_week("2026-05-04").expect("mac edited");
    assert!(ios_edited_week.is_materialized);
    assert_eq!(ios_edited_week.rows.len(), old_row_count);
    assert_eq!(mac_edited_week.rows.len(), old_row_count);
    assert_ne!(
        ios_edited_week.rows[0].default_label.as_deref(),
        Some("Updated Morning Block")
    );

    // Untouched future week (2026-05-11) dynamically inherits the synced Schedule Template!
    let ios_future_week = ios.get_timetable_week("2026-05-11").expect("future");
    let mac_future_week = mac.get_timetable_week("2026-05-11").expect("mac future");
    assert!(!ios_future_week.is_materialized);
    assert_eq!(ios_future_week.rows.len(), old_row_count + 1);
    assert_eq!(mac_future_week.rows.len(), old_row_count + 1);
    assert_eq!(
        ios_future_week.rows[0].default_label.as_deref(),
        Some("Updated Morning Block")
    );
    assert_eq!(
        ios_future_week.rows.last().unwrap().default_label.as_deref(),
        Some("After-School Club")
    );
}

#[test]
fn concurrent_duplicate_tags_and_print_profiles_canonicalize_and_remap_foreign_keys() {
    let dir = TempDir::new().expect("temp dir");
    let mut mac = Vault::create(&dir.path().join("Mac")).expect("mac");

    let theme = mac
        .create_theme(CreateThemeInput {
            name: "Literacy".to_string(),
            icon: "book".to_string(),
            color: "blue".to_string(),
        })
        .expect("theme");
    let lesson_1 = mac
        .create_lesson(CreateLessonInput {
            title: "Vowel Blending".to_string(),
            theme_ids: vec![theme.id.clone()],
        })
        .expect("lesson 1");
    let lesson_2 = mac
        .create_lesson(CreateLessonInput {
            title: "Sight Words".to_string(),
            theme_ids: vec![theme.id.clone()],
        })
        .expect("lesson 2");
    let asset_1 = mac
        .create_file_asset_from_bytes(CreateFileAssetFromBytesInput {
            filename: "vowels.pdf".to_string(),
            bytes: b"%PDF-1.4 vowels".to_vec(),
            theme_ids: vec![theme.id.clone()],
            ..Default::default()
        })
        .expect("asset 1");
    let asset_2 = mac
        .create_file_asset_from_bytes(CreateFileAssetFromBytesInput {
            filename: "sight.pdf".to_string(),
            bytes: b"%PDF-1.4 sight".to_vec(),
            theme_ids: vec![theme.id],
            ..Default::default()
        })
        .expect("asset 2");

    let (mut ios, _) = bootstrap_ios_from_mac(&mut mac, &dir.path().join("Ios"), dir.path());

    // Offline on Mac: create tag "Phonics" + print profile "Laminate A4".
    mac.attach_tag_to_lesson(&lesson_1.summary.id, "Phonics")
        .expect("mac tag lesson 1");
    mac.attach_tag_to_asset(&asset_1.id, "Phonics")
        .expect("mac tag asset 1");
    let mac_profile = mac
        .create_print_profile(CreatePrintProfileInput {
            name: "Laminate A4".to_string(),
            copies: 1,
            ..Default::default()
        })
        .expect("mac profile");
    mac.update_asset_print_settings(UpdateAssetPrintSettingsInput {
        asset_id: asset_1.id.clone(),
        print_profile_id: Some(mac_profile.id.clone()),
        print_overrides: None,
    })
    .expect("mac assign profile");

    // Offline on iPhone: create colliding case-insensitive tag "phonics" + profile "laminate a4".
    ios.attach_tag_to_lesson(&lesson_2.summary.id, "phonics")
        .expect("ios tag lesson 2");
    let ios_profile = ios
        .create_print_profile(CreatePrintProfileInput {
            name: "laminate a4".to_string(),
            copies: 3,
            ..Default::default()
        })
        .expect("ios profile");
    ios.update_asset_print_settings(UpdateAssetPrintSettingsInput {
        asset_id: asset_2.id.clone(),
        print_profile_id: Some(ios_profile.id.clone()),
        print_overrides: None,
    })
    .expect("ios assign profile");

    let expected_tag_id = {
        let mac_tag = mac.list_tags().expect("mac tags")[0].id.clone();
        let ios_tag = ios.list_tags().expect("ios tags")[0].id.clone();
        mac_tag.min(ios_tag)
    };
    let expected_profile_id = mac_profile.id.clone().min(ios_profile.id.clone());

    sync_pair(&mut mac, &mut ios);

    // Both Vaults must converge to ONE tag and ONE print profile with all links remapped cleanly.
    let mac_tags = mac.list_tags().expect("mac tags after");
    let ios_tags = ios.list_tags().expect("ios tags after");
    assert_eq!(mac_tags.len(), 1);
    assert_eq!(ios_tags.len(), 1);
    assert_eq!(mac_tags[0].id, expected_tag_id);
    assert_eq!(ios_tags[0].id, expected_tag_id);

    for vault in [&mac, &ios] {
        let l1 = vault.get_lesson(&lesson_1.summary.id).unwrap();
        let l2 = vault.get_lesson(&lesson_2.summary.id).unwrap();
        let a1 = vault.get_asset(&asset_1.id).unwrap();
        let a2 = vault.get_asset(&asset_2.id).unwrap();
        assert_eq!(l1.summary.tags.len(), 1);
        assert_eq!(l1.summary.tags[0].id, expected_tag_id);
        assert_eq!(l2.summary.tags.len(), 1);
        assert_eq!(l2.summary.tags[0].id, expected_tag_id);
        assert_eq!(a1.tags.len(), 1);
        assert_eq!(a1.tags[0].id, expected_tag_id);

        let profiles = vault.list_print_profiles().unwrap();
        assert_eq!(profiles.len(), 1);
        assert_eq!(profiles[0].id, expected_profile_id);
        assert_eq!(a1.print_profile_id.as_deref(), Some(expected_profile_id.as_str()));
        assert_eq!(a2.print_profile_id.as_deref(), Some(expected_profile_id.as_str()));
    }

    // Second round emits zero ops (converged!).
    let r2 = sync_pair(&mut mac, &mut ios);
    assert_eq!(r2.mac_ops_sent, 0);
    assert_eq!(r2.ios_ops_sent, 0);
}

#[test]
fn delete_vs_edit_lww_and_orphan_fk_guard_prevent_violations() {
    let dir = TempDir::new().expect("temp dir");
    let mut mac = Vault::create(&dir.path().join("Mac")).expect("mac");

    let theme = mac
        .create_theme(CreateThemeInput {
            name: "Crafts".to_string(),
            icon: "scissors".to_string(),
            color: "rose".to_string(),
        })
        .expect("theme");
    let lesson_deleted_wins = mac
        .create_lesson(CreateLessonInput {
            title: "Old Craft".to_string(),
            theme_ids: vec![theme.id.clone()],
        })
        .expect("lesson 1");
    let lesson_edit_wins = mac
        .create_lesson(CreateLessonInput {
            title: "Saved Craft".to_string(),
            theme_ids: vec![theme.id],
        })
        .expect("lesson 2");

    let (mut ios, _) = bootstrap_ios_from_mac(&mut mac, &dir.path().join("Ios"), dir.path());

    // Case 1: MacBook edits lesson_deleted_wins & attaches a child tag at an earlier HLC,
    // while iPhone deletes lesson_deleted_wins at a strictly newer HLC.
    mac.update_lesson(UpdateLessonInput {
        id: lesson_deleted_wins.summary.id.clone(),
        title: Some("Old Craft Edited".to_string()),
        ..Default::default()
    })
    .expect("mac edit");
    mac.attach_tag_to_lesson(&lesson_deleted_wins.summary.id, "OrphanTag")
        .expect("mac attach tag");

    // Advance iPhone HLC strictly past MacBook's edit HLC before deleting.
    let future_ms = crate::vault::sync::current_wall_ms() + 60_000;
    ios.tick_hlc_at(future_ms).expect("advance ios clock");
    ios.delete_lesson(&lesson_deleted_wins.summary.id)
        .expect("ios delete newer");

    // Case 2: iPhone deletes lesson_edit_wins, then MacBook edits it at an even newer HLC.
    ios.delete_lesson(&lesson_edit_wins.summary.id)
        .expect("ios delete older");
    mac.tick_hlc_at(future_ms + 60_000)
        .expect("advance mac clock");
    mac.update_lesson(UpdateLessonInput {
        id: lesson_edit_wins.summary.id.clone(),
        title: Some("Saved Craft Resurrected".to_string()),
        ..Default::default()
    })
    .expect("mac edit newer");

    let stats = sync_pair(&mut mac, &mut ios);
    assert!(
        stats.ios_apply.dropped_orphans >= 1,
        "child lesson_tags op referencing tombstoned lesson must be dropped by orphan FK guard"
    );

    // Verify Case 1 (delete won) & Case 2 (newer edit won) converged on both devices.
    for vault in [&mac, &ios] {
        let lessons = vault.list_lessons(ListLessonsInput::default()).unwrap();
        assert!(!lessons.iter().any(|l| l.id == lesson_deleted_wins.summary.id));
        let surviving = lessons
            .iter()
            .find(|l| l.id == lesson_edit_wins.summary.id)
            .expect("newer edit must survive");
        assert_eq!(surviving.title, "Saved Craft Resurrected");
    }
}

#[test]
fn remote_deletions_route_assets_and_inbox_files_through_trash_adapter() {
    let dir = TempDir::new().expect("temp dir");
    let mac_root = dir.path().join("Mac");
    let ios_root = dir.path().join("Ios");
    let mac_trash = Arc::new(FakeTrashAdapter::default());

    let mut mac = Vault::create(&mac_root)
        .expect("mac")
        .with_trash_adapter(mac_trash.clone());
    let theme = mac
        .create_theme(CreateThemeInput {
            name: "Audio".to_string(),
            icon: "music".to_string(),
            color: "teal".to_string(),
        })
        .expect("theme");
    let asset_to_delete_from_ios = mac
        .create_file_asset_from_bytes(CreateFileAssetFromBytesInput {
            filename: "song1.mp3".to_string(),
            bytes: b"ID3-song-one".to_vec(),
            theme_ids: vec![theme.id.clone()],
            ..Default::default()
        })
        .expect("asset 1");
    let asset_to_delete_from_mac = mac
        .create_file_asset_from_bytes(CreateFileAssetFromBytesInput {
            filename: "song2.mp3".to_string(),
            bytes: b"ID3-song-two".to_vec(),
            theme_ids: vec![theme.id],
            ..Default::default()
        })
        .expect("asset 2");

    fs::write(mac.inbox_dir().join("ios-deletes-me.txt"), b"inbox one").expect("inbox 1");
    fs::write(mac.inbox_dir().join("mac-deletes-me.txt"), b"inbox two").expect("inbox 2");

    let (mut ios, _) = bootstrap_ios_from_mac(&mut mac, &ios_root, dir.path());

    // Delete asset 1 + inbox 1 on iPhone -> must route through MacBook's FakeTrashAdapter!
    ios.delete_asset(&asset_to_delete_from_ios.id)
        .expect("ios delete asset 1");
    fs::remove_file(ios.inbox_dir().join("ios-deletes-me.txt")).expect("ios remove inbox 1");

    // Delete asset 2 + inbox 2 on MacBook -> must route through iPhone's SoftDeleteTrashAdapter (.trash/)!
    mac.delete_asset(&asset_to_delete_from_mac.id)
        .expect("mac delete asset 2");
    fs::remove_file(mac.inbox_dir().join("mac-deletes-me.txt")).expect("mac remove inbox 2");

    let stats = sync_pair(&mut mac, &mut ios);
    assert_eq!(stats.mac_apply.trashed_asset_files, 1);
    assert_eq!(stats.ios_apply.trashed_asset_files, 1);

    // MacBook FakeTrashAdapter must have received both the remotely deleted Asset AND Inbox file.
    let mac_trashed = mac_trash.recorded_paths();
    assert!(
        mac_trashed.iter().any(|p| p.ends_with("song1.mp3")),
        "MacBook FakeTrashAdapter must receive remotely deleted Asset file; got {mac_trashed:?}"
    );
    assert!(
        mac_trashed.iter().any(|p| p.ends_with("ios-deletes-me.txt")),
        "MacBook FakeTrashAdapter must receive remotely deleted Inbox file; got {mac_trashed:?}"
    );
    assert!(!mac_root
        .join(asset_to_delete_from_ios.relative_path.as_deref().unwrap())
        .exists());
    assert!(!mac.inbox_dir().join("ios-deletes-me.txt").exists());

    // iPhone SoftDeleteTrashAdapter must have moved both remotely deleted files into `<ios>/.trash/`.
    let ios_trash_dir = ios_root.join(".trash");
    let ios_trash_names: Vec<String> = fs::read_dir(&ios_trash_dir)
        .expect("read ios .trash")
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    assert!(
        ios_trash_names.iter().any(|n| n.contains("song2")),
        "iPhone .trash/ must contain remotely deleted Asset; got {ios_trash_names:?}"
    );
    assert!(
        ios_trash_names.iter().any(|n| n.contains("mac-deletes-me")),
        "iPhone .trash/ must contain remotely deleted Inbox file; got {ios_trash_names:?}"
    );
    assert!(!ios_root
        .join(asset_to_delete_from_mac.relative_path.as_deref().unwrap())
        .exists());
    assert!(!ios.inbox_dir().join("mac-deletes-me.txt").exists());
}

#[test]
fn bidirectional_inbox_intake_update_triage_oversized_warning_and_blob_tamper_rejection() {
    let dir = TempDir::new().expect("temp dir");
    let mut mac = Vault::create(&dir.path().join("Mac")).expect("mac");
    let theme = mac
        .create_theme(CreateThemeInput {
            name: "Worksheets".to_string(),
            icon: "file".to_string(),
            color: "emerald".to_string(),
        })
        .expect("theme");

    let (mut ios, _) = bootstrap_ios_from_mac(&mut mac, &dir.path().join("Ios"), dir.path());

    // 1. Intake a nested Inbox file on iPhone -> sync to MacBook.
    let ios_nested = ios.inbox_dir().join("Week1");
    fs::create_dir_all(&ios_nested).expect("mkdir Week1");
    fs::write(ios_nested.join("tracing.pdf"), b"%PDF-1.4 v1").expect("write v1");

    let r1 = sync_pair(&mut mac, &mut ios);
    assert_eq!(r1.blobs_copied_to_mac, 1);
    assert_eq!(
        fs::read(mac.inbox_dir().join("Week1/tracing.pdf")).expect("mac read v1"),
        b"%PDF-1.4 v1"
    );

    // 2. Update the Inbox file on MacBook -> sync back to iPhone.
    fs::write(mac.inbox_dir().join("Week1/tracing.pdf"), b"%PDF-1.4 v2 updated")
        .expect("mac update v2");
    let r2 = sync_pair(&mut mac, &mut ios);
    assert_eq!(r2.blobs_copied_to_ios, 1);
    assert_eq!(
        fs::read(ios.inbox_dir().join("Week1/tracing.pdf")).expect("ios read v2"),
        b"%PDF-1.4 v2 updated"
    );

    // 3. Triage the Inbox file into a Vault Asset on MacBook -> sync to iPhone!
    let filed = mac
        .file_inbox_items(FileInboxItemsInput {
            relative_paths: vec!["Week1/tracing.pdf".to_string()],
            title: Some("Tracing Worksheet".to_string()),
            theme_ids: vec![theme.id],
            ..Default::default()
        })
        .expect("file inbox item");
    assert_eq!(filed.assets.len(), 1);

    sync_pair(&mut mac, &mut ios);

    assert!(
        !ios.inbox_dir().join("Week1/tracing.pdf").exists(),
        "triaged Inbox file must be removed from iPhone Inbox"
    );
    let ios_assets = ios.list_assets(ListAssetsInput::default()).expect("ios assets");
    let synced_asset = ios_assets
        .iter()
        .find(|a| a.id == filed.assets[0].id)
        .expect("triaged asset synced to ios");
    assert_eq!(
        fs::read(dir.path().join("Ios").join(synced_asset.relative_path.as_deref().unwrap()))
            .expect("read synced asset blob"),
        b"%PDF-1.4 v2 updated"
    );

    // 4. Oversized untriaged Inbox file (> 250 MB sparse file) reports a soft warning without failing.
    let huge_path = mac.inbox_dir().join("huge-video.mp4");
    let huge_file = fs::File::create(&huge_path).expect("create sparse file");
    huge_file
        .set_len(OVERSIZED_INBOX_WARNING_BYTES + 1024)
        .expect("set_len 250MB+1KB");
    drop(huge_file);

    let refresh = mac
        .refresh_local_inbox_manifest()
        .expect("oversized inbox file must not fail refresh");
    assert_eq!(refresh.oversized_warnings.len(), 1);
    assert_eq!(refresh.oversized_warnings[0].relative_path, "huge-video.mp4");
    assert!(refresh.oversized_warnings[0].size_bytes > OVERSIZED_INBOX_WARNING_BYTES);

    // 5. Blob SHA-256 tamper rejection & path traversal rejection leave zero files behind.
    let good_sha = compute_bytes_sha256(b"trusted-content");
    let tamper_err = ios.install_verified_blob("inbox/tampered.txt", &good_sha, b"evil-bytes");
    assert!(tamper_err.is_err(), "SHA-256 mismatch must be rejected");
    assert!(!ios.inbox_dir().join("tampered.txt").exists());

    let traversal_err = ios.install_verified_blob("../escape.txt", &good_sha, b"trusted-content");
    assert!(traversal_err.is_err(), "path traversal must be rejected");
    assert!(!dir.path().join("escape.txt").exists());
}

#[test]
fn stale_tombstoned_or_outdated_ops_never_mutate_live_tags_or_print_profiles() {
    let dir = TempDir::new().expect("temp dir");
    let mut vault = Vault::create(&dir.path().join("Vault")).expect("vault");

    let theme = vault
        .create_theme(CreateThemeInput {
            name: "Reading".to_string(),
            icon: "book".to_string(),
            color: "blue".to_string(),
        })
        .expect("theme");
    let lesson = vault
        .create_lesson(CreateLessonInput {
            title: "Phonics Lesson".to_string(),
            theme_ids: vec![theme.id.clone()],
        })
        .expect("lesson");
    let asset = vault
        .create_file_asset_from_bytes(CreateFileAssetFromBytesInput {
            filename: "sheet.pdf".to_string(),
            bytes: b"%PDF-1.4 sheet".to_vec(),
            theme_ids: vec![theme.id],
            ..Default::default()
        })
        .expect("asset");

    // Repro A: local holds tombstone `tags("0000...")@hlc=200` + live `tags("ffff...", "Phonics")@hlc=10`
    // linked to `lesson_tags`. A stale remote insert for `0000...` at hlc=50 must be skipped BEFORE
    // canonicalization so `ffff...` and its `lesson_tags` link remain completely untouched.
    let tomb_tag_id = "00000000-0000-4000-8000-000000000001";
    let live_tag_id = "ffffffff-ffff-4fff-8fff-ffffffffffff";
    let hlc_10 = "0000000000000010-0000-local";
    let hlc_50 = "0000000000000050-0000-peer";
    let hlc_100 = "0000000000000100-0000-local";
    let hlc_200 = "0000000000000200-0000-local";

    vault
        .with_sync_triggers_suppressed(|tx| {
            tx.execute(
                "INSERT INTO tags (id, name, created_at) VALUES (?1, 'Phonics', '2026-01-01T00:00:00Z')",
                params![live_tag_id],
            )?;
            tx.execute(
                "INSERT INTO lesson_tags (lesson_id, tag_id) VALUES (?1, ?2)",
                params![lesson.summary.id, live_tag_id],
            )?;
            tx.execute(
                "INSERT INTO sync_row_clock (table_name, pk_json, hlc, deleted)
                 VALUES ('tags', ?1, ?2, 0), ('tags', ?3, ?4, 1)",
                params![
                    format!(r#"{{"id":"{live_tag_id}"}}"#),
                    hlc_10,
                    format!(r#"{{"id":"{tomb_tag_id}"}}"#),
                    hlc_200,
                ],
            )?;

            // Repro B: local holds `print_profiles("0000...", "Glossy")@hlc=200` and
            // `print_profiles("ffff...", "Draft")@hlc=100` linked to `asset`.
            let renamed_prof_id = "00000000-0000-4000-8000-000000000002";
            let draft_prof_id = "ffffffff-ffff-4fff-8fff-fffffffffffe";
            tx.execute(
                "INSERT INTO print_profiles (
                    id, name, paper_size, paper_source, copies, color_mode, duplex_mode, scaling_mode, created_at, updated_at
                 ) VALUES
                    (?1, 'Glossy', 'a4', 'auto', 1, 'color', 'oneSided', 'fitToPage', '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z'),
                    (?2, 'Draft', 'a4', 'auto', 1, 'color', 'oneSided', 'fitToPage', '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
                params![renamed_prof_id, draft_prof_id],
            )?;
            tx.execute(
                "UPDATE assets SET print_profile_id = ?1 WHERE id = ?2",
                params![draft_prof_id, asset.id],
            )?;
            tx.execute(
                "INSERT INTO sync_row_clock (table_name, pk_json, hlc, deleted)
                 VALUES ('print_profiles', ?1, ?2, 0), ('print_profiles', ?3, ?4, 0)",
                params![
                    format!(r#"{{"id":"{renamed_prof_id}"}}"#),
                    hlc_200,
                    format!(r#"{{"id":"{draft_prof_id}"}}"#),
                    hlc_100,
                ],
            )?;
            Ok(())
        })
        .expect("seed repro A & B");

    let stale_ops = vec![
        crate::vault::sync::SyncOutboxEntry {
            seq: 1,
            table_name: "tags".to_string(),
            pk_json: format!(r#"{{"id":"{tomb_tag_id}"}}"#),
            op: "insert".to_string(),
            row_json: Some(format!(
                r#"{{"id":"{tomb_tag_id}","name":"Phonics","created_at":"2026-01-01T00:00:00Z"}}"#
            )),
            hlc: hlc_50.to_string(),
        },
        crate::vault::sync::SyncOutboxEntry {
            seq: 2,
            table_name: "print_profiles".to_string(),
            pk_json: r#"{"id":"00000000-0000-4000-8000-000000000002"}"#.to_string(),
            op: "insert".to_string(),
            row_json: Some(
                r#"{"id":"00000000-0000-4000-8000-000000000002","name":"Draft","paper_size":"a4","paper_source":"auto","copies":1,"color_mode":"color","duplex_mode":"oneSided","scaling_mode":"fitToPage","created_at":"2026-01-01T00:00:00Z","updated_at":"2026-01-01T00:00:00Z"}"#
                    .to_string(),
            ),
            hlc: hlc_50.to_string(),
        },
    ];

    let apply_res = vault
        .apply_remote_ops(
            &RemoteApplyContext {
                peer_device_id: "peer".to_string(),
                peer_device_name: "iPhone".to_string(),
                local_device_name: "MacBook".to_string(),
                local_pushed_seq_watermark: Some(0),
            },
            &stale_ops,
        )
        .expect("stale ops must apply cleanly without FK violation");

    assert_eq!(apply_res.skipped_stale, 2);
    assert_eq!(apply_res.unique_names_remapped, 0);
    assert_foreign_keys_clean(&vault);

    // Live tag and its lesson link must remain completely intact.
    let lesson_after = vault.get_lesson(&lesson.summary.id).expect("lesson");
    assert_eq!(lesson_after.summary.tags.len(), 1);
    assert_eq!(lesson_after.summary.tags[0].id, live_tag_id);

    // Both print profiles and asset's Draft profile link must remain completely intact.
    let asset_after = vault.get_asset(&asset.id).expect("asset");
    assert_eq!(
        asset_after.print_profile_id.as_deref(),
        Some("ffffffff-ffff-4fff-8fff-fffffffffffe")
    );
    assert_eq!(vault.list_print_profiles().expect("profiles").len(), 2);
}

#[test]
fn interrupted_sync_and_bootstrap_preserve_unhydrated_inbox_entries_without_false_delete_or_revert() {
    let dir = TempDir::new().expect("temp dir");
    let mut mac = Vault::create(&dir.path().join("Mac")).expect("mac");
    fs::write(mac.inbox_dir().join("boot.txt"), b"bootstrap payload").expect("write boot");
    mac.refresh_local_inbox_manifest().expect("mac refresh");

    // 1. Bootstrap iPhone WITHOUT installing Inbox blobs yet (simulating Wi-Fi drop mid-bootstrap).
    let snap_path = dir.path().join("bootstrap.db");
    let snap_meta = mac
        .create_bootstrap_snapshot(&snap_path)
        .expect("bootstrap snap");
    let ios_root = dir.path().join("Ios");
    let ios_trash: Arc<dyn TrashAdapter> = Arc::new(SoftDeleteTrashAdapter::for_vault(&ios_root));
    let mut ios = install_bootstrap_snapshot_with_trash(
        &ios_root,
        &snap_path,
        &snap_meta.source_device_id,
        "MacBook",
        snap_meta.outbox_seq,
        ios_trash,
    )
    .expect("install bootstrap");

    // Running refresh_local_inbox_manifest() before blobs finish downloading MUST NOT tombstone `boot.txt`.
    let refresh_before_download = ios
        .refresh_local_inbox_manifest()
        .expect("ios refresh before blob download");
    assert_eq!(refresh_before_download.deleted, 0);
    let boot_entry = ios
        .list_inbox_manifest_entries()
        .expect("ios manifest")
        .into_iter()
        .find(|e| e.relative_path == "boot.txt")
        .expect("boot entry");
    assert!(!boot_entry.deleted);
    assert!(boot_entry.mtime_ms < 0, "un-hydrated bootstrap row must hold mtime_ms = -1");

    // Hydrate `boot.txt` -> mtime_ms becomes >= 0.
    let boot_sha = compute_bytes_sha256(b"bootstrap payload");
    ios.install_verified_blob("inbox/boot.txt", &boot_sha, b"bootstrap payload")
        .expect("hydrate boot.txt");
    let hydrated_entry = ios
        .list_inbox_manifest_entries()
        .expect("ios manifest")
        .into_iter()
        .find(|e| e.relative_path == "boot.txt")
        .expect("boot entry");
    assert!(hydrated_entry.mtime_ms >= 0);

    // 2. Remote update to `boot.txt` (`v2`) + new file `new.txt` reconciled on iPhone, then Wi-Fi
    //    drops BEFORE `install_verified_blob` runs!
    fs::write(mac.inbox_dir().join("boot.txt"), b"v2 updated payload").expect("mac write v2");
    fs::write(mac.inbox_dir().join("new.txt"), b"brand new file").expect("mac write new");
    mac.refresh_local_inbox_manifest().expect("mac refresh 2");

    let mac_manifest = mac.list_inbox_manifest_entries().expect("mac manifest");
    let reconcile = ios
        .reconcile_remote_inbox_manifest(&mac_manifest)
        .expect("ios reconcile");
    assert_eq!(reconcile.needed_blobs.len(), 2);

    // Refreshing local inbox on iPhone while disk still has `v1` and lacks `new.txt` MUST NOT:
    // (a) tombstone `new.txt`, or (b) bump HLC to revert `boot.txt` from `v2` back to `v1`!
    let v2_sha = compute_bytes_sha256(b"v2 updated payload");
    let refresh_mid_drop = ios
        .refresh_local_inbox_manifest()
        .expect("ios refresh during interrupted sync");
    assert_eq!(refresh_mid_drop.deleted, 0);
    assert_eq!(refresh_mid_drop.updated, 0);

    let ios_manifest_mid = ios.list_inbox_manifest_entries().expect("ios manifest mid");
    let mid_boot = ios_manifest_mid
        .iter()
        .find(|e| e.relative_path == "boot.txt")
        .expect("mid boot");
    assert_eq!(mid_boot.sha256.as_deref(), Some(v2_sha.as_str()));
    assert!(!mid_boot.deleted);
    let mid_new = ios_manifest_mid
        .iter()
        .find(|e| e.relative_path == "new.txt")
        .expect("mid new");
    assert!(!mid_new.deleted);
    assert!(mid_new.mtime_ms < 0);

    // Resume sync: install both verified blobs and confirm subsequent local deletion works normally!
    let new_sha = compute_bytes_sha256(b"brand new file");
    ios.install_verified_blob("inbox/boot.txt", &v2_sha, b"v2 updated payload")
        .expect("install v2");
    ios.install_verified_blob("inbox/new.txt", &new_sha, b"brand new file")
        .expect("install new");
    fs::remove_file(ios.inbox_dir().join("new.txt")).expect("delete hydrated file locally");
    let refresh_after_delete = ios
        .refresh_local_inbox_manifest()
        .expect("refresh after local delete of hydrated file");
    assert_eq!(refresh_after_delete.deleted, 1);
}

#[test]
fn path_containment_rejects_interior_dots_empty_segments_symlinks_and_preserves_assets_root() {
    let dir = TempDir::new().expect("temp dir");
    let vault_root = dir.path().join("Vault");
    let fake_trash = Arc::new(FakeTrashAdapter::default());
    let mut vault = Vault::create(&vault_root)
        .expect("vault")
        .with_trash_adapter(fake_trash.clone());

    let good_sha = compute_bytes_sha256(b"safe");

    // Reject interior `.` and empty `//` segments in blob install and Inbox reconcile.
    for bad_blob in [
        "inbox/Week1/./a.pdf",
        "inbox//a.pdf",
        "assets/./a.pdf",
        "assets//a.pdf",
    ] {
        assert!(
            vault
                .install_verified_blob(bad_blob, &good_sha, b"safe")
                .is_err(),
            "blob install must reject '{bad_blob}'"
        );
    }
    for bad_inbox in ["Week1/./a.pdf", "Week1//a.pdf", "./a.pdf", "/a.pdf"] {
        let entry = crate::vault::sync::SyncInboxManifestEntry {
            relative_path: bad_inbox.to_string(),
            sha256: Some(good_sha.clone()),
            size_bytes: 4,
            mtime_ms: 1,
            deleted: false,
            hlc: "0000000000000100-0000-peer".to_string(),
        };
        assert!(
            vault.reconcile_remote_inbox_manifest(&[entry]).is_err(),
            "inbox reconcile must reject '{bad_inbox}'"
        );
    }

    // Flat asset under `assets/flat.pdf`: deleting it remotely must trash the file WITHOUT
    // removing `<vault_root>/assets/` itself!
    let flat_asset_id = "flat-asset-id";
    let flat_file = vault_root.join("assets/flat.pdf");
    fs::write(&flat_file, b"%PDF-flat").expect("write flat");

    // Internal symlink `assets/sym-a1/link.pdf -> assets/real-a2/real.pdf`: deleting `sym-a1`
    // remotely must NEVER trash `real-a2/real.pdf`!
    let real_dir = vault_root.join("assets/real-a2");
    let sym_dir = vault_root.join("assets/sym-a1");
    fs::create_dir_all(&real_dir).expect("mkdir real");
    fs::create_dir_all(&sym_dir).expect("mkdir sym");
    let real_file = real_dir.join("real.pdf");
    fs::write(&real_file, b"%PDF-real-a2").expect("write real");
    #[cfg(unix)]
    std::os::unix::fs::symlink(&real_file, sym_dir.join("link.pdf")).expect("create internal symlink");

    let real_sha = compute_bytes_sha256(b"%PDF-real-a2");
    vault
        .with_sync_triggers_suppressed(|tx| {
            tx.execute(
                "INSERT INTO assets (
                    id, title, kind, mime_type, relative_path, filename, size_bytes,
                    notes_markdown, content_sha256, created_at, updated_at
                 ) VALUES
                    (?1, 'Flat', 'pdf', 'application/pdf', 'assets/flat.pdf', 'flat.pdf', 9, '', ?2, '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z'),
                    ('sym-a1', 'Sym', 'pdf', 'application/pdf', 'assets/sym-a1/link.pdf', 'link.pdf', 12, '', ?3, '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
                params![flat_asset_id, compute_bytes_sha256(b"%PDF-flat"), real_sha],
            )?;
            Ok(())
        })
        .expect("seed flat & symlink assets");

    // `find_blob_path_by_sha256` must NOT return the symlink path for `sym-a1`.
    #[cfg(unix)]
    assert!(
        vault
            .find_blob_path_by_sha256(&real_sha)
            .expect("find blob")
            .is_none(),
        "find_blob_path_by_sha256 must skip symlinks"
    );

    let del_ops = vec![
        crate::vault::sync::SyncOutboxEntry {
            seq: 1,
            table_name: "assets".to_string(),
            pk_json: format!(r#"{{"id":"{flat_asset_id}"}}"#),
            op: "delete".to_string(),
            row_json: None,
            hlc: "0000000000000500-0000-peer".to_string(),
        },
        crate::vault::sync::SyncOutboxEntry {
            seq: 2,
            table_name: "assets".to_string(),
            pk_json: r#"{"id":"sym-a1"}"#.to_string(),
            op: "delete".to_string(),
            row_json: None,
            hlc: "0000000000000501-0000-peer".to_string(),
        },
    ];
    vault
        .apply_remote_ops(
            &RemoteApplyContext {
                peer_device_id: "peer".to_string(),
                peer_device_name: "iPhone".to_string(),
                local_device_name: "MacBook".to_string(),
                local_pushed_seq_watermark: Some(0),
            },
            &del_ops,
        )
        .expect("apply deletes");

    // `assets/` root directory must still exist!
    assert!(
        vault_root.join("assets").is_dir(),
        "<vault_root>/assets/ must NEVER be deleted when removing a flat asset"
    );
    assert!(!flat_file.exists());
    // Real file referenced by internal symlink must NEVER be trashed!
    assert!(
        real_file.is_file(),
        "internal asset symlink target must NEVER be trashed"
    );
    assert!(
        !fake_trash
            .recorded_paths()
            .iter()
            .any(|p| p.ends_with("real.pdf")),
        "TrashAdapter must not receive symlink target"
    );
}

#[test]
fn non_canonical_pk_json_coalesces_and_matches_row_clock_cleanly() {
    let dir = TempDir::new().expect("temp dir");
    let mut vault = Vault::create(&dir.path().join("Vault")).expect("vault");

    let theme = vault
        .create_theme(CreateThemeInput {
            name: "Science".to_string(),
            icon: "flask".to_string(),
            color: "green".to_string(),
        })
        .expect("theme");
    let lesson = vault
        .create_lesson(CreateLessonInput {
            title: "Water Cycle".to_string(),
            theme_ids: vec![theme.id],
        })
        .expect("lesson");
    vault
        .attach_tag_to_lesson(&lesson.summary.id, "Lab")
        .expect("attach tag");
    let tag_id = vault.list_tags().expect("tags")[0].id.clone();

    // Send a batch with non-canonical whitespace & reversed composite key order on `lesson_tags`:
    // an older insert + a newer delete must coalesce into a single delete matching canonical clock!
    let ops = vec![
        crate::vault::sync::SyncOutboxEntry {
            seq: 1,
            table_name: "lesson_tags".to_string(),
            pk_json: format!(r#"{{ "tag_id" : "{tag_id}" , "lesson_id" : "{}" }}"#, lesson.summary.id),
            op: "insert".to_string(),
            row_json: Some(format!(
                r#"{{"lesson_id":"{}","tag_id":"{tag_id}"}}"#,
                lesson.summary.id
            )),
            hlc: "ffffffff00000001-0000-peer".to_string(),
        },
        crate::vault::sync::SyncOutboxEntry {
            seq: 2,
            table_name: "lesson_tags".to_string(),
            pk_json: format!(r#"{{"lesson_id": "{}", "tag_id": "{tag_id}"}}"#, lesson.summary.id),
            op: "delete".to_string(),
            row_json: None,
            hlc: "ffffffff00000002-0000-peer".to_string(),
        },
    ];

    let res = vault
        .apply_remote_ops(
            &RemoteApplyContext {
                peer_device_id: "peer".to_string(),
                peer_device_name: "iPhone".to_string(),
                local_device_name: "MacBook".to_string(),
                local_pushed_seq_watermark: Some(0),
            },
            &ops,
        )
        .expect("apply non-canonical pk_json ops");

    assert_eq!(res.applied_deletes, 1);
    assert_eq!(res.applied_upserts, 0);
    assert!(
        vault
            .get_lesson(&lesson.summary.id)
            .expect("lesson")
            .summary
            .tags
            .is_empty()
    );

    let canonical_pk = format!(r#"{{"lesson_id":"{}","tag_id":"{tag_id}"}}"#, lesson.summary.id);
    let clock = vault
        .get_sync_row_clock("lesson_tags", &canonical_pk)
        .expect("clock")
        .expect("canonical clock exists");
    assert!(clock.deleted);
    assert_eq!(clock.hlc, "ffffffff00000002-0000-peer");
}

#[test]
fn classroom_hub_duplicate_learning_domains_canonicalize_and_remap_foreign_keys() {
    let dir = TempDir::new().expect("temp dir");
    let mut mac = Vault::create(&dir.path().join("Mac")).expect("mac");

    // Seed shared Class, Report Sections, and Observations before bootstrap.
    mac.conn
        .execute_batch(
            "INSERT INTO classes (id, name, academic_year, coverage_radar_target, archived, created_at, updated_at)
             VALUES ('cls-1', 'K2 Bears', '2026-27', 3, 0, '2026-03-01T00:00:00Z', '2026-03-01T00:00:00Z');
             INSERT INTO class_report_sections (id, class_id, name, sort_order, created_at, updated_at)
             VALUES
                ('sec-mac', 'cls-1', 'Literacy', 0, '2026-03-01T00:00:00Z', '2026-03-01T00:00:00Z'),
                ('sec-ios', 'cls-1', 'Reading', 1, '2026-03-01T00:00:00Z', '2026-03-01T00:00:00Z');
             INSERT INTO observations (id, class_id, raw_text, is_quote, is_milestone, starred, context_text, observed_at, created_at, updated_at)
             VALUES
                ('obs-mac', 'cls-1', 'Sounded out cat', 0, 0, 0, NULL, '2026-03-02T09:00:00Z', '2026-03-02T09:00:00Z', '2026-03-02T09:00:00Z'),
                ('obs-ios', 'cls-1', 'Blended sun', 0, 0, 0, NULL, '2026-03-02T09:05:00Z', '2026-03-02T09:05:00Z', '2026-03-02T09:05:00Z'),
                ('obs-both', 'cls-1', 'Rhymed hat and bat', 0, 0, 0, NULL, '2026-03-02T09:10:00Z', '2026-03-02T09:10:00Z', '2026-03-02T09:10:00Z');",
        )
        .expect("seed shared classroom hub rows");

    let (mut ios, _) = bootstrap_ios_from_mac(&mut mac, &dir.path().join("Ios"), dir.path());

    // Offline collision 1: Mac has smaller UUID ("1111...") -> Mac's ID wins ("Phonics" vs "phonics").
    let mac_phonics_id = "11111111-1111-4111-8111-111111111111";
    let ios_phonics_id = "99999999-9999-4999-8999-999999999999";
    // Offline collision 2: iPhone has smaller UUID ("2222...") -> iPhone's ID wins ("Artistry" vs "artistry").
    let mac_artistry_id = "88888888-8888-4888-8888-888888888888";
    let ios_artistry_id = "22222222-2222-4222-8222-222222222222";

    mac.conn
        .execute(
            "INSERT INTO learning_domains (id, name, color_token, created_at)
             VALUES (?1, 'Phonics', 'indigo', '2026-03-03T09:00:00Z'),
                    (?2, 'Artistry', 'pink', '2026-03-03T09:00:00Z')",
            params![mac_phonics_id, mac_artistry_id],
        )
        .expect("mac domains");
    mac.conn
        .execute(
            "INSERT INTO observation_domains (observation_id, domain_id)
             VALUES ('obs-mac', ?1), ('obs-both', ?1), ('obs-mac', ?2)",
            params![mac_phonics_id, mac_artistry_id],
        )
        .expect("mac obs domains");
    mac.conn
        .execute(
            "INSERT INTO report_section_domains (section_id, domain_id)
             VALUES ('sec-mac', ?1), ('sec-mac', ?2)",
            params![mac_phonics_id, mac_artistry_id],
        )
        .expect("mac sec domains");

    ios.conn
        .execute(
            "INSERT INTO learning_domains (id, name, color_token, created_at)
             VALUES (?1, 'phonics', 'cyan', '2026-03-03T09:01:00Z'),
                    (?2, 'artistry', 'amber', '2026-03-03T09:01:00Z')",
            params![ios_phonics_id, ios_artistry_id],
        )
        .expect("ios domains");
    ios.conn
        .execute(
            "INSERT INTO observation_domains (observation_id, domain_id)
             VALUES ('obs-ios', ?1), ('obs-both', ?1), ('obs-ios', ?2)",
            params![ios_phonics_id, ios_artistry_id],
        )
        .expect("ios obs domains");
    ios.conn
        .execute(
            "INSERT INTO report_section_domains (section_id, domain_id)
             VALUES ('sec-ios', ?1), ('sec-ios', ?2)",
            params![ios_phonics_id, ios_artistry_id],
        )
        .expect("ios sec domains");

    let stats = sync_pair(&mut mac, &mut ios);
    assert!(
        stats.mac_apply.unique_names_remapped >= 2 && stats.ios_apply.unique_names_remapped >= 2,
        "expected both devices to canonicalize colliding learning_domains: mac={:?} ios={:?}",
        stats.mac_apply,
        stats.ios_apply
    );

    // Follow-up sync must be a strict zero-echo no-op.
    let quiet = sync_pair(&mut mac, &mut ios);
    assert_eq!(quiet.mac_ops_sent, 0);
    assert_eq!(quiet.ios_ops_sent, 0);

    for (label, vault) in [("mac", &mac), ("ios", &ios)] {
        let phonics_ids: Vec<String> = vault
            .conn
            .prepare("SELECT id FROM learning_domains WHERE LOWER(name) = 'phonics'")
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        assert_eq!(
            phonics_ids,
            vec![mac_phonics_id.to_string()],
            "{label} phonics canonical id"
        );

        let artistry_ids: Vec<String> = vault
            .conn
            .prepare("SELECT id FROM learning_domains WHERE LOWER(name) = 'artistry'")
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        assert_eq!(
            artistry_ids,
            vec![ios_artistry_id.to_string()],
            "{label} artistry canonical id"
        );

        // All 3 observations linked to phonics on either device must point to mac_phonics_id.
        let phonics_obs: Vec<String> = vault
            .conn
            .prepare("SELECT observation_id FROM observation_domains WHERE domain_id = ?1 ORDER BY observation_id")
            .unwrap()
            .query_map(params![mac_phonics_id], |r| r.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        assert_eq!(
            phonics_obs,
            vec!["obs-both", "obs-ios", "obs-mac"],
            "{label} remapped observation_domains for phonics"
        );

        // Both report sections linked to phonics must point to mac_phonics_id.
        let phonics_secs: Vec<String> = vault
            .conn
            .prepare("SELECT section_id FROM report_section_domains WHERE domain_id = ?1 ORDER BY section_id")
            .unwrap()
            .query_map(params![mac_phonics_id], |r| r.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        assert_eq!(
            phonics_secs,
            vec!["sec-ios", "sec-mac"],
            "{label} remapped report_section_domains for phonics"
        );

        // Both observations & report sections linked to artistry must point to ios_artistry_id.
        let artistry_obs: Vec<String> = vault
            .conn
            .prepare("SELECT observation_id FROM observation_domains WHERE domain_id = ?1 ORDER BY observation_id")
            .unwrap()
            .query_map(params![ios_artistry_id], |r| r.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        assert_eq!(
            artistry_obs,
            vec!["obs-ios", "obs-mac"],
            "{label} remapped observation_domains for artistry"
        );

        let artistry_secs: Vec<String> = vault
            .conn
            .prepare("SELECT section_id FROM report_section_domains WHERE domain_id = ?1 ORDER BY section_id")
            .unwrap()
            .query_map(params![ios_artistry_id], |r| r.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        assert_eq!(
            artistry_secs,
            vec!["sec-ios", "sec-mac"],
            "{label} remapped report_section_domains for artistry"
        );
    }
}

#[test]
fn classroom_hub_concurrent_edits_and_markdown_note_merges_converge_identically() {
    let dir = TempDir::new().expect("temp dir");
    let mut mac = Vault::create(&dir.path().join("Mac")).expect("mac");

    mac.conn
        .execute_batch(
            "INSERT INTO classes (id, name, academic_year, coverage_radar_target, archived, created_at, updated_at)
             VALUES ('cls-1', 'K2 Bears', '2026-27', 3, 0, '2026-03-01T00:00:00Z', '2026-03-01T00:00:00Z');
             INSERT INTO students (id, class_id, full_name, short_name, aliases_json, pronouns, avatar_color, avatar_relative_path, avatar_sha256, active, face_consent, created_at, updated_at)
             VALUES ('stu-1', 'cls-1', 'Maya Lin', 'Maya', '[]', 'she/her', 'coral', NULL, NULL, 1, 0, '2026-03-01T00:00:00Z', '2026-03-01T00:00:00Z');
             INSERT INTO semesters (id, name, start_date, end_date, archived, created_at, updated_at)
             VALUES ('sem-1', '2026-27 Fall', '2026-09-01', '2027-01-31', 0, '2026-03-01T00:00:00Z', '2026-03-01T00:00:00Z');
             INSERT INTO observations (id, class_id, raw_text, is_quote, is_milestone, starred, context_text, observed_at, created_at, updated_at)
             VALUES ('obs-1', 'cls-1', 'Initial observation', 0, 0, 0, NULL, '2026-03-02T09:00:00Z', '2026-03-02T09:00:00Z', '2026-03-02T09:00:00Z');
             INSERT INTO unsorted_notes (id, class_id, raw_text, source, captured_at, created_at, updated_at)
             VALUES ('un-1', 'cls-1', 'Initial unsorted note', 'quick_capture', '2026-03-02T09:00:00Z', '2026-03-02T09:00:00Z', '2026-03-02T09:00:00Z');
             INSERT INTO monthly_reports (id, class_id, student_id, period_start, period_end, period_label, status, draft_text, teacher_edited, created_at, updated_at)
             VALUES ('mr-1', 'cls-1', 'stu-1', '2026-03-01', '2026-03-31', 'March', 'draft', 'Initial draft', 0, '2026-03-02T09:00:00Z', '2026-03-02T09:00:00Z');
             INSERT INTO collation_groups (id, monthly_report_id, student_id, group_type, summary_text, teacher_edited, created_at, updated_at)
             VALUES ('cg-1', 'mr-1', 'stu-1', 'progression', 'Initial summary', 0, '2026-03-02T09:00:00Z', '2026-03-02T09:00:00Z');
             INSERT INTO photo_activities (id, class_id, semester_id, name, description, cover_relative_path, cover_sha256, activity_date, category, created_at, updated_at)
             VALUES ('pa-1', 'cls-1', 'sem-1', 'Clay Sculpting', NULL, NULL, NULL, '2026-03-05', 'art', '2026-03-02T09:00:00Z', '2026-03-02T09:00:00Z');
             INSERT INTO activity_rosters (activity_id, student_id, photo_count)
             VALUES ('pa-1', 'stu-1', 0);",
        )
        .expect("seed baseline");

    let (mut ios, _) = bootstrap_ios_from_mac(&mut mac, &dir.path().join("Ios"), dir.path());

    // Offline concurrent edits on Mac (earlier wall time) and iPhone (later wall time) across all
    // 4 note_columns plus scalar fields (`students.face_consent`, `activity_rosters.photo_count`).
    mac.conn
        .execute_batch(
            "UPDATE observations SET raw_text = 'MacBook observed Maya counting to 20', updated_at = '2026-03-03T09:00:00Z' WHERE id = 'obs-1';
             UPDATE unsorted_notes SET raw_text = 'MacBook quick note: shared blocks', updated_at = '2026-03-03T09:00:00Z' WHERE id = 'un-1';
             UPDATE monthly_reports SET draft_text = 'MacBook paragraph on phonics growth', updated_at = '2026-03-03T09:00:00Z' WHERE id = 'mr-1';
             UPDATE collation_groups SET summary_text = 'MacBook progression summary', updated_at = '2026-03-03T09:00:00Z' WHERE id = 'cg-1';
             UPDATE students SET face_consent = 1, updated_at = '2026-03-03T09:00:00Z' WHERE id = 'stu-1';
             UPDATE activity_rosters SET photo_count = 2 WHERE activity_id = 'pa-1' AND student_id = 'stu-1';",
        )
        .expect("mac concurrent edits");

    // Advance iOS HLC slightly ahead so iOS wins scalar LWW deterministically while note_columns merge.
    let mac_hlc = crate::vault::sync::HlcTimestamp::parse(&mac.sync_meta().unwrap().last_hlc).unwrap();
    let ahead_ios = crate::vault::sync::HlcTimestamp::new(
        mac_hlc.wall_ms + 5_000,
        0,
        &ios.sync_meta().unwrap().device_id,
    )
    .unwrap();
    ios.conn
        .execute(
            "UPDATE sync_meta SET last_hlc = ?1 WHERE id = 1",
            params![ahead_ios.to_string()],
        )
        .expect("advance ios hlc");

    ios.conn
        .execute_batch(
            "UPDATE observations SET raw_text = 'iPhone observed Maya helping Leo tidy up', updated_at = '2026-03-03T09:05:00Z' WHERE id = 'obs-1';
             UPDATE unsorted_notes SET raw_text = 'iPhone quick note: asked about frogs', updated_at = '2026-03-03T09:05:00Z' WHERE id = 'un-1';
             UPDATE monthly_reports SET status = 'done', draft_text = 'iPhone paragraph on social confidence', updated_at = '2026-03-03T09:05:00Z' WHERE id = 'mr-1';
             UPDATE collation_groups SET summary_text = 'iPhone progression summary', updated_at = '2026-03-03T09:05:00Z' WHERE id = 'cg-1';
             UPDATE activity_rosters SET photo_count = 4 WHERE activity_id = 'pa-1' AND student_id = 'stu-1';",
        )
        .expect("ios concurrent edits");

    let stats = sync_pair(&mut mac, &mut ios);
    assert!(
        stats.mac_apply.note_conflicts_merged == 4 && stats.ios_apply.note_conflicts_merged == 4,
        "expected all 4 Classroom Hub note_columns to conflict-merge on both peers: mac={:?} ios={:?}",
        stats.mac_apply,
        stats.ios_apply
    );

    // Follow-up sync must be a strict zero-echo no-op.
    let quiet = sync_pair(&mut mac, &mut ios);
    assert_eq!(quiet.mac_ops_sent, 0);
    assert_eq!(quiet.ios_ops_sent, 0);

    for (table, col, id, mac_snippet, ios_snippet) in [
        (
            "observations",
            "raw_text",
            "obs-1",
            "MacBook observed Maya counting to 20",
            "iPhone observed Maya helping Leo tidy up",
        ),
        (
            "unsorted_notes",
            "raw_text",
            "un-1",
            "MacBook quick note: shared blocks",
            "iPhone quick note: asked about frogs",
        ),
        (
            "monthly_reports",
            "draft_text",
            "mr-1",
            "MacBook paragraph on phonics growth",
            "iPhone paragraph on social confidence",
        ),
        (
            "collation_groups",
            "summary_text",
            "cg-1",
            "MacBook progression summary",
            "iPhone progression summary",
        ),
    ] {
        let sql = format!("SELECT {col} FROM {table} WHERE id = ?1");
        let mac_val: String = mac.conn.query_row(&sql, params![id], |r| r.get(0)).unwrap();
        let ios_val: String = ios.conn.query_row(&sql, params![id], |r| r.get(0)).unwrap();
        assert_eq!(
            mac_val, ios_val,
            "{table}.{col} must converge byte-for-byte across devices"
        );
        assert!(
            mac_val.contains(mac_snippet) && mac_val.contains(ios_snippet),
            "{table}.{col} must preserve both edits; got: {mac_val}"
        );
        assert!(
            mac_val.contains("--- Sync Conflict (MacBook,"),
            "{table}.{col} must contain conflict header; got: {mac_val}"
        );
    }

    // Verify scalar LWW convergence (`photo_count = 4`, `status = 'done'`, `face_consent = 1`).
    for vault in [&mac, &ios] {
        let photo_count: i64 = vault
            .conn
            .query_row(
                "SELECT photo_count FROM activity_rosters WHERE activity_id = 'pa-1' AND student_id = 'stu-1'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(photo_count, 4);

        let status: String = vault
            .conn
            .query_row(
                "SELECT status FROM monthly_reports WHERE id = 'mr-1'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(status, "done");

        let consent: i64 = vault
            .conn
            .query_row(
                "SELECT face_consent FROM students WHERE id = 'stu-1'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(consent, 1);
    }
}

#[test]
fn classroom_hub_cascade_and_set_null_deletes_and_dangling_fk_scrub_converge_cleanly() {
    let dir = TempDir::new().expect("temp dir");
    let mut mac = Vault::create(&dir.path().join("Mac")).expect("mac");

    let cp1_bytes = b"field-trip-photo-a";
    let cp1_sha = compute_bytes_sha256(cp1_bytes);
    mac.install_verified_blob("classroom_photos/photos/cp-1/a.jpg", &cp1_sha, cp1_bytes)
        .expect("install cp-1 blob on mac");

    mac.conn
        .execute_batch(&format!(
            "INSERT INTO classes (id, name, academic_year, coverage_radar_target, archived, created_at, updated_at)
             VALUES ('cls-1', 'K2 Bears', '2026-27', 3, 0, '2026-03-01T00:00:00Z', '2026-03-01T00:00:00Z');
             INSERT INTO students (id, class_id, full_name, short_name, aliases_json, pronouns, avatar_color, avatar_relative_path, avatar_sha256, active, face_consent, created_at, updated_at)
             VALUES
                ('stu-keep', 'cls-1', 'Maya Lin', 'Maya', '[]', NULL, 'coral', NULL, NULL, 1, 1, '2026-03-01T00:00:00Z', '2026-03-01T00:00:00Z'),
                ('stu-del', 'cls-1', 'Leo Park', 'Leo', '[]', NULL, 'blue', NULL, NULL, 1, 1, '2026-03-01T00:00:00Z', '2026-03-01T00:00:00Z');
             INSERT INTO semesters (id, name, start_date, end_date, archived, created_at, updated_at)
             VALUES ('sem-1', '2026-27 Fall', '2026-09-01', '2027-01-31', 0, '2026-03-01T00:00:00Z', '2026-03-01T00:00:00Z');
             INSERT INTO photo_activities (id, class_id, semester_id, name, description, cover_relative_path, cover_sha256, activity_date, category, created_at, updated_at)
             VALUES ('pa-del', 'cls-1', 'sem-1', 'Field Trip', NULL, NULL, NULL, '2026-03-10', 'ib', '2026-03-01T00:00:00Z', '2026-03-01T00:00:00Z');
             INSERT INTO activity_rosters (activity_id, student_id, photo_count)
             VALUES ('pa-del', 'stu-keep', 1), ('pa-del', 'stu-del', 2);
             INSERT INTO classroom_photos (id, activity_id, relative_path, content_sha256, size_bytes, original_filename, captured_at, created_at, updated_at)
             VALUES ('cp-1', 'pa-del', 'classroom_photos/photos/cp-1/a.jpg', '{cp1_sha}', {}, 'a.jpg', NULL, '2026-03-01T00:00:00Z', '2026-03-01T00:00:00Z');
             INSERT INTO photo_tags (photo_id, student_id, source, face_box_x, face_box_y, face_box_w, face_box_h, created_at, updated_at)
             VALUES ('cp-1', 'stu-del', 'manual', NULL, NULL, NULL, NULL, '2026-03-01T00:00:00Z', '2026-03-01T00:00:00Z');
             INSERT INTO photo_report_selections (student_id, photo_id, created_at)
             VALUES ('stu-del', 'cp-1', '2026-03-01T00:00:00Z');
             INSERT INTO photo_report_done (student_id, semester_id, signed_off_at)
             VALUES ('stu-del', 'sem-1', '2026-03-01T00:00:00Z');",
            cp1_bytes.len()
        ))
        .expect("seed baseline");

    let (mut ios, _) = bootstrap_ios_from_mac(&mut mac, &dir.path().join("Ios"), dir.path());

    // Offline on iPhone (earlier HLC): add a new photo under `pa-del` AND a face rejection for `stu-del`.
    ios.conn
        .execute_batch(
            "INSERT INTO classroom_photos (id, activity_id, relative_path, content_sha256, size_bytes, original_filename, captured_at, created_at, updated_at)
             VALUES ('cp-ios', 'pa-del', 'classroom_photos/photos/cp-ios/b.jpg', 'abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789', 700, 'b.jpg', NULL, '2026-03-02T09:00:00Z', '2026-03-02T09:00:00Z');
             INSERT INTO face_rejections (id, photo_id, student_id, box_x, box_y, box_w, box_h, created_at)
             VALUES ('fj-orphan', 'cp-ios', 'stu-del', 0.1, 0.1, 0.2, 0.2, '2026-03-02T09:00:00Z');",
        )
        .expect("ios offline writes");

    // Advance Mac HLC strictly ahead so Mac's deletes win delete-vs-edit and orphan FK guard drops `fj-orphan`.
    let ios_hlc = crate::vault::sync::HlcTimestamp::parse(&ios.sync_meta().unwrap().last_hlc).unwrap();
    let ahead_mac = crate::vault::sync::HlcTimestamp::new(
        ios_hlc.wall_ms + 5_000,
        0,
        &mac.sync_meta().unwrap().device_id,
    )
    .unwrap();
    mac.conn
        .execute(
            "UPDATE sync_meta SET last_hlc = ?1 WHERE id = 1",
            params![ahead_mac.to_string()],
        )
        .expect("advance mac hlc");

    // Offline on Mac: delete `pa-del` (ON DELETE SET NULL on classroom_photos, CASCADE on activity_rosters)
    // and delete `stu-del` (CASCADE on photo_tags, photo_report_selections, photo_report_done).
    mac.conn
        .execute_batch(
            "DELETE FROM photo_activities WHERE id = 'pa-del';
             DELETE FROM students WHERE id = 'stu-del';",
        )
        .expect("mac deletes");

    sync_pair(&mut mac, &mut ios);

    for (label, vault) in [("mac", &mac), ("ios", &ios)] {
        // Both `cp-1` and `cp-ios` survive as Unassigned (`activity_id IS NULL`)!
        let photos: Vec<(String, Option<String>)> = vault
            .conn
            .prepare("SELECT id, activity_id FROM classroom_photos ORDER BY id")
            .unwrap()
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        assert_eq!(
            photos,
            vec![
                ("cp-1".to_string(), None),
                ("cp-ios".to_string(), None),
            ],
            "{label} classroom_photos must survive as unassigned after activity delete"
        );

        // `stu-del` and all its cascaded children + orphan `fj-orphan` must be absent.
        let count_for = |table: &str, where_clause: &str| -> i64 {
            vault
                .conn
                .query_row(
                    &format!("SELECT COUNT(*) FROM {table} WHERE {where_clause}"),
                    [],
                    |r| r.get(0),
                )
                .unwrap()
        };
        assert_eq!(count_for("students", "id = 'stu-del'"), 0, "{label} stu-del");
        assert_eq!(count_for("activity_rosters", "activity_id = 'pa-del'"), 0, "{label} rosters");
        assert_eq!(count_for("photo_tags", "student_id = 'stu-del'"), 0, "{label} photo_tags");
        assert_eq!(count_for("face_rejections", "id = 'fj-orphan'"), 0, "{label} orphan rejection");
        assert_eq!(count_for("photo_report_selections", "student_id = 'stu-del'"), 0, "{label} selections");
        assert_eq!(count_for("photo_report_done", "student_id = 'stu-del'"), 0, "{label} done");
    }

    // Also verify `scrub_dangling_foreign_keys` nullifies an incoming `classroom_photos.activity_id`
    // pointing to an unknown/missing `photo_activities` row without failing `PRAGMA foreign_key_check`.
    let dangling_op = crate::vault::sync::SyncOutboxEntry {
        seq: 9999,
        table_name: "classroom_photos".to_string(),
        pk_json: r#"{"id":"cp-dangling"}"#.to_string(),
        op: "insert".to_string(),
        row_json: Some(
            r#"{"id":"cp-dangling","activity_id":"pa-never-existed","relative_path":"classroom_photos/photos/cp-dangling/c.jpg","content_sha256":"1111111111111111111111111111111111111111111111111111111111111111","size_bytes":123,"original_filename":"c.jpg","captured_at":null,"created_at":"2026-03-03T00:00:00Z","updated_at":"2026-03-03T00:00:00Z"}"#
                .to_string(),
        ),
        hlc: "ffffffff00000010-0000-peer".to_string(),
    };
    mac.apply_remote_ops(
        &RemoteApplyContext {
            peer_device_id: "peer".to_string(),
            peer_device_name: "iPhone".to_string(),
            local_device_name: "MacBook".to_string(),
            local_pushed_seq_watermark: Some(0),
        },
        &[dangling_op],
    )
    .expect("dangling classroom_photos.activity_id must scrub to NULL cleanly");
    let scrubbed_activity: Option<String> = mac
        .conn
        .query_row(
            "SELECT activity_id FROM classroom_photos WHERE id = 'cp-dangling'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(scrubbed_activity, None);
    assert_foreign_keys_clean(&mac);
}

#[test]
fn classroom_hub_two_vault_blob_sync_tamper_rejection_and_trash_vs_permanent_unlink() {
    let dir = TempDir::new().expect("temp dir");
    let mac_root = dir.path().join("Mac");
    let ios_root = dir.path().join("Ios");
    let mac_trash = Arc::new(FakeTrashAdapter::default());

    let mut mac = Vault::create(&mac_root)
        .expect("mac")
        .with_trash_adapter(mac_trash.clone());

    // Seed baseline class, semester, two students (each with managed avatar + enrolment),
    // one activity (with managed cover), and two classroom photos.
    mac.conn
        .execute_batch(
            "INSERT INTO classes (id, name, academic_year, coverage_radar_target, archived, created_at, updated_at)
             VALUES ('cls-1', 'K2 Bears', '2026-27', 3, 0, '2026-09-01T00:00:00Z', '2026-09-01T00:00:00Z');
             INSERT INTO semesters (id, name, start_date, end_date, archived, created_at, updated_at)
             VALUES ('sem-1', '2026-27 Fall', '2026-09-01', '2027-01-31', 0, '2026-09-01T00:00:00Z', '2026-09-01T00:00:00Z');",
        )
        .expect("seed class/semester");

    let (avatar1, ()) = mac
        .write_and_verify_classroom_media_bytes_with_rollback(
            "mia_v1.png",
            b"mia-avatar-v1",
            crate::vault::ClassroomMediaTarget::Avatar {
                student_id: "stu-1".to_string(),
                token: "tok-v1".to_string(),
            },
            |v, m| {
                v.conn.execute(
                    "INSERT INTO students (id, class_id, full_name, short_name, aliases_json, pronouns, avatar_color, avatar_relative_path, avatar_sha256, active, face_consent, created_at, updated_at)
                     VALUES ('stu-1', 'cls-1', 'Mia Chen', 'Mia', '[]', NULL, 'blue', ?1, ?2, 1, 1, '2026-09-01T00:00:00Z', '2026-09-01T00:00:00Z')",
                    params![m.relative_path, m.sha256],
                )?;
                Ok(())
            },
        )
        .expect("stage stu-1 avatar");

    let (avatar2, ()) = mac
        .write_and_verify_classroom_media_bytes_with_rollback(
            "leo_v1.png",
            b"leo-avatar-v1",
            crate::vault::ClassroomMediaTarget::Avatar {
                student_id: "stu-2".to_string(),
                token: "tok-leo".to_string(),
            },
            |v, m| {
                v.conn.execute(
                    "INSERT INTO students (id, class_id, full_name, short_name, aliases_json, pronouns, avatar_color, avatar_relative_path, avatar_sha256, active, face_consent, created_at, updated_at)
                     VALUES ('stu-2', 'cls-1', 'Leo Park', 'Leo', '[]', NULL, 'green', ?1, ?2, 1, 1, '2026-09-01T00:00:00Z', '2026-09-01T00:00:00Z')",
                    params![m.relative_path, m.sha256],
                )?;
                Ok(())
            },
        )
        .expect("stage stu-2 avatar");

    let (cover1, ()) = mac
        .write_and_verify_classroom_media_bytes_with_rollback(
            "autumn_cover.webp",
            b"autumn-cover-bytes",
            crate::vault::ClassroomMediaTarget::Cover {
                activity_id: "act-1".to_string(),
                token: "tok-cov".to_string(),
            },
            |v, m| {
                v.conn.execute(
                    "INSERT INTO photo_activities (id, class_id, semester_id, name, description, cover_relative_path, cover_sha256, activity_date, category, created_at, updated_at)
                     VALUES ('act-1', 'cls-1', 'sem-1', 'Autumn Walk', NULL, ?1, ?2, '2026-10-05', 'ib', '2026-10-05T00:00:00Z', '2026-10-05T00:00:00Z')",
                    params![m.relative_path, m.sha256],
                )?;
                Ok(())
            },
        )
        .expect("stage act-1 cover");

    let (photo_del, ()) = mac
        .write_and_verify_classroom_media_bytes_with_rollback(
            "delete_me.jpg",
            b"photo-to-delete",
            crate::vault::ClassroomMediaTarget::Photo {
                photo_id: "ph-del".to_string(),
            },
            |v, m| {
                v.conn.execute(
                    "INSERT INTO classroom_photos (id, activity_id, relative_path, content_sha256, size_bytes, original_filename, captured_at, created_at, updated_at)
                     VALUES ('ph-del', 'act-1', ?1, ?2, ?3, 'delete_me.jpg', NULL, '2026-10-05T00:00:00Z', '2026-10-05T00:00:00Z')",
                    params![m.relative_path, m.sha256, m.size_bytes],
                )?;
                Ok(())
            },
        )
        .expect("stage ph-del");

    let (photo_keep, ()) = mac
        .write_and_verify_classroom_media_bytes_with_rollback(
            "keep_unassigned.jpg",
            b"photo-survives-activity-delete",
            crate::vault::ClassroomMediaTarget::Photo {
                photo_id: "ph-keep".to_string(),
            },
            |v, m| {
                v.conn.execute(
                    "INSERT INTO classroom_photos (id, activity_id, relative_path, content_sha256, size_bytes, original_filename, captured_at, created_at, updated_at)
                     VALUES ('ph-keep', 'act-1', ?1, ?2, ?3, 'keep_unassigned.jpg', NULL, '2026-10-05T00:00:00Z', '2026-10-05T00:00:00Z')",
                    params![m.relative_path, m.sha256, m.size_bytes],
                )?;
                Ok(())
            },
        )
        .expect("stage ph-keep");

    let (enrol1, ()) = mac
        .write_and_verify_classroom_media_bytes_with_rollback(
            "mia_enrol.jpg",
            b"mia-biometric-crop",
            crate::vault::ClassroomMediaTarget::Enrolment {
                face_ref_id: "fr-mia".to_string(),
            },
            |v, m| {
                v.conn.execute(
                    "INSERT INTO face_references (id, student_id, photo_id, enrolment_relative_path, enrolment_sha256, enrolment_size_bytes, box_x, box_y, box_w, box_h, added_at)
                     VALUES ('fr-mia', 'stu-1', NULL, ?1, ?2, ?3, 0.1, 0.1, 0.3, 0.3, '2026-10-05T00:00:00Z')",
                    params![m.relative_path, m.sha256, m.size_bytes],
                )?;
                Ok(())
            },
        )
        .expect("stage fr-mia");

    let (enrol2, ()) = mac
        .write_and_verify_classroom_media_bytes_with_rollback(
            "leo_enrol.jpg",
            b"leo-biometric-crop",
            crate::vault::ClassroomMediaTarget::Enrolment {
                face_ref_id: "fr-leo".to_string(),
            },
            |v, m| {
                v.conn.execute(
                    "INSERT INTO face_references (id, student_id, photo_id, enrolment_relative_path, enrolment_sha256, enrolment_size_bytes, box_x, box_y, box_w, box_h, added_at)
                     VALUES ('fr-leo', 'stu-2', NULL, ?1, ?2, ?3, 0.1, 0.1, 0.3, 0.3, '2026-10-05T00:00:00Z')",
                    params![m.relative_path, m.sha256, m.size_bytes],
                )?;
                Ok(())
            },
        )
        .expect("stage fr-leo");

    // 1. Bootstrap iPhone from MacBook — all 7 classroom_photos/ blobs must hydrate cleanly!
    let (mut ios, boot_meta) = bootstrap_ios_from_mac(&mut mac, &ios_root, dir.path());
    assert_eq!(
        boot_meta
            .blobs
            .iter()
            .filter(|b| b.kind == crate::vault::BlobKind::ClassroomPhoto)
            .count(),
        7
    );
    assert!(ios.missing_blob_entries().unwrap().is_empty());
    assert_eq!(
        fs::read(ios_root.join(&photo_del.relative_path)).unwrap(),
        b"photo-to-delete"
    );
    assert_eq!(
        fs::read(ios_root.join(&enrol1.relative_path)).unwrap(),
        b"mia-biometric-crop"
    );

    // 2. Tamper & traversal rejection for BlobKind::ClassroomPhoto on iPhone.
    let bad_sha = compute_bytes_sha256(b"trusted-photo");
    assert!(ios
        .install_verified_blob(
            "classroom_photos/photos/ph-tamper/evil.jpg",
            &bad_sha,
            b"corrupted"
        )
        .is_err());
    assert!(!ios_root
        .join("classroom_photos/photos/ph-tamper/evil.jpg")
        .exists());
    assert!(ios
        .install_verified_blob("classroom_photos/photos/../escape/x.jpg", &bad_sha, b"trusted-photo")
        .is_err());

    // 3. Offline mutations on iPhone:
    //    - Delete `ph-del` -> MacBook must route `delete_me.jpg` to FakeTrashAdapter!
    //    - Delete `act-1` -> MacBook must route `autumn_cover.webp` to FakeTrashAdapter,
    //      while `ph-keep` stays on disk as Unassigned (`activity_id IS NULL`)!
    //    - Delete `fr-mia` enrolment -> MacBook must PERMANENTLY UNLINK `mia_enrol.jpg` (NEVER Trash)!
    //    - Add a new photo `ph-ios` on iPhone -> must sync blob back to MacBook!
    ios.conn
        .execute("DELETE FROM classroom_photos WHERE id = 'ph-del'", [])
        .expect("ios delete ph-del");
    ios.delete_managed_classroom_media(&photo_del.relative_path)
        .expect("ios local trash ph-del");
    ios.conn
        .execute("DELETE FROM photo_activities WHERE id = 'act-1'", [])
        .expect("ios delete act-1");
    ios.delete_managed_classroom_media(&cover1.relative_path)
        .expect("ios local trash cover1");
    ios.conn
        .execute("DELETE FROM face_references WHERE id = 'fr-mia'", [])
        .expect("ios delete fr-mia");
    ios.delete_managed_classroom_media(&enrol1.relative_path)
        .expect("ios local unlink fr-mia");

    let (photo_from_ios, ()) = ios
        .write_and_verify_classroom_media_bytes_with_rollback(
            "from_iphone.jpg",
            b"captured-on-iphone",
            crate::vault::ClassroomMediaTarget::Photo {
                photo_id: "ph-ios".to_string(),
            },
            |v, m| {
                v.conn.execute(
                    "INSERT INTO classroom_photos (id, activity_id, relative_path, content_sha256, size_bytes, original_filename, captured_at, created_at, updated_at)
                     VALUES ('ph-ios', NULL, ?1, ?2, ?3, 'from_iphone.jpg', NULL, '2026-10-06T00:00:00Z', '2026-10-06T00:00:00Z')",
                    params![m.relative_path, m.sha256, m.size_bytes],
                )?;
                Ok(())
            },
        )
        .expect("ios stage ph-ios");

    // 4. Offline mutations on MacBook:
    //    - Replace `stu-1`'s avatar with a new token -> iPhone must pull new avatar & trash old `mia_v1.png`!
    //    - Delete `stu-2` (cascading to `fr-leo`) -> iPhone must trash `leo_v1.png` AND permanently
    //      unlink `leo_enrol.jpg` without EVER placing `leo_enrol.jpg` in iPhone's `.trash/`!
    let (avatar1_v2, ()) = mac
        .write_and_verify_classroom_media_bytes_with_rollback(
            "mia_v2.png",
            b"mia-avatar-v2",
            crate::vault::ClassroomMediaTarget::Avatar {
                student_id: "stu-1".to_string(),
                token: "tok-v2".to_string(),
            },
            |v, m| {
                v.conn.execute(
                    "UPDATE students SET avatar_relative_path = ?1, avatar_sha256 = ?2, updated_at = '2026-10-06T01:00:00Z' WHERE id = 'stu-1'",
                    params![m.relative_path, m.sha256],
                )?;
                Ok(())
            },
        )
        .expect("mac replace stu-1 avatar");
    mac.delete_managed_classroom_media(&avatar1.relative_path)
        .expect("mac trash old mia_v1");

    mac.conn
        .execute("DELETE FROM students WHERE id = 'stu-2'", [])
        .expect("mac delete stu-2");
    mac.delete_managed_classroom_media(&avatar2.relative_path)
        .expect("mac trash leo_v1");
    mac.delete_managed_classroom_media(&enrol2.relative_path)
        .expect("mac unlink leo_enrol");

    // Clear MacBook's FakeTrashAdapter log right before sync so we isolate REMOTE-sync trash calls!
    let mac_trashed_before_sync = mac_trash.recorded_paths().len();
    assert!(mac_trashed_before_sync >= 2);

    let stats = sync_pair(&mut mac, &mut ios);

    // MacBook applied remote deletes of `ph-del` + `act-1` cover (trashed) and `fr-mia` (unlinked)!
    assert_eq!(stats.mac_apply.trashed_classroom_media_files, 2);
    assert_eq!(stats.mac_apply.permanently_unlinked_enrolment_files, 1);
    assert_eq!(stats.blobs_copied_to_mac, 1);
    assert_eq!(
        fs::read(mac_root.join(&photo_from_ios.relative_path)).unwrap(),
        b"captured-on-iphone"
    );

    let mac_remote_trashed = &mac_trash.recorded_paths()[mac_trashed_before_sync..];
    assert!(
        mac_remote_trashed.iter().any(|p| p.ends_with("delete_me.jpg")),
        "MacBook must trash remotely deleted photo; got {mac_remote_trashed:?}"
    );
    assert!(
        mac_remote_trashed
            .iter()
            .any(|p| p.ends_with("autumn_cover.webp")),
        "MacBook must trash remotely deleted activity cover; got {mac_remote_trashed:?}"
    );
    assert!(
        !mac_trash
            .recorded_paths()
            .iter()
            .any(|p| p.to_string_lossy().contains("enrol")),
        "MacBook FakeTrashAdapter must NEVER receive any enrolment face file!"
    );
    assert!(!mac_root.join(&photo_del.relative_path).exists());
    assert!(!mac_root.join(&cover1.relative_path).exists());
    assert!(!mac_root.join(&enrol1.relative_path).exists());
    // Non-destructive activity delete: `ph-keep` file survives untouched on MacBook!
    assert_eq!(
        fs::read(mac_root.join(&photo_keep.relative_path)).unwrap(),
        b"photo-survives-activity-delete"
    );

    // iPhone applied remote avatar replacement (`mia_v1.png` trashed) + `stu-2` delete
    // (`leo_v1.png` trashed, cascaded `leo_enrol.jpg` permanently unlinked, NEVER in `.trash/`)!
    assert_eq!(stats.ios_apply.trashed_classroom_media_files, 2);
    assert_eq!(stats.ios_apply.permanently_unlinked_enrolment_files, 1);
    assert_eq!(stats.blobs_copied_to_ios, 1);
    assert_eq!(
        fs::read(ios_root.join(&avatar1_v2.relative_path)).unwrap(),
        b"mia-avatar-v2"
    );
    assert!(!ios_root.join(&avatar1.relative_path).exists());
    assert!(!ios_root.join(&avatar2.relative_path).exists());
    assert!(!ios_root.join(&enrol2.relative_path).exists());

    let ios_trash_names: Vec<String> = fs::read_dir(ios_root.join(".trash"))
        .expect("read ios .trash")
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    assert!(
        ios_trash_names.iter().any(|n| n.contains("mia_v1")),
        "iPhone .trash/ must contain replaced mia_v1 avatar; got {ios_trash_names:?}"
    );
    assert!(
        ios_trash_names.iter().any(|n| n.contains("leo_v1")),
        "iPhone .trash/ must contain deleted leo_v1 avatar; got {ios_trash_names:?}"
    );
    assert!(
        !ios_trash_names.iter().any(|n| n.contains("enrol")),
        "iPhone .trash/ must NEVER contain enrolment face files; got {ios_trash_names:?}"
    );
    assert!(mac.missing_blob_entries().unwrap().is_empty());
    assert!(ios.missing_blob_entries().unwrap().is_empty());
}

#[test]
fn fieldnotes_domain_ops_converge_across_two_vaults_with_markdown_merges_and_domain_canonicalization() {
    use crate::vault::{
        CollationGroupType, CreateClassInput, CreateCollationGroupInput,
        CreateLearningDomainInput, CreateMonthlyReportInput, CreateObservationInput,
        CreateReportSectionInput, CreateSemesterInput, CreateStudentInput,
        MonthlyReportStatus, QuickCaptureInput, QuickCaptureOutcome, TriageObservationDraft,
        UnsortedNoteSource, UpdateMonthlyReportInput, UpdateObservationInput,
    };

    let dir = TempDir::new().expect("temp dir");
    let mac_root = dir.path().join("MacVault");
    let ios_root = dir.path().join("IosVault");

    let mac_trash = Arc::new(FakeTrashAdapter::default());
    let mut mac = Vault::create(&mac_root)
        .expect("create mac vault")
        .with_trash_adapter(mac_trash);

    // 1. Seed roster, avatar, semester, report section, quick-capture, triage, report & collation on Mac
    let class = mac
        .create_class(CreateClassInput {
            name: "K2 Bears".to_string(),
            academic_year: Some("2026-2027".to_string()),
            coverage_radar_target: Some(2),
        })
        .expect("create class");
    let mia = mac
        .create_student(CreateStudentInput {
            class_id: class.id.clone(),
            full_name: "Mia Chen".to_string(),
            short_name: "Mia".to_string(),
            aliases: vec!["Mimi".to_string()],
            pronouns: Some("she/her".to_string()),
            avatar_color: Some("emerald".to_string()),
            face_consent: Some(false),
        })
        .expect("create Mia");
    let mia = mac
        .set_student_avatar_from_bytes(&mia.id, "mia.png", b"mia-avatar-bytes")
        .expect("set avatar");
    let sem = mac
        .create_semester(CreateSemesterInput {
            name: "2026-27 Fall".to_string(),
            start_date: Some("2026-09-01".to_string()),
            end_date: Some("2027-01-20".to_string()),
        })
        .expect("create semester");

    let social = mac
        .list_learning_domains()
        .expect("domains")
        .into_iter()
        .find(|d| d.name == "Social")
        .expect("Social domain");
    let section = mac
        .create_report_section(CreateReportSectionInput {
            class_id: class.id.clone(),
            name: "Social Skills".to_string(),
            sort_order: Some(0),
            domain_ids: vec![social.id.clone()],
        })
        .expect("create report section");

    let obs = match mac
        .capture_quick_note(QuickCaptureInput {
            class_id: class.id.clone(),
            raw_text: "@Mimi \"I helped Leo find his puzzle piece!\" #social".to_string(),
            source: UnsortedNoteSource::QuickCapture,
            is_quote: true,
            is_milestone: true,
            starred: true,
            context_text: Some("Morning center".to_string()),
            observed_at: Some("2026-10-05T09:00:00Z".to_string()),
        })
        .expect("quick capture")
    {
        QuickCaptureOutcome::CreatedObservation { observation, .. } => observation,
        other => panic!("expected CreatedObservation, got {other:?}"),
    };

    let pending = match mac
        .capture_quick_note(QuickCaptureInput {
            class_id: class.id.clone(),
            raw_text: "Unattributed circle time note".to_string(),
            source: UnsortedNoteSource::ManualPaste,
            observed_at: Some("2026-10-06T09:00:00Z".to_string()),
            ..Default::default()
        })
        .expect("capture unsorted")
    {
        QuickCaptureOutcome::CreatedUnsortedNote { unsorted_note, .. } => unsorted_note,
        other => panic!("expected CreatedUnsortedNote, got {other:?}"),
    };
    let triaged = mac
        .triage_unsorted_note(
            &pending.id,
            vec![TriageObservationDraft {
                raw_text: "Mia led the morning greeting song.".to_string(),
                student_ids: vec![mia.id.clone()],
                domain_ids: vec![social.id.clone()],
                observed_at: Some("2026-10-06T09:15:00Z".to_string()),
                ..Default::default()
            }],
        )
        .expect("triage unsorted note");
    assert_eq!(triaged.len(), 1);

    let report = mac
        .create_monthly_report(CreateMonthlyReportInput {
            class_id: class.id.clone(),
            student_id: mia.id.clone(),
            period_start: "2026-10-01".to_string(),
            period_end: "2026-10-30".to_string(),
            period_label: Some("October 2026".to_string()),
            status: Some(MonthlyReportStatus::Draft),
            draft_text: Some("Initial October narrative.".to_string()),
            teacher_edited: Some(true),
            used_observation_ids: vec![obs.id.clone(), triaged[0].id.clone()],
        })
        .expect("create monthly report");
    let group = mac
        .create_collation_group(CreateCollationGroupInput {
            monthly_report_id: report.id.clone(),
            group_type: CollationGroupType::Progression,
            summary_text: Some("Growing leadership in morning routines.".to_string()),
            teacher_edited: Some(false),
            observation_ids: vec![obs.id.clone(), triaged[0].id.clone()],
        })
        .expect("create collation group");
    mac.set_collation_observation_override(&report.id, &triaged[0].id, true)
        .expect("set unfold override");

    // 2. Bootstrap iPhone from MacBook and verify full state & avatar blob converged
    let snap_db_path = dir.path().join("bootstrap.db");
    let bootstrap_snap = mac
        .create_bootstrap_snapshot(&snap_db_path)
        .expect("bootstrap snapshot");
    let ios_trash = Arc::new(SoftDeleteTrashAdapter::for_vault(&ios_root));
    let mut ios = install_bootstrap_snapshot_with_trash(
        &ios_root,
        &snap_db_path,
        &bootstrap_snap.source_device_id,
        "MacBook",
        bootstrap_snap.outbox_seq,
        ios_trash,
    )
    .expect("install bootstrap");
    let sync0 = sync_pair(&mut mac, &mut ios);
    assert_eq!(sync0.blobs_copied_to_ios, 1);
    assert!(ios.missing_blob_entries().unwrap().is_empty());
    assert_eq!(
        fs::read(ios_root.join(mia.avatar_relative_path.as_ref().unwrap())).unwrap(),
        b"mia-avatar-bytes"
    );
    assert_eq!(ios.get_semester(&sem.id).expect("ios sem").name, "2026-27 Fall");
    assert_eq!(
        ios.list_collation_groups(&report.id)
            .expect("ios groups")
            .len(),
        1
    );
    assert_eq!(
        ios.list_collation_observation_overrides(&report.id)
            .expect("ios overrides"),
        vec![triaged[0].id.clone()]
    );
    assert_eq!(
        ios.list_used_quote_observation_ids(&mia.id, None)
            .expect("ios used quotes"),
        vec![obs.id.clone()]
    );
    assert_eq!(
        ios.suggest_next_report_period_start(&mia.id)
            .expect("ios next start"),
        Some("2026-10-31".to_string())
    );
    let ios_radar = ios
        .get_class_coverage_radar(&class.id, "2026-10-01", "2026-10-31", false)
        .expect("ios radar");
    assert_eq!(ios_radar.students[0].observation_count, 2);
    assert!(!ios_radar.students[0].below_target);

    // 3. Concurrent offline edits on Mac & iPhone:
    //    - Observation raw_text Markdown merge
    //    - MonthlyReport draft_text Markdown merge
    //    - Offline duplicate LearningDomain ("Fine Motor" vs "fine motor") canonicalization
    mac.update_observation(UpdateObservationInput {
        id: obs.id.clone(),
        raw_text: Some("Mac edit: Mia helped Leo find the puzzle piece.".to_string()),
        ..Default::default()
    })
    .expect("mac update obs");
    ios.update_observation(UpdateObservationInput {
        id: obs.id.clone(),
        raw_text: Some("iPhone edit: Mia shared the puzzle tray with Leo.".to_string()),
        ..Default::default()
    })
    .expect("ios update obs");

    mac.update_monthly_report(UpdateMonthlyReportInput {
        id: report.id.clone(),
        draft_text: Some("Mac narrative: Mia thrives in collaborative play.".to_string()),
        ..Default::default()
    })
    .expect("mac update report");
    ios.update_monthly_report(UpdateMonthlyReportInput {
        id: report.id.clone(),
        draft_text: Some("iPhone narrative: Mia leads circle time confidently.".to_string()),
        ..Default::default()
    })
    .expect("ios update report");

    let mac_fm = mac
        .create_learning_domain(CreateLearningDomainInput {
            name: "Fine Motor".to_string(),
            color_token: Some("teal".to_string()),
            include_in_planning: None,
        })
        .expect("mac create Fine Motor");
    let ios_fm = ios
        .create_learning_domain(CreateLearningDomainInput {
            name: "fine motor".to_string(),
            color_token: Some("cyan".to_string()),
            include_in_planning: None,
        })
        .expect("ios create fine motor");
    let expected_winner_id = if mac_fm.id < ios_fm.id {
        mac_fm.id.clone()
    } else {
        ios_fm.id.clone()
    };

    let mac_fm_obs = mac
        .create_observation(CreateObservationInput {
            class_id: class.id.clone(),
            raw_text: "Used tweezers cleanly.".to_string(),
            student_ids: vec![mia.id.clone()],
            domain_ids: vec![mac_fm.id.clone()],
            observed_at: Some("2026-10-20T09:00:00Z".to_string()),
            ..Default::default()
        })
        .expect("mac fm obs");
    let ios_fm_obs = ios
        .create_observation(CreateObservationInput {
            class_id: class.id.clone(),
            raw_text: "Cut paper along curved lines.".to_string(),
            student_ids: vec![mia.id.clone()],
            domain_ids: vec![ios_fm.id.clone()],
            observed_at: Some("2026-10-21T09:00:00Z".to_string()),
            ..Default::default()
        })
        .expect("ios fm obs");
    ios.set_report_section_domains(&section.id, &[social.id.clone(), ios_fm.id.clone()])
        .expect("ios map section to ios_fm");

    // Bidirectional sync + follow-up pass to confirm zero echo loops
    let _ = sync_pair(&mut mac, &mut ios);
    let settle = sync_pair(&mut mac, &mut ios);
    assert_eq!(settle.mac_ops_sent, 0, "expected converged Mac outbox");
    assert_eq!(settle.ios_ops_sent, 0, "expected converged iPhone outbox");

    // Verify Markdown conflict merges converged identically on both peers
    let mac_obs = mac.get_observation(&obs.id).expect("mac obs");
    let ios_obs = ios.get_observation(&obs.id).expect("ios obs");
    assert_eq!(mac_obs.raw_text, ios_obs.raw_text);
    assert!(mac_obs.raw_text.contains("--- Sync Conflict ("));
    assert!(mac_obs.raw_text.contains("Mac edit:"));
    assert!(mac_obs.raw_text.contains("iPhone edit:"));

    let mac_rep = mac.get_monthly_report(&report.id).expect("mac report");
    let ios_rep = ios.get_monthly_report(&report.id).expect("ios report");
    assert_eq!(mac_rep.draft_text, ios_rep.draft_text);
    assert!(mac_rep.draft_text.contains("--- Sync Conflict ("));
    assert!(mac_rep.draft_text.contains("Mac narrative:"));
    assert!(mac_rep.draft_text.contains("iPhone narrative:"));

    // Verify duplicate learning domain canonicalized to smallest UUID and remapped all links
    let mac_domains = mac.list_learning_domains().expect("mac domains");
    let ios_domains = ios.list_learning_domains().expect("ios domains");
    assert_eq!(mac_domains.len(), 7, "6 starters + 1 canonical Fine Motor");
    assert_eq!(ios_domains.len(), 7, "6 starters + 1 canonical Fine Motor");
    assert_eq!(
        mac.get_observation(&mac_fm_obs.id).unwrap().domain_ids,
        vec![expected_winner_id.clone()]
    );
    assert_eq!(
        mac.get_observation(&ios_fm_obs.id).unwrap().domain_ids,
        vec![expected_winner_id.clone()]
    );
    assert_eq!(
        ios.get_observation(&mac_fm_obs.id).unwrap().domain_ids,
        vec![expected_winner_id.clone()]
    );
    assert_eq!(
        ios.get_observation(&ios_fm_obs.id).unwrap().domain_ids,
        vec![expected_winner_id.clone()]
    );
    assert!(mac
        .get_report_section(&section.id)
        .unwrap()
        .domain_ids
        .contains(&expected_winner_id));
    assert!(ios
        .get_report_section(&section.id)
        .unwrap()
        .domain_ids
        .contains(&expected_winner_id));
    assert_eq!(
        mac.get_collation_group(&group.id).unwrap().observation_ids,
        ios.get_collation_group(&group.id).unwrap().observation_ids
    );
}

#[test]
fn photo_coverage_domain_ops_reports_gallery_and_forget_face_data_converge_across_peers() {
    use crate::vault::{
        ActivityCategory, AddFaceDismissalInput, AddFaceRejectionInput, AddPhotoFaceReferenceInput,
        CreateClassInput, CreatePhotoActivityInput, CreateSemesterInput, CreateStudentInput,
        ImportClassroomPhotoBytesInput, NormalizedFaceBox, PhotoReportStatus, PhotoTagSource,
        SelectPhotoForReportInput, UpsertPhotoTagInput,
    };

    let dir = TempDir::new().expect("temp dir");
    let mac_root = dir.path().join("MacVault");
    let ios_root = dir.path().join("IosVault");
    let mac_trash = Arc::new(FakeTrashAdapter::default());
    let ios_trash = Arc::new(FakeTrashAdapter::default());

    let mut mac = Vault::create(&mac_root)
        .expect("mac vault")
        .with_trash_adapter(mac_trash.clone());

    // 1. Seed Photo Coverage workflow on MacBook.
    let class = mac
        .create_class(CreateClassInput {
            name: "K2 Bears".to_string(),
            academic_year: Some("2026-27".to_string()),
            ..Default::default()
        })
        .expect("class");
    let sem = mac
        .create_semester(CreateSemesterInput {
            name: "2026-27 Fall".to_string(),
            start_date: Some("2026-09-01".to_string()),
            end_date: Some("2027-01-31".to_string()),
        })
        .expect("sem");
    let mia = mac
        .create_student(CreateStudentInput {
            class_id: class.id.clone(),
            full_name: "Mia Chen".to_string(),
            short_name: "Mia".to_string(),
            face_consent: Some(true),
            ..Default::default()
        })
        .expect("mia");
    let leo = mac
        .create_student(CreateStudentInput {
            class_id: class.id.clone(),
            full_name: "Leo Park".to_string(),
            short_name: "Leo".to_string(),
            face_consent: Some(true),
            ..Default::default()
        })
        .expect("leo");

    let eng = mac
        .create_photo_activity(CreatePhotoActivityInput {
            class_id: class.id.clone(),
            semester_id: sem.id.clone(),
            name: "Story Circle".to_string(),
            activity_date: "2026-10-01".to_string(),
            category: Some(ActivityCategory::English),
            ..Default::default()
        })
        .expect("eng");
    let eng = mac
        .set_photo_activity_cover_from_bytes(&eng.id, "story_cover.jpg", b"story-cover-bytes")
        .expect("eng cover");
    let ib = mac
        .create_photo_activity(CreatePhotoActivityInput {
            class_id: class.id.clone(),
            semester_id: sem.id.clone(),
            name: "Sink or Float".to_string(),
            activity_date: "2026-10-03".to_string(),
            category: Some(ActivityCategory::Ib),
            ..Default::default()
        })
        .expect("ib");
    let art = mac
        .create_photo_activity(CreatePhotoActivityInput {
            class_id: class.id.clone(),
            semester_id: sem.id.clone(),
            name: "Leaf Prints".to_string(),
            activity_date: "2026-10-05".to_string(),
            category: Some(ActivityCategory::Art),
            ..Default::default()
        })
        .expect("art");
    let art = mac
        .set_photo_activity_cover_from_bytes(&art.id, "leaf_cover.jpg", b"leaf-cover-bytes")
        .expect("art cover");
    let art_cover_rel = art.cover_relative_path.clone().expect("art cover rel");

    let e1 = mac
        .import_classroom_photo_from_bytes(ImportClassroomPhotoBytesInput {
            filename: "e1.jpg".to_string(),
            bytes: b"eng-photo-1".to_vec(),
            activity_id: Some(eng.id.clone()),
            captured_at: Some("2026-10-01T09:00:00Z".to_string()),
        })
        .expect("e1");
    let e2 = mac
        .import_classroom_photo_from_bytes(ImportClassroomPhotoBytesInput {
            filename: "e2.jpg".to_string(),
            bytes: b"eng-photo-2".to_vec(),
            activity_id: Some(eng.id.clone()),
            captured_at: Some("2026-10-01T09:05:00Z".to_string()),
        })
        .expect("e2");
    let i1 = mac
        .import_classroom_photo_from_bytes(ImportClassroomPhotoBytesInput {
            filename: "i1.jpg".to_string(),
            bytes: b"ib-photo-1".to_vec(),
            activity_id: Some(ib.id.clone()),
            captured_at: None,
        })
        .expect("i1");
    let i2 = mac
        .import_classroom_photo_from_bytes(ImportClassroomPhotoBytesInput {
            filename: "i2.jpg".to_string(),
            bytes: b"ib-photo-2".to_vec(),
            activity_id: Some(ib.id.clone()),
            captured_at: None,
        })
        .expect("i2");
    let a1 = mac
        .import_classroom_photo_from_bytes(ImportClassroomPhotoBytesInput {
            filename: "a1.jpg".to_string(),
            bytes: b"art-photo-1".to_vec(),
            activity_id: Some(art.id.clone()),
            captured_at: None,
        })
        .expect("a1");
    let a2 = mac
        .import_classroom_photo_from_bytes(ImportClassroomPhotoBytesInput {
            filename: "a2.jpg".to_string(),
            bytes: b"art-photo-2".to_vec(),
            activity_id: Some(art.id.clone()),
            captured_at: None,
        })
        .expect("a2");
    let u1 = mac
        .import_classroom_photo_from_bytes(ImportClassroomPhotoBytesInput {
            filename: "u1.jpg".to_string(),
            bytes: b"unassigned-delete-me".to_vec(),
            activity_id: None,
            captured_at: None,
        })
        .expect("u1");

    // Tags (face-bound + manual), manual counts & upward-only Sync count.
    mac.upsert_photo_tag(UpsertPhotoTagInput {
        photo_id: e1.id.clone(),
        student_id: mia.id.clone(),
        source: PhotoTagSource::FaceChip,
        face_box: Some(NormalizedFaceBox::new(0.1, 0.2, 0.2, 0.25)),
    })
    .expect("tag mia e1");
    mac.upsert_photo_tag(UpsertPhotoTagInput {
        photo_id: e2.id.clone(),
        student_id: mia.id.clone(),
        source: PhotoTagSource::Manual,
        face_box: None,
    })
    .expect("tag mia e2");
    mac.upsert_photo_tag(UpsertPhotoTagInput {
        photo_id: i1.id.clone(),
        student_id: mia.id.clone(),
        source: PhotoTagSource::Backfill,
        face_box: Some(NormalizedFaceBox::new(0.3, 0.15, 0.2, 0.2)),
    })
    .expect("tag mia i1");
    mac.upsert_photo_tag(UpsertPhotoTagInput {
        photo_id: e1.id.clone(),
        student_id: leo.id.clone(),
        source: PhotoTagSource::ReviewQueue,
        face_box: Some(NormalizedFaceBox::new(0.55, 0.2, 0.2, 0.25)),
    })
    .expect("tag leo e1");

    mac.set_photo_count(&eng.id, &mia.id, 4)
        .expect("set eng mia 4");
    mac.apply_tag_counts(&eng.id).expect("sync eng");
    mac.apply_tag_counts(&ib.id).expect("sync ib");

    // Semester report selections + Done sign-off for Mia.
    for pid in [&e1.id, &e2.id, &i1.id, &i2.id] {
        mac.select_photo_for_report(SelectPhotoForReportInput {
            student_id: mia.id.clone(),
            photo_id: pid.clone(),
            confirm_fourth_photo: false,
        })
        .expect("select report photo");
    }
    mac.set_photo_report_done(&mia.id, &sem.id, true)
        .expect("mia report done");

    // Reference Gallery (photo-backed + managed enrolment images) + rejections & dismissals.
    let _mia_photo_ref = mac
        .add_photo_face_reference(AddPhotoFaceReferenceInput {
            student_id: mia.id.clone(),
            photo_id: e1.id.clone(),
            face_box: NormalizedFaceBox::new(0.1, 0.2, 0.2, 0.25),
        })
        .expect("mia photo ref");
    let mia_enrol = mac
        .add_enrolment_face_reference_from_bytes(
            &mia.id,
            "mia_enrol.jpg",
            b"mia-enrolment-bytes",
            NormalizedFaceBox::new(0.1, 0.1, 0.6, 0.6),
        )
        .expect("mia enrol");
    let mia_enrol_rel = mia_enrol.enrolment_relative_path.clone().expect("mia enrol rel");
    let leo_enrol = mac
        .add_enrolment_face_reference_from_bytes(
            &leo.id,
            "leo_enrol.jpg",
            b"leo-enrolment-bytes",
            NormalizedFaceBox::new(0.1, 0.1, 0.6, 0.6),
        )
        .expect("leo enrol");
    let leo_enrol_rel = leo_enrol.enrolment_relative_path.clone().expect("leo enrol rel");

    mac.add_face_rejection(AddFaceRejectionInput {
        photo_id: e1.id.clone(),
        student_id: leo.id.clone(),
        face_box: NormalizedFaceBox::new(0.1, 0.2, 0.2, 0.25),
    })
    .expect("rejection");
    mac.add_face_dismissal(AddFaceDismissalInput {
        photo_id: e1.id.clone(),
        face_box: NormalizedFaceBox::new(0.75, 0.1, 0.15, 0.2),
    })
    .expect("dismissal");

    // 2. Bootstrap iPhone from MacBook and sync blobs.
    let snap_db_path = dir.path().join("photo_bootstrap.db");
    let bootstrap_snap = mac
        .create_bootstrap_snapshot(&snap_db_path)
        .expect("bootstrap snapshot");
    let mut ios = install_bootstrap_snapshot_with_trash(
        &ios_root,
        &snap_db_path,
        &bootstrap_snap.source_device_id,
        "MacBook",
        bootstrap_snap.outbox_seq,
        ios_trash.clone(),
    )
    .expect("install bootstrap");
    let sync0 = sync_pair(&mut mac, &mut ios);
    assert!(sync0.blobs_copied_to_ios >= 10);
    assert!(ios.missing_blob_entries().unwrap().is_empty());
    assert!(ios_root.join(&mia_enrol_rel).is_file());
    assert!(ios_root.join(&leo_enrol_rel).is_file());
    assert!(ios_root.join(&art_cover_rel).is_file());
    assert!(ios_root.join(eng.cover_relative_path.as_ref().unwrap()).is_file());

    // Verify identical tags, coverage, report selections, references, rejections, dismissals post-bootstrap.
    assert_eq!(
        mac.list_photo_tags_for_activity(&eng.id).unwrap(),
        ios.list_photo_tags_for_activity(&eng.id).unwrap()
    );
    assert_eq!(
        mac.get_semester_coverage(&class.id, &sem.id).unwrap(),
        ios.get_semester_coverage(&class.id, &sem.id).unwrap()
    );
    assert_eq!(
        mac.get_student_semester_photo_report(&mia.id, &sem.id).unwrap(),
        ios.get_student_semester_photo_report(&mia.id, &sem.id).unwrap()
    );
    assert_eq!(
        mac.list_face_references_for_class(&class.id).unwrap(),
        ios.list_face_references_for_class(&class.id).unwrap()
    );
    assert_eq!(
        mac.list_face_rejections_for_activity(&eng.id).unwrap(),
        ios.list_face_rejections_for_activity(&eng.id).unwrap()
    );
    assert_eq!(
        mac.list_face_dismissals_for_activity(&eng.id).unwrap(),
        ios.list_face_dismissals_for_activity(&eng.id).unwrap()
    );

    // 3. Offline mutations on BOTH devices:
    //    - iPhone runs Forget face data for Mia AND disables face_consent on Leo.
    //    - Mac moves a1 to Unassigned, deletes `art` activity (non-destructive for a2, trashes art cover),
    //      and deletes u1 (routine photo delete -> Trash).
    let ios_forgot = ios
        .forget_student_face_data(&mia.id)
        .expect("ios forget mia");
    assert_eq!(ios_forgot.permanently_unlinked_enrolment_count, 1);
    assert_eq!(ios_forgot.demoted_tag_count, 2);
    ios.set_student_face_consent(&leo.id, false)
        .expect("ios revoke leo consent");
    assert!(
        ios_trash.recorded_paths().is_empty(),
        "Forget face data & consent revocation on iPhone must NEVER touch TrashAdapter"
    );

    mac.move_classroom_photo(&a1.id, None)
        .expect("mac move a1 unassigned");
    let mac_del_art = mac
        .delete_photo_activity(&art.id)
        .expect("mac delete art activity");
    assert_eq!(mac_del_art.unassigned_photo_count, 1);
    mac.delete_classroom_photo(&u1.id)
        .expect("mac delete u1");

    // 4. Bidirectional sync + settle pass (confirming zero echo loops).
    let _ = sync_pair(&mut mac, &mut ios);
    let settle = sync_pair(&mut mac, &mut ios);
    assert_eq!(settle.mac_ops_sent, 0);
    assert_eq!(settle.ios_ops_sent, 0);

    // 5. Verify ADR-0019 deletion hygiene on BOTH devices:
    //    - Enrolment files are permanently unlinked on BOTH peers and NEVER hit FakeTrashAdapter!
    assert!(!mac_root.join(&mia_enrol_rel).exists());
    assert!(!mac_root.join(&leo_enrol_rel).exists());
    assert!(!ios_root.join(&mia_enrol_rel).exists());
    assert!(!ios_root.join(&leo_enrol_rel).exists());
    assert!(
        !mac_trash
            .recorded_paths()
            .iter()
            .any(|p| p.to_string_lossy().contains("enrolments")),
        "Mac TrashAdapter must NEVER receive enrolment files"
    );
    assert!(
        !ios_trash
            .recorded_paths()
            .iter()
            .any(|p| p.to_string_lossy().contains("enrolments")),
        "iOS TrashAdapter must NEVER receive enrolment files"
    );

    //    - Routine deletes (`u1.jpg` and `leaf_cover.jpg`) DID route to TrashAdapter on BOTH peers!
    assert!(mac_trash.recorded_paths().iter().any(|p| p.ends_with("u1.jpg")));
    assert!(mac_trash
        .recorded_paths()
        .iter()
        .any(|p| p.ends_with("leaf_cover.jpg")));
    assert!(ios_trash.recorded_paths().iter().any(|p| p.ends_with("u1.jpg")));
    assert!(ios_trash
        .recorded_paths()
        .iter()
        .any(|p| p.ends_with("leaf_cover.jpg")));

    //    - Non-destructive activity delete kept a1 & a2 on disk as Unassigned on BOTH peers!
    assert!(mac_root.join(&a1.relative_path).is_file());
    assert!(mac_root.join(&a2.relative_path).is_file());
    assert!(ios_root.join(&a1.relative_path).is_file());
    assert!(ios_root.join(&a2.relative_path).is_file());
    assert_eq!(
        mac.list_unassigned_classroom_photos().unwrap().len(),
        2
    );
    assert_eq!(
        ios.list_unassigned_classroom_photos().unwrap().len(),
        2
    );

    // 6. Verify full converged domain state across Mac & iPhone:
    assert!(mac.list_face_references_for_class(&class.id).unwrap().is_empty());
    assert!(ios.list_face_references_for_class(&class.id).unwrap().is_empty());
    assert!(!mac.get_student(&leo.id).unwrap().face_consent);
    assert!(!ios.get_student(&leo.id).unwrap().face_consent);

    let mac_eng_tags = mac.list_photo_tags_for_activity(&eng.id).unwrap();
    let ios_eng_tags = ios.list_photo_tags_for_activity(&eng.id).unwrap();
    assert_eq!(mac_eng_tags, ios_eng_tags);
    let mac_e1_mia = mac_eng_tags
        .iter()
        .find(|t| t.photo_id == e1.id && t.student_id == mia.id)
        .unwrap();
    assert_eq!(mac_e1_mia.source, PhotoTagSource::WasAFaceTag);
    assert!(mac_e1_mia.face_box.is_none());
    let mac_e2_mia = mac_eng_tags
        .iter()
        .find(|t| t.photo_id == e2.id && t.student_id == mia.id)
        .unwrap();
    assert_eq!(mac_e2_mia.source, PhotoTagSource::Manual);

    assert_eq!(
        mac.get_semester_coverage(&class.id, &sem.id).unwrap(),
        ios.get_semester_coverage(&class.id, &sem.id).unwrap()
    );
    let mac_mia_rep = mac
        .get_student_semester_photo_report(&mia.id, &sem.id)
        .unwrap();
    let ios_mia_rep = ios
        .get_student_semester_photo_report(&mia.id, &sem.id)
        .unwrap();
    assert_eq!(mac_mia_rep, ios_mia_rep);
    assert_eq!(mac_mia_rep.status, PhotoReportStatus::Done);
    assert_eq!(
        mac.list_face_rejections_for_activity(&eng.id).unwrap(),
        ios.list_face_rejections_for_activity(&eng.id).unwrap()
    );
    assert_eq!(
        mac.list_face_dismissals_for_activity(&eng.id).unwrap(),
        ios.list_face_dismissals_for_activity(&eng.id).unwrap()
    );
}

#[test]
fn review_regressions_corrupted_avatar_size_concurrent_consent_revocation_and_domain_rename() {
    use crate::vault::photo_coverage::{
        CreatePhotoActivityInput, ImportClassroomPhotoBytesInput, NormalizedFaceBox,
        PhotoTagSource, UpsertPhotoTagInput,
    };
    use crate::vault::sync::hlc::HlcTimestamp;
    use crate::vault::{
        install_bootstrap_snapshot, CreateClassInput, CreateSemesterInput, CreateStudentInput,
        UpdateStudentInput,
    };

    let dir = tempfile::tempdir().expect("tempdir");
    let mac_root = dir.path().join("mac");
    let ios_root = dir.path().join("ios");
    let mut mac = Vault::create(&mac_root).expect("mac vault");
    let mac_meta = mac.sync_meta().expect("mac meta");
    let snap = dir.path().join("init.db");
    let snap_manifest = mac.create_bootstrap_snapshot(&snap).expect("bootstrap snap");
    let mut ios = install_bootstrap_snapshot(
        &ios_root,
        &snap,
        &mac_meta.device_id,
        "MacBook",
        snap_manifest.outbox_seq,
    )
    .expect("ios vault");

    let class = mac
        .create_class(CreateClassInput {
            name: "Oak".into(),
            academic_year: None,
            coverage_radar_target: None,
        })
        .expect("class");
    let sem = mac
        .create_semester(CreateSemesterInput {
            name: "Fall".into(),
            start_date: Some("2026-09-01".into()),
            end_date: Some("2026-12-15".into()),
        })
        .expect("sem");
    let leo = mac
        .create_student(CreateStudentInput {
            class_id: class.id.clone(),
            full_name: "Leo Chen".into(),
            short_name: "Leo".into(),
            aliases: vec![],
            pronouns: None,
            avatar_color: None,
            face_consent: Some(true),
        })
        .expect("leo");
    // Unconsented student created on Mac -> Spec #16: syncing to iOS must NOT add to face_purge_student_ids.
    let no_consent = mac
        .create_student(CreateStudentInput {
            class_id: class.id.clone(),
            full_name: "Sam Park".into(),
            short_name: "Sam".into(),
            aliases: vec![],
            pronouns: None,
            avatar_color: None,
            face_consent: Some(false),
        })
        .expect("sam");

    // Attach an avatar to Leo on Mac and verify Spec #4 (corrupted local avatar -> size_bytes == 0).
    let leo_with_avatar = mac
        .set_student_avatar_from_bytes(&leo.id, "leo.png", &vec![42u8; 500])
        .expect("set avatar");
    let avatar_rel = leo_with_avatar
        .avatar_relative_path
        .as_ref()
        .expect("avatar rel");
    std::fs::write(mac.root().join(avatar_rel), b"short").expect("corrupt avatar");
    let missing = mac.missing_blob_entries().expect("missing blobs");
    let avatar_missing = missing
        .iter()
        .find(|e| e.relative_path == *avatar_rel)
        .expect("corrupted avatar detected");
    assert_eq!(
        avatar_missing.size_bytes, 0,
        "corrupted local avatar must report size_bytes = 0 for self-healing"
    );
    // Restore valid avatar bytes before syncing.
    std::fs::write(mac.root().join(avatar_rel), vec![42u8; 500]).expect("restore avatar");

    let act = mac
        .create_photo_activity(CreatePhotoActivityInput {
            class_id: class.id.clone(),
            semester_id: sem.id.clone(),
            name: "Garden".into(),
            activity_date: "2026-09-12".into(),
            ..Default::default()
        })
        .expect("act");
    let photo = mac
        .import_classroom_photo_from_bytes(ImportClassroomPhotoBytesInput {
            activity_id: Some(act.id.clone()),
            filename: "g1.jpg".into(),
            bytes: b"garden-photo".to_vec(),
            captured_at: None,
        })
        .expect("photo");

    // Create two pre-existing learning domains for Spec #19.
    mac.conn
        .execute_batch(
            "INSERT INTO learning_domains (id, name, color_token, created_at)
             VALUES ('ld-aaa', 'Alpha', 'blue', '2026-09-01T00:00:00Z'),
                    ('ld-zzz', 'Beta', 'amber', '2026-09-01T00:00:00Z');",
        )
        .expect("insert two domains");

    let initial = sync_pair(&mut mac, &mut ios);
    assert!(
        !initial
            .ios_apply
            .face_purge_student_ids
            .contains(&no_consent.id),
        "newly synced unconsented student must not be added to face_purge_student_ids"
    );

    // Spec #11: Concurrent offline `face_consent = 0` revocation on Mac (higher HLC) vs
    // new enrolment reference + face-bound photo tag on iOS.
    let ios_enrol = ios
        .add_enrolment_face_reference_from_bytes(
            &leo.id,
            "leo_ios.jpg",
            b"ios-enrol-bytes",
            NormalizedFaceBox {
                x: 0.1,
                y: 0.1,
                w: 0.2,
                h: 0.2,
            },
        )
        .expect("ios enrol");
    let ios_enrol_abs = ios
        .root()
        .join(ios_enrol.enrolment_relative_path.as_ref().unwrap());
    assert!(ios_enrol_abs.is_file());
    ios.upsert_photo_tag(UpsertPhotoTagInput {
        photo_id: photo.id.clone(),
        student_id: leo.id.clone(),
        source: PhotoTagSource::FaceChip,
        face_box: Some(NormalizedFaceBox {
            x: 0.1,
            y: 0.1,
            w: 0.2,
            h: 0.2,
        }),
    })
    .expect("ios face tag");

    // Advance Mac HLC above iOS so Mac's revocation wins LWW.
    let ios_hlc = HlcTimestamp::parse(&ios.sync_meta().unwrap().last_hlc).unwrap();
    let ahead_mac = HlcTimestamp {
        wall_ms: ios_hlc.wall_ms + 5000,
        counter: 0,
        device_id: mac.sync_meta().unwrap().device_id,
    };
    mac.conn
        .execute(
            "UPDATE sync_meta SET last_hlc = ?1 WHERE id = 1",
            params![ahead_mac.to_string()],
        )
        .expect("advance mac hlc");
    mac.update_student(UpdateStudentInput {
        id: leo.id.clone(),
        face_consent: Some(false),
        ..Default::default()
    })
    .expect("mac revokes consent");

    // Spec #19: Concurrent rename-into-collision on two pre-existing learning_domains rows.
    mac.conn
        .execute(
            "UPDATE learning_domains SET name = 'MergedDomain' WHERE id = 'ld-aaa'",
            [],
        )
        .expect("mac rename ld-aaa");
    ios.conn
        .execute(
            "UPDATE learning_domains SET name = 'MergedDomain' WHERE id = 'ld-zzz'",
            [],
        )
        .expect("ios rename ld-zzz");

    let _round1 = sync_pair(&mut mac, &mut ios);
    let _round2 = sync_pair(&mut mac, &mut ios);

    // Both peers must have 0 face_references for Leo, unlinked enrolment file on iOS, and
    // demoted `was a face tag` photo tag!
    assert!(mac.list_face_references_for_student(&leo.id).unwrap().is_empty());
    assert!(ios.list_face_references_for_student(&leo.id).unwrap().is_empty());
    assert!(
        !ios_enrol_abs.exists(),
        "concurrently created enrolment file on iOS must be permanently unlinked after consent revocation sync"
    );
    let ios_tags = ios.list_photo_tags_for_photo(&photo.id).unwrap();
    assert_eq!(ios_tags.len(), 1);
    assert_eq!(ios_tags[0].source, PhotoTagSource::WasAFaceTag);
    assert!(ios_tags[0].face_box.is_none());

    // Spec #19: On both peers, `ld-zzz` must be gone and `ld-aaa` must be the canonical winner.
    let mac_domain_ids: Vec<String> = mac
        .list_learning_domains()
        .unwrap()
        .into_iter()
        .filter(|d| d.id == "ld-aaa" || d.id == "ld-zzz")
        .map(|d| d.id)
        .collect();
    let ios_domain_ids: Vec<String> = ios
        .list_learning_domains()
        .unwrap()
        .into_iter()
        .filter(|d| d.id == "ld-aaa" || d.id == "ld-zzz")
        .map(|d| d.id)
        .collect();
    assert_eq!(mac_domain_ids, vec!["ld-aaa"]);
    assert_eq!(ios_domain_ids, vec!["ld-aaa"]);
}

#[test]
fn two_vault_sync_propagates_pruned_classroom_photo_removes_local_file_and_purges_face_cache() {
    use std::sync::{Arc, Mutex};

    use crate::vault::face_cache::{
        DetectedFaceObservation, FaceCache, RecordPhotoAnalysisInput,
    };
    use crate::vault::photo_coverage::{
        ActivityCategory, CreatePhotoActivityInput, ImportClassroomPhotoBytesInput,
        NormalizedFaceBox, PhotoTagSource, SelectPhotoForReportInput, UpsertPhotoTagInput,
    };
    use crate::vault::trash::{SoftDeleteTrashAdapter, VAULT_TRASH_DIRNAME};
    use crate::vault::{
        install_bootstrap_snapshot_with_trash, CreateClassInput, CreateSemesterInput,
        CreateStudentInput,
    };

    let dir = tempfile::tempdir().expect("tempdir");
    let mac_root = dir.path().join("mac");
    let ios_root = dir.path().join("ios");
    let mac2_root = dir.path().join("mac2");

    let mac_trash = Arc::new(FakeTrashAdapter::default());
    let mac2_trash = Arc::new(FakeTrashAdapter::default());
    let mut mac = Vault::create(&mac_root)
        .expect("mac vault")
        .with_trash_adapter(mac_trash.clone());

    let class = mac
        .create_class(CreateClassInput {
            name: "K2 Bears".to_string(),
            ..Default::default()
        })
        .expect("class");
    let sem = mac
        .create_semester(CreateSemesterInput {
            name: "2025-26 Fall".to_string(),
            ..Default::default()
        })
        .expect("sem");
    mac.set_semester_archived(&sem.id, true)
        .expect("archive sem");
    let mia = mac
        .create_student(CreateStudentInput {
            class_id: class.id.clone(),
            full_name: "Mia Chen".to_string(),
            short_name: "Mia".to_string(),
            ..Default::default()
        })
        .expect("mia");
    mac.set_student_face_consent(&mia.id, true)
        .expect("opt in mia");
    let mia_enrol = mac
        .add_enrolment_face_reference_from_bytes(
            &mia.id,
            "mia_enrol.jpg",
            b"mia-enrolment-bytes",
            NormalizedFaceBox::new(0.1, 0.1, 0.4, 0.4),
        )
        .expect("add mia enrolment");
    let act = mac
        .create_photo_activity(CreatePhotoActivityInput {
            class_id: class.id.clone(),
            semester_id: sem.id.clone(),
            name: "Leaf Prints".to_string(),
            activity_date: "2025-10-05".to_string(),
            category: Some(ActivityCategory::Art),
            ..Default::default()
        })
        .expect("act");
    mac.set_photo_count(&act.id, &mia.id, 3)
        .expect("set roster count");

    let photo = mac
        .import_classroom_photo_from_bytes(ImportClassroomPhotoBytesInput {
            filename: "leaf.jpg".to_string(),
            bytes: b"leaf-photo-bytes".to_vec(),
            activity_id: Some(act.id.clone()),
            captured_at: None,
        })
        .expect("import photo");
    mac.upsert_photo_tag(UpsertPhotoTagInput {
        photo_id: photo.id.clone(),
        student_id: mia.id.clone(),
        source: PhotoTagSource::Manual,
        face_box: None,
    })
    .expect("tag photo");
    mac.select_photo_for_report(SelectPhotoForReportInput {
        student_id: mia.id.clone(),
        photo_id: photo.id.clone(),
        confirm_fourth_photo: false,
    })
    .expect("select for report");

    // Bootstrap both a mobile peer (SoftDeleteTrashAdapter) and a desktop peer (FakeTrashAdapter).
    let snap = dir.path().join("boot.db");
    let meta = mac.create_bootstrap_snapshot(&snap).expect("snapshot");
    let mac_meta = mac.sync_meta().expect("mac meta");

    let ios_trash = Arc::new(SoftDeleteTrashAdapter::for_vault(&ios_root));
    let mut ios = install_bootstrap_snapshot_with_trash(
        &ios_root,
        &snap,
        &mac_meta.device_id,
        "MacBook",
        meta.outbox_seq,
        ios_trash,
    )
    .expect("install ios");
    let mut mac2 = install_bootstrap_snapshot_with_trash(
        &mac2_root,
        &snap,
        &mac_meta.device_id,
        "MacBook",
        meta.outbox_seq,
        mac2_trash.clone(),
    )
    .expect("install mac2");

    // Hydrate the photo blob on both peers.
    for peer in [&ios, &mac2] {
        peer.install_verified_blob(
            &photo.relative_path,
            &photo.content_sha256,
            b"leaf-photo-bytes",
        )
        .expect("install photo blob on peer");
    }
    assert!(ios_root.join(&photo.relative_path).is_file());
    assert!(mac2_root.join(&photo.relative_path).is_file());

    // Attach device-local FaceCaches outside Vault folders and populate cached faces/state for `photo`.
    let ios_cache = Arc::new(Mutex::new(
        FaceCache::open_for_vault(&dir.path().join("ios_face_cache.db"), &ios)
            .expect("open ios face cache"),
    ));
    let mac2_cache = Arc::new(Mutex::new(
        FaceCache::open_for_vault(&dir.path().join("mac2_face_cache.db"), &mac2)
            .expect("open mac2 face cache"),
    ));
    let unit_emb = {
        let mut v = vec![0.0f32; 128];
        v[0] = 1.0;
        v
    };
    {
        use crate::vault::face_cache::StoreEnrolmentEmbeddingInput;
        for (peer, cache_arc) in [(&mut ios, &ios_cache), (&mut mac2, &mac2_cache)] {
            let mut cache = cache_arc.lock().expect("lock cache");
            cache
                .store_enrolment_embedding(
                    peer,
                    StoreEnrolmentEmbeddingInput {
                        face_reference_id: mia_enrol.id.clone(),
                        model_id: "coreml-v1".to_string(),
                        embedding: unit_emb.clone(),
                    },
                )
                .expect("store enrolment embedding");
            cache
                .record_photo_analysis(
                    peer,
                    RecordPhotoAnalysisInput {
                        photo_id: photo.id.clone(),
                        model_id: "coreml-v1".to_string(),
                        faces: vec![DetectedFaceObservation {
                            face_box: NormalizedFaceBox::new(0.1, 0.1, 0.2, 0.2),
                            score: 0.98,
                            sharpness: 120.0,
                            frontal: true,
                            pixel_width: 96.0,
                            embedding: unit_emb.clone(),
                        }],
                    },
                )
                .expect("record face analysis");
            assert_eq!(cache.list_cached_photo_faces(&photo.id).unwrap().len(), 1);
            assert!(cache.get_cached_photo_state(&photo.id).unwrap().is_some());
        }
    }
    ios = ios.with_face_cache(ios_cache.clone()).expect("attach ios cache");
    mac2 = mac2
        .with_face_cache(mac2_cache.clone())
        .expect("attach mac2 cache");

    // Mac prunes `photo` (`file_pruned = 1`) AND inserts a brand-new already-pruned photo row
    // (simulating remote insert with `file_pruned = 1` when no local file exists on peers).
    let seq_before = mac.latest_outbox_seq().expect("seq before");
    mac.conn()
        .execute(
            "UPDATE classroom_photos SET file_pruned = 1, updated_at = '2026-04-01T00:00:00Z' WHERE id = ?1",
            params![photo.id],
        )
        .expect("mark pruned on mac");
    mac.conn()
        .execute(
            "INSERT INTO classroom_photos (id, activity_id, relative_path, content_sha256, size_bytes, original_filename, captured_at, file_pruned, created_at, updated_at)
             VALUES ('ph-already-pruned', ?1, 'classroom_photos/photos/ph-already-pruned/old.jpg', '0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef', 512, 'old.jpg', NULL, 1, '2026-04-01T00:00:00Z', '2026-04-01T00:00:00Z')",
            params![act.id],
        )
        .expect("insert already-pruned row on mac");
    let ops = mac.list_sync_outbox_since(seq_before).expect("mac prune ops");
    assert_eq!(ops.len(), 2);

    // Apply ops to mobile peer (`SoftDeleteTrashAdapter`): must directly unlink local file
    // (NOT move to `.trash/`), ignore NotFound for `ph-already-pruned`, record both IDs in
    // `pruned_classroom_photo_ids`, and purge local FaceCache rows.
    let ios_res = ios
        .apply_remote_ops(
            &RemoteApplyContext {
                peer_device_id: mac_meta.device_id.clone(),
                peer_device_name: "MacBook".to_string(),
                local_device_name: "iPhone".to_string(),
                local_pushed_seq_watermark: Some(0),
            },
            &ops,
        )
        .expect("apply prune ops to ios");
    assert_eq!(ios_res.applied_upserts, 2);
    assert_eq!(ios_res.unlinked_pruned_photo_files, 1);
    assert!(ios_res.pruned_classroom_photo_ids.contains(&photo.id));
    assert!(ios_res
        .pruned_classroom_photo_ids
        .contains(&"ph-already-pruned".to_string()));
    assert!(
        !ios_root.join(&photo.relative_path).exists(),
        "iOS local photo file must be unlinked on remote prune"
    );
    assert!(
        !ios_root
            .join("classroom_photos/photos")
            .join(&photo.id)
            .exists(),
        "empty <photo_id> folder should be pruned on iOS"
    );
    let ios_trash_dir = ios_root.join(VAULT_TRASH_DIRNAME);
    let ios_trashed_entries: Vec<_> = if ios_trash_dir.is_dir() {
        fs::read_dir(&ios_trash_dir)
            .unwrap()
            .filter_map(Result::ok)
            .filter(|e| !e.file_name().to_string_lossy().starts_with('.'))
            .collect()
    } else {
        Vec::new()
    };
    assert!(
        ios_trashed_entries.is_empty(),
        "iOS remote prune must directly unlink instead of moving into .trash/: {ios_trashed_entries:?}"
    );
    {
        let cache = ios_cache.lock().expect("lock ios cache");
        assert!(cache.list_cached_photo_faces(&photo.id).unwrap().is_empty());
        assert!(cache.get_cached_photo_state(&photo.id).unwrap().is_none());
    }

    // Metadata (tags, roster photo_count, report selections) stays intact on iOS!
    assert_eq!(ios.list_photo_tags_for_photo(&photo.id).unwrap().len(), 1);
    assert_eq!(
        ios.list_photo_report_selections_for_activity(&act.id)
            .unwrap()
            .len(),
        1
    );
    let ios_roster = ios.get_photo_activity_detail(&act.id).unwrap().roster;
    assert_eq!(ios_roster[0].photo_count, 3);

    // Apply ops to desktop peer (`FakeTrashAdapter`): must route local file to TrashAdapter,
    // prune empty folder, and purge local FaceCache rows.
    let mac2_res = mac2
        .apply_remote_ops(
            &RemoteApplyContext {
                peer_device_id: mac_meta.device_id.clone(),
                peer_device_name: "MacBook".to_string(),
                local_device_name: "MacBook-2".to_string(),
                local_pushed_seq_watermark: Some(0),
            },
            &ops,
        )
        .expect("apply prune ops to mac2");
    assert_eq!(mac2_res.applied_upserts, 2);
    assert_eq!(mac2_res.trashed_classroom_media_files, 1);
    assert!(mac2_res.pruned_classroom_photo_ids.contains(&photo.id));
    assert!(mac2_trash
        .recorded_paths()
        .iter()
        .any(|p| p.ends_with("leaf.jpg")));
    assert!(!mac2_root.join(&photo.relative_path).exists());
    {
        let cache = mac2_cache.lock().expect("lock mac2 cache");
        assert!(cache.list_cached_photo_faces(&photo.id).unwrap().is_empty());
        assert!(cache.get_cached_photo_state(&photo.id).unwrap().is_none());
    }
}

#[test]
fn lesson_reflections_and_class_pulses_sync_merge_cascade_and_set_null_across_two_vaults() {
    use crate::vault::{
        ClassPulseEditSource, CreateLessonReflectionInput, LessonReflectionSignal,
        UpdateLearningDomainInput, UpsertClassPulseInput,
    };

    let dir = TempDir::new().expect("temp dir");
    let mut mac = Vault::create(&dir.path().join("Mac")).expect("mac");
    mac.conn
        .execute_batch(
            "INSERT INTO classes (id, name, academic_year, coverage_radar_target, archived, created_at, updated_at)
             VALUES ('cls-1', 'K2 Bears', '2026-27', 3, 0, '2026-03-01T00:00:00Z', '2026-03-01T00:00:00Z');
             INSERT INTO lessons (id, title, aims_markdown, cover_asset_id, created_at, updated_at)
             VALUES ('ls-1', 'Bug Hunt', '', NULL, '2026-03-01T00:00:00Z', '2026-03-01T00:00:00Z');
             INSERT INTO themes (id, name, icon, color, sort_order, created_at, updated_at)
             VALUES ('th-1', 'Insects', 'bug', 'emerald', 0, '2026-03-01T00:00:00Z', '2026-03-01T00:00:00Z');",
        )
        .expect("seed baseline");
    let (mut ios, _) = bootstrap_ios_from_mac(&mut mac, &dir.path().join("Ios"), dir.path());

    // iPhone captures reflections (one linked, one unlinked); Mac writes the Class Pulse and
    // excludes a domain from planning.
    let linked = ios
        .create_lesson_reflection(CreateLessonReflectionInput {
            lesson_id: "ls-1".to_string(),
            class_id: Some("cls-1".to_string()),
            taught_on: Some("2026-03-02".to_string()),
            signals: vec![LessonReflectionSignal::TooLong],
            notes: Some("Initial note".to_string()),
        })
        .expect("ios linked reflection");
    let unlinked = ios
        .create_lesson_reflection(CreateLessonReflectionInput {
            lesson_id: "ls-1".to_string(),
            taught_on: Some("2025-03-02".to_string()),
            notes: Some("Last year's cohort".to_string()),
            ..Default::default()
        })
        .expect("ios unlinked reflection");
    mac.upsert_class_pulse(UpsertClassPulseInput {
        class_id: "cls-1".to_string(),
        body_markdown: Some("- Initial pulse".to_string()),
        current_theme_id: Some("th-1".to_string()),
        theme_focus_note: Some("Week 3 of 8".to_string()),
        source: ClassPulseEditSource::AiRefresh,
        ..Default::default()
    })
    .expect("mac pulse");
    let social = "5805aa54-5897-5ae9-8eb3-113501d1e441";
    mac.update_learning_domain(UpdateLearningDomainInput {
        id: social.to_string(),
        include_in_planning: Some(false),
        ..Default::default()
    })
    .expect("mac exclude social");

    sync_pair(&mut mac, &mut ios);
    for (label, vault) in [("mac", &mac), ("ios", &ios)] {
        let reflection = vault.get_lesson_reflection(&linked.id).expect("linked synced");
        assert_eq!(reflection.signals, vec![LessonReflectionSignal::TooLong], "{label}");
        assert!(vault.get_lesson_reflection(&unlinked.id).is_ok(), "{label} unlinked");
        let pulse = vault.get_class_pulse("cls-1").unwrap().expect("pulse synced");
        assert_eq!(pulse.body_markdown, "- Initial pulse", "{label}");
        assert_eq!(pulse.current_theme_id.as_deref(), Some("th-1"), "{label}");
        assert_eq!(pulse.theme_focus_note.as_deref(), Some("Week 3 of 8"), "{label}");
        assert!(!vault.get_learning_domain(social).unwrap().include_in_planning, "{label}");
        assert_eq!(vault.get_lesson("ls-1").unwrap().summary.reflection_count, 2, "{label}");
    }

    // Concurrent offline edits: reflection notes and pulse body both conflict-merge; scalar
    // fields (teacher_edited, signals) resolve by LWW with iPhone strictly ahead.
    mac.conn
        .execute_batch(&format!(
            "UPDATE lesson_reflections SET notes = 'MacBook: shorter intro', updated_at = '2026-03-03T09:00:00Z' WHERE id = '{}';
             UPDATE class_pulses SET body_markdown = '- MacBook bullet', teacher_edited = 1, updated_at = '2026-03-03T09:00:00Z' WHERE class_id = 'cls-1';",
            linked.id
        ))
        .expect("mac concurrent edits");
    let mac_hlc = crate::vault::sync::HlcTimestamp::parse(&mac.sync_meta().unwrap().last_hlc).unwrap();
    let ahead_ios = crate::vault::sync::HlcTimestamp::new(
        mac_hlc.wall_ms + 5_000,
        0,
        &ios.sync_meta().unwrap().device_id,
    )
    .unwrap();
    ios.conn
        .execute(
            "UPDATE sync_meta SET last_hlc = ?1 WHERE id = 1",
            params![ahead_ios.to_string()],
        )
        .expect("advance ios hlc");
    ios.conn
        .execute_batch(&format!(
            "UPDATE lesson_reflections SET notes = 'iPhone: add a song', signals_json = '[\"worked_well\"]', updated_at = '2026-03-03T09:05:00Z' WHERE id = '{}';
             UPDATE class_pulses SET body_markdown = '- iPhone bullet', updated_at = '2026-03-03T09:05:00Z' WHERE class_id = 'cls-1';",
            linked.id
        ))
        .expect("ios concurrent edits");

    let stats = sync_pair(&mut mac, &mut ios);
    assert_eq!(stats.mac_apply.note_conflicts_merged, 2, "mac: {:?}", stats.mac_apply);
    assert_eq!(stats.ios_apply.note_conflicts_merged, 2, "ios: {:?}", stats.ios_apply);
    let quiet = sync_pair(&mut mac, &mut ios);
    assert_eq!(quiet.mac_ops_sent, 0);
    assert_eq!(quiet.ios_ops_sent, 0);

    let mac_reflection = mac.get_lesson_reflection(&linked.id).unwrap();
    let ios_reflection = ios.get_lesson_reflection(&linked.id).unwrap();
    assert_eq!(mac_reflection, ios_reflection, "reflection converges byte-for-byte");
    assert!(mac_reflection.notes.contains("MacBook: shorter intro"));
    assert!(mac_reflection.notes.contains("iPhone: add a song"));
    assert!(mac_reflection.notes.contains("--- Sync Conflict ("));
    assert_eq!(mac_reflection.signals, vec![LessonReflectionSignal::WorkedWell]);

    let mac_pulse = mac.get_class_pulse("cls-1").unwrap().unwrap();
    let ios_pulse = ios.get_class_pulse("cls-1").unwrap().unwrap();
    assert_eq!(mac_pulse.body_markdown, ios_pulse.body_markdown);
    assert_eq!(mac_pulse.teacher_edited, ios_pulse.teacher_edited);
    assert!(mac_pulse.body_markdown.contains("- MacBook bullet"));
    assert!(mac_pulse.body_markdown.contains("- iPhone bullet"));

    // Deleting the pinned Theme on Mac clears current_theme_id on both peers (ON DELETE SET NULL).
    mac.delete_theme("th-1").expect("delete theme");
    sync_pair(&mut mac, &mut ios);
    for (label, vault) in [("mac", &mac), ("ios", &ios)] {
        let pulse = vault.get_class_pulse("cls-1").unwrap().expect("pulse survives");
        assert_eq!(pulse.current_theme_id, None, "{label} theme cleared");
        assert_eq!(pulse.theme_focus_note.as_deref(), Some("Week 3 of 8"), "{label}");
        assert_foreign_keys_clean(vault);
    }

    // An incoming pulse pointing at a theme that never existed locally scrubs to NULL.
    let mac_clock = crate::vault::sync::HlcTimestamp::parse(&mac.sync_meta().unwrap().last_hlc).unwrap();
    let dangling_hlc = crate::vault::sync::HlcTimestamp::new(mac_clock.wall_ms + 1_000, 0, "peer")
        .unwrap()
        .to_string();
    let dangling_op = crate::vault::sync::SyncOutboxEntry {
        seq: 9999,
        table_name: "class_pulses".to_string(),
        pk_json: r#"{"class_id":"cls-1"}"#.to_string(),
        op: "update".to_string(),
        row_json: Some(
            r#"{"class_id":"cls-1","current_theme_id":"th-never","theme_focus_note":null,"body_markdown":"- Remote","teacher_edited":0,"last_refreshed_at":null,"created_at":"2026-03-01T00:00:00Z","updated_at":"2026-03-09T00:00:00Z"}"#
                .to_string(),
        ),
        hlc: dangling_hlc,
    };
    mac.apply_remote_ops(
        &RemoteApplyContext {
            peer_device_id: "peer".to_string(),
            peer_device_name: "iPhone".to_string(),
            local_device_name: "MacBook".to_string(),
            // Treat every local edit as already pushed so this is a plain LWW upsert.
            local_pushed_seq_watermark: Some(i64::MAX),
        },
        &[dangling_op],
    )
    .expect("dangling class_pulses.current_theme_id must scrub cleanly");
    let mac_pulse = mac.get_class_pulse("cls-1").unwrap().unwrap();
    assert_eq!(mac_pulse.current_theme_id, None);
    assert_eq!(mac_pulse.body_markdown, "- Remote");
    assert_foreign_keys_clean(&mac);

    // Deleting the Class on iPhone cascades its pulse and linked reflection on both peers,
    // while the unlinked reflection survives until its Lesson is deleted.
    let ios_now = crate::vault::sync::HlcTimestamp::parse(&ios.sync_meta().unwrap().last_hlc).unwrap();
    let mac_now = crate::vault::sync::HlcTimestamp::parse(&mac.sync_meta().unwrap().last_hlc).unwrap();
    let ahead = crate::vault::sync::HlcTimestamp::new(
        ios_now.wall_ms.max(mac_now.wall_ms) + 5_000,
        0,
        &ios.sync_meta().unwrap().device_id,
    )
    .unwrap();
    ios.conn
        .execute(
            "UPDATE sync_meta SET last_hlc = ?1 WHERE id = 1",
            params![ahead.to_string()],
        )
        .expect("advance ios hlc");
    ios.delete_class("cls-1").expect("delete class");
    sync_pair(&mut mac, &mut ios);
    for (label, vault) in [("mac", &mac), ("ios", &ios)] {
        assert!(vault.get_class("cls-1").is_err(), "{label} class gone");
        let pulses: i64 = vault
            .conn
            .query_row("SELECT COUNT(*) FROM class_pulses", [], |r| r.get(0))
            .unwrap();
        assert_eq!(pulses, 0, "{label} pulse cascaded");
        assert!(vault.get_lesson_reflection(&linked.id).is_err(), "{label} linked cascaded");
        assert!(vault.get_lesson_reflection(&unlinked.id).is_ok(), "{label} unlinked kept");
        assert_foreign_keys_clean(vault);
    }

    mac.delete_lesson("ls-1").expect("delete lesson");
    sync_pair(&mut mac, &mut ios);
    for (label, vault) in [("mac", &mac), ("ios", &ios)] {
        let remaining: i64 = vault
            .conn
            .query_row("SELECT COUNT(*) FROM lesson_reflections", [], |r| r.get(0))
            .unwrap();
        assert_eq!(remaining, 0, "{label} reflections cascaded with lesson");
        assert_foreign_keys_clean(vault);
    }
}
