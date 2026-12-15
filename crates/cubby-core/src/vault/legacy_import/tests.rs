use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use rusqlite::Connection;
use tempfile::TempDir;

use crate::face_matcher::GALLERY_CAP;
use crate::vault::{
    compute_bytes_sha256, compute_file_sha256, ActivityCategory, CollationGroupType,
    CreateClassInput, CreateStudentInput, LegacyImportInput, LegacyImportTargetClass,
    LegacyImportWarningKind, ListMonthlyReportsFilter, ListObservationsFilter,
    ListPhotoActivitiesFilter, MonthlyReportStatus, PhotoReportStatus, PhotoTagSource,
    StudentMappingOverride, StudentMappingTarget, StudentMatchResolution, UnsortedNoteSource,
    UpdateObservationInput, UpdateStudentInput, Vault, VaultError,
};

#[derive(Debug, Clone, PartialEq, Eq)]
struct FileSnapshot {
    path: PathBuf,
    sha256: String,
    mtime: SystemTime,
    len: u64,
}

fn snapshot_sqlite_files(db_path: &Path) -> Vec<FileSnapshot> {
    let candidates = [
        db_path.to_path_buf(),
        PathBuf::from(format!("{}-wal", db_path.display())),
        PathBuf::from(format!("{}-shm", db_path.display())),
    ];
    let mut snaps = Vec::new();
    for path in candidates {
        if let Ok(meta) = fs::metadata(&path) {
            if meta.is_file() {
                snaps.push(FileSnapshot {
                    sha256: compute_file_sha256(&path).expect("hash source file"),
                    mtime: meta.modified().expect("mtime"),
                    len: meta.len(),
                    path,
                });
            }
        }
    }
    snaps
}

fn assert_sqlite_files_untouched(before: &[FileSnapshot], db_path: &Path) {
    let after = snapshot_sqlite_files(db_path);
    assert_eq!(
        before, after,
        "Live legacy SQLite files (.db / -wal / -shm) must remain byte-for-byte and mtime identical"
    );
}

/// Builds a synthetic standalone FieldNotes DB in active WAL mode with uncheckpointed `-wal` rows.
/// Returns the DB path plus an open WAL connection (held open to prevent auto-checkpointing on close)
/// that keeps uncheckpointed pages alive in `fieldnotes.db-wal`.
fn create_wal_fieldnotes_fixture(root: &Path) -> (PathBuf, Connection) {
    let db_path = root.join("fieldnotes.db");
    let conn = Connection::open(&db_path).expect("open fieldnotes fixture");
    let mode: String = conn
        .query_row("PRAGMA journal_mode = WAL", [], |r| r.get(0))
        .expect("wal mode");
    assert_eq!(mode.to_lowercase(), "wal");
    conn.execute_batch("PRAGMA wal_autocheckpoint = 0;")
        .expect("disable autocheckpoint");

    conn.execute_batch(
        "CREATE TABLE app_settings (
            key TEXT PRIMARY KEY,
            value TEXT NOT NULL
        );
        CREATE TABLE classes (
            id INTEGER PRIMARY KEY,
            name TEXT NOT NULL,
            academic_year TEXT,
            archived INTEGER NOT NULL DEFAULT 0,
            created_at TEXT NOT NULL,
            updated_at TEXT NOT NULL
        );
        CREATE TABLE students (
            id INTEGER PRIMARY KEY,
            class_id INTEGER NOT NULL,
            full_name TEXT NOT NULL,
            short_name TEXT NOT NULL,
            nickname TEXT,
            pronouns TEXT,
            avatar_color TEXT NOT NULL DEFAULT 'blue',
            active INTEGER NOT NULL DEFAULT 1,
            created_at TEXT NOT NULL,
            updated_at TEXT NOT NULL
        );
        CREATE TABLE domain_tags (
            id INTEGER PRIMARY KEY,
            name TEXT NOT NULL,
            color_token TEXT NOT NULL DEFAULT 'slate',
            created_at TEXT NOT NULL
        );
        CREATE TABLE observations (
            id INTEGER PRIMARY KEY,
            class_id INTEGER NOT NULL,
            raw_text TEXT NOT NULL,
            is_quote INTEGER NOT NULL DEFAULT 0,
            is_milestone INTEGER NOT NULL DEFAULT 0,
            starred INTEGER NOT NULL DEFAULT 0,
            context_text TEXT,
            observed_at TEXT NOT NULL,
            created_at TEXT NOT NULL,
            updated_at TEXT NOT NULL
        );
        CREATE TABLE observation_students (
            observation_id INTEGER NOT NULL,
            student_id INTEGER NOT NULL,
            PRIMARY KEY (observation_id, student_id)
        );
        CREATE TABLE observation_domains (
            observation_id INTEGER NOT NULL,
            domain_id INTEGER NOT NULL,
            PRIMARY KEY (observation_id, domain_id)
        );
        CREATE TABLE inbox_items (
            id INTEGER PRIMARY KEY,
            class_id INTEGER NOT NULL,
            raw_text TEXT NOT NULL,
            source TEXT NOT NULL DEFAULT 'quick_capture',
            captured_at TEXT NOT NULL,
            resolved_at TEXT
        );
        CREATE TABLE reports (
            id INTEGER PRIMARY KEY,
            student_id INTEGER NOT NULL,
            month TEXT NOT NULL,
            status TEXT NOT NULL DEFAULT 'todo',
            draft_text TEXT NOT NULL DEFAULT '',
            teacher_edited INTEGER NOT NULL DEFAULT 0,
            created_at TEXT NOT NULL,
            updated_at TEXT NOT NULL
        );
        CREATE TABLE report_observations (
            report_id INTEGER NOT NULL,
            observation_id INTEGER NOT NULL,
            PRIMARY KEY (report_id, observation_id)
        );
        CREATE TABLE collation_groups (
            id INTEGER PRIMARY KEY,
            student_id INTEGER NOT NULL,
            month TEXT NOT NULL,
            group_type TEXT NOT NULL,
            summary_text TEXT,
            teacher_edited INTEGER NOT NULL DEFAULT 0,
            created_at TEXT NOT NULL,
            updated_at TEXT NOT NULL
        );
        CREATE TABLE collation_group_observations (
            group_id INTEGER NOT NULL,
            observation_id INTEGER NOT NULL,
            PRIMARY KEY (group_id, observation_id)
        );
        CREATE TABLE collation_observation_overrides (
            student_id INTEGER NOT NULL,
            month TEXT NOT NULL,
            observation_id INTEGER NOT NULL,
            PRIMARY KEY (student_id, month, observation_id)
        );",
    )
    .expect("create fieldnotes schema");

    // Checkpoint initial schema so the base DB file has tables, then insert rows purely into -wal!
    conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);")
        .expect("checkpoint base schema");

    conn.execute_batch(
        "INSERT INTO app_settings (key, value) VALUES
            ('coverage_radar_target', '4'),
            ('active_class_id', '1');
         INSERT INTO classes (id, name, academic_year, archived, created_at, updated_at) VALUES
            (1, 'PN1 Bears', '2026-27', 0, '2026-08-20T08:00:00Z', '2026-08-20T08:00:00Z');
         INSERT INTO students (id, class_id, full_name, short_name, nickname, pronouns, avatar_color, active, created_at, updated_at) VALUES
            (1, 1, 'Mia Chen', 'Mia', 'Mimi', 'she/her', 'rose', 1, '2026-08-20T08:05:00Z', '2026-08-20T08:05:00Z');
         INSERT INTO domain_tags (id, name, color_token, created_at) VALUES
            (1, 'social', 'blue', '2026-08-20T08:00:00Z'),
            (2, 'Creative Play', 'indigo', '2026-08-20T08:00:00Z');
         INSERT INTO observations (id, class_id, raw_text, is_quote, is_milestone, starred, context_text, observed_at, created_at, updated_at) VALUES
            (1, 1, 'Mia said: Look at my tall bridge!', 1, 1, 1, 'Block corner', '2026-09-02T09:15:00Z', '2026-09-02T09:15:00Z', '2026-09-02T09:15:00Z');
         INSERT INTO observation_students (observation_id, student_id) VALUES (1, 1);
         INSERT INTO observation_domains (observation_id, domain_id) VALUES (1, 1), (1, 2);",
    )
    .expect("insert wal-only fieldnotes rows");

    let wal_path = PathBuf::from(format!("{}-wal", db_path.display()));
    assert!(
        fs::metadata(&wal_path).map(|m| m.len()).unwrap_or(0) > 0,
        "Expected uncheckpointed WAL pages in fieldnotes.db-wal"
    );

    (db_path, conn)
}

#[test]
fn rejects_missing_sources_and_invalid_legacy_schemas() {
    let dir = TempDir::new().expect("temp dir");
    let vault = Vault::create(&dir.path().join("Vault")).expect("create vault");

    // Neither source provided
    let err = vault
        .preview_legacy_import(LegacyImportInput::default())
        .expect_err("expected validation error");
    assert!(matches!(err, VaultError::Validation(_)));

    // Pointing FieldNotes at a Cubby vault.db (wrong schema)
    let wrong_fn_err = vault
        .preview_legacy_import(LegacyImportInput {
            fieldnotes_db_path: Some(vault.root().join("vault.db")),
            ..Default::default()
        })
        .expect_err("expected wrong schema error");
    assert!(matches!(wrong_fn_err, VaultError::Validation(_)));

    // Pointing Photo Coverage at an empty folder (missing vault.db)
    let empty_dir = dir.path().join("NotPhotoVault");
    fs::create_dir_all(&empty_dir).expect("mkdir");
    let wrong_pc_err = vault
        .preview_legacy_import(LegacyImportInput {
            photo_vault_dir: Some(empty_dir),
            target_class: LegacyImportTargetClass::CreateNew {
                name: "K1".to_string(),
                academic_year: None,
            },
            ..Default::default()
        })
        .expect_err("expected missing photo vault db error");
    assert!(matches!(wrong_pc_err, VaultError::Validation(_)));
}

#[test]
fn wal_safe_preview_reads_uncheckpointed_rows_without_touching_source_files() {
    let dir = TempDir::new().expect("temp dir");
    let vault = Vault::create(&dir.path().join("Vault")).expect("create vault");
    let (fn_db, _live_conn) = create_wal_fieldnotes_fixture(dir.path());

    let before = snapshot_sqlite_files(&fn_db);
    assert!(
        before.iter().any(|s| s.path.to_string_lossy().ends_with("-wal")),
        "Fixture must include active -wal sidecar"
    );

    let preview = vault
        .preview_legacy_import(LegacyImportInput {
            fieldnotes_db_path: Some(fn_db.clone()),
            target_class: LegacyImportTargetClass::CreateFromFieldNotes,
            ..Default::default()
        })
        .expect("preview wal fieldnotes");

    assert_eq!(preview.target_class_name, "PN1 Bears");
    assert!(preview.target_class_is_new);
    assert_eq!(preview.counts.classes.new_count, 1);
    assert_eq!(preview.counts.students.new_count, 1);
    assert_eq!(preview.counts.observations.new_count, 1);
    assert_eq!(preview.counts.learning_domains.new_count, 1); // 'social' matches starter, 'Creative Play' is new
    assert_eq!(preview.counts.learning_domains.already_imported_skipped, 1);
    assert_eq!(preview.student_matches.len(), 1);
    assert_eq!(preview.student_matches[0].resolved_full_name, "Mia Chen");
    assert_eq!(preview.student_matches[0].resolved_aliases, vec!["Mimi"]);

    // Verify source .db, -wal, and -shm are 100% untouched byte-for-byte & mtime!
    assert_sqlite_files_untouched(&before, &fn_db);
}

#[test]
fn imports_fieldnotes_losslessly_including_leap_year_months_and_orphan_collation_synthesis() {
    let dir = TempDir::new().expect("temp dir");
    let mut vault = Vault::create(&dir.path().join("Vault")).expect("create vault");
    let (fn_db, live_conn) = create_wal_fieldnotes_fixture(dir.path());

    // Enrich the WAL-mode FieldNotes DB with full entity coverage (still uncheckpointed in -wal!)
    live_conn
        .execute_batch(
            "INSERT INTO classes (id, name, academic_year, archived, created_at, updated_at) VALUES
                (2, 'K1 Owls', '2025-26', 1, '2025-08-15T08:00:00Z', '2025-08-15T08:00:00Z');
             INSERT INTO students (id, class_id, full_name, short_name, nickname, pronouns, avatar_color, active, created_at, updated_at) VALUES
                (2, 1, 'Leo Park', 'Leo', NULL, 'he/him', 'emerald', 1, '2026-08-20T08:06:00Z', '2026-08-20T08:06:00Z'),
                (3, 1, 'Ava Lin', 'Ava', 'Avie', 'she/her', 'amber', 0, '2026-08-20T08:07:00Z', '2026-08-20T08:07:00Z'),
                (4, 2, 'Noah Wu', 'Noah', NULL, 'he/him', 'sky', 1, '2025-08-20T08:00:00Z', '2025-08-20T08:00:00Z');
             INSERT INTO observations (id, class_id, raw_text, is_quote, is_milestone, starred, context_text, observed_at, created_at, updated_at) VALUES
                (2, 1, 'Mia and Leo collaborated on a marble run.', 0, 0, 0, NULL, '2026-09-03T10:00:00Z', '2026-09-03T10:00:00Z', '2026-09-03T10:00:00Z'),
                (3, 1, 'Whole class sang the cleanup song together.', 0, 0, 1, 'Circle time', '2026-09-04T11:30:00Z', '2026-09-04T11:30:00Z', '2026-09-04T11:30:00Z'),
                (4, 1, 'Mia stacked 10 blocks steadily.', 0, 1, 0, NULL, '2024-02-15T09:00:00Z', '2024-02-15T09:00:00Z', '2024-02-15T09:00:00Z');
             INSERT INTO observation_students (observation_id, student_id) VALUES
                (2, 1), (2, 2), (4, 1);
             INSERT INTO observation_domains (observation_id, domain_id) VALUES
                (2, 1), (4, 2);
             INSERT INTO inbox_items (id, class_id, raw_text, source, captured_at, resolved_at) VALUES
                (1, 1, 'Unresolved note about rain puddles', 'quick_capture', '2026-09-05T08:30:00Z', NULL),
                (2, 1, 'Already resolved note must be ignored', 'manual_paste', '2026-09-05T08:35:00Z', '2026-09-05T09:00:00Z');
             INSERT INTO reports (id, student_id, month, status, draft_text, teacher_edited, created_at, updated_at) VALUES
                (1, 1, '2024-02', 'draft', 'Mia showed steady growth in February.', 1, '2024-02-28T16:00:00Z', '2024-02-29T12:00:00Z');
             INSERT INTO report_observations (report_id, observation_id) VALUES (1, 4);
             -- Collation group attached to existing report (student 1, 2024-02)
             INSERT INTO collation_groups (id, student_id, month, group_type, summary_text, teacher_edited, created_at, updated_at) VALUES
                (1, 1, '2024-02', 'progression', 'Growing block control', 1, '2024-02-28T16:05:00Z', '2024-02-28T16:05:00Z'),
                -- Orphan collation group for (student 1, 2026-02) with NO reports row!
                (2, 1, '2026-02', 'duplicate_cluster', NULL, 0, '2026-02-20T10:00:00Z', '2026-02-20T10:00:00Z');
             INSERT INTO collation_group_observations (group_id, observation_id) VALUES
                (1, 4),
                (2, 1), (2, 2);
             -- Orphan unfold override for (student 2, 2026-09) with NO reports row!
             INSERT INTO collation_observation_overrides (student_id, month, observation_id) VALUES
                (1, '2024-02', 4),
                (2, '2026-09', 2);",
        )
        .expect("enrich fieldnotes fixture");

    let before = snapshot_sqlite_files(&fn_db);

    let result = vault
        .execute_legacy_import(LegacyImportInput {
            fieldnotes_db_path: Some(fn_db.clone()),
            target_class: LegacyImportTargetClass::CreateFromFieldNotes,
            ..Default::default()
        })
        .expect("execute fieldnotes import");

    assert_eq!(result.counts.classes.new_count, 2);
    assert_eq!(result.counts.students.new_count, 4);
    assert_eq!(result.counts.learning_domains.new_count, 1);
    assert_eq!(result.counts.learning_domains.already_imported_skipped, 1);
    assert_eq!(result.counts.observations.new_count, 4);
    assert_eq!(result.counts.unsorted_notes.new_count, 1); // resolved inbox_item excluded
    assert_eq!(result.counts.monthly_reports.new_count, 1);
    assert_eq!(result.counts.synthesized_monthly_reports.new_count, 2); // (1, 2026-02) + (2, 2026-09)
    assert_eq!(result.counts.collation_groups.new_count, 2);
    assert_eq!(result.counts.collation_overrides.new_count, 2);

    // Verify classes, coverage_radar_target, and starter Report Sections
    let classes = vault.list_classes(true).expect("list classes");
    assert_eq!(classes.len(), 2);
    let pn1 = classes.iter().find(|c| c.name == "PN1 Bears").expect("PN1");
    assert_eq!(pn1.academic_year.as_deref(), Some("2026-27"));
    assert_eq!(pn1.coverage_radar_target, 4);
    assert!(!pn1.archived);
    let sections = vault
        .list_report_sections(&pn1.id)
        .expect("starter report sections");
    let section_names: Vec<&str> = sections.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(
        section_names,
        vec![
            "Overview",
            "Social & Self-Help",
            "Motor Skills",
            "Language & Inquiry"
        ]
    );

    // Verify students including nickname -> aliases, pronouns, avatar_color, active
    let students = vault.list_students(&pn1.id, true).expect("list students");
    assert_eq!(students.len(), 3);
    let mia = students.iter().find(|s| s.short_name == "Mia").expect("Mia");
    assert_eq!(mia.full_name, "Mia Chen");
    assert_eq!(mia.aliases, vec!["Mimi"]);
    assert_eq!(mia.pronouns.as_deref(), Some("she/her"));
    assert_eq!(mia.avatar_color, "rose");
    assert!(mia.active);
    let ava = students.iter().find(|s| s.short_name == "Ava").expect("Ava");
    assert!(!ava.active);
    assert_eq!(ava.aliases, vec!["Avie"]);

    // Verify domains (6 starters + 1 custom Creative Play with indigo color)
    let domains = vault.list_learning_domains().expect("list domains");
    assert_eq!(domains.len(), 7);
    let creative = domains
        .iter()
        .find(|d| d.name == "Creative Play")
        .expect("Creative Play");
    assert_eq!(creative.color_token, "indigo");

    // Verify observations (quote/milestone/starred/context, multi-student, whole-class)
    let obs = vault
        .list_observations(&ListObservationsFilter {
            class_id: pn1.id.clone(),
            ..Default::default()
        })
        .expect("list observations");
    assert_eq!(obs.len(), 4);
    let whole_class = obs
        .iter()
        .find(|o| o.raw_text.contains("Whole class"))
        .expect("whole-class obs");
    assert!(whole_class.student_ids.is_empty());
    assert!(whole_class.starred);
    assert_eq!(whole_class.context_text.as_deref(), Some("Circle time"));
    let multi = obs
        .iter()
        .find(|o| o.raw_text.contains("marble run"))
        .expect("multi-student obs");
    assert_eq!(multi.student_ids.len(), 2);

    // Verify only unresolved unsorted note imported
    let notes = vault
        .list_unsorted_notes(&pn1.id)
        .expect("list unsorted notes");
    assert_eq!(notes.len(), 1);
    assert_eq!(notes[0].raw_text, "Unresolved note about rain puddles");
    assert_eq!(notes[0].source, UnsortedNoteSource::QuickCapture);

    // Verify monthly reports: leap year 2024-02, synthesized non-leap 2026-02, synthesized 2026-09
    let reports = vault
        .list_monthly_reports(&ListMonthlyReportsFilter {
            class_id: Some(pn1.id.clone()),
            ..Default::default()
        })
        .expect("list monthly reports");
    assert_eq!(reports.len(), 3);

    let feb_2024 = reports
        .iter()
        .find(|r| r.period_start == "2024-02-01")
        .expect("Feb 2024 leap year report");
    assert_eq!(feb_2024.period_end, "2024-02-29");
    assert_eq!(feb_2024.period_label.as_deref(), Some("February 2024"));
    assert_eq!(feb_2024.status, MonthlyReportStatus::Draft);
    assert_eq!(feb_2024.draft_text, "Mia showed steady growth in February.");
    assert!(feb_2024.teacher_edited);
    assert_eq!(feb_2024.used_observation_ids.len(), 1);

    let feb_2024_detail = vault
        .get_monthly_report_detail(&feb_2024.id)
        .expect("feb 2024 detail");
    let prog = feb_2024_detail
        .sections
        .iter()
        .flat_map(|s| s.collation_groups.iter())
        .chain(feb_2024_detail.unmapped_collation_groups.iter())
        .find(|g| g.group_type == CollationGroupType::Progression)
        .expect("progression group");
    assert_eq!(prog.summary_text.as_deref(), Some("Growing block control"));
    assert!(prog.teacher_edited);
    assert_eq!(feb_2024_detail.unfolded_observation_ids.len(), 1);

    let feb_2026_synth = reports
        .iter()
        .find(|r| r.period_start == "2026-02-01")
        .expect("synthesized Feb 2026 report");
    assert_eq!(feb_2026_synth.period_end, "2026-02-28");
    assert_eq!(feb_2026_synth.period_label.as_deref(), Some("February 2026"));
    assert_eq!(feb_2026_synth.status, MonthlyReportStatus::Todo);
    assert_eq!(feb_2026_synth.draft_text, "");
    assert!(!feb_2026_synth.teacher_edited);
    let feb_2026_detail = vault
        .get_monthly_report_detail(&feb_2026_synth.id)
        .expect("feb 2026 detail");
    let cluster = feb_2026_detail
        .sections
        .iter()
        .flat_map(|s| s.collation_groups.iter())
        .chain(feb_2026_detail.unmapped_collation_groups.iter())
        .find(|g| g.group_type == CollationGroupType::DuplicateCluster)
        .expect("orphan duplicate cluster attached to synthesized report");
    assert_eq!(cluster.observation_ids.len(), 2);

    let sep_2026_synth = reports
        .iter()
        .find(|r| r.period_start == "2026-09-01")
        .expect("synthesized Sep 2026 report");
    assert_eq!(sep_2026_synth.period_end, "2026-09-30");
    assert_eq!(sep_2026_synth.period_label.as_deref(), Some("September 2026"));
    let sep_detail = vault
        .get_monthly_report_detail(&sep_2026_synth.id)
        .expect("sep 2026 detail");
    assert_eq!(sep_detail.unfolded_observation_ids.len(), 1);

    // Live FieldNotes files must remain 100% untouched after commit!
    assert_sqlite_files_untouched(&before, &fn_db);
}

const RAW_ONNX_EMBEDDING_SENTINEL: &[u8] = b"ONNX_RAW_EMBEDDING_NEVER_ENTER_VAULT_DB_1234567890";

fn build_raw_onnx_embedding_blob(seed: u8) -> Vec<u8> {
    let mut blob = Vec::with_capacity(512);
    blob.extend_from_slice(RAW_ONNX_EMBEDDING_SENTINEL);
    while blob.len() < 512 {
        blob.push(seed.wrapping_add(blob.len() as u8));
    }
    blob
}

/// Builds a rich synthetic standalone Photo Coverage `PhotoVault/` directory in active WAL mode
/// with uncheckpointed `-wal` pages, `.jpg`/`.HEIC`/`.png`/`.webp` avatars, activity cover,
/// 23 face references for student 1 (2 enrolments + 21 photo refs > GALLERY_CAP = 20),
/// raw ONNX `faces.embedding` BLOBs, rejections, dismissed faces, report selections & Done,
/// missing photo file, path traversal photo, symlinked photo, and optional `inbox/` images.
fn create_wal_photo_coverage_fixture(root: &Path) -> (PathBuf, Connection) {
    let pv_dir = root.join("PhotoVault");
    let avatars_dir = pv_dir.join("assets").join("avatars");
    let covers_dir = pv_dir.join("assets").join("covers");
    let photos_dir = pv_dir.join("assets").join("photos");
    let enrol_dir = pv_dir.join("assets").join("enrolments");
    let inbox_dir = pv_dir.join("inbox");

    for d in [&avatars_dir, &covers_dir, &photos_dir, &enrol_dir, &inbox_dir] {
        fs::create_dir_all(d).expect("mkdir photovault subdir");
    }

    // Outside file for path-traversal & symlink rejection tests
    let outside_file = root.join("outside_secret.jpg");
    fs::write(&outside_file, b"outside-secret-bytes").expect("write outside file");

    // Avatars in all 4 supported formats (.jpg, .HEIC, .png, .webp)
    fs::write(avatars_dir.join("mia.HEIC"), b"mia-heic-avatar-bytes").expect("write mia avatar");
    fs::write(avatars_dir.join("leo.jpg"), b"leo-jpg-avatar-bytes").expect("write leo avatar");
    fs::write(avatars_dir.join("jesper.png"), b"jesper-png-avatar-bytes")
        .expect("write jesper avatar");
    fs::write(avatars_dir.join("zoe.webp"), b"zoe-webp-avatar-bytes").expect("write zoe avatar");

    // Activity cover
    fs::write(covers_dir.join("story_cover.jpg"), b"story-cover-bytes").expect("write cover");

    // Enrolment portraits (2 for Jesper, 1 for Mia)
    fs::write(enrol_dir.join("jesper_e1.jpg"), b"jesper-enrol-1").expect("write enrol 1");
    fs::write(enrol_dir.join("jesper_e2.jpg"), b"jesper-enrol-2").expect("write enrol 2");
    fs::write(enrol_dir.join("mia_e1.HEIC"), b"mia-enrol-1").expect("write mia enrol");

    // 22 real photo files (photos 1..=22)
    let mut photo_hashes = Vec::new();
    for i in 1..=22usize {
        let filename = format!("img_{i:02}.jpg");
        let bytes = format!("classroom-photo-payload-{i:02}").into_bytes();
        let sha = compute_bytes_sha256(&bytes);
        fs::write(photos_dir.join(&filename), &bytes).expect("write photo");
        photo_hashes.push((i, filename, sha));
    }

    // Symlink inside assets/photos pointing outside PhotoVault
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(&outside_file, photos_dir.join("symlink_escape.jpg"))
            .expect("create photo symlink");
        std::os::unix::fs::symlink(&outside_file, inbox_dir.join("bad_symlink.jpg"))
            .expect("create inbox symlink");
    }

    // PhotoVault/inbox/ images + non-image file
    fs::write(inbox_dir.join("drop_01.jpg"), b"inbox-image-one").expect("write inbox 1");
    fs::write(inbox_dir.join("drop_02.HEIC"), b"inbox-image-two").expect("write inbox 2");
    fs::write(inbox_dir.join("readme.txt"), b"ignore non-image").expect("write inbox txt");

    let db_path = pv_dir.join("vault.db");
    let conn = Connection::open(&db_path).expect("open photovault db");
    let mode: String = conn
        .query_row("PRAGMA journal_mode = WAL", [], |r| r.get(0))
        .expect("wal mode");
    assert_eq!(mode.to_lowercase(), "wal");
    conn.execute_batch("PRAGMA wal_autocheckpoint = 0;")
        .expect("disable autocheckpoint");

    conn.execute_batch(
        "CREATE TABLE semesters (
            id INTEGER PRIMARY KEY,
            name TEXT NOT NULL,
            start_date TEXT,
            end_date TEXT,
            archived INTEGER NOT NULL DEFAULT 0,
            created_at TEXT NOT NULL,
            updated_at TEXT NOT NULL
        );
        CREATE TABLE categories (
            id INTEGER PRIMARY KEY,
            name TEXT NOT NULL
        );
        CREATE TABLE students (
            id INTEGER PRIMARY KEY,
            name TEXT NOT NULL,
            picture_path TEXT,
            face_consent INTEGER NOT NULL DEFAULT 0,
            active INTEGER NOT NULL DEFAULT 1,
            created_at TEXT NOT NULL,
            updated_at TEXT NOT NULL
        );
        CREATE TABLE activities (
            id INTEGER PRIMARY KEY,
            semester_id INTEGER NOT NULL,
            name TEXT NOT NULL,
            description TEXT,
            date TEXT NOT NULL,
            category_id INTEGER,
            picture_path TEXT,
            created_at TEXT NOT NULL,
            updated_at TEXT NOT NULL
        );
        CREATE TABLE roster (
            activity_id INTEGER NOT NULL,
            student_id INTEGER NOT NULL,
            photo_count INTEGER NOT NULL DEFAULT 0,
            PRIMARY KEY (activity_id, student_id)
        );
        CREATE TABLE photos (
            id INTEGER PRIMARY KEY,
            activity_id INTEGER,
            file_path TEXT NOT NULL,
            original_filename TEXT NOT NULL,
            content_hash TEXT,
            captured_at TEXT,
            created_at TEXT NOT NULL,
            updated_at TEXT NOT NULL
        );
        CREATE TABLE faces (
            id INTEGER PRIMARY KEY,
            photo_id INTEGER,
            student_id INTEGER,
            source_path TEXT,
            box_x REAL NOT NULL,
            box_y REAL NOT NULL,
            box_w REAL NOT NULL,
            box_h REAL NOT NULL,
            embedding BLOB,
            dismissed INTEGER NOT NULL DEFAULT 0,
            created_at TEXT NOT NULL
        );
        CREATE TABLE photo_tags (
            photo_id INTEGER NOT NULL,
            student_id INTEGER NOT NULL,
            source TEXT NOT NULL DEFAULT 'manual',
            face_id INTEGER,
            created_at TEXT NOT NULL,
            updated_at TEXT NOT NULL,
            PRIMARY KEY (photo_id, student_id)
        );
        CREATE TABLE face_references (
            id INTEGER PRIMARY KEY,
            student_id INTEGER NOT NULL,
            face_id INTEGER NOT NULL,
            added_at TEXT NOT NULL
        );
        CREATE TABLE face_rejections (
            id INTEGER PRIMARY KEY,
            face_id INTEGER NOT NULL,
            student_id INTEGER NOT NULL,
            created_at TEXT NOT NULL
        );
        CREATE TABLE report_selections (
            student_id INTEGER NOT NULL,
            photo_id INTEGER NOT NULL,
            created_at TEXT NOT NULL,
            PRIMARY KEY (student_id, photo_id)
        );
        CREATE TABLE report_done (
            student_id INTEGER NOT NULL,
            semester_id INTEGER NOT NULL,
            signed_off_at TEXT NOT NULL,
            PRIMARY KEY (student_id, semester_id)
        );
        CREATE TABLE report_notices (
            id INTEGER PRIMARY KEY,
            message TEXT NOT NULL,
            created_at TEXT NOT NULL
        );",
    )
    .expect("create photovault schema");

    // Checkpoint empty schema so ALL data lives purely in uncheckpointed vault.db-wal!
    conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);")
        .expect("checkpoint base schema");

    conn.execute_batch(
        "INSERT INTO semesters (id, name, start_date, end_date, archived, created_at, updated_at) VALUES
            (1, 'Fall 2026', '2026-08-20', '2026-12-18', 0, '2026-08-20T08:00:00Z', '2026-08-20T08:00:00Z');
         INSERT INTO categories (id, name) VALUES
            (1, 'English'),
            (2, 'IB'),
            (3, 'Art'),
            (4, 'Music');
         INSERT INTO students (id, name, picture_path, face_consent, active, created_at, updated_at) VALUES
            (1, 'Jesper', 'assets/avatars/jesper.png', 1, 1, '2026-08-20T08:00:00Z', '2026-08-20T08:00:00Z'),
            (2, 'mia', 'assets/avatars/mia.HEIC', 1, 1, '2026-08-20T08:01:00Z', '2026-08-20T08:01:00Z'),
            (3, 'Leonardo', 'assets/avatars/leo.jpg', 0, 1, '2026-08-20T08:02:00Z', '2026-08-20T08:02:00Z'),
            (4, 'Zoe', 'assets/avatars/zoe.webp', 0, 1, '2026-08-20T08:03:00Z', '2026-08-20T08:03:00Z');
         INSERT INTO activities (id, semester_id, name, description, date, category_id, picture_path, created_at, updated_at) VALUES
            (1, 1, 'Story Circle', 'Autumn storytelling', '2026-09-10', 1, 'assets/covers/story_cover.jpg', '2026-09-10T09:00:00Z', '2026-09-10T09:00:00Z'),
            (2, 1, 'Leaf Prints', 'Watercolor leaves', '2026-09-12', 3, NULL, '2026-09-12T09:00:00Z', '2026-09-12T09:00:00Z'),
            (3, 1, 'Rhythm Band', 'Custom category warning test', '2026-09-14', 4, NULL, '2026-09-14T09:00:00Z', '2026-09-14T09:00:00Z');
         INSERT INTO roster (activity_id, student_id, photo_count) VALUES
            (1, 1, 5),
            (1, 2, 3),
            (2, 1, 2),
            (2, 2, 2);",
    )
    .expect("insert core photovault rows");

    // Insert 22 real photos (1..=20 in Activity 1, 21..=22 in Activity 2)
    for (i, filename, sha) in &photo_hashes {
        let act_id = if *i <= 20 { 1 } else { 2 };
        let rel = format!("assets/photos/{filename}");
        let ts = format!("2026-09-{:02}T10:00:00Z", 1 + (*i % 25));
        conn.execute(
            "INSERT INTO photos (id, activity_id, file_path, original_filename, content_hash, captured_at, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?6, ?6)",
            rusqlite::params![*i as i64, act_id, rel, filename, sha, ts],
        )
        .expect("insert photo");
    }

    // Photo 23: missing on disk; Photo 24: path traversal; Photo 25: symlink escape
    conn.execute_batch(
        "INSERT INTO photos (id, activity_id, file_path, original_filename, content_hash, captured_at, created_at, updated_at) VALUES
            (23, 1, 'assets/photos/missing_on_disk.jpg', 'missing_on_disk.jpg', 'deadbeef', '2026-09-15T10:00:00Z', '2026-09-15T10:00:00Z', '2026-09-15T10:00:00Z'),
            (24, 1, '../outside_secret.jpg', 'outside_secret.jpg', 'badpath', '2026-09-15T10:01:00Z', '2026-09-15T10:01:00Z', '2026-09-15T10:01:00Z'),
            (25, 1, 'assets/photos/symlink_escape.jpg', 'symlink_escape.jpg', 'symlink', '2026-09-15T10:02:00Z', '2026-09-15T10:02:00Z', '2026-09-15T10:02:00Z');",
    )
    .expect("insert missing and unsafe photos");

    // Enrolment faces (IDs 101, 102 for Jesper; 103 for Mia) WITH raw ONNX embedding BLOBs!
    let mut face_stmt = conn
        .prepare(
            "INSERT INTO faces (id, photo_id, student_id, source_path, box_x, box_y, box_w, box_h, embedding, dismissed, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
        )
        .expect("prepare faces");
    face_stmt
        .execute(rusqlite::params![
            101i64,
            Option::<i64>::None,
            Some(1i64),
            Some("assets/enrolments/jesper_e1.jpg"),
            0.1,
            0.1,
            0.3,
            0.3,
            build_raw_onnx_embedding_blob(1),
            0i64,
            "2026-08-21T08:00:00Z"
        ])
        .expect("insert enrol face 101");
    face_stmt
        .execute(rusqlite::params![
            102i64,
            Option::<i64>::None,
            Some(1i64),
            Some("assets/enrolments/jesper_e2.jpg"),
            0.15,
            0.15,
            0.3,
            0.3,
            build_raw_onnx_embedding_blob(2),
            0i64,
            "2026-08-21T08:05:00Z"
        ])
        .expect("insert enrol face 102");
    face_stmt
        .execute(rusqlite::params![
            103i64,
            Option::<i64>::None,
            Some(2i64),
            Some("assets/enrolments/mia_e1.HEIC"),
            0.2,
            0.2,
            0.25,
            0.25,
            build_raw_onnx_embedding_blob(3),
            0i64,
            "2026-08-21T08:10:00Z"
        ])
        .expect("insert enrol face 103");

    // 21 photo faces (IDs 201..=221 on photos 1..=21) for Jesper -> total 23 refs (2 enrol + 21 photo)!
    for idx in 1..=21i64 {
        let face_id = 200 + idx;
        face_stmt
            .execute(rusqlite::params![
                face_id,
                Some(idx),
                Option::<i64>::None,
                Option::<&str>::None,
                0.2,
                0.2,
                0.2,
                0.2,
                build_raw_onnx_embedding_blob((idx + 10) as u8),
                0i64,
                format!("2026-09-{:02}T11:00:00Z", idx)
            ])
            .expect("insert photo face");
    }
    // Dismissed face on photo 1 (ID 301) and rejected face on photo 2 (ID 302)
    face_stmt
        .execute(rusqlite::params![
            301i64,
            Some(1i64),
            Option::<i64>::None,
            Option::<&str>::None,
            0.7,
            0.1,
            0.15,
            0.15,
            build_raw_onnx_embedding_blob(99),
            1i64,
            "2026-09-10T12:00:00Z"
        ])
        .expect("insert dismissed face");
    face_stmt
        .execute(rusqlite::params![
            302i64,
            Some(2i64),
            Option::<i64>::None,
            Option::<&str>::None,
            0.6,
            0.2,
            0.18,
            0.18,
            build_raw_onnx_embedding_blob(100),
            0i64,
            "2026-09-10T12:05:00Z"
        ])
        .expect("insert rejected face");
    drop(face_stmt);

    // Insert 23 face_references for Jesper (2 enrolments + 21 photo refs with ascending added_at),
    // plus 1 enrolment ref for Mia
    let mut ref_stmt = conn
        .prepare("INSERT INTO face_references (id, student_id, face_id, added_at) VALUES (?1, ?2, ?3, ?4)")
        .expect("prepare face_references");
    ref_stmt
        .execute(rusqlite::params![1i64, 1i64, 101i64, "2026-08-21T08:00:00Z"])
        .expect("ref enrol 1");
    ref_stmt
        .execute(rusqlite::params![2i64, 1i64, 102i64, "2026-08-21T08:05:00Z"])
        .expect("ref enrol 2");
    for idx in 1..=21i64 {
        ref_stmt
            .execute(rusqlite::params![
                10 + idx,
                1i64,
                200 + idx,
                format!("2026-09-{:02}T12:00:00Z", idx)
            ])
            .expect("ref photo");
    }
    ref_stmt
        .execute(rusqlite::params![100i64, 2i64, 103i64, "2026-08-21T08:10:00Z"])
        .expect("ref mia enrol");
    drop(ref_stmt);

    // Tags (face chip, review queue, manual, plus a tag referencing missing photo 23!)
    conn.execute_batch(
        "INSERT INTO photo_tags (photo_id, student_id, source, face_id, created_at, updated_at) VALUES
            (1, 1, 'face chip', 201, '2026-09-10T10:30:00Z', '2026-09-10T10:30:00Z'),
            (2, 1, 'review queue', 202, '2026-09-10T10:35:00Z', '2026-09-10T10:35:00Z'),
            (1, 3, 'manual', NULL, '2026-09-10T10:40:00Z', '2026-09-10T10:40:00Z'),
            (21, 1, 'backfill', 221, '2026-09-12T10:30:00Z', '2026-09-12T10:30:00Z'),
            (22, 1, 'manual', NULL, '2026-09-12T10:35:00Z', '2026-09-12T10:35:00Z'),
            (23, 1, 'manual', NULL, '2026-09-15T10:30:00Z', '2026-09-15T10:30:00Z');
         INSERT INTO face_rejections (id, face_id, student_id, created_at) VALUES
            (1, 302, 2, '2026-09-10T12:10:00Z');
         INSERT INTO report_selections (student_id, photo_id, created_at) VALUES
            (1, 1, '2026-09-15T15:00:00Z'),
            (1, 2, '2026-09-15T15:01:00Z'),
            (1, 21, '2026-09-15T15:02:00Z'),
            (1, 22, '2026-09-15T15:03:00Z'),
            (1, 23, '2026-09-15T15:04:00Z');
         INSERT INTO report_done (student_id, semester_id, signed_off_at) VALUES
            (1, 1, '2026-09-20T16:00:00Z');
         INSERT INTO report_notices (id, message, created_at) VALUES
            (1, 'Moved one autumn photo out of Story Circle.', '2026-09-16T09:00:00Z');",
    )
    .expect("insert tags, rejections, selections, done, notices");

    let wal_path = PathBuf::from(format!("{}-wal", db_path.display()));
    assert!(
        fs::metadata(&wal_path).map(|m| m.len()).unwrap_or(0) > 0,
        "Expected active uncheckpointed WAL pages in PhotoVault/vault.db-wal"
    );

    (pv_dir, conn)
}

fn assert_no_raw_onnx_embeddings_in_vault_db(vault_root: &Path) {
    for suffix in ["", "-wal"] {
        let p = PathBuf::from(format!("{}{}", vault_root.join("vault.db").display(), suffix));
        if let Ok(bytes) = fs::read(&p) {
            assert!(
                !bytes
                    .windows(RAW_ONNX_EMBEDDING_SENTINEL.len())
                    .any(|w| w == RAW_ONNX_EMBEDDING_SENTINEL),
                "Raw ONNX embedding sentinel leaked into {}!",
                p.display()
            );
        }
    }
}

#[test]
fn imports_photo_coverage_with_biometrics_gallery_cap_20_and_inbox() {
    let dir = TempDir::new().expect("temp dir");
    let mut vault = Vault::create(&dir.path().join("Vault")).expect("create vault");
    let (pv_dir, _live_conn) = create_wal_photo_coverage_fixture(dir.path());
    let pv_db = pv_dir.join("vault.db");
    let before = snapshot_sqlite_files(&pv_db);

    let input = LegacyImportInput {
        fieldnotes_db_path: None,
        photo_vault_dir: Some(pv_dir.clone()),
        target_class: LegacyImportTargetClass::CreateNew {
            name: "PN1 Bears".to_string(),
            academic_year: Some("2026-27".to_string()),
        },
        student_mappings: Vec::new(),
        preserve_face_consent: None, // defaults to true because >= 1 opted-in student exists
        import_photovault_inbox: true,
    };

    let preview = vault.preview_legacy_import(input.clone()).expect("preview pc");
    assert!(preview.default_preserve_face_consent);
    assert!(preview.effective_preserve_face_consent);
    assert_eq!(preview.legacy_face_consent_student_count, 2);
    assert_eq!(preview.photovault_inbox_image_count, 2);
    assert_eq!(preview.counts.classroom_photos.new_count, 22);
    assert_eq!(preview.counts.unassigned_inbox_photos.new_count, 2);
    assert_eq!(preview.gallery_overflow_trims.len(), 1);
    assert_eq!(preview.gallery_overflow_trims[0].legacy_reference_count, 23);
    assert_eq!(preview.gallery_overflow_trims[0].kept_reference_count, GALLERY_CAP);
    assert_eq!(preview.gallery_overflow_trims[0].trimmed_count, 3);
    assert!(preview
        .warnings
        .iter()
        .any(|w| w.kind == LegacyImportWarningKind::MissingSourceFile));
    assert!(preview
        .warnings
        .iter()
        .any(|w| w.kind == LegacyImportWarningKind::UnsafeSourcePath));
    assert!(preview
        .warnings
        .iter()
        .any(|w| w.kind == LegacyImportWarningKind::UnknownActivityCategory));
    assert!(preview
        .warnings
        .iter()
        .any(|w| w.kind == LegacyImportWarningKind::GalleryCapTrimmed));

    let result = vault.execute_legacy_import(input).expect("execute pc");
    assert_eq!(result.counts.semesters.new_count, 1);
    assert_eq!(result.counts.photo_activities.new_count, 3);
    assert_eq!(result.counts.activity_rosters.new_count, 4);
    assert_eq!(result.counts.classroom_photos.new_count, 22);
    assert_eq!(result.counts.unassigned_inbox_photos.new_count, 2);
    assert_eq!(result.counts.student_avatars.new_count, 4);
    assert_eq!(result.counts.activity_covers.new_count, 1);
    assert_eq!(result.counts.photo_tags.new_count, 5); // tag on missing photo 23 skipped!
    assert_eq!(result.counts.photo_report_selections.new_count, 4); // selection on missing photo 23 skipped!
    assert_eq!(result.counts.photo_report_done.new_count, 1);
    assert_eq!(result.counts.photo_report_notices.new_count, 1);
    assert_eq!(result.counts.face_references.new_count, 21); // 20 for Jesper + 1 for Mia
    assert_eq!(result.counts.face_enrolments.new_count, 3); // 2 for Jesper + 1 for Mia
    assert_eq!(result.counts.face_rejections.new_count, 1);
    assert_eq!(result.counts.face_dismissals.new_count, 1);

    // Verify semesters, activities, categories, cover, exact manual rosters
    let semesters = vault.list_semesters(true).expect("list semesters");
    assert_eq!(semesters.len(), 1);
    assert_eq!(semesters[0].name, "Fall 2026");

    let activities = vault
        .list_photo_activities(ListPhotoActivitiesFilter {
            class_id: result.target_class_id.clone(),
            semester_id: semesters[0].id.clone(),
            category: None,
        })
        .expect("list activities");
    assert_eq!(activities.len(), 3);
    let story = activities
        .iter()
        .find(|a| a.name == "Story Circle")
        .expect("Story Circle");
    assert_eq!(story.category, Some(ActivityCategory::English));
    assert!(vault
        .resolve_photo_activity_cover_path(&story.id)
        .expect("cover path")
        .is_some());
    let rhythm = activities
        .iter()
        .find(|a| a.name == "Rhythm Band")
        .expect("Rhythm Band");
    assert_eq!(rhythm.category, None); // unknown Music -> NULL

    // Verify students, avatars (.jpg/.HEIC/.png/.webp), face_consent, and GALLERY_CAP = 20 prioritization
    let students = vault
        .list_students(&result.target_class_id, true)
        .expect("list students");
    assert_eq!(students.len(), 4);
    for stu in &students {
        assert!(
            vault
                .resolve_student_avatar_path(&stu.id)
                .expect("avatar path")
                .is_some(),
            "Expected avatar copied for {}",
            stu.full_name
        );
    }
    let jesper = students.iter().find(|s| s.short_name == "Jesper").expect("Jesper");
    assert!(jesper.face_consent);
    let jesper_refs = vault
        .list_face_references_for_student(&jesper.id)
        .expect("jesper face refs");
    assert_eq!(jesper_refs.len(), GALLERY_CAP);
    let enrol_refs: Vec<_> = jesper_refs
        .iter()
        .filter(|r| r.enrolment_relative_path.is_some())
        .collect();
    assert_eq!(enrol_refs.len(), 2, "Both enrolment portraits must be prioritized first");
    for er in &enrol_refs {
        assert!(vault
            .resolve_face_enrolment_path(&er.id)
            .expect("enrol path")
            .is_some());
    }
    // Verify the 18 kept photo refs are the NEWEST ones (added_at 2026-09-04..=2026-09-21, NOT 01/02/03!)
    let photo_ref_dates: Vec<&str> = jesper_refs
        .iter()
        .filter(|r| r.photo_id.is_some())
        .map(|r| r.added_at.as_str())
        .collect();
    assert_eq!(photo_ref_dates.len(), 18);
    assert!(!photo_ref_dates.contains(&"2026-09-01T12:00:00Z"));
    assert!(!photo_ref_dates.contains(&"2026-09-02T12:00:00Z"));
    assert!(!photo_ref_dates.contains(&"2026-09-03T12:00:00Z"));
    assert!(photo_ref_dates.contains(&"2026-09-21T12:00:00Z"));

    // Verify activity detail, tags with face boxes, rejections, dismissals, rosters, report Done & notices
    let story_detail = vault
        .get_photo_activity_detail(&story.id)
        .expect("story detail");
    assert_eq!(story_detail.photos.len(), 20);
    let jesper_roster = story_detail
        .roster
        .iter()
        .find(|r| r.student_id == jesper.id)
        .expect("jesper roster");
    assert_eq!(jesper_roster.photo_count, 5);
    let img1 = story_detail
        .photos
        .iter()
        .find(|p| p.original_filename == "img_01.jpg")
        .expect("img_01");
    assert!(vault
        .resolve_classroom_photo_path(&img1.id)
        .expect("photo path")
        .is_some());
    let img1_tag = story_detail
        .tags
        .iter()
        .find(|t| t.photo_id == img1.id && t.student_id == jesper.id)
        .expect("img1 face chip tag");
    assert_eq!(img1_tag.source, PhotoTagSource::FaceChip);
    assert!(img1_tag.face_box.is_some());

    let dismissals = vault
        .list_face_dismissals_for_photo(&img1.id)
        .expect("dismissals");
    assert_eq!(dismissals.len(), 1);
    let img2 = story_detail
        .photos
        .iter()
        .find(|p| p.original_filename == "img_02.jpg")
        .expect("img_02");
    let rejections = vault
        .list_face_rejections_for_photo(&img2.id)
        .expect("rejections");
    assert_eq!(rejections.len(), 1);

    // Verify unassigned inbox photos
    let unassigned = vault
        .list_unassigned_classroom_photos()
        .expect("unassigned photos");
    assert_eq!(unassigned.len(), 2);

    // Verify semester photo report is Ready & Done (2 activities: English + Art, 2 picks each)
    let sem_report = vault
        .get_student_semester_photo_report(&jesper.id, &semesters[0].id)
        .expect("jesper semester report");
    assert_eq!(sem_report.status, PhotoReportStatus::Done);
    assert!(sem_report.is_ready);
    assert!(sem_report.is_done);

    let notices = vault.list_photo_report_notices().expect("notices");
    assert_eq!(notices.len(), 1);

    // STRICT ADR-0019 CHECK: zero raw ONNX embedding bytes anywhere in vault.db or vault.db-wal!
    assert_no_raw_onnx_embeddings_in_vault_db(vault.root());

    // Live PhotoVault files remain 100% untouched byte-for-byte & mtime!
    assert_sqlite_files_untouched(&before, &pv_db);
}

#[test]
fn demotes_face_tags_and_skips_biometrics_when_preserve_face_consent_is_false() {
    let dir = TempDir::new().expect("temp dir");
    let mut vault = Vault::create(&dir.path().join("Vault")).expect("create vault");
    let (pv_dir, _live_conn) = create_wal_photo_coverage_fixture(dir.path());

    let result = vault
        .execute_legacy_import(LegacyImportInput {
            fieldnotes_db_path: None,
            photo_vault_dir: Some(pv_dir),
            target_class: LegacyImportTargetClass::CreateNew {
                name: "Consent Off Class".to_string(),
                academic_year: None,
            },
            student_mappings: Vec::new(),
            preserve_face_consent: Some(false),
            import_photovault_inbox: false,
        })
        .expect("execute consent-off import");

    assert!(!result.effective_preserve_face_consent);
    assert_eq!(result.counts.unassigned_inbox_photos.new_count, 0);
    assert_eq!(result.counts.face_references.new_count, 0);
    assert_eq!(result.counts.face_enrolments.new_count, 0);
    assert_eq!(result.counts.face_rejections.new_count, 0);
    assert_eq!(result.counts.face_dismissals.new_count, 0);

    let students = vault
        .list_students(&result.target_class_id, true)
        .expect("students");
    for stu in &students {
        assert!(!stu.face_consent, "face_consent must be 0 when toggle is off");
        assert!(vault
            .list_face_references_for_student(&stu.id)
            .expect("refs")
            .is_empty());
    }

    // No enrolment directory files should exist
    let enrol_root = vault.classroom_photos_dir().join("enrolments");
    assert!(!enrol_root.exists());

    // Face-bound tags must be demoted to 'was a face tag' with face_box = None; manual tags stay manual
    let semesters = vault.list_semesters(true).expect("semesters");
    let activities = vault
        .list_photo_activities(ListPhotoActivitiesFilter {
            class_id: result.target_class_id.clone(),
            semester_id: semesters[0].id.clone(),
            category: None,
        })
        .expect("activities");
    let story = activities
        .iter()
        .find(|a| a.name == "Story Circle")
        .expect("Story Circle");
    let detail = vault.get_photo_activity_detail(&story.id).expect("detail");
    let jesper = students.iter().find(|s| s.short_name == "Jesper").expect("Jesper");
    let leo = students.iter().find(|s| s.short_name == "Leonardo").expect("Leonardo");

    let jesper_tags: Vec<_> = detail
        .tags
        .iter()
        .filter(|t| t.student_id == jesper.id)
        .collect();
    assert_eq!(jesper_tags.len(), 2);
    for t in jesper_tags {
        assert_eq!(t.source, PhotoTagSource::WasAFaceTag);
        assert_eq!(t.face_box, None);
    }

    let leo_tag = detail
        .tags
        .iter()
        .find(|t| t.student_id == leo.id)
        .expect("manual tag");
    assert_eq!(leo_tag.source, PhotoTagSource::Manual);
    assert_eq!(leo_tag.face_box, None);

    assert_no_raw_onnx_embeddings_in_vault_db(vault.root());
}

#[test]
fn dual_source_unified_merge_supports_auto_matching_manual_overrides_and_existing_class() {
    let dir = TempDir::new().expect("temp dir");
    let mut vault = Vault::create(&dir.path().join("Vault")).expect("create vault");
    let (fn_db, fn_conn) = create_wal_fieldnotes_fixture(dir.path());
    fn_conn
        .execute_batch(
            "INSERT INTO students (id, class_id, full_name, short_name, nickname, pronouns, avatar_color, active, created_at, updated_at) VALUES
                (2, 1, 'Leo Park', 'Leo', NULL, 'he/him', 'emerald', 1, '2026-08-20T08:06:00Z', '2026-08-20T08:06:00Z');",
        )
        .expect("add Leo to fieldnotes");
    let (pv_dir, _pv_conn) = create_wal_photo_coverage_fixture(dir.path());

    // Pre-create an existing Cubby Class with one pre-existing student ("Jesper") who ALREADY has an avatar
    let existing_class = vault
        .create_class(CreateClassInput {
            name: "Unified PN1".to_string(),
            academic_year: Some("2026-27".to_string()),
            coverage_radar_target: Some(3),
        })
        .expect("create existing class");
    let existing_jesper = vault
        .create_student(CreateStudentInput {
            class_id: existing_class.id.clone(),
            full_name: "Jesper Sorensen".to_string(),
            short_name: "Jesper".to_string(),
            ..Default::default()
        })
        .expect("create existing jesper");
    let custom_avatar = dir.path().join("existing_jesper_avatar.png");
    fs::write(&custom_avatar, b"existing-cubby-avatar").expect("write existing avatar");
    let existing_jesper = vault
        .set_student_avatar_from_file(&existing_jesper.id, &custom_avatar)
        .expect("set existing avatar");
    let original_jesper_avatar_sha = existing_jesper.avatar_sha256.clone().expect("sha");

    // Manual override: pair FieldNotes Leo ("2") with Photo Coverage Leonardo ("3"),
    // and force Photo Coverage Zoe ("4") to CreateNew explicitly.
    let input = LegacyImportInput {
        fieldnotes_db_path: Some(fn_db.clone()),
        photo_vault_dir: Some(pv_dir.clone()),
        target_class: LegacyImportTargetClass::ExistingClass {
            class_id: existing_class.id.clone(),
        },
        student_mappings: vec![
            StudentMappingOverride {
                fieldnotes_student_id: Some("2".to_string()),
                photo_coverage_student_id: Some("3".to_string()),
                target: None,
            },
            StudentMappingOverride {
                fieldnotes_student_id: None,
                photo_coverage_student_id: Some("4".to_string()),
                target: Some(StudentMappingTarget::CreateNew),
            },
        ],
        preserve_face_consent: Some(true),
        import_photovault_inbox: false,
    };

    let preview = vault
        .preview_legacy_import(input.clone())
        .expect("preview dual-source");
    // Expected 4 unified rows:
    // 1. Leo (FN 2) + Leonardo (PC 3) -> CreateNew (manual override)
    // 2. Zoe (PC 4) -> CreateNew (manual override)
    // 3. Mia (FN 1) + mia (PC 2) -> CreateNew (case-insensitive auto-match!)
    // 4. Jesper (PC 1) -> MatchExisting (existing_jesper!)
    assert_eq!(preview.student_matches.len(), 4);

    let mia_row = preview
        .student_matches
        .iter()
        .find(|r| r.fieldnotes_student_id.as_deref() == Some("1"))
        .expect("Mia row");
    assert_eq!(mia_row.photo_coverage_student_id.as_deref(), Some("2"));
    assert!(mia_row.auto_matched);
    assert_eq!(mia_row.resolved_pronouns.as_deref(), Some("she/her"));
    assert!(mia_row.photo_coverage_has_avatar);
    assert!(mia_row.resolved_face_consent);

    let leo_row = preview
        .student_matches
        .iter()
        .find(|r| r.fieldnotes_student_id.as_deref() == Some("2"))
        .expect("Leo override row");
    assert_eq!(leo_row.photo_coverage_student_id.as_deref(), Some("3"));
    assert!(!leo_row.auto_matched);

    let jesper_row = preview
        .student_matches
        .iter()
        .find(|r| r.photo_coverage_student_id.as_deref() == Some("1"))
        .expect("Jesper existing row");
    assert_eq!(jesper_row.resolved_student_id, existing_jesper.id);
    assert_eq!(jesper_row.resolution, StudentMatchResolution::MatchExisting);

    let result = vault
        .execute_legacy_import(input)
        .expect("execute dual-source merge");
    assert_eq!(result.target_class_id, existing_class.id);

    // Zero duplicate students: exactly 4 students in Unified PN1!
    let students = vault
        .list_students(&existing_class.id, true)
        .expect("students after merge");
    assert_eq!(students.len(), 4);

    // Existing Jesper kept his original Cubby avatar (not overwritten!) AND gained face_consent + refs
    let jesper_after = vault.get_student(&existing_jesper.id).expect("jesper");
    assert_eq!(
        jesper_after.avatar_sha256.as_deref(),
        Some(original_jesper_avatar_sha.as_str())
    );
    assert!(jesper_after.face_consent);
    assert_eq!(
        vault
            .list_face_references_for_student(&existing_jesper.id)
            .expect("refs")
            .len(),
        GALLERY_CAP
    );

    // Merged Mia has FieldNotes pronouns/aliases AND Photo Coverage HEIC avatar + face_consent
    let mia = students.iter().find(|s| s.short_name == "Mia").expect("Mia");
    assert_eq!(mia.pronouns.as_deref(), Some("she/her"));
    assert_eq!(mia.aliases, vec!["Mimi"]);
    assert!(mia.face_consent);
    assert!(vault
        .resolve_student_avatar_path(&mia.id)
        .expect("mia avatar")
        .is_some());

    // Manually paired Leo has FieldNotes name + Photo Coverage tag & avatar!
    let leo = students.iter().find(|s| s.short_name == "Leo").expect("Leo");
    assert_eq!(leo.full_name, "Leo Park");
    assert!(vault
        .resolve_student_avatar_path(&leo.id)
        .expect("leo avatar")
        .is_some());
}

#[test]
fn rerun_is_idempotent_preserves_post_import_edits_and_emits_hlc_sync_ops() {
    let dir = TempDir::new().expect("temp dir");
    let mut vault = Vault::create(&dir.path().join("Vault")).expect("create vault");
    let (fn_db, _fn_conn) = create_wal_fieldnotes_fixture(dir.path());
    let (pv_dir, _pv_conn) = create_wal_photo_coverage_fixture(dir.path());

    let input = LegacyImportInput {
        fieldnotes_db_path: Some(fn_db.clone()),
        photo_vault_dir: Some(pv_dir.clone()),
        target_class: LegacyImportTargetClass::CreateFromFieldNotes,
        student_mappings: Vec::new(),
        preserve_face_consent: Some(true),
        import_photovault_inbox: true,
    };

    // Pass 1
    let first = vault
        .execute_legacy_import(input.clone())
        .expect("first import");
    assert!(first.copied_media_files > 0);

    // Verify normal HLC sync triggers fired into sync_outbox
    let outbox_count: i64 = vault
        .conn()
        .query_row("SELECT COUNT(*) FROM sync_outbox", [], |r| r.get(0))
        .expect("count outbox");
    assert!(
        outbox_count > 30,
        "Expected HLC sync_outbox entries for imported Classroom Hub rows, got {outbox_count}"
    );

    // Apply post-import Cubby edits: rename Mia, revoke Mia's face_consent, edit observation text
    let students = vault
        .list_students(&first.target_class_id, true)
        .expect("students");
    let mia = students.iter().find(|s| s.short_name == "Mia").expect("Mia");
    vault
        .update_student(UpdateStudentInput {
            id: mia.id.clone(),
            full_name: Some("Mia Chen-Edited".to_string()),
            pronouns: Some("they/them".to_string()),
            face_consent: Some(false),
            ..Default::default()
        })
        .expect("edit Mia after import");

    let obs = vault
        .list_observations(&ListObservationsFilter {
            class_id: first.target_class_id.clone(),
            ..Default::default()
        })
        .expect("obs");
    vault
        .update_observation(UpdateObservationInput {
            id: obs[0].id.clone(),
            raw_text: Some("Teacher refined this observation in Cubby.".to_string()),
            ..Default::default()
        })
        .expect("edit observation after import");

    // Re-run preview: every single entity must show new_count == 0 and already_imported_skipped > 0!
    let preview2 = vault
        .preview_legacy_import(input.clone())
        .expect("second preview");
    assert_eq!(preview2.counts.classes.new_count, 0);
    assert_eq!(preview2.counts.students.new_count, 0);
    assert_eq!(preview2.counts.observations.new_count, 0);
    assert_eq!(preview2.counts.semesters.new_count, 0);
    assert_eq!(preview2.counts.photo_activities.new_count, 0);
    assert_eq!(preview2.counts.classroom_photos.new_count, 0);
    assert_eq!(preview2.counts.unassigned_inbox_photos.new_count, 0);
    assert_eq!(preview2.counts.photo_tags.new_count, 0);
    assert_eq!(preview2.counts.photo_report_selections.new_count, 0);
    assert_eq!(preview2.counts.photo_report_done.new_count, 0);
    assert_eq!(preview2.counts.face_references.new_count, 0);
    assert_eq!(preview2.counts.face_rejections.new_count, 0);
    assert_eq!(preview2.counts.face_dismissals.new_count, 0);
    assert_eq!(preview2.counts.classroom_photos.already_imported_skipped, 22);
    assert_eq!(preview2.estimated_copied_media_bytes, 0);

    // Re-run execute: zero files copied, zero duplicates, all post-import edits preserved!
    let second = vault.execute_legacy_import(input).expect("second import");
    assert_eq!(second.copied_media_files, 0);
    assert_eq!(second.copied_media_bytes, 0);

    let mia_after = vault.get_student(&mia.id).expect("mia after rerun");
    assert_eq!(mia_after.full_name, "Mia Chen-Edited");
    assert_eq!(mia_after.pronouns.as_deref(), Some("they/them"));
    assert!(
        !mia_after.face_consent,
        "Re-run must NOT overwrite post-import revoked face_consent"
    );

    let obs_after = vault
        .list_observations(&ListObservationsFilter {
            class_id: first.target_class_id.clone(),
            ..Default::default()
        })
        .expect("obs after rerun");
    assert_eq!(obs_after.len(), 1);
    assert_eq!(
        obs_after[0].raw_text,
        "Teacher refined this observation in Cubby."
    );
}

#[test]
fn atomic_rollback_reverts_sqlite_and_unlinks_copied_media_on_failure() {
    let dir = TempDir::new().expect("temp dir");
    let mut vault = Vault::create(&dir.path().join("Vault")).expect("create vault");
    let (fn_db, _fn_conn) = create_wal_fieldnotes_fixture(dir.path());
    let (pv_dir, _pv_conn) = create_wal_photo_coverage_fixture(dir.path());

    let err = vault
        .execute_legacy_import_with_fault(
            LegacyImportInput {
                fieldnotes_db_path: Some(fn_db),
                photo_vault_dir: Some(pv_dir),
                target_class: LegacyImportTargetClass::CreateFromFieldNotes,
                student_mappings: Vec::new(),
                preserve_face_consent: Some(true),
                import_photovault_inbox: true,
            },
            "before_commit",
        )
        .expect_err("expected injected failure");
    assert!(matches!(err, VaultError::Io(_)));

    // SQLite must be 100% rolled back (0 classes, 0 semesters, 0 photos, 0 sync_outbox rows)
    assert!(vault.list_classes(true).expect("classes").is_empty());
    assert!(vault.list_semesters(true).expect("semesters").is_empty());
    let photo_count: i64 = vault
        .conn()
        .query_row("SELECT COUNT(*) FROM classroom_photos", [], |r| r.get(0))
        .expect("photo count");
    assert_eq!(photo_count, 0);
    let outbox_count: i64 = vault
        .conn()
        .query_row("SELECT COUNT(*) FROM sync_outbox", [], |r| r.get(0))
        .expect("outbox count");
    assert_eq!(outbox_count, 0);

    // Every newly copied media file and empty subdirectory under classroom_photos/ must be cleaned up!
    fn count_files_recursive(dir: &Path) -> usize {
        if !dir.exists() {
            return 0;
        }
        let mut total = 0;
        for entry in fs::read_dir(dir).expect("read_dir").flatten() {
            let p = entry.path();
            if p.is_dir() {
                total += count_files_recursive(&p);
            } else {
                total += 1;
            }
        }
        total
    }
    assert_eq!(
        count_files_recursive(&vault.classroom_photos_dir()),
        0,
        "All staged photos, avatars, covers, and enrolments must be unlinked on rollback"
    );
}

#[test]
fn detects_duplicate_photo_sha256_in_same_activity_and_flags_name_collisions() {
    let dir = TempDir::new().expect("temp dir");
    let mut vault = Vault::create(&dir.path().join("Vault"))
        .expect("create vault")
        .with_trash_adapter(std::sync::Arc::new(
            crate::vault::trash::FakeTrashAdapter::new(),
        ));
    let (fn_db, fn_conn) = create_wal_fieldnotes_fixture(dir.path());
    // Add a second FieldNotes student sharing the same short_name 'Mia' to trigger a collision!
    fn_conn
        .execute_batch(
            "INSERT INTO students (id, class_id, full_name, short_name, nickname, pronouns, avatar_color, active, created_at, updated_at) VALUES
                (9, 1, 'Mia Wong', 'Mia', NULL, 'she/her', 'blue', 1, '2026-08-20T08:10:00Z', '2026-08-20T08:10:00Z');",
        )
        .expect("insert colliding student");
    let (pv_dir, _pv_conn) = create_wal_photo_coverage_fixture(dir.path());

    // 1. Name collision surfaces a clear warning instead of silently mis-merging
    let collision_preview = vault
        .preview_legacy_import(LegacyImportInput {
            fieldnotes_db_path: Some(fn_db),
            photo_vault_dir: Some(pv_dir.clone()),
            target_class: LegacyImportTargetClass::CreateFromFieldNotes,
            ..Default::default()
        })
        .expect("preview with collision");
    assert!(collision_preview
        .warnings
        .iter()
        .any(|w| w.kind == LegacyImportWarningKind::NameCollision));
    assert!(collision_preview
        .student_matches
        .iter()
        .any(|r| r.collision_warning.is_some()));

    // 2. Duplicate content_sha256 detection within the same target activity:
    // Import Photo Coverage once, then delete one photo row and re-insert the EXACT same file
    // under a fresh random UUID into the same activity, then preview/execute again.
    let pc_input = LegacyImportInput {
        fieldnotes_db_path: None,
        photo_vault_dir: Some(pv_dir.clone()),
        target_class: LegacyImportTargetClass::CreateNew {
            name: "Dedup Class".to_string(),
            academic_year: None,
        },
        student_mappings: Vec::new(),
        preserve_face_consent: Some(false),
        import_photovault_inbox: false,
    };
    let first = vault
        .execute_legacy_import(pc_input.clone())
        .expect("first pc import");
    let semesters = vault.list_semesters(true).expect("semesters");
    let activities = vault
        .list_photo_activities(ListPhotoActivitiesFilter {
            class_id: first.target_class_id.clone(),
            semester_id: semesters[0].id.clone(),
            category: None,
        })
        .expect("activities");
    let story = activities
        .iter()
        .find(|a| a.name == "Story Circle")
        .expect("Story Circle");
    let detail = vault.get_photo_activity_detail(&story.id).expect("detail");
    let img1 = detail
        .photos
        .iter()
        .find(|p| p.original_filename == "img_01.jpg")
        .expect("img_01");
    vault
        .delete_classroom_photo(&img1.id)
        .expect("delete deterministic photo");
    // Re-import the exact same file via normal Vault API (different random UUID, same activity & SHA-256!)
    let manual_photo = vault
        .import_classroom_photo_from_file(crate::vault::ImportClassroomPhotoInput {
            source_path: pv_dir.join("assets").join("photos").join("img_01.jpg"),
            activity_id: Some(story.id.clone()),
            captured_at: None,
        })
        .expect("manual re-import of identical bytes");
    assert_ne!(manual_photo.id, img1.id);

    let dedup_preview = vault
        .preview_legacy_import(pc_input.clone())
        .expect("dedup preview");
    assert_eq!(
        dedup_preview.counts.classroom_photos.new_count, 0,
        "Identical SHA-256 photo in same activity must be detected as already_imported_skipped"
    );
    assert_eq!(
        dedup_preview
            .counts
            .classroom_photos
            .already_imported_skipped,
        22
    );
    let dedup_exec = vault.execute_legacy_import(pc_input).expect("dedup exec");
    assert_eq!(dedup_exec.copied_media_files, 0);
}

#[test]
fn detects_default_macos_legacy_sources_in_home() {
    let dir = TempDir::new().expect("temp home");
    let home = dir.path();

    // 1. Neither exists
    let empty = crate::vault::detect_default_legacy_sources_in_home(home);
    assert_eq!(empty.fieldnotes_db_path, None);
    assert_eq!(empty.photo_vault_dir, None);

    // 2. Empty PhotoVault folder without vault.db is ignored
    let pv_dir = home.join("Documents").join("PhotoVault");
    fs::create_dir_all(&pv_dir).expect("create empty PhotoVault");
    let no_db = crate::vault::detect_default_legacy_sources_in_home(home);
    assert_eq!(no_db.photo_vault_dir, None);

    // 3. Create both default macOS locations
    let fn_db = home
        .join("Library")
        .join("Application Support")
        .join("FieldNotes")
        .join("fieldnotes.db");
    fs::create_dir_all(fn_db.parent().expect("parent")).expect("create FieldNotes dir");
    fs::write(&fn_db, b"sqlite-placeholder").expect("write fieldnotes.db");
    fs::write(pv_dir.join("vault.db"), b"sqlite-placeholder").expect("write vault.db");

    let detected = crate::vault::detect_default_legacy_sources_in_home(home);
    assert_eq!(
        detected.fieldnotes_db_path.as_deref(),
        Some(fn_db.to_string_lossy().as_ref())
    );
    assert_eq!(
        detected.photo_vault_dir.as_deref(),
        Some(pv_dir.to_string_lossy().as_ref())
    );
}

#[test]
fn fieldnotes_null_timestamps_produce_stable_fingerprint_and_readonly_db_opens() {
    use std::os::unix::fs::PermissionsExt;

    let dir = TempDir::new().expect("temp dir");
    let fn_db = dir.path().join("null_ts_fieldnotes.db");
    {
        let conn = Connection::open(&fn_db).expect("open fn db");
        conn.execute_batch(
            "PRAGMA journal_mode = WAL;
             CREATE TABLE classes (id INTEGER PRIMARY KEY, name TEXT NOT NULL, created_at TEXT);
             CREATE TABLE students (id INTEGER PRIMARY KEY, class_id INTEGER NOT NULL, full_name TEXT NOT NULL, short_name TEXT, created_at TEXT);
             CREATE TABLE observations (id INTEGER PRIMARY KEY, class_id INTEGER NOT NULL, raw_text TEXT NOT NULL, observed_at TEXT);
             INSERT INTO classes (id, name, created_at) VALUES (1, 'K2 Bears', NULL);
             INSERT INTO students (id, class_id, full_name, short_name, created_at) VALUES (10, 1, 'Maya Chen', 'Maya', NULL);
             INSERT INTO observations (id, class_id, raw_text, observed_at) VALUES (100, 1, 'Shared blocks.', NULL);",
        )
        .expect("seed null ts db");
    }

    // Make the source .db read-only (0o444) to test WAL-safe copy permission handling.
    let mut perms = fs::metadata(&fn_db).expect("meta").permissions();
    perms.set_mode(0o444);
    fs::set_permissions(&fn_db, perms).expect("set readonly");

    let mut vault = Vault::create(&dir.path().join("Vault")).expect("create vault");
    let input = LegacyImportInput {
        fieldnotes_db_path: Some(fn_db.clone()),
        photo_vault_dir: None,
        target_class: LegacyImportTargetClass::CreateNew {
            name: "K2 Bears".to_string(),
            academic_year: None,
        },
        student_mappings: vec![],
        preserve_face_consent: Some(false),
        import_photovault_inbox: false,
    };

    let preview1 = vault
        .preview_legacy_import(input.clone())
        .expect("preview 1 on readonly null-ts db");
    std::thread::sleep(std::time::Duration::from_millis(20));
    let preview2 = vault
        .preview_legacy_import(input.clone())
        .expect("preview 2");
    assert_eq!(
        preview1.fieldnotes_fingerprint, preview2.fieldnotes_fingerprint,
        "NULL timestamps must produce deterministic fingerprint across calls"
    );
    assert_eq!(
        preview1.student_matches[0].resolved_student_id,
        preview2.student_matches[0].resolved_student_id
    );

    let exec = vault
        .execute_legacy_import(input.clone())
        .expect("execute import");
    assert_eq!(exec.fieldnotes_fingerprint, preview1.fieldnotes_fingerprint);
    assert_eq!(exec.counts.students.new_count, 1);
    assert_eq!(exec.counts.observations.new_count, 1);

    // Re-running preview must recognize everything as already imported (idempotent).
    let rerun_preview = vault.preview_legacy_import(input).expect("rerun preview");
    assert_eq!(rerun_preview.counts.students.new_count, 0);
    assert_eq!(rerun_preview.counts.students.already_imported_skipped, 1);
    assert_eq!(rerun_preview.counts.observations.new_count, 0);
    assert_eq!(rerun_preview.counts.observations.already_imported_skipped, 1);

    // Restore writable permissions so TempDir cleanup succeeds cleanly.
    let mut restore = fs::metadata(&fn_db).expect("meta").permissions();
    restore.set_mode(0o644);
    let _ = fs::set_permissions(&fn_db, restore);
}

#[test]
fn photo_tags_respect_per_student_consent_and_strip_was_a_face_tag_boxes() {
    let dir = TempDir::new().expect("temp dir");
    let pv_dir = dir.path().join("PhotoVault");
    fs::create_dir_all(pv_dir.join("assets").join("photos")).expect("mkdir photos");
    fs::write(
        pv_dir.join("assets").join("photos").join("group.jpg"),
        b"fake-group-jpg-bytes",
    )
    .expect("write group.jpg");

    let pc_db = pv_dir.join("vault.db");
    {
        let conn = Connection::open(&pc_db).expect("open pc db");
        conn.execute_batch(
            "CREATE TABLE semesters (id INTEGER PRIMARY KEY, name TEXT NOT NULL, start_date TEXT, end_date TEXT, archived INTEGER DEFAULT 0, created_at TEXT, updated_at TEXT);
             CREATE TABLE students (id INTEGER PRIMARY KEY, name TEXT NOT NULL, face_consent INTEGER DEFAULT 0, created_at TEXT, updated_at TEXT);
             CREATE TABLE activities (id INTEGER PRIMARY KEY, semester_id INTEGER NOT NULL, name TEXT NOT NULL, date TEXT NOT NULL, category TEXT, created_at TEXT, updated_at TEXT);
             CREATE TABLE roster (activity_id INTEGER NOT NULL, student_id INTEGER NOT NULL, photo_count INTEGER DEFAULT 0);
             CREATE TABLE photos (id INTEGER PRIMARY KEY, activity_id INTEGER NOT NULL, relative_path TEXT NOT NULL, original_filename TEXT NOT NULL, content_hash TEXT, created_at TEXT, updated_at TEXT);
             CREATE TABLE faces (id INTEGER PRIMARY KEY, photo_id INTEGER NOT NULL, box_x REAL, box_y REAL, box_w REAL, box_h REAL, embedding BLOB);
             CREATE TABLE photo_tags (photo_id INTEGER NOT NULL, student_id INTEGER NOT NULL, source TEXT NOT NULL, face_id INTEGER, created_at TEXT, updated_at TEXT);

             INSERT INTO semesters VALUES (1, '2026-27 Fall', '2026-09-01', '2027-01-31', 0, '2026-09-01T00:00:00Z', '2026-09-01T00:00:00Z');
             INSERT INTO students VALUES (1, 'Maya', 1, '2026-09-01T00:00:00Z', '2026-09-01T00:00:00Z');
             INSERT INTO students VALUES (2, 'Leo', 0, '2026-09-01T00:00:00Z', '2026-09-01T00:00:00Z');
             INSERT INTO activities VALUES (1, 1, 'Painting', '2026-10-10', 'Art', '2026-10-10T09:00:00Z', '2026-10-10T09:00:00Z');
             INSERT INTO photos VALUES (1, 1, 'assets/photos/group.jpg', 'group.jpg', 'hash-group', '2026-10-10T09:05:00Z', '2026-10-10T09:05:00Z');
             INSERT INTO faces VALUES (10, 1, 0.1, 0.1, 0.2, 0.2, X'DEADBEEF');
             INSERT INTO faces VALUES (11, 1, 0.5, 0.1, 0.2, 0.2, X'DEADBEEF');
             -- Consented student Maya has a 'was a face tag' row still pointing to legacy face 10
             INSERT INTO photo_tags VALUES (1, 1, 'was a face tag', 10, '2026-10-10T09:10:00Z', '2026-10-10T09:10:00Z');
             -- Unconsented student Leo has a 'face chip' row pointing to legacy face 11
             INSERT INTO photo_tags VALUES (1, 2, 'face chip', 11, '2026-10-10T09:10:00Z', '2026-10-10T09:10:00Z');",
        )
        .expect("seed pc db");
    }

    let mut vault = Vault::create(&dir.path().join("Vault")).expect("create vault");
    let res = vault
        .execute_legacy_import(LegacyImportInput {
            fieldnotes_db_path: None,
            photo_vault_dir: Some(pv_dir.clone()),
            target_class: LegacyImportTargetClass::CreateNew {
                name: "K2 Bears".to_string(),
                academic_year: None,
            },
            student_mappings: vec![],
            preserve_face_consent: Some(true),
            import_photovault_inbox: false,
        })
        .expect("execute pc import");

    let students = vault
        .list_students(&res.target_class_id, true)
        .expect("students");
    let maya = students.iter().find(|s| s.short_name == "Maya").expect("maya");
    let leo = students.iter().find(|s| s.short_name == "Leo").expect("leo");
    assert!(maya.face_consent);
    assert!(!leo.face_consent);

    let sems = vault.list_semesters(true).expect("sems");
    let acts = vault
        .list_photo_activities(crate::vault::ListPhotoActivitiesFilter {
            class_id: res.target_class_id.clone(),
            semester_id: sems[0].id.clone(),
            category: None,
        })
        .expect("acts");
    let detail = vault
        .get_photo_activity_detail(&acts[0].id)
        .expect("detail");
    let maya_tag = detail
        .tags
        .iter()
        .find(|t| t.student_id == maya.id)
        .expect("maya tag");
    assert_eq!(maya_tag.source, PhotoTagSource::WasAFaceTag);
    assert!(
        maya_tag.face_box.is_none(),
        "was a face tag must ALWAYS strip face_box even when student has face_consent"
    );

    let leo_tag = detail
        .tags
        .iter()
        .find(|t| t.student_id == leo.id)
        .expect("leo tag");
    assert_eq!(
        leo_tag.source,
        PhotoTagSource::WasAFaceTag,
        "face-bound tag for unconsented student must be demoted to was a face tag"
    );
    assert!(
        leo_tag.face_box.is_none(),
        "face-bound tag for unconsented student must strip face_box"
    );
}

#[test]
fn rejects_duplicate_existing_student_override_and_cross_class_reimport_collision() {
    let dir = TempDir::new().expect("temp dir");
    let fn_db = dir.path().join("fn.db");
    {
        let conn = Connection::open(&fn_db).expect("open fn db");
        conn.execute_batch(
            "CREATE TABLE classes (id INTEGER PRIMARY KEY, name TEXT NOT NULL, created_at TEXT);
             CREATE TABLE students (id INTEGER PRIMARY KEY, class_id INTEGER NOT NULL, full_name TEXT NOT NULL, short_name TEXT, created_at TEXT);
             CREATE TABLE observations (id INTEGER PRIMARY KEY, class_id INTEGER NOT NULL, raw_text TEXT NOT NULL, observed_at TEXT);
             INSERT INTO classes VALUES (1, 'K2 Bears', '2026-09-01T00:00:00Z');
             INSERT INTO students VALUES (1, 1, 'Maya Chen', 'Maya', '2026-09-01T00:00:00Z');
             INSERT INTO students VALUES (2, 1, 'Leo Wang', 'Leo', '2026-09-01T00:00:00Z');
             INSERT INTO observations VALUES (1, 1, 'Built a tower.', '2026-10-01T09:00:00Z');",
        )
        .expect("seed fn db");
    }

    let mut vault = Vault::create(&dir.path().join("Vault")).expect("create vault");
    let cls_a = vault
        .create_class(CreateClassInput {
            name: "Class A".to_string(),
            ..Default::default()
        })
        .expect("cls A");
    let existing_stu = vault
        .create_student(CreateStudentInput {
            class_id: cls_a.id.clone(),
            full_name: "Existing Child".to_string(),
            short_name: "Existing".to_string(),
            ..Default::default()
        })
        .expect("existing stu");

    // 1. Two overrides targeting the same ExistingStudent must fail validation.
    let dup_err = vault
        .preview_legacy_import(LegacyImportInput {
            fieldnotes_db_path: Some(fn_db.clone()),
            photo_vault_dir: None,
            target_class: LegacyImportTargetClass::ExistingClass {
                class_id: cls_a.id.clone(),
            },
            student_mappings: vec![
                StudentMappingOverride {
                    fieldnotes_student_id: Some("1".to_string()),
                    photo_coverage_student_id: None,
                    target: Some(StudentMappingTarget::ExistingStudent {
                        student_id: existing_stu.id.clone(),
                    }),
                },
                StudentMappingOverride {
                    fieldnotes_student_id: Some("2".to_string()),
                    photo_coverage_student_id: None,
                    target: Some(StudentMappingTarget::ExistingStudent {
                        student_id: existing_stu.id.clone(),
                    }),
                },
            ],
            preserve_face_consent: Some(false),
            import_photovault_inbox: false,
        })
        .expect_err("duplicate ExistingStudent override must be rejected");
    assert!(
        matches!(dup_err, VaultError::Validation(ref msg) if msg.contains("Duplicate StudentMappingOverride targeting existing student")),
        "unexpected error: {dup_err:?}"
    );

    // 2. Import into Class A cleanly, then attempt to re-import the same DB into a different Class B.
    vault
        .execute_legacy_import(LegacyImportInput {
            fieldnotes_db_path: Some(fn_db.clone()),
            photo_vault_dir: None,
            target_class: LegacyImportTargetClass::ExistingClass {
                class_id: cls_a.id.clone(),
            },
            student_mappings: vec![],
            preserve_face_consent: Some(false),
            import_photovault_inbox: false,
        })
        .expect("import into Class A");

    let cls_b = vault
        .create_class(CreateClassInput {
            name: "Class B".to_string(),
            ..Default::default()
        })
        .expect("cls B");
    let collision_err = vault
        .preview_legacy_import(LegacyImportInput {
            fieldnotes_db_path: Some(fn_db.clone()),
            photo_vault_dir: None,
            target_class: LegacyImportTargetClass::ExistingClass {
                class_id: cls_b.id.clone(),
            },
            student_mappings: vec![],
            preserve_face_consent: Some(false),
            import_photovault_inbox: false,
        })
        .expect_err("cross-class re-import collision must return Validation error");
    assert!(
        matches!(collision_err, VaultError::Validation(ref msg) if msg.contains("already imported into a different Class")),
        "unexpected error: {collision_err:?}"
    );
}
