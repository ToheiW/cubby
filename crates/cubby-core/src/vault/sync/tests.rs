use std::collections::BTreeSet;
use std::fs;

use rusqlite::{params, Connection};
use serde_json::{json, Value};
use tempfile::TempDir;
use uuid::{Uuid, Version};

use super::*;
use crate::mcp::McpServer;
use crate::vault::{
    deterministic_timetable_week_row_id, AddTimetableSlotItemInput, CreateFileAssetFromBytesInput,
    CreateLessonInput, CreateTextAssetInput, CreateThemeInput, FileInboxItemsInput,
    ImportFileAssetsInput, SaveScheduleTemplateInput, ScheduleTemplateRowInput,
    ScheduleTemplateSlotInput, TimetableItemKind, UpsertTimetableWeekRowInput, Vault,
    VAULT_ASSETS_DIRNAME, VAULT_DB_FILENAME, VAULT_INBOX_DIRNAME,
};

fn build_v8_database(db_path: &Path) -> Connection {
    let conn = Connection::open(db_path).expect("open raw v8 db");
    conn.pragma_update(None, "foreign_keys", "OFF")
        .expect("fk off");
    conn.execute_batch(
        "CREATE TABLE schema_migrations (
            version INTEGER PRIMARY KEY,
            applied_at TEXT NOT NULL
        );",
    )
    .expect("create schema_migrations");

    let migrations: &[(i64, &str)] = &[
        (1, include_str!("../migrations/0001_initial.sql")),
        (2, include_str!("../migrations/0002_reusable_assets.sql")),
        (3, include_str!("../migrations/0003_asset_groups.sql")),
        (4, include_str!("../migrations/0004_office_asset_kind.sql")),
        (5, include_str!("../migrations/0005_weekly_timetable.sql")),
        (6, include_str!("../migrations/0006_print_profiles.sql")),
        (7, include_str!("../migrations/0007_prep_checklist.sql")),
        (8, include_str!("../migrations/0008_school_calendar.sql")),
    ];

    for &(version, sql) in migrations {
        conn.execute_batch(sql)
            .unwrap_or_else(|e| panic!("apply v{version}: {e}"));
        conn.execute(
            "INSERT INTO schema_migrations (version, applied_at) VALUES (?1, '2026-01-01T00:00:00Z')",
            params![version],
        )
        .expect("record migration");
    }

    conn.pragma_update(None, "foreign_keys", "ON")
        .expect("fk on");
    conn
}

#[test]
fn migration_9_upgrades_v8_vault_lazily_backfills_asset_sha256_and_persists_new_asset_digests() {
    let dir = TempDir::new().expect("temp dir");
    let vault_root = dir.path().join("LegacyV8Vault");
    let present_dir = vault_root.join(VAULT_ASSETS_DIRNAME).join("a-present");
    fs::create_dir_all(&present_dir).expect("mkdir a-present");
    fs::create_dir_all(vault_root.join(VAULT_INBOX_DIRNAME)).expect("mkdir inbox");

    let present_bytes = b"%PDF-1.4 legacy worksheet bytes";
    fs::write(present_dir.join("sheet.pdf"), present_bytes).expect("write present pdf");

    let db_path = vault_root.join(VAULT_DB_FILENAME);
    {
        let conn = build_v8_database(&db_path);
        conn.execute(
            "INSERT INTO assets (id, title, notes_markdown, filename, relative_path, mime_type, kind, size_bytes, created_at, updated_at)
             VALUES
                ('a-present', 'Legacy Sheet', '', 'sheet.pdf', 'assets/a-present/sheet.pdf', 'application/pdf', 'pdf', ?1, '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z'),
                ('a-missing', 'Missing Sheet', '', 'gone.pdf', 'assets/a-missing/gone.pdf', 'application/pdf', 'pdf', 100, '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z'),
                ('a-text', 'Text Chant', 'Clap clap', NULL, NULL, 'text/markdown', 'text', 0, '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
            params![present_bytes.len() as i64],
        )
        .expect("seed v8 assets");
    }

    // Open upgrades v8 -> v9 and lazily backfills content_sha256 without emitting outbox noise.
    let mut vault = Vault::open(&vault_root).expect("open and migrate v8 -> v9");
    assert!(vault.migration_version().expect("version") >= 9);

    let meta = vault.sync_meta().expect("sync_meta");
    assert_eq!(
        Uuid::parse_str(&meta.device_id).expect("device_id uuid").get_version(),
        Some(Version::Random)
    );
    assert_eq!(
        Uuid::parse_str(&meta.vault_id).expect("vault_id uuid").get_version(),
        Some(Version::Random)
    );
    assert_ne!(meta.device_id, meta.vault_id);
    assert_eq!(
        HlcTimestamp::parse(&meta.last_hlc).expect("canonical last_hlc").device_id,
        meta.device_id
    );

    let expected_legacy_sha = compute_bytes_sha256(present_bytes);
    assert_eq!(
        vault.asset_content_sha256("a-present").expect("sha present"),
        Some(expected_legacy_sha.clone())
    );
    assert_eq!(
        vault.asset_content_sha256("a-missing").expect("sha missing"),
        None
    );
    assert_eq!(
        vault.asset_content_sha256("a-text").expect("sha text"),
        None
    );
    assert!(
        vault.list_sync_outbox_since(0).expect("outbox").is_empty(),
        "lazy v8->v9 backfill must not emit spurious sync_outbox entries"
    );

    // Second backfill / reopen is a strict no-op.
    assert_eq!(vault.backfill_missing_asset_sha256().expect("second backfill"), 0);
    drop(vault);

    let mut reopened = Vault::open(&vault_root).expect("reopen v9");
    assert_eq!(reopened.sync_meta().expect("meta preserved"), meta);

    // Verify all 3 file-backed Asset creation paths persist content_sha256 immediately,
    // and create_text_asset keeps content_sha256 = NULL.
    let src_file = dir.path().join("imported.png");
    let import_bytes = b"\x89PNG\r\n\x1a\nimport-payload";
    fs::write(&src_file, import_bytes).expect("write import fixture");
    let imported = reopened
        .import_file_assets(ImportFileAssetsInput {
            source_paths: vec![src_file.to_string_lossy().into_owned()],
            ..Default::default()
        })
        .expect("import_file_assets");
    assert_eq!(
        reopened
            .asset_content_sha256(&imported.assets[0].id)
            .expect("imported sha"),
        Some(compute_bytes_sha256(import_bytes))
    );

    let generated_bytes = b"generated-worksheet-content".to_vec();
    let generated = reopened
        .create_file_asset_from_bytes(CreateFileAssetFromBytesInput {
            filename: "gen.txt".to_string(),
            bytes: generated_bytes.clone(),
            ..Default::default()
        })
        .expect("create_file_asset_from_bytes");
    assert_eq!(
        reopened
            .asset_content_sha256(&generated.id)
            .expect("generated sha"),
        Some(compute_bytes_sha256(&generated_bytes))
    );

    let inbox_bytes = b"inbox-triage-bytes";
    fs::write(reopened.inbox_dir().join("drop.txt"), inbox_bytes).expect("write inbox file");
    let filed = reopened
        .file_inbox_items(FileInboxItemsInput {
            relative_paths: vec!["drop.txt".to_string()],
            allow_unassigned: true,
            ..Default::default()
        })
        .expect("file_inbox_items");
    assert_eq!(
        reopened
            .asset_content_sha256(&filed.assets[0].id)
            .expect("filed sha"),
        Some(compute_bytes_sha256(inbox_bytes))
    );

    let text_asset = reopened
        .create_text_asset(CreateTextAssetInput {
            title: "Text Only".to_string(),
            ..Default::default()
        })
        .expect("create_text_asset");
    assert_eq!(
        reopened
            .asset_content_sha256(&text_asset.id)
            .expect("text sha"),
        None
    );

    // Verify sync_peers and sync_inbox_manifest tables accept expected columns.
    reopened
        .conn()
        .execute(
            "INSERT INTO sync_peers (peer_device_id, peer_name, last_pulled_seq, last_pushed_seq, last_synced_at, paired_at)
             VALUES ('peer-1', 'iPhone', 0, 0, NULL, '2026-03-01T00:00:00Z')",
            [],
        )
        .expect("insert sync_peers");
    reopened
        .conn()
        .execute(
            "INSERT INTO sync_inbox_manifest (relative_path, sha256, size_bytes, mtime_ms, deleted, hlc)
             VALUES ('sub/note.pdf', ?1, 42, 1700000000000, 0, ?2)",
            params![expected_legacy_sha, meta.last_hlc],
        )
        .expect("insert sync_inbox_manifest");
}

// These tables maintain the database or sync protocol itself. No prefix exemptions.
// Document any future device-only tables here and review bootstrap snapshot handling.
const NON_REPLICATED_TABLES: &[&str] = &[
    "schema_migrations",
    "sync_control",
    "sync_inbox_manifest",
    "sync_meta",
    "sync_outbox",
    "sync_peers",
    "sync_row_clock",
];

#[test]
fn every_vault_table_has_exactly_one_sync_classification() -> rusqlite::Result<()> {
    let dir = TempDir::new().unwrap();
    let vault = Vault::create(&dir.path().join("Classification")).unwrap();
    let actual = vault
        .conn()
        .prepare(
            "SELECT name FROM sqlite_schema
             WHERE type = 'table' AND name NOT GLOB 'sqlite_*' ORDER BY name",
        )?
        .query_map([], |row| row.get::<_, String>(0))?
        .collect::<Result<Vec<_>, _>>()?;

    // Keep duplicates visible so a table cannot be both replicated and exempt.
    let mut classified = [SYNC_DOMAIN_TABLES, NON_REPLICATED_TABLES].concat();
    classified.sort_unstable();
    assert_eq!(
        actual, classified,
        "Classify each Vault table exactly once. See docs/agents/adding-persisted-entities.md"
    );
    Ok(())
}

#[test]
fn sync_schema_matches_migrated_vault() -> rusqlite::Result<()> {
    use super::schema::{FkOnDelete, TABLE_SCHEMAS};

    let dir = TempDir::new().unwrap();
    let vault = Vault::create(&dir.path().join("Schema")).unwrap();
    let conn = vault.conn();
    let names: Vec<_> = TABLE_SCHEMAS.iter().map(|table| table.name).collect();
    assert_eq!(
        names, SYNC_DOMAIN_TABLES,
        "sync registries disagree on tables or reconciliation order"
    );

    let mut columns = conn.prepare("SELECT name, pk FROM pragma_table_xinfo(?1) ORDER BY name")?;
    let mut relationships = conn.prepare(
        r#"SELECT "from", "table", "to", on_delete FROM pragma_foreign_key_list(?1)
           ORDER BY "from", "table", "to", on_delete"#,
    )?;
    for table in TABLE_SCHEMAS {
        let name = table.name;
        let mut actual = Vec::new();
        let mut keys = Vec::new();
        let mut rows = columns.query([name])?;
        while let Some(row) = rows.next()? {
            let column: String = row.get(0)?;
            if row.get::<_, i64>(1)? > 0 {
                keys.push(column.clone());
            }
            actual.push(column);
        }
        let mut expected = table.columns.to_vec();
        expected.sort_unstable();
        assert_eq!(actual, expected, "{name} sync columns");
        assert_eq!(keys, table.pk_columns, "{name} canonical primary key");
        for column in table.note_columns {
            assert!(
                table.columns.contains(column),
                "unknown merge column {name}.{column}"
            );
        }

        let actual_fks = relationships
            .query_map([name], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, String>(3)?,
                ))
            })?
            .collect::<Result<Vec<_>, _>>()?;
        let mut expected_fks: Vec<_> = table
            .foreign_keys
            .iter()
            .map(|fk| {
                let action = match fk.on_delete {
                    FkOnDelete::Cascade => "CASCADE",
                    FkOnDelete::SetNull => "SET NULL",
                };
                (
                    fk.column.to_owned(),
                    fk.parent_table.to_owned(),
                    fk.parent_pk_column.to_owned(),
                    action.to_owned(),
                )
            })
            .collect();
        expected_fks.sort_unstable();
        assert_eq!(
            actual_fks, expected_fks,
            "{name} sync foreign keys and delete actions"
        );
    }

    // Verify `BLOB_BEARING_SHA_COLUMNS` matches every `*_sha256` column across `TABLE_SCHEMAS`
    // so new blob-bearing columns are never missed during sync upload probing.
    let mut schema_sha_cols: Vec<(&str, &str)> = TABLE_SCHEMAS
        .iter()
        .flat_map(|t| {
            t.columns
                .iter()
                .filter(|c| c.ends_with("_sha256"))
                .map(move |c| (t.name, *c))
        })
        .collect();
    schema_sha_cols.sort_unstable();
    let mut registered_sha_cols: Vec<(&str, &str)> = BLOB_BEARING_SHA_COLUMNS
        .iter()
        .map(|(table, col, _)| (*table, *col))
        .collect();
    registered_sha_cols.sort_unstable();
    assert_eq!(
        registered_sha_cols, schema_sha_cols,
        "BLOB_BEARING_SHA_COLUMNS must cover every *_sha256 column in TABLE_SCHEMAS"
    );
    Ok(())
}

#[test]
fn is_virgin_empty_covers_every_domain_table_and_extract_referenced_blob_shas_maps_all_five_tables() {
    use crate::vault::CreateClassInput;

    let dir = TempDir::new().expect("temp dir");
    let fresh_root = dir.path().join("FreshVault");
    let fresh = Vault::create(&fresh_root).expect("fresh vault");
    assert!(
        fresh.is_virgin_empty().expect("virgin check"),
        "fresh Vault with only starter learning_domains must be virgin empty"
    );

    // Adding an Inbox file on disk makes it non-virgin.
    fs::write(fresh.inbox_dir().join("drop.txt"), b"hello").expect("write inbox");
    assert!(
        !fresh.is_virgin_empty().expect("virgin check with inbox"),
        "Vault with Inbox file must not be virgin empty"
    );
    fs::remove_file(fresh.inbox_dir().join("drop.txt")).expect("remove inbox");
    assert!(fresh.is_virgin_empty().expect("virgin restored"));

    // Bootstrapping a Classroom-Hub-only Vault and unpairing leaves outbox=0 and peers=0,
    // yet `is_virgin_empty` MUST return false so 409 VaultMismatch protects local data.
    let source_root = dir.path().join("SourceVault");
    let mut source = Vault::create(&source_root).expect("source");
    source
        .create_class(CreateClassInput {
            name: "Sunbeam".into(),
            academic_year: None,
            coverage_radar_target: None,
        })
        .expect("class");
    let source_meta = source.sync_meta().expect("meta");
    let snap = dir.path().join("snap.db");
    let manifest = source.create_bootstrap_snapshot(&snap).expect("snap");
    let target_root = dir.path().join("TargetVault");
    let mut target = install_bootstrap_snapshot(
        &target_root,
        &snap,
        &source_meta.device_id,
        "MacBook",
        manifest.outbox_seq,
    )
    .expect("install");
    target
        .remove_sync_peer(&source_meta.device_id)
        .expect("unpair");
    assert_eq!(target.latest_outbox_seq().expect("seq"), 0);
    assert!(target.list_sync_peers().expect("peers").is_empty());
    assert!(
        !target.is_virgin_empty().expect("non-empty check"),
        "unpaired Classroom-Hub-only Vault must NOT be virgin empty"
    );

    // Verify `extract_referenced_blob_shas` extracts all 5 blob-bearing columns and ignores deletes.
    let ops = vec![
        SyncOutboxEntry {
            seq: 1,
            table_name: "assets".into(),
            pk_json: "{\"id\":\"a1\"}".into(),
            op: "insert".into(),
            row_json: Some("{\"content_sha256\":\"sha-asset\"}".into()),
            hlc: "0001-0000-d".into(),
        },
        SyncOutboxEntry {
            seq: 2,
            table_name: "assets".into(),
            pk_json: "{\"id\":\"a2\"}".into(),
            op: "delete".into(),
            row_json: Some("{\"content_sha256\":\"sha-deleted\"}".into()),
            hlc: "0002-0000-d".into(),
        },
        SyncOutboxEntry {
            seq: 3,
            table_name: "classroom_photos".into(),
            pk_json: "{\"id\":\"p1\"}".into(),
            op: "insert".into(),
            row_json: Some("{\"content_sha256\":\"sha-photo\"}".into()),
            hlc: "0003-0000-d".into(),
        },
        SyncOutboxEntry {
            seq: 4,
            table_name: "students".into(),
            pk_json: "{\"id\":\"s1\"}".into(),
            op: "update".into(),
            row_json: Some("{\"avatar_sha256\":\"sha-avatar\"}".into()),
            hlc: "0004-0000-d".into(),
        },
        SyncOutboxEntry {
            seq: 5,
            table_name: "photo_activities".into(),
            pk_json: "{\"id\":\"act1\"}".into(),
            op: "update".into(),
            row_json: Some("{\"cover_sha256\":\"sha-cover\"}".into()),
            hlc: "0005-0000-d".into(),
        },
        SyncOutboxEntry {
            seq: 6,
            table_name: "face_references".into(),
            pk_json: "{\"id\":\"fr1\"}".into(),
            op: "insert".into(),
            row_json: Some("{\"enrolment_sha256\":\"sha-enrol\"}".into()),
            hlc: "0006-0000-d".into(),
        },
    ];
    let refs = extract_referenced_blob_shas(&ops);
    assert!(refs.asset_shas.contains("sha-asset"));
    assert!(!refs.asset_shas.contains("sha-deleted"));
    assert!(refs.classroom_photo_shas.contains("sha-photo"));
    assert!(refs.classroom_photo_shas.contains("sha-avatar"));
    assert!(refs.classroom_photo_shas.contains("sha-cover"));
    assert!(refs.classroom_photo_shas.contains("sha-enrol"));
    assert_eq!(refs.asset_shas.len(), 1);
    assert_eq!(refs.classroom_photo_shas.len(), 4);
}

#[test]
fn sync_triggers_cover_every_domain_table_in_sqlite_master_with_all_columns_and_monotonic_hlcs() {
    let dir = TempDir::new().expect("temp dir");
    let vault = Vault::create(&dir.path().join("AllTablesVault")).expect("create vault");
    let conn = vault.conn();

    // Check ownership too, including accidental sync triggers on exempt tables.
    let mut triggers = conn
        .prepare(
            "SELECT tbl_name, name FROM sqlite_schema
             WHERE type = 'trigger' AND name GLOB 'trg_sync_*'",
        )
        .unwrap()
        .query_map([], |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)))
        .unwrap()
        .collect::<Result<BTreeSet<_>, _>>()
        .unwrap();
    for &table in SYNC_DOMAIN_TABLES {
        for suffix in ["ai", "au", "ad"] {
            let trg = format!("trg_sync_{table}_{suffix}");
            assert!(
                triggers.remove(&(table.to_owned(), trg.clone())),
                "missing sync trigger {trg} on {table}"
            );
        }
    }
    assert!(triggers.is_empty(), "unexpected sync triggers: {triggers:?}");

    // Exercise INSERT, UPDATE, and DELETE on EVERY single domain table in valid FK order.
    let t = "2026-03-01T00:00:00Z";
    let t2 = "2026-03-01T00:01:00Z";

    struct TableExercise {
        table: &'static str,
        pk_json: &'static str,
        insert_sql: &'static str,
        update_sql: &'static str,
        delete_sql: &'static str,
    }

    let exercises = [
        TableExercise {
            table: "themes",
            pk_json: r#"{"id":"th1"}"#,
            insert_sql: "INSERT INTO themes (id, name, icon, color, sort_order, created_at, updated_at) VALUES ('th1', 'Weather', 'cloud', 'sky', 0, '2026-03-01T00:00:00Z', '2026-03-01T00:00:00Z')",
            update_sql: "UPDATE themes SET name = 'Weather 2', updated_at = '2026-03-01T00:01:00Z' WHERE id = 'th1'",
            delete_sql: "DELETE FROM themes WHERE id = 'th1'",
        },
        TableExercise {
            table: "tags",
            pk_json: r#"{"id":"tg1"}"#,
            insert_sql: "INSERT INTO tags (id, name, created_at) VALUES ('tg1', 'Worksheet', '2026-03-01T00:00:00Z')",
            update_sql: "UPDATE tags SET name = 'Worksheets' WHERE id = 'tg1'",
            delete_sql: "DELETE FROM tags WHERE id = 'tg1'",
        },
        TableExercise {
            table: "print_profiles",
            pk_json: r#"{"id":"pp1"}"#,
            insert_sql: "INSERT INTO print_profiles (id, name, paper_size, paper_source, copies, color_mode, duplex_mode, scaling_mode, created_at, updated_at) VALUES ('pp1', 'A4 Color', 'a4', 'auto', 1, 'color', 'oneSided', 'actualSize', '2026-03-01T00:00:00Z', '2026-03-01T00:00:00Z')",
            update_sql: "UPDATE print_profiles SET copies = 2, updated_at = '2026-03-01T00:01:00Z' WHERE id = 'pp1'",
            delete_sql: "DELETE FROM print_profiles WHERE id = 'pp1'",
        },
        TableExercise {
            table: "asset_groups",
            pk_json: r#"{"id":"ag1"}"#,
            insert_sql: "INSERT INTO asset_groups (id, title, notes_markdown, cover_asset_id, created_at, updated_at) VALUES ('ag1', 'Pack 1', '', NULL, '2026-03-01T00:00:00Z', '2026-03-01T00:00:00Z')",
            update_sql: "UPDATE asset_groups SET title = 'Pack 2', updated_at = '2026-03-01T00:01:00Z' WHERE id = 'ag1'",
            delete_sql: "DELETE FROM asset_groups WHERE id = 'ag1'",
        },
        TableExercise {
            table: "lessons",
            pk_json: r#"{"id":"ls1"}"#,
            insert_sql: "INSERT INTO lessons (id, title, aims_markdown, cover_asset_id, created_at, updated_at) VALUES ('ls1', 'Rain', 'Sing', NULL, '2026-03-01T00:00:00Z', '2026-03-01T00:00:00Z')",
            update_sql: "UPDATE lessons SET title = 'Rain 2', updated_at = '2026-03-01T00:01:00Z' WHERE id = 'ls1'",
            delete_sql: "DELETE FROM lessons WHERE id = 'ls1'",
        },
        TableExercise {
            table: "assets",
            pk_json: r#"{"id":"as1"}"#,
            insert_sql: "INSERT INTO assets (id, title, notes_markdown, filename, relative_path, mime_type, kind, size_bytes, created_at, updated_at, group_id, group_sort_order, print_profile_id, print_overrides_json, prep_steps_json, prep_no_prep_needed, already_made, content_sha256) VALUES ('as1', 'Chant', 'Notes', NULL, NULL, 'text/markdown', 'text', 0, '2026-03-01T00:00:00Z', '2026-03-01T00:00:00Z', 'ag1', 0, 'pp1', NULL, NULL, 0, 0, NULL)",
            update_sql: "UPDATE assets SET title = 'Chant 2', already_made = 1, updated_at = '2026-03-01T00:01:00Z' WHERE id = 'as1'",
            delete_sql: "DELETE FROM assets WHERE id = 'as1'",
        },
        TableExercise {
            table: "props",
            pk_json: r#"{"id":"pr1"}"#,
            insert_sql: "INSERT INTO props (id, lesson_id, label, sort_order, created_at) VALUES ('pr1', 'ls1', 'Shaker', 0, '2026-03-01T00:00:00Z')",
            update_sql: "UPDATE props SET label = 'Drum' WHERE id = 'pr1'",
            delete_sql: "DELETE FROM props WHERE id = 'pr1'",
        },
        TableExercise {
            table: "lesson_themes",
            pk_json: r#"{"lesson_id":"ls1","theme_id":"th1"}"#,
            insert_sql: "INSERT INTO lesson_themes (lesson_id, theme_id) VALUES ('ls1', 'th1')",
            update_sql: "UPDATE lesson_themes SET theme_id = 'th1' WHERE lesson_id = 'ls1' AND theme_id = 'th1'",
            delete_sql: "DELETE FROM lesson_themes WHERE lesson_id = 'ls1' AND theme_id = 'th1'",
        },
        TableExercise {
            table: "lesson_tags",
            pk_json: r#"{"lesson_id":"ls1","tag_id":"tg1"}"#,
            insert_sql: "INSERT INTO lesson_tags (lesson_id, tag_id) VALUES ('ls1', 'tg1')",
            update_sql: "UPDATE lesson_tags SET tag_id = 'tg1' WHERE lesson_id = 'ls1' AND tag_id = 'tg1'",
            delete_sql: "DELETE FROM lesson_tags WHERE lesson_id = 'ls1' AND tag_id = 'tg1'",
        },
        TableExercise {
            table: "lesson_assets",
            pk_json: r#"{"asset_id":"as1","lesson_id":"ls1"}"#,
            insert_sql: "INSERT INTO lesson_assets (lesson_id, asset_id, sort_order, created_at) VALUES ('ls1', 'as1', 0, '2026-03-01T00:00:00Z')",
            update_sql: "UPDATE lesson_assets SET sort_order = 1 WHERE lesson_id = 'ls1' AND asset_id = 'as1'",
            delete_sql: "DELETE FROM lesson_assets WHERE lesson_id = 'ls1' AND asset_id = 'as1'",
        },
        TableExercise {
            table: "asset_themes",
            pk_json: r#"{"asset_id":"as1","theme_id":"th1"}"#,
            insert_sql: "INSERT INTO asset_themes (asset_id, theme_id) VALUES ('as1', 'th1')",
            update_sql: "UPDATE asset_themes SET theme_id = 'th1' WHERE asset_id = 'as1' AND theme_id = 'th1'",
            delete_sql: "DELETE FROM asset_themes WHERE asset_id = 'as1' AND theme_id = 'th1'",
        },
        TableExercise {
            table: "asset_tags",
            pk_json: r#"{"asset_id":"as1","tag_id":"tg1"}"#,
            insert_sql: "INSERT INTO asset_tags (asset_id, tag_id) VALUES ('as1', 'tg1')",
            update_sql: "UPDATE asset_tags SET tag_id = 'tg1' WHERE asset_id = 'as1' AND tag_id = 'tg1'",
            delete_sql: "DELETE FROM asset_tags WHERE asset_id = 'as1' AND tag_id = 'tg1'",
        },
        TableExercise {
            table: "asset_group_themes",
            pk_json: r#"{"group_id":"ag1","theme_id":"th1"}"#,
            insert_sql: "INSERT INTO asset_group_themes (group_id, theme_id) VALUES ('ag1', 'th1')",
            update_sql: "UPDATE asset_group_themes SET theme_id = 'th1' WHERE group_id = 'ag1' AND theme_id = 'th1'",
            delete_sql: "DELETE FROM asset_group_themes WHERE group_id = 'ag1' AND theme_id = 'th1'",
        },
        TableExercise {
            table: "asset_group_tags",
            pk_json: r#"{"group_id":"ag1","tag_id":"tg1"}"#,
            insert_sql: "INSERT INTO asset_group_tags (group_id, tag_id) VALUES ('ag1', 'tg1')",
            update_sql: "UPDATE asset_group_tags SET tag_id = 'tg1' WHERE group_id = 'ag1' AND tag_id = 'tg1'",
            delete_sql: "DELETE FROM asset_group_tags WHERE group_id = 'ag1' AND tag_id = 'tg1'",
        },
        TableExercise {
            table: "lesson_asset_groups",
            pk_json: r#"{"group_id":"ag1","lesson_id":"ls1"}"#,
            insert_sql: "INSERT INTO lesson_asset_groups (lesson_id, group_id, sort_order, created_at) VALUES ('ls1', 'ag1', 0, '2026-03-01T00:00:00Z')",
            update_sql: "UPDATE lesson_asset_groups SET sort_order = 1 WHERE lesson_id = 'ls1' AND group_id = 'ag1'",
            delete_sql: "DELETE FROM lesson_asset_groups WHERE lesson_id = 'ls1' AND group_id = 'ag1'",
        },
        TableExercise {
            table: "schedule_template_config",
            pk_json: r#"{"id":1}"#,
            insert_sql: "INSERT INTO schedule_template_config (id, active_weekdays, updated_at) VALUES (1, '[1,2,3,4,5]', '2026-03-01T00:00:00Z')",
            update_sql: "UPDATE schedule_template_config SET active_weekdays = '[1,2,3,4,5,6]', updated_at = '2026-03-01T00:01:00Z' WHERE id = 1",
            delete_sql: "DELETE FROM schedule_template_config WHERE id = 1",
        },
        TableExercise {
            table: "schedule_template_rows",
            pk_json: r#"{"id":"tr1"}"#,
            insert_sql: "INSERT INTO schedule_template_rows (id, start_time, end_time, default_label, sort_order, created_at, updated_at) VALUES ('tr1', '08:30', '09:00', 'Circle', 0, '2026-03-01T00:00:00Z', '2026-03-01T00:00:00Z')",
            update_sql: "UPDATE schedule_template_rows SET default_label = 'Morning Circle', updated_at = '2026-03-01T00:01:00Z' WHERE id = 'tr1'",
            delete_sql: "DELETE FROM schedule_template_rows WHERE id = 'tr1'",
        },
        TableExercise {
            table: "schedule_template_slots",
            pk_json: r#"{"template_row_id":"tr1","weekday":1}"#,
            insert_sql: "INSERT INTO schedule_template_slots (template_row_id, weekday, label_override, no_plan_needed) VALUES ('tr1', 1, 'Assembly', 0)",
            update_sql: "UPDATE schedule_template_slots SET no_plan_needed = 1 WHERE template_row_id = 'tr1' AND weekday = 1",
            delete_sql: "DELETE FROM schedule_template_slots WHERE template_row_id = 'tr1' AND weekday = 1",
        },
        TableExercise {
            table: "timetable_weeks",
            pk_json: r#"{"week_start_date":"2026-03-09"}"#,
            insert_sql: "INSERT INTO timetable_weeks (week_start_date, note, template_fingerprint, created_at, updated_at) VALUES ('2026-03-09', 'Note 1', 'fp1', '2026-03-01T00:00:00Z', '2026-03-01T00:00:00Z')",
            update_sql: "UPDATE timetable_weeks SET note = 'Note 2', updated_at = '2026-03-01T00:01:00Z' WHERE week_start_date = '2026-03-09'",
            delete_sql: "DELETE FROM timetable_weeks WHERE week_start_date = '2026-03-09'",
        },
        TableExercise {
            table: "timetable_week_days",
            pk_json: r#"{"week_start_date":"2026-03-09","weekday":1}"#,
            insert_sql: "INSERT INTO timetable_week_days (week_start_date, weekday, is_extra_day, is_day_off, day_off_reason) VALUES ('2026-03-09', 1, 0, 0, NULL)",
            update_sql: "UPDATE timetable_week_days SET is_day_off = 1, day_off_reason = 'Holiday' WHERE week_start_date = '2026-03-09' AND weekday = 1",
            delete_sql: "DELETE FROM timetable_week_days WHERE week_start_date = '2026-03-09' AND weekday = 1",
        },
        TableExercise {
            table: "timetable_week_rows",
            pk_json: r#"{"id":"wr1"}"#,
            insert_sql: "INSERT INTO timetable_week_rows (id, week_start_date, source_template_row_id, start_time, end_time, default_label, sort_order, is_hidden, created_at, updated_at) VALUES ('wr1', '2026-03-09', 'tr1', '08:30', '09:00', 'Circle', 0, 0, '2026-03-01T00:00:00Z', '2026-03-01T00:00:00Z')",
            update_sql: "UPDATE timetable_week_rows SET is_hidden = 1, updated_at = '2026-03-01T00:01:00Z' WHERE id = 'wr1'",
            delete_sql: "DELETE FROM timetable_week_rows WHERE id = 'wr1'",
        },
        TableExercise {
            table: "timetable_week_slots",
            pk_json: r#"{"week_row_id":"wr1","weekday":1}"#,
            insert_sql: "INSERT INTO timetable_week_slots (week_row_id, weekday, base_label, label_override, time_override, base_no_plan_needed, no_plan_needed_override, freeform_note) VALUES ('wr1', 1, 'Circle', NULL, NULL, 0, NULL, 'Bring drum')",
            update_sql: "UPDATE timetable_week_slots SET freeform_note = 'Bring bells' WHERE week_row_id = 'wr1' AND weekday = 1",
            delete_sql: "DELETE FROM timetable_week_slots WHERE week_row_id = 'wr1' AND weekday = 1",
        },
        TableExercise {
            table: "timetable_slot_items",
            pk_json: r#"{"id":"si1"}"#,
            insert_sql: "INSERT INTO timetable_slot_items (id, week_start_date, week_row_id, weekday, item_kind, lesson_id, asset_id, asset_group_id, sort_order, created_at) VALUES ('si1', '2026-03-09', 'wr1', 1, 'lesson', 'ls1', NULL, NULL, 0, '2026-03-01T00:00:00Z')",
            update_sql: "UPDATE timetable_slot_items SET sort_order = 1 WHERE id = 'si1'",
            delete_sql: "DELETE FROM timetable_slot_items WHERE id = 'si1'",
        },
        TableExercise {
            table: "timetable_unscheduled_items",
            pk_json: r#"{"id":"ui1"}"#,
            insert_sql: "INSERT INTO timetable_unscheduled_items (id, week_start_date, item_kind, lesson_id, asset_id, asset_group_id, sort_order, created_at) VALUES ('ui1', '2026-03-09', 'asset', NULL, 'as1', NULL, 0, '2026-03-01T00:00:00Z')",
            update_sql: "UPDATE timetable_unscheduled_items SET sort_order = 1 WHERE id = 'ui1'",
            delete_sql: "DELETE FROM timetable_unscheduled_items WHERE id = 'ui1'",
        },
        TableExercise {
            table: "timetable_week_asset_prep",
            pk_json: r#"{"asset_id":"as1","week_start_date":"2026-03-09"}"#,
            insert_sql: "INSERT INTO timetable_week_asset_prep (week_start_date, asset_id, completed_steps_json, extra_steps_json, removed_steps_json, updated_at) VALUES ('2026-03-09', 'as1', '[\"print\"]', '[]', '[]', '2026-03-01T00:00:00Z')",
            update_sql: "UPDATE timetable_week_asset_prep SET completed_steps_json = '[\"print\",\"cut\"]', updated_at = '2026-03-01T00:01:00Z' WHERE week_start_date = '2026-03-09' AND asset_id = 'as1'",
            delete_sql: "DELETE FROM timetable_week_asset_prep WHERE week_start_date = '2026-03-09' AND asset_id = 'as1'",
        },
        TableExercise {
            table: "calendar_events",
            pk_json: r#"{"id":"ce1"}"#,
            insert_sql: "INSERT INTO calendar_events (id, title, start_date, end_date, start_time, end_time, color, notes, created_at, updated_at) VALUES ('ce1', 'Sports Day', '2026-03-10', '2026-03-10', '09:00', '12:00', 'emerald', 'Outdoors', '2026-03-01T00:00:00Z', '2026-03-01T00:00:00Z')",
            update_sql: "UPDATE calendar_events SET notes = 'Gym if rain', updated_at = '2026-03-01T00:01:00Z' WHERE id = 'ce1'",
            delete_sql: "DELETE FROM calendar_events WHERE id = 'ce1'",
        },
        TableExercise {
            table: "calendar_todos",
            pk_json: r#"{"id":"ct1"}"#,
            insert_sql: "INSERT INTO calendar_todos (id, title, notes, due_date, event_id, completed_at, sort_order, created_at, updated_at) VALUES ('ct1', 'Bring whistle', NULL, '2026-03-09', 'ce1', NULL, 0, '2026-03-01T00:00:00Z', '2026-03-01T00:00:00Z')",
            update_sql: "UPDATE calendar_todos SET completed_at = '2026-03-01T00:01:00Z', updated_at = '2026-03-01T00:01:00Z' WHERE id = 'ct1'",
            delete_sql: "DELETE FROM calendar_todos WHERE id = 'ct1'",
        },
        // Classroom Hub (migration 0010)
        TableExercise {
            table: "classes",
            pk_json: r#"{"id":"cl1"}"#,
            insert_sql: "INSERT INTO classes (id, name, academic_year, coverage_radar_target, archived, created_at, updated_at) VALUES ('cl1', 'K2 Bears', '2026-27', 3, 0, '2026-03-01T00:00:00Z', '2026-03-01T00:00:00Z')",
            update_sql: "UPDATE classes SET coverage_radar_target = 4, updated_at = '2026-03-01T00:01:00Z' WHERE id = 'cl1'",
            delete_sql: "DELETE FROM classes WHERE id = 'cl1'",
        },
        TableExercise {
            table: "students",
            pk_json: r#"{"id":"st1"}"#,
            insert_sql: "INSERT INTO students (id, class_id, full_name, short_name, aliases_json, pronouns, avatar_color, avatar_relative_path, avatar_sha256, active, face_consent, created_at, updated_at) VALUES ('st1', 'cl1', 'Maya Lin', 'Maya', '[\"Mimi\"]', 'she/her', 'coral', NULL, NULL, 1, 0, '2026-03-01T00:00:00Z', '2026-03-01T00:00:00Z')",
            update_sql: "UPDATE students SET face_consent = 1, updated_at = '2026-03-01T00:01:00Z' WHERE id = 'st1'",
            delete_sql: "DELETE FROM students WHERE id = 'st1'",
        },
        TableExercise {
            table: "semesters",
            pk_json: r#"{"id":"sm1"}"#,
            insert_sql: "INSERT INTO semesters (id, name, start_date, end_date, archived, created_at, updated_at) VALUES ('sm1', '2026-27 Fall', '2026-09-01', '2027-01-31', 0, '2026-03-01T00:00:00Z', '2026-03-01T00:00:00Z')",
            update_sql: "UPDATE semesters SET archived = 1, updated_at = '2026-03-01T00:01:00Z' WHERE id = 'sm1'",
            delete_sql: "DELETE FROM semesters WHERE id = 'sm1'",
        },
        TableExercise {
            table: "learning_domains",
            pk_json: r#"{"id":"ld1"}"#,
            insert_sql: "INSERT INTO learning_domains (id, name, color_token, include_in_planning, created_at) VALUES ('ld1', 'Phonics', 'indigo', 1, '2026-03-01T00:00:00Z')",
            update_sql: "UPDATE learning_domains SET name = 'Early Phonics', include_in_planning = 0 WHERE id = 'ld1'",
            delete_sql: "DELETE FROM learning_domains WHERE id = 'ld1'",
        },
        TableExercise {
            table: "class_report_sections",
            pk_json: r#"{"id":"rs1"}"#,
            insert_sql: "INSERT INTO class_report_sections (id, class_id, name, sort_order, created_at, updated_at) VALUES ('rs1', 'cl1', 'Literacy', 0, '2026-03-01T00:00:00Z', '2026-03-01T00:00:00Z')",
            update_sql: "UPDATE class_report_sections SET sort_order = 1, updated_at = '2026-03-01T00:01:00Z' WHERE id = 'rs1'",
            delete_sql: "DELETE FROM class_report_sections WHERE id = 'rs1'",
        },
        TableExercise {
            table: "report_section_domains",
            pk_json: r#"{"domain_id":"ld1","section_id":"rs1"}"#,
            insert_sql: "INSERT INTO report_section_domains (section_id, domain_id) VALUES ('rs1', 'ld1')",
            update_sql: "UPDATE report_section_domains SET domain_id = 'ld1' WHERE section_id = 'rs1' AND domain_id = 'ld1'",
            delete_sql: "DELETE FROM report_section_domains WHERE section_id = 'rs1' AND domain_id = 'ld1'",
        },
        TableExercise {
            table: "observations",
            pk_json: r#"{"id":"ob1"}"#,
            insert_sql: "INSERT INTO observations (id, class_id, raw_text, is_quote, is_milestone, starred, context_text, observed_at, created_at, updated_at) VALUES ('ob1', 'cl1', 'Built a tall bridge', 0, 1, 0, 'Block corner', '2026-03-01T09:15:00Z', '2026-03-01T00:00:00Z', '2026-03-01T00:00:00Z')",
            update_sql: "UPDATE observations SET starred = 1, updated_at = '2026-03-01T00:01:00Z' WHERE id = 'ob1'",
            delete_sql: "DELETE FROM observations WHERE id = 'ob1'",
        },
        TableExercise {
            table: "observation_students",
            pk_json: r#"{"observation_id":"ob1","student_id":"st1"}"#,
            insert_sql: "INSERT INTO observation_students (observation_id, student_id) VALUES ('ob1', 'st1')",
            update_sql: "UPDATE observation_students SET student_id = 'st1' WHERE observation_id = 'ob1' AND student_id = 'st1'",
            delete_sql: "DELETE FROM observation_students WHERE observation_id = 'ob1' AND student_id = 'st1'",
        },
        TableExercise {
            table: "observation_domains",
            pk_json: r#"{"domain_id":"ld1","observation_id":"ob1"}"#,
            insert_sql: "INSERT INTO observation_domains (observation_id, domain_id) VALUES ('ob1', 'ld1')",
            update_sql: "UPDATE observation_domains SET domain_id = 'ld1' WHERE observation_id = 'ob1' AND domain_id = 'ld1'",
            delete_sql: "DELETE FROM observation_domains WHERE observation_id = 'ob1' AND domain_id = 'ld1'",
        },
        TableExercise {
            table: "unsorted_notes",
            pk_json: r#"{"id":"un1"}"#,
            insert_sql: "INSERT INTO unsorted_notes (id, class_id, raw_text, source, captured_at, created_at, updated_at) VALUES ('un1', 'cl1', 'Shared crayons during art', 'quick_capture', '2026-03-01T10:00:00Z', '2026-03-01T00:00:00Z', '2026-03-01T00:00:00Z')",
            update_sql: "UPDATE unsorted_notes SET raw_text = 'Shared crayons generously', updated_at = '2026-03-01T00:01:00Z' WHERE id = 'un1'",
            delete_sql: "DELETE FROM unsorted_notes WHERE id = 'un1'",
        },
        TableExercise {
            table: "monthly_reports",
            pk_json: r#"{"id":"mr1"}"#,
            insert_sql: "INSERT INTO monthly_reports (id, class_id, student_id, period_start, period_end, period_label, status, draft_text, teacher_edited, created_at, updated_at) VALUES ('mr1', 'cl1', 'st1', '2026-03-01', '2026-03-31', 'March 2026', 'draft', 'Great progress', 0, '2026-03-01T00:00:00Z', '2026-03-01T00:00:00Z')",
            update_sql: "UPDATE monthly_reports SET status = 'done', teacher_edited = 1, updated_at = '2026-03-01T00:01:00Z' WHERE id = 'mr1'",
            delete_sql: "DELETE FROM monthly_reports WHERE id = 'mr1'",
        },
        TableExercise {
            table: "report_observations",
            pk_json: r#"{"observation_id":"ob1","report_id":"mr1"}"#,
            insert_sql: "INSERT INTO report_observations (report_id, observation_id) VALUES ('mr1', 'ob1')",
            update_sql: "UPDATE report_observations SET observation_id = 'ob1' WHERE report_id = 'mr1' AND observation_id = 'ob1'",
            delete_sql: "DELETE FROM report_observations WHERE report_id = 'mr1' AND observation_id = 'ob1'",
        },
        TableExercise {
            table: "collation_groups",
            pk_json: r#"{"id":"cg1"}"#,
            insert_sql: "INSERT INTO collation_groups (id, monthly_report_id, student_id, group_type, summary_text, teacher_edited, created_at, updated_at) VALUES ('cg1', 'mr1', 'st1', 'progression', 'Growing confidence in block play', 0, '2026-03-01T00:00:00Z', '2026-03-01T00:00:00Z')",
            update_sql: "UPDATE collation_groups SET teacher_edited = 1, updated_at = '2026-03-01T00:01:00Z' WHERE id = 'cg1'",
            delete_sql: "DELETE FROM collation_groups WHERE id = 'cg1'",
        },
        TableExercise {
            table: "collation_group_observations",
            pk_json: r#"{"group_id":"cg1","observation_id":"ob1"}"#,
            insert_sql: "INSERT INTO collation_group_observations (group_id, observation_id) VALUES ('cg1', 'ob1')",
            update_sql: "UPDATE collation_group_observations SET observation_id = 'ob1' WHERE group_id = 'cg1' AND observation_id = 'ob1'",
            delete_sql: "DELETE FROM collation_group_observations WHERE group_id = 'cg1' AND observation_id = 'ob1'",
        },
        TableExercise {
            table: "collation_observation_overrides",
            pk_json: r#"{"monthly_report_id":"mr1","observation_id":"ob1"}"#,
            insert_sql: "INSERT INTO collation_observation_overrides (monthly_report_id, observation_id) VALUES ('mr1', 'ob1')",
            update_sql: "UPDATE collation_observation_overrides SET observation_id = 'ob1' WHERE monthly_report_id = 'mr1' AND observation_id = 'ob1'",
            delete_sql: "DELETE FROM collation_observation_overrides WHERE monthly_report_id = 'mr1' AND observation_id = 'ob1'",
        },
        TableExercise {
            table: "photo_activities",
            pk_json: r#"{"id":"pa1"}"#,
            insert_sql: "INSERT INTO photo_activities (id, class_id, semester_id, name, description, cover_relative_path, cover_sha256, activity_date, category, created_at, updated_at) VALUES ('pa1', 'cl1', 'sm1', 'Watercolour Trees', 'Outdoor painting', NULL, NULL, '2026-03-10', 'art', '2026-03-01T00:00:00Z', '2026-03-01T00:00:00Z')",
            update_sql: "UPDATE photo_activities SET category = 'ib', updated_at = '2026-03-01T00:01:00Z' WHERE id = 'pa1'",
            delete_sql: "DELETE FROM photo_activities WHERE id = 'pa1'",
        },
        TableExercise {
            table: "activity_rosters",
            pk_json: r#"{"activity_id":"pa1","student_id":"st1"}"#,
            insert_sql: "INSERT INTO activity_rosters (activity_id, student_id, photo_count) VALUES ('pa1', 'st1', 0)",
            update_sql: "UPDATE activity_rosters SET photo_count = 2 WHERE activity_id = 'pa1' AND student_id = 'st1'",
            delete_sql: "DELETE FROM activity_rosters WHERE activity_id = 'pa1' AND student_id = 'st1'",
        },
        TableExercise {
            table: "classroom_photos",
            pk_json: r#"{"id":"cp1"}"#,
            insert_sql: "INSERT INTO classroom_photos (id, activity_id, relative_path, content_sha256, size_bytes, original_filename, captured_at, file_pruned, created_at, updated_at) VALUES ('cp1', 'pa1', 'classroom_photos/photos/cp1/img.jpg', '0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef', 2048, 'img.jpg', '2026-03-10T09:00:00Z', 0, '2026-03-01T00:00:00Z', '2026-03-01T00:00:00Z')",
            update_sql: "UPDATE classroom_photos SET original_filename = 'img-renamed.jpg', file_pruned = 1, updated_at = '2026-03-01T00:01:00Z' WHERE id = 'cp1'",
            delete_sql: "DELETE FROM classroom_photos WHERE id = 'cp1'",
        },
        TableExercise {
            table: "photo_tags",
            pk_json: r#"{"photo_id":"cp1","student_id":"st1"}"#,
            insert_sql: "INSERT INTO photo_tags (photo_id, student_id, source, face_box_x, face_box_y, face_box_w, face_box_h, created_at, updated_at) VALUES ('cp1', 'st1', 'face chip', 0.1, 0.2, 0.3, 0.4, '2026-03-01T00:00:00Z', '2026-03-01T00:00:00Z')",
            update_sql: "UPDATE photo_tags SET source = 'was a face tag', face_box_x = NULL, face_box_y = NULL, face_box_w = NULL, face_box_h = NULL, updated_at = '2026-03-01T00:01:00Z' WHERE photo_id = 'cp1' AND student_id = 'st1'",
            delete_sql: "DELETE FROM photo_tags WHERE photo_id = 'cp1' AND student_id = 'st1'",
        },
        TableExercise {
            table: "face_references",
            pk_json: r#"{"id":"fr1"}"#,
            insert_sql: "INSERT INTO face_references (id, student_id, photo_id, enrolment_relative_path, enrolment_sha256, enrolment_size_bytes, box_x, box_y, box_w, box_h, added_at) VALUES ('fr1', 'st1', 'cp1', NULL, NULL, NULL, 0.1, 0.2, 0.3, 0.4, '2026-03-01T00:00:00Z')",
            update_sql: "UPDATE face_references SET box_x = 0.15 WHERE id = 'fr1'",
            delete_sql: "DELETE FROM face_references WHERE id = 'fr1'",
        },
        TableExercise {
            table: "face_rejections",
            pk_json: r#"{"id":"fj1"}"#,
            insert_sql: "INSERT INTO face_rejections (id, photo_id, student_id, box_x, box_y, box_w, box_h, created_at) VALUES ('fj1', 'cp1', 'st1', 0.2, 0.2, 0.2, 0.2, '2026-03-01T00:00:00Z')",
            update_sql: "UPDATE face_rejections SET box_x = 0.25 WHERE id = 'fj1'",
            delete_sql: "DELETE FROM face_rejections WHERE id = 'fj1'",
        },
        TableExercise {
            table: "face_dismissals",
            pk_json: r#"{"id":"fd1"}"#,
            insert_sql: "INSERT INTO face_dismissals (id, photo_id, box_x, box_y, box_w, box_h, created_at) VALUES ('fd1', 'cp1', 0.5, 0.5, 0.2, 0.2, '2026-03-01T00:00:00Z')",
            update_sql: "UPDATE face_dismissals SET box_x = 0.55 WHERE id = 'fd1'",
            delete_sql: "DELETE FROM face_dismissals WHERE id = 'fd1'",
        },
        TableExercise {
            table: "photo_report_selections",
            pk_json: r#"{"photo_id":"cp1","student_id":"st1"}"#,
            insert_sql: "INSERT INTO photo_report_selections (student_id, photo_id, created_at) VALUES ('st1', 'cp1', '2026-03-01T00:00:00Z')",
            update_sql: "UPDATE photo_report_selections SET created_at = '2026-03-01T00:01:00Z' WHERE student_id = 'st1' AND photo_id = 'cp1'",
            delete_sql: "DELETE FROM photo_report_selections WHERE student_id = 'st1' AND photo_id = 'cp1'",
        },
        TableExercise {
            table: "photo_report_done",
            pk_json: r#"{"semester_id":"sm1","student_id":"st1"}"#,
            insert_sql: "INSERT INTO photo_report_done (student_id, semester_id, signed_off_at) VALUES ('st1', 'sm1', '2026-03-01T00:00:00Z')",
            update_sql: "UPDATE photo_report_done SET signed_off_at = '2026-03-01T00:01:00Z' WHERE student_id = 'st1' AND semester_id = 'sm1'",
            delete_sql: "DELETE FROM photo_report_done WHERE student_id = 'st1' AND semester_id = 'sm1'",
        },
        TableExercise {
            table: "photo_report_notices",
            pk_json: r#"{"id":"pn1"}"#,
            insert_sql: "INSERT INTO photo_report_notices (id, message, created_at) VALUES ('pn1', 'Photo removed from report', '2026-03-01T00:00:00Z')",
            update_sql: "UPDATE photo_report_notices SET message = 'Updated notice' WHERE id = 'pn1'",
            delete_sql: "DELETE FROM photo_report_notices WHERE id = 'pn1'",
        },
        // Lesson Reflections & Class Pulse (migration 0012)
        TableExercise {
            table: "lesson_reflections",
            pk_json: r#"{"id":"lr1"}"#,
            insert_sql: "INSERT INTO lesson_reflections (id, lesson_id, class_id, taught_on, signals_json, notes, created_at, updated_at) VALUES ('lr1', 'ls1', 'cl1', '2026-03-02', '[\"too_long\"]', 'Shorter intro', '2026-03-01T00:00:00Z', '2026-03-01T00:00:00Z')",
            update_sql: "UPDATE lesson_reflections SET signals_json = '[\"worked_well\",\"needs_tweak\"]', updated_at = '2026-03-01T00:01:00Z' WHERE id = 'lr1'",
            delete_sql: "DELETE FROM lesson_reflections WHERE id = 'lr1'",
        },
        TableExercise {
            table: "class_pulses",
            pk_json: r#"{"class_id":"cl1"}"#,
            insert_sql: "INSERT INTO class_pulses (class_id, current_theme_id, theme_focus_note, body_markdown, teacher_edited, last_refreshed_at, created_at, updated_at) VALUES ('cl1', 'th1', 'Week 3 of 8', '- Loves rain songs', 0, '2026-03-01T00:00:00Z', '2026-03-01T00:00:00Z', '2026-03-01T00:00:00Z')",
            update_sql: "UPDATE class_pulses SET body_markdown = '- Loves puddles', teacher_edited = 1, updated_at = '2026-03-01T00:01:00Z' WHERE class_id = 'cl1'",
            delete_sql: "DELETE FROM class_pulses WHERE class_id = 'cl1'",
        },
    ];
    let _ = (t, t2);
    let mut exercised: Vec<_> = exercises.iter().map(|ex| ex.table).collect();
    exercised.sort_unstable();
    let mut registered = SYNC_DOMAIN_TABLES.to_vec();
    registered.sort_unstable();
    assert_eq!(
        exercised, registered,
        "add one TableExercise per synced table"
    );

    // Insert + update all tables in parent-first order.
    for ex in &exercises {
        conn.execute(ex.insert_sql, [])
            .unwrap_or_else(|e| panic!("insert {} failed: {e}", ex.table));
        conn.execute(ex.update_sql, [])
            .unwrap_or_else(|e| panic!("update {} failed: {e}", ex.table));
    }

    // Delete all tables in reverse (child-first) order so every DELETE trigger fires explicitly.
    for ex in exercises.iter().rev() {
        conn.execute(ex.delete_sql, [])
            .unwrap_or_else(|e| panic!("delete {} failed: {e}", ex.table));
    }

    let outbox = vault.list_sync_outbox_since(0).expect("outbox");
    assert_eq!(
        outbox.len(),
        exercises.len() * 3,
        "expected exactly 3 outbox ops (insert, update, delete) per table across all tables"
    );

    // Every outbox entry must have a strictly monotonically increasing canonical HLC.
    for win in outbox.windows(2) {
        let a = HlcTimestamp::parse(&win[0].hlc).expect("parse hlc a");
        let b = HlcTimestamp::parse(&win[1].hlc).expect("parse hlc b");
        assert!(
            win[0].hlc < win[1].hlc && a < b,
            "HLC must be strictly monotonic: {} vs {}",
            win[0].hlc,
            win[1].hlc
        );
        assert!(win[0].seq < win[1].seq);
    }

    // Verify each table's insert, update, and delete outbox entries + full PRAGMA table_info columns + row clock.
    for ex in &exercises {
        let expected_cols: BTreeSet<String> = {
            let mut stmt = conn
                .prepare(&format!("PRAGMA table_info({})", ex.table))
                .expect("table_info");
            stmt.query_map([], |row| row.get::<_, String>(1))
                .expect("map cols")
                .collect::<Result<_, _>>()
                .expect("collect cols")
        };

        let table_ops: Vec<&SyncOutboxEntry> = outbox
            .iter()
            .filter(|e| e.table_name == ex.table)
            .collect();
        assert_eq!(table_ops.len(), 3, "expected 3 ops for {}", ex.table);
        assert_eq!(table_ops[0].op, "insert");
        assert_eq!(table_ops[1].op, "update");
        assert_eq!(table_ops[2].op, "delete");

        for op in &table_ops {
            assert_eq!(op.pk_json, ex.pk_json, "pk_json mismatch for {}", ex.table);
        }

        for op in [&table_ops[0], &table_ops[1]] {
            let raw_row = op
                .row_json
                .as_deref()
                .unwrap_or_else(|| panic!("missing row_json for {} {}", ex.table, op.op));
            let parsed: Value = serde_json::from_str(raw_row).expect("valid row_json");
            let actual_cols: BTreeSet<String> = parsed
                .as_object()
                .expect("row_json object")
                .keys()
                .cloned()
                .collect();
            assert_eq!(
                actual_cols, expected_cols,
                "row_json columns mismatch for {} {}",
                ex.table, op.op
            );
        }
        assert!(
            table_ops[2].row_json.is_none(),
            "delete op row_json must be NULL for {}",
            ex.table
        );

        let clock_row = vault
            .get_sync_row_clock(ex.table, ex.pk_json)
            .expect("get_sync_row_clock")
            .unwrap_or_else(|| panic!("missing sync_row_clock for {}", ex.table));
        assert!(clock_row.deleted, "expected deleted=1 for {}", ex.table);
        assert_eq!(clock_row.hlc, table_ops[2].hlc);
    }
}

#[test]
fn raw_sqlite_and_standalone_mcp_writes_fire_triggers_and_handle_future_hlc_and_counter_overflow() {
    let dir = TempDir::new().expect("temp dir");
    let vault_root = dir.path().join("ExternalMcpVault");
    let mut vault = Vault::create(&vault_root).expect("create vault");

    // 1. Absorb a remote HLC far in the future with a lexicographically greater device_id ("zzzz").
    let future_remote = HlcTimestamp::new(9_000_000_000_000, 0xfffe, "zzzz").expect("remote");
    let absorbed = vault
        .absorb_remote_hlc_at(&future_remote, 1_700_000_000_000)
        .expect("absorb");
    assert_eq!(absorbed.wall_ms, 9_000_000_000_000);
    assert_eq!(absorbed.counter, 0xffff);
    assert!(absorbed > future_remote);

    // 2. Drop Vault (simulating desktop Cubby closed) and write via a raw rusqlite Connection
    // with ZERO custom SQLite functions registered.
    drop(vault);
    {
        let raw_conn = Connection::open(vault_root.join(VAULT_DB_FILENAME)).expect("raw open");
        raw_conn
            .execute(
                "INSERT INTO themes (id, name, icon, color, sort_order, created_at, updated_at)
                 VALUES ('raw-t1', 'Raw SQLite Theme', 'star', 'amber', 0, '2026-03-01T00:00:00Z', '2026-03-01T00:00:00Z')",
                [],
            )
            .expect("raw insert must fire pure-SQLite trigger (and roll over 0xffff counter)");
    }

    // 3. Also run standalone McpServer writes against the Vault.
    let vault_for_mcp = Vault::open(&vault_root).expect("reopen for mcp");
    let mut mcp = McpServer::new(vault_for_mcp);
    let mcp_res = mcp.call_tool(
        "create_theme",
        json!({ "name": "MCP Theme", "icon": "sun", "color": "emerald" }),
    );
    assert!(!mcp_res.is_error, "mcp create_theme failed: {mcp_res:?}");

    let outbox = mcp.vault().list_sync_outbox_since(0).expect("outbox");
    assert_eq!(outbox.len(), 2);
    assert_eq!(outbox[0].table_name, "themes");
    assert_eq!(outbox[0].pk_json, r#"{"id":"raw-t1"}"#);

    let first_hlc = HlcTimestamp::parse(&outbox[0].hlc).expect("parse first hlc");
    let second_hlc = HlcTimestamp::parse(&outbox[1].hlc).expect("parse second hlc");
    // Counter was at 0xffff -> trigger rolled wall_ms forward by +1 and reset counter to 0x0000.
    assert_eq!(first_hlc.wall_ms, 9_000_000_000_001);
    assert_eq!(first_hlc.counter, 0);
    assert!(first_hlc > absorbed);
    assert!(second_hlc > first_hlc);
    assert!(outbox[0].hlc < outbox[1].hlc);
}

#[test]
fn suppress_triggers_prevents_outbox_echo_and_restores_on_commit_and_rollback() {
    let dir = TempDir::new().expect("temp dir");
    let mut vault = Vault::create(&dir.path().join("SuppressVault")).expect("create vault");

    let meta_before = vault.sync_meta().expect("meta before");

    // 1. Writes inside with_sync_triggers_suppressed emit ZERO outbox/row_clock entries.
    vault
        .with_sync_triggers_suppressed(|tx| {
            tx.execute(
                "INSERT INTO themes (id, name, icon, color, sort_order, created_at, updated_at)
                 VALUES ('remote-t1', 'Synced Theme', 'cloud', 'blue', 0, '2026-03-01T00:00:00Z', '2026-03-01T00:00:00Z')",
                [],
            )?;
            tx.execute(
                "UPDATE themes SET name = 'Synced Theme v2' WHERE id = 'remote-t1'",
                [],
            )?;
            tx.execute("DELETE FROM themes WHERE id = 'remote-t1'", [])?;
            Ok(())
        })
        .expect("suppressed writes");

    assert!(vault.list_sync_outbox_since(0).expect("outbox").is_empty());
    assert!(vault
        .get_sync_row_clock("themes", r#"{"id":"remote-t1"}"#)
        .expect("clock")
        .is_none());
    assert_eq!(vault.sync_meta().expect("meta unchanged"), meta_before);

    // 2. Failing suppressed transaction rolls back suppress_triggers back to 0.
    let err: Result<(), VaultError> = vault.with_sync_triggers_suppressed(|_tx| {
        Err(VaultError::Validation("simulated apply failure".to_string()))
    });
    assert!(err.is_err());

    let flag: i64 = vault
        .conn()
        .query_row(
            "SELECT suppress_triggers FROM sync_control WHERE id = 1",
            [],
            |row| row.get(0),
        )
        .expect("suppress_triggers flag");
    assert_eq!(flag, 0);

    // 3. Subsequent normal writes are captured again.
    let theme = vault
        .create_theme(CreateThemeInput {
            name: "Local Theme".to_string(),
            icon: "folder".to_string(),
            color: "emerald".to_string(),
        })
        .expect("create_theme");
    let outbox = vault.list_sync_outbox_since(0).expect("outbox after local write");
    assert_eq!(outbox.len(), 1);
    assert_eq!(outbox[0].table_name, "themes");
    assert_eq!(outbox[0].pk_json, format!(r#"{{"id":"{}"}}"#, theme.id));
}

#[test]
fn deterministic_uuidv5_timetable_week_rows_match_across_devices_and_preserve_adr0009_isolation() {
    let dir = TempDir::new().expect("temp dir");
    let mut mac_vault = Vault::create(&dir.path().join("MacVault")).expect("mac vault");
    let mut ios_vault = Vault::create(&dir.path().join("IosVault")).expect("ios vault");

    // Create the Schedule Template on Mac, then replicate the exact same schedule_template_* rows
    // onto iOS (as happens via initial pairing/bootstrap or template sync).
    let mac_template = mac_vault
        .save_schedule_template(SaveScheduleTemplateInput {
            active_weekdays: vec![1, 2, 3, 4, 5],
            rows: vec![
                ScheduleTemplateRowInput {
                    id: None,
                    start_time: "08:30".to_string(),
                    end_time: Some("09:00".to_string()),
                    default_label: Some("Circle Time".to_string()),
                    slots: vec![],
                },
                ScheduleTemplateRowInput {
                    id: None,
                    start_time: "10:00".to_string(),
                    end_time: Some("10:45".to_string()),
                    default_label: Some("Phonics".to_string()),
                    slots: vec![ScheduleTemplateSlotInput {
                        weekday: 2,
                        label_override: Some("P.E.".to_string()),
                        no_plan_needed: true,
                    }],
                },
            ],
        })
        .expect("mac template");
    let shared_row_1 = mac_template.rows[0].id.clone();
    let shared_row_2 = mac_template.rows[1].id.clone();

    ios_vault
        .with_sync_triggers_suppressed(|tx| {
            tx.execute(
                "INSERT INTO schedule_template_config (id, active_weekdays, updated_at)
                 VALUES (1, '[1,2,3,4,5]', '2026-03-01T00:00:00Z')",
                [],
            )?;
            tx.execute(
                "INSERT INTO schedule_template_rows (id, start_time, end_time, default_label, sort_order, created_at, updated_at)
                 VALUES
                    (?1, '08:30', '09:00', 'Circle Time', 0, '2026-03-01T00:00:00Z', '2026-03-01T00:00:00Z'),
                    (?2, '10:00', '10:45', 'Phonics', 1, '2026-03-01T00:00:00Z', '2026-03-01T00:00:00Z')",
                params![shared_row_1, shared_row_2],
            )?;
            tx.execute(
                "INSERT INTO schedule_template_slots (template_row_id, weekday, label_override, no_plan_needed)
                 VALUES (?1, 2, 'P.E.', 1)",
                params![shared_row_2],
            )?;
            Ok(())
        })
        .expect("seed ios with synced template");

    let mac_lesson = mac_vault
        .create_lesson(CreateLessonInput {
            title: "Monday Song".to_string(),
            theme_ids: vec![],
        })
        .expect("mac lesson");
    let ios_lesson = ios_vault
        .create_lesson(CreateLessonInput {
            title: "Tuesday Phonics".to_string(),
            theme_ids: vec![],
        })
        .expect("ios lesson");

    // Both devices independently materialize 2026-04-06 offline.
    let mac_week = mac_vault
        .add_timetable_slot_item(AddTimetableSlotItemInput {
            week_start_date: "2026-04-06".to_string(),
            week_row_id: shared_row_1.clone(),
            weekday: 1,
            item_kind: TimetableItemKind::Lesson,
            item_id: mac_lesson.summary.id.clone(),
            target_index: None,
        })
        .expect("mac materialize week");
    let ios_week = ios_vault
        .add_timetable_slot_item(AddTimetableSlotItemInput {
            week_start_date: "2026-04-06".to_string(),
            week_row_id: shared_row_2.clone(),
            weekday: 2,
            item_kind: TimetableItemKind::Lesson,
            item_id: ios_lesson.summary.id.clone(),
            target_index: None,
        })
        .expect("ios materialize week");

    assert!(mac_week.is_materialized && ios_week.is_materialized);
    assert_eq!(mac_week.rows.len(), 2);
    assert_eq!(ios_week.rows.len(), 2);

    let expected_row_1 = deterministic_timetable_week_row_id("2026-04-06", &shared_row_1);
    let expected_row_2 = deterministic_timetable_week_row_id("2026-04-06", &shared_row_2);
    assert_eq!(
        Uuid::parse_str(&expected_row_1).expect("uuid").get_version(),
        Some(Version::Sha1)
    );
    assert_eq!(
        Uuid::parse_str(&expected_row_2).expect("uuid").get_version(),
        Some(Version::Sha1)
    );
    assert_eq!(mac_week.rows[0].id, expected_row_1);
    assert_eq!(ios_week.rows[0].id, expected_row_1);
    assert_eq!(mac_week.rows[1].id, expected_row_2);
    assert_eq!(ios_week.rows[1].id, expected_row_2);

    // Different weeks derive distinct deterministic UUIDv5 row IDs.
    let next_week_expected = deterministic_timetable_week_row_id("2026-04-13", &shared_row_1);
    assert_ne!(expected_row_1, next_week_expected);

    // Week-only rows (source_template_row_id = None) continue using UUIDv4.
    let week_with_custom = mac_vault
        .upsert_timetable_week_row(UpsertTimetableWeekRowInput {
            week_start_date: "2026-04-06".to_string(),
            row_id: None,
            start_time: "15:00".to_string(),
            end_time: None,
            default_label: Some("Assembly".to_string()),
        })
        .expect("add week-only row");
    let custom_row = week_with_custom
        .rows
        .iter()
        .find(|r| r.source_template_row_id.is_none())
        .expect("custom row");
    assert_eq!(
        Uuid::parse_str(&custom_row.id).expect("custom uuid").get_version(),
        Some(Version::Random)
    );

    // ADR-0009 snapshot isolation: updating the Schedule Template updates untouched future weeks
    // read-only while leaving already-materialized week 2026-04-06 isolated.
    let updated_template = mac_vault
        .save_schedule_template(SaveScheduleTemplateInput {
            active_weekdays: vec![1, 2, 3, 4, 5],
            rows: vec![
                ScheduleTemplateRowInput {
                    id: Some(shared_row_1.clone()),
                    start_time: "08:45".to_string(),
                    end_time: Some("09:15".to_string()),
                    default_label: Some("Updated Circle".to_string()),
                    slots: vec![],
                },
                ScheduleTemplateRowInput {
                    id: Some(shared_row_2.clone()),
                    start_time: "10:00".to_string(),
                    end_time: Some("10:45".to_string()),
                    default_label: Some("Phonics".to_string()),
                    slots: vec![],
                },
                ScheduleTemplateRowInput {
                    id: None,
                    start_time: "13:30".to_string(),
                    end_time: Some("14:00".to_string()),
                    default_label: Some("Story Time".to_string()),
                    slots: vec![],
                },
            ],
        })
        .expect("update template");
    let new_template_row_id = updated_template.rows[2].id.clone();

    // Untouched future week inherits the updated template read-only.
    let (untouched_week, untouched_differs) = mac_vault
        .get_timetable_week_with_template_differs(Some("2026-04-20"))
        .expect("untouched week");
    assert!(!untouched_week.is_materialized);
    assert!(!untouched_differs);
    assert_eq!(untouched_week.rows.len(), 3);
    assert_eq!(untouched_week.rows[0].default_label.as_deref(), Some("Updated Circle"));
    assert_eq!(untouched_week.rows[2].default_label.as_deref(), Some("Story Time"));

    // Materialized week 2026-04-06 preserves its snapshot and flags template_differs = true.
    let (edited_week, edited_differs) = mac_vault
        .get_timetable_week_with_template_differs(Some("2026-04-06"))
        .expect("edited week");
    assert!(edited_week.is_materialized);
    assert!(edited_differs);
    assert_eq!(edited_week.rows[0].default_label.as_deref(), Some("Circle Time"));
    assert_eq!(edited_week.rows[0].start_time, "08:30");

    // Applying the updated Schedule Template to 2026-04-06 gives the newly added template row
    // its deterministic UUIDv5 ID as well.
    let synced_week = mac_vault
        .apply_schedule_template_to_week("2026-04-06")
        .expect("apply template");
    let added_row = synced_week
        .rows
        .iter()
        .find(|r| r.source_template_row_id.as_deref() == Some(new_template_row_id.as_str()))
        .expect("added row");
    assert_eq!(
        added_row.id,
        deterministic_timetable_week_row_id("2026-04-06", &new_template_row_id)
    );
}

#[test]
fn hlc_trigger_rollover_stays_strictly_monotonic_across_32bit_and_48bit_boundaries() {
    let dir = TempDir::new().expect("temp dir");
    let vault = Vault::create(&dir.path().join("BoundaryRolloverVault")).expect("create vault");
    let dev = vault.sync_meta().expect("meta").device_id;
    let conn = vault.conn();

    // 1. Cross 48-bit boundary: 0x0000ffffffffffff-ffff -> 0x0001000000000000-0000
    let pre_48 = format!("0000ffffffffffff-ffff-{dev}");
    conn.execute("UPDATE sync_meta SET last_hlc = ?1 WHERE id = 1", params![pre_48])
        .expect("seed pre-48bit");
    conn.execute(
        "INSERT INTO tags (id, name, created_at) VALUES ('t48a', 'Roll48A', '2026-03-01T00:00:00Z')",
        [],
    )
    .expect("insert t48a");
    let after_48 = vault.sync_meta().expect("meta after 48").last_hlc;
    assert_eq!(after_48, format!("0001000000000000-0000-{dev}"));
    assert!(after_48 > pre_48);

    // 2. Roll over while high 16 bits are non-zero: 0x0001000000000000-ffff -> 0x0001000000000001-0000
    let post_48 = format!("0001000000000000-ffff-{dev}");
    conn.execute("UPDATE sync_meta SET last_hlc = ?1 WHERE id = 1", params![post_48])
        .expect("seed post-48bit");
    conn.execute(
        "INSERT INTO tags (id, name, created_at) VALUES ('t48b', 'Roll48B', '2026-03-01T00:00:00Z')",
        [],
    )
    .expect("insert t48b");
    let after_post_48 = vault.sync_meta().expect("meta after post 48").last_hlc;
    assert_eq!(after_post_48, format!("0001000000000001-0000-{dev}"));
    assert!(after_post_48 > post_48);

    // 3. Cross 32-bit low-word carry while upper word > 2^63 (unsigned u64 safety):
    // 0x80000000ffffffff-ffff -> 0x8000000100000000-0000
    let high_bit = format!("80000000ffffffff-ffff-{dev}");
    conn.execute("UPDATE sync_meta SET last_hlc = ?1 WHERE id = 1", params![high_bit])
        .expect("seed high-bit");
    conn.execute(
        "INSERT INTO tags (id, name, created_at) VALUES ('t64', 'Roll64', '2026-03-01T00:00:00Z')",
        [],
    )
    .expect("insert t64");
    let after_high = vault.sync_meta().expect("meta after high").last_hlc;
    assert_eq!(after_high, format!("8000000100000000-0000-{dev}"));
    assert!(after_high > high_bit);
}

#[test]
fn fk_cascade_and_set_null_deletes_record_consistent_sync_outbox_and_row_clocks() {
    use crate::vault::{
        CreateCalendarEventInput, CreateCalendarTodoInput, DeleteCalendarEventInput,
    };

    let dir = TempDir::new().expect("temp dir");
    let mut vault = Vault::create(&dir.path().join("FkCascadeSyncVault")).expect("create vault");

    let theme = vault
        .create_theme(CreateThemeInput {
            name: "Music".to_string(),
            icon: "music".to_string(),
            color: "violet".to_string(),
        })
        .expect("create theme");
    let lesson = vault
        .create_lesson(CreateLessonInput {
            title: "Rhythm Circle".to_string(),
            theme_ids: vec![theme.id.clone()],
        })
        .expect("create lesson");
    let prop = vault
        .add_prop(&lesson.summary.id, "Tambourine")
        .expect("add prop");

    let event = vault
        .create_calendar_event(CreateCalendarEventInput {
            title: "Concert".to_string(),
            start_date: "2026-04-10".to_string(),
            end_date: Some("2026-04-10".to_string()),
            color: Some("emerald".to_string()),
            ..Default::default()
        })
        .expect("create event");
    let todo = vault
        .create_calendar_todo(CreateCalendarTodoInput {
            title: "Tune guitar".to_string(),
            event_id: Some(event.id.clone()),
            ..Default::default()
        })
        .expect("create todo");

    let seq_before_deletes = vault
        .list_sync_outbox_since(0)
        .expect("outbox before")
        .last()
        .expect("non-empty outbox")
        .seq;

    // 1. Delete Lesson (cascades props and lesson_themes via ON DELETE CASCADE).
    vault
        .delete_lesson(&lesson.summary.id)
        .expect("delete lesson");

    // 2. Delete Calendar Event (unlinks linked Todo via ON DELETE SET NULL).
    vault
        .delete_calendar_event(DeleteCalendarEventInput {
            id: event.id.clone(),
            delete_linked_todos: false,
        })
        .expect("delete calendar event");

    let ops = vault
        .list_sync_outbox_since(seq_before_deletes)
        .expect("outbox after deletes");

    let lesson_pk = format!(r#"{{"id":"{}"}}"#, lesson.summary.id);
    let prop_pk = format!(r#"{{"id":"{}"}}"#, prop.id);
    let lt_pk = format!(
        r#"{{"lesson_id":"{}","theme_id":"{}"}}"#,
        lesson.summary.id, theme.id
    );
    let event_pk = format!(r#"{{"id":"{}"}}"#, event.id);
    let todo_pk = format!(r#"{{"id":"{}"}}"#, todo.id);

    // Parent deletes must be recorded in sync_outbox and tombstoned in sync_row_clock.
    assert!(ops
        .iter()
        .any(|o| o.table_name == "lessons" && o.pk_json == lesson_pk && o.op == "delete"));
    assert!(ops
        .iter()
        .any(|o| o.table_name == "calendar_events" && o.pk_json == event_pk && o.op == "delete"));
    assert!(
        vault
            .get_sync_row_clock("lessons", &lesson_pk)
            .expect("lesson clock")
            .expect("lesson clock present")
            .deleted
    );
    assert!(
        vault
            .get_sync_row_clock("calendar_events", &event_pk)
            .expect("event clock")
            .expect("event clock present")
            .deleted
    );

    // Verify cascaded child deletes (props, lesson_themes) and ON DELETE SET NULL (calendar_todos)
    // are also captured cleanly in sync_outbox and sync_row_clock.
    assert!(
        ops.iter()
            .any(|o| o.table_name == "props" && o.pk_json == prop_pk && o.op == "delete"),
        "expected cascaded prop delete in outbox; got ops: {ops:?}"
    );
    assert!(
        ops.iter()
            .any(|o| o.table_name == "lesson_themes" && o.pk_json == lt_pk && o.op == "delete"),
        "expected cascaded lesson_themes delete in outbox; got ops: {ops:?}"
    );
    assert!(
        vault
            .get_sync_row_clock("props", &prop_pk)
            .expect("prop clock")
            .expect("prop clock present")
            .deleted
    );
    assert!(
        vault
            .get_sync_row_clock("lesson_themes", &lt_pk)
            .expect("lt clock")
            .expect("lt clock present")
            .deleted
    );

    let todo_update = ops
        .iter()
        .find(|o| o.table_name == "calendar_todos" && o.pk_json == todo_pk && o.op == "update")
        .unwrap_or_else(|| panic!("expected ON DELETE SET NULL update on calendar_todos in outbox; got ops: {ops:?}"));
    let todo_row: Value =
        serde_json::from_str(todo_update.row_json.as_deref().expect("todo row_json"))
            .expect("valid json");
    assert_eq!(todo_row["event_id"], Value::Null);
}

fn build_v9_database(db_path: &Path) -> Connection {
    let conn = build_v8_database(db_path);
    conn.execute_batch(include_str!("../migrations/0009_peer_sync.sql"))
        .expect("apply v9");
    conn.execute(
        "INSERT INTO schema_migrations (version, applied_at) VALUES (9, '2026-01-01T00:00:00Z')",
        [],
    )
    .expect("record v9 migration");
    conn
}

#[test]
fn migration_10_creates_classroom_hub_schema_seeds_starter_domains_and_enforces_checks() {
    let dir = TempDir::new().expect("temp dir");
    let vault_a = Vault::create(&dir.path().join("FreshA")).expect("create vault A");
    let vault_b = Vault::create(&dir.path().join("FreshB")).expect("create vault B");

    assert!(vault_a.migration_version().expect("version A") >= 10);
    assert!(vault_b.migration_version().expect("version B") >= 10);

    // Zero outbox churn from pre-seeded starter learning domains.
    assert!(
        vault_a.list_sync_outbox_since(0).expect("outbox A").is_empty(),
        "fresh v10 vault must not emit sync_outbox entries during starter domain seeding"
    );

    let load_domains = |v: &Vault| -> Vec<(String, String)> {
        v.conn()
            .prepare("SELECT id, name FROM learning_domains ORDER BY name")
            .expect("prepare domains")
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
            .expect("query domains")
            .collect::<Result<Vec<_>, _>>()
            .expect("collect domains")
    };

    let domains_a = load_domains(&vault_a);
    let domains_b = load_domains(&vault_b);
    assert_eq!(domains_a, domains_b, "starter domain UUIDs must be deterministic");
    let domain_names: Vec<&str> = domains_a.iter().map(|(_, n)| n.as_str()).collect();
    assert_eq!(
        domain_names,
        vec!["Inquiry", "Language", "Motor", "Numeracy", "Self-Help", "Social"]
    );
    for (id, _) in &domains_a {
        assert_eq!(
            Uuid::parse_str(id).expect("valid uuid").get_version(),
            Some(Version::Sha1),
            "starter learning domain IDs should be deterministic UUIDv5"
        );
    }

    // Seed parent rows to test CHECK constraints on child tables.
    let conn = vault_a.conn();
    conn.execute(
        "INSERT INTO classes (id, name, academic_year, coverage_radar_target, archived, created_at, updated_at)
         VALUES ('cls-1', 'K2 Bears', '2026-27', 3, 0, '2026-03-01T00:00:00Z', '2026-03-01T00:00:00Z')",
        [],
    )
    .expect("insert class");
    conn.execute(
        "INSERT INTO students (id, class_id, full_name, short_name, aliases_json, pronouns, avatar_color, avatar_relative_path, avatar_sha256, active, face_consent, created_at, updated_at)
         VALUES ('stu-1', 'cls-1', 'Maya Lin', 'Maya', '[\"Mimi\"]', 'she/her', 'coral', NULL, NULL, 1, 0, '2026-03-01T00:00:00Z', '2026-03-01T00:00:00Z')",
        [],
    )
    .expect("insert student");
    conn.execute(
        "INSERT INTO semesters (id, name, start_date, end_date, archived, created_at, updated_at)
         VALUES ('sem-1', '2026-27 Fall', '2026-09-01', '2027-01-31', 0, '2026-03-01T00:00:00Z', '2026-03-01T00:00:00Z')",
        [],
    )
    .expect("insert semester");

    // photo_activities.category CHECK (NULL, 'english', 'ib', 'art')
    assert!(conn
        .execute(
            "INSERT INTO photo_activities (id, class_id, semester_id, name, description, cover_relative_path, cover_sha256, activity_date, category, created_at, updated_at)
             VALUES ('act-bad', 'cls-1', 'sem-1', 'Music', NULL, NULL, NULL, '2026-09-10', 'music', '2026-03-01T00:00:00Z', '2026-03-01T00:00:00Z')",
            [],
        )
        .is_err());
    for (id, cat) in [
        ("act-null", None),
        ("act-eng", Some("english")),
        ("act-ib", Some("ib")),
        ("act-art", Some("art")),
    ] {
        conn.execute(
            "INSERT INTO photo_activities (id, class_id, semester_id, name, description, cover_relative_path, cover_sha256, activity_date, category, created_at, updated_at)
             VALUES (?1, 'cls-1', 'sem-1', 'Valid Activity', NULL, NULL, NULL, '2026-09-10', ?2, '2026-03-01T00:00:00Z', '2026-03-01T00:00:00Z')",
            params![id, cat],
        )
        .unwrap_or_else(|e| panic!("expected valid category {cat:?}: {e}"));
    }

    // activity_rosters.photo_count CHECK >= 0
    assert!(conn
        .execute(
            "INSERT INTO activity_rosters (activity_id, student_id, photo_count) VALUES ('act-eng', 'stu-1', -1)",
            [],
        )
        .is_err());

    // classroom_photos + photo_tags.source CHECK
    conn.execute(
        "INSERT INTO classroom_photos (id, activity_id, relative_path, content_sha256, size_bytes, original_filename, captured_at, created_at, updated_at)
         VALUES ('ph-1', 'act-eng', 'classroom_photos/photos/ph-1/img.jpg', '0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef', 1024, 'img.jpg', '2026-09-10T09:00:00Z', '2026-03-01T00:00:00Z', '2026-03-01T00:00:00Z')",
        [],
    )
    .expect("insert classroom photo");
    assert!(conn
        .execute(
            "INSERT INTO photo_tags (photo_id, student_id, source, face_box_x, face_box_y, face_box_w, face_box_h, created_at, updated_at)
             VALUES ('ph-1', 'stu-1', 'auto', NULL, NULL, NULL, NULL, '2026-03-01T00:00:00Z', '2026-03-01T00:00:00Z')",
            [],
        )
        .is_err());

    // unsorted_notes.source CHECK
    assert!(conn
        .execute(
            "INSERT INTO unsorted_notes (id, class_id, raw_text, source, captured_at, created_at, updated_at)
             VALUES ('un-bad', 'cls-1', 'Hello', 'email', '2026-09-10T09:00:00Z', '2026-03-01T00:00:00Z', '2026-03-01T00:00:00Z')",
            [],
        )
        .is_err());

    // monthly_reports.status CHECK
    assert!(conn
        .execute(
            "INSERT INTO monthly_reports (id, class_id, student_id, period_start, period_end, period_label, status, draft_text, teacher_edited, created_at, updated_at)
             VALUES ('mr-bad', 'cls-1', 'stu-1', '2026-09-01', '2026-09-30', 'Sept', 'published', '', 0, '2026-03-01T00:00:00Z', '2026-03-01T00:00:00Z')",
            [],
        )
        .is_err());
    conn.execute(
        "INSERT INTO monthly_reports (id, class_id, student_id, period_start, period_end, period_label, status, draft_text, teacher_edited, created_at, updated_at)
         VALUES ('mr-1', 'cls-1', 'stu-1', '2026-09-01', '2026-09-30', 'Sept', 'draft', 'Draft', 0, '2026-03-01T00:00:00Z', '2026-03-01T00:00:00Z')",
        [],
    )
    .expect("insert monthly report");

    // collation_groups.group_type CHECK
    assert!(conn
        .execute(
            "INSERT INTO collation_groups (id, monthly_report_id, student_id, group_type, summary_text, teacher_edited, created_at, updated_at)
             VALUES ('cg-bad', 'mr-1', 'stu-1', 'summary', NULL, 0, '2026-03-01T00:00:00Z', '2026-03-01T00:00:00Z')",
            [],
        )
        .is_err());

    // face_references mutually exclusive photo_id vs enrolment image CHECK
    assert!(conn
        .execute(
            "INSERT INTO face_references (id, student_id, photo_id, enrolment_relative_path, enrolment_sha256, enrolment_size_bytes, box_x, box_y, box_w, box_h, added_at)
             VALUES ('fr-neither', 'stu-1', NULL, NULL, NULL, NULL, 0.1, 0.1, 0.2, 0.2, '2026-03-01T00:00:00Z')",
            [],
        )
        .is_err());
    assert!(conn
        .execute(
            "INSERT INTO face_references (id, student_id, photo_id, enrolment_relative_path, enrolment_sha256, enrolment_size_bytes, box_x, box_y, box_w, box_h, added_at)
             VALUES ('fr-both', 'stu-1', 'ph-1', 'classroom_photos/enrolments/fr-both/face.jpg', '0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef', 512, 0.1, 0.1, 0.2, 0.2, '2026-03-01T00:00:00Z')",
            [],
        )
        .is_err());
    conn.execute(
        "INSERT INTO face_references (id, student_id, photo_id, enrolment_relative_path, enrolment_sha256, enrolment_size_bytes, box_x, box_y, box_w, box_h, added_at)
         VALUES ('fr-photo', 'stu-1', 'ph-1', NULL, NULL, NULL, 0.1, 0.1, 0.2, 0.2, '2026-03-01T00:00:00Z')",
        [],
    )
    .expect("photo-backed face_reference must succeed");
    conn.execute(
        "INSERT INTO face_references (id, student_id, photo_id, enrolment_relative_path, enrolment_sha256, enrolment_size_bytes, box_x, box_y, box_w, box_h, added_at)
         VALUES ('fr-enrol', 'stu-1', NULL, 'classroom_photos/enrolments/fr-enrol/face.jpg', '0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef', 512, 0.1, 0.1, 0.2, 0.2, '2026-03-01T00:00:00Z')",
        [],
    )
    .expect("enrolment-backed face_reference must succeed");
}

#[test]
fn migration_10_upgrades_v9_vault_preserving_existing_data_with_zero_outbox_churn() {
    let dir = TempDir::new().expect("temp dir");
    let vault_root = dir.path().join("LegacyV9Vault");
    fs::create_dir_all(vault_root.join(VAULT_ASSETS_DIRNAME)).expect("mkdir assets");
    fs::create_dir_all(vault_root.join(VAULT_INBOX_DIRNAME)).expect("mkdir inbox");

    let db_path = vault_root.join(VAULT_DB_FILENAME);
    let outbox_count_before: i64;
    let meta_before: (String, String);
    {
        let conn = build_v9_database(&db_path);
        conn.execute(
            "INSERT INTO themes (id, name, icon, color, sort_order, created_at, updated_at)
             VALUES ('th-v9', 'Seasons', 'leaf', 'amber', 0, '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
            [],
        )
        .expect("seed v9 theme");
        conn.execute(
            "INSERT INTO lessons (id, title, aims_markdown, cover_asset_id, created_at, updated_at)
             VALUES ('ls-v9', 'Autumn Leaves', 'Explore colors', NULL, '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
            [],
        )
        .expect("seed v9 lesson");
        conn.execute(
            "INSERT INTO calendar_events (id, title, start_date, end_date, start_time, end_time, color, notes, created_at, updated_at)
             VALUES ('ce-v9', 'Open House', '2026-10-01', '2026-10-01', NULL, NULL, 'blue', NULL, '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
            [],
        )
        .expect("seed v9 calendar event");
        conn.execute(
            "INSERT INTO sync_peers (peer_device_id, peer_name, last_pulled_seq, last_pushed_seq, last_synced_at, paired_at)
             VALUES ('peer-ios-v9', 'iPhone', 3, 3, '2026-02-01T00:00:00Z', '2026-01-15T00:00:00Z')",
            [],
        )
        .expect("seed v9 peer");
        outbox_count_before = conn
            .query_row("SELECT COUNT(*) FROM sync_outbox", [], |row| row.get(0))
            .expect("outbox count before");
        meta_before = conn
            .query_row("SELECT device_id, vault_id FROM sync_meta WHERE id = 1", [], |row| {
                Ok((row.get(0)?, row.get(1)?))
            })
            .expect("meta before");
    }

    let upgraded = Vault::open(&vault_root).expect("upgrade v9 -> v10+");
    assert!(upgraded.migration_version().expect("version") >= 10);

    // Zero additional sync_outbox entries from starter learning domain seeding.
    let outbox_after = upgraded.list_sync_outbox_since(0).expect("outbox after");
    assert_eq!(
        outbox_after.len() as i64,
        outbox_count_before,
        "v9 -> v10 migration must emit zero outbox ops"
    );

    // Existing v9 data and sync metadata survive intact.
    let meta_after = upgraded.sync_meta().expect("meta after");
    assert_eq!((meta_after.device_id, meta_after.vault_id), meta_before);
    assert_eq!(upgraded.list_themes().expect("themes").len(), 1);
    assert!(upgraded.get_lesson("ls-v9").is_ok());
    assert!(upgraded
        .get_sync_peer("peer-ios-v9")
        .expect("peer")
        .is_some());

    // Upgraded vault starter domain UUIDs match a fresh vault identically.
    let fresh = Vault::create(&dir.path().join("FreshRef")).expect("fresh ref");
    let query_domains = |v: &Vault| -> Vec<(String, String)> {
        v.conn()
            .prepare("SELECT id, name FROM learning_domains ORDER BY id")
            .expect("prepare")
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
            .expect("query")
            .collect::<Result<Vec<_>, _>>()
            .expect("collect")
    };
    assert_eq!(query_domains(&upgraded), query_domains(&fresh));

    // Persist new Classroom Hub data and verify it survives Vault reopen.
    upgraded
        .conn()
        .execute(
            "INSERT INTO classes (id, name, academic_year, coverage_radar_target, archived, created_at, updated_at)
             VALUES ('cls-reopen', 'Nursery Foxes', '2026-27', 4, 0, '2026-03-01T00:00:00Z', '2026-03-01T00:00:00Z')",
            [],
        )
        .expect("insert class");
    drop(upgraded);

    let reopened = Vault::open(&vault_root).expect("reopen upgraded vault");
    assert!(reopened.migration_version().expect("version reopened") >= 10);
    let class_name: String = reopened
        .conn()
        .query_row("SELECT name FROM classes WHERE id = 'cls-reopen'", [], |row| {
            row.get(0)
        })
        .expect("class persisted across reopen");
    assert_eq!(class_name, "Nursery Foxes");
}

fn build_v10_database(db_path: &Path) -> Connection {
    let conn = build_v9_database(db_path);
    conn.execute_batch(include_str!("../migrations/0010_classroom_hub.sql"))
        .expect("apply v10");
    conn.execute(
        "INSERT INTO schema_migrations (version, applied_at) VALUES (10, '2026-01-01T00:00:00Z')",
        [],
    )
    .expect("record v10 migration");
    conn
}

#[test]
fn migration_11_adds_file_pruned_column_checks_and_upgrades_v10_with_zero_outbox_churn() {
    let dir = TempDir::new().expect("temp dir");

    // 1. Fresh Vault runs migration 11, defaults file_pruned = 0, enforces CHECK(0|1),
    //    and emits file_pruned inside classroom_photos HLC trigger row_json payloads.
    let fresh = Vault::create(&dir.path().join("FreshV11")).expect("create v11 vault");
    assert!(fresh.migration_version().expect("fresh version") >= 11);
    assert!(
        fresh.list_sync_outbox_since(0).expect("fresh outbox").is_empty(),
        "fresh v11 vault must start with empty outbox"
    );

    let conn = fresh.conn();
    conn.execute(
        "INSERT INTO classes (id, name, academic_year, coverage_radar_target, archived, created_at, updated_at)
         VALUES ('cls-11', 'K2 Bears', '2026-27', 3, 0, '2026-03-01T00:00:00Z', '2026-03-01T00:00:00Z')",
        [],
    )
    .expect("insert class");
    conn.execute(
        "INSERT INTO semesters (id, name, start_date, end_date, archived, created_at, updated_at)
         VALUES ('sem-11', '2026-27 Fall', '2026-09-01', '2027-01-31', 0, '2026-03-01T00:00:00Z', '2026-03-01T00:00:00Z')",
        [],
    )
    .expect("insert semester");
    conn.execute(
        "INSERT INTO photo_activities (id, class_id, semester_id, name, description, cover_relative_path, cover_sha256, activity_date, category, created_at, updated_at)
         VALUES ('act-11', 'cls-11', 'sem-11', 'Autumn Walk', NULL, NULL, NULL, '2026-10-01', 'ib', '2026-03-01T00:00:00Z', '2026-03-01T00:00:00Z')",
        [],
    )
    .expect("insert activity");
    conn.execute(
        "INSERT INTO classroom_photos (id, activity_id, relative_path, content_sha256, size_bytes, original_filename, captured_at, created_at, updated_at)
         VALUES ('ph-default', 'act-11', 'classroom_photos/photos/ph-default/img.jpg', '0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef', 1024, 'img.jpg', NULL, '2026-03-01T00:00:00Z', '2026-03-01T00:00:00Z')",
        [],
    )
    .expect("insert default photo");
    let default_pruned: i64 = conn
        .query_row(
            "SELECT file_pruned FROM classroom_photos WHERE id = 'ph-default'",
            [],
            |r| r.get(0),
        )
        .expect("query file_pruned");
    assert_eq!(default_pruned, 0);

    // CHECK constraint rejects values outside {0, 1}.
    assert!(conn
        .execute(
            "INSERT INTO classroom_photos (id, activity_id, relative_path, content_sha256, size_bytes, original_filename, captured_at, file_pruned, created_at, updated_at)
             VALUES ('ph-bad', 'act-11', 'classroom_photos/photos/ph-bad/img.jpg', '0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef', 1024, 'img.jpg', NULL, 2, '2026-03-01T00:00:00Z', '2026-03-01T00:00:00Z')",
            [],
        )
        .is_err());
    assert!(conn
        .execute(
            "UPDATE classroom_photos SET file_pruned = -1 WHERE id = 'ph-default'",
            [],
        )
        .is_err());

    // Update file_pruned -> 1 and verify both insert & update outbox row_json include file_pruned.
    conn.execute(
        "UPDATE classroom_photos SET file_pruned = 1, updated_at = '2026-03-02T00:00:00Z' WHERE id = 'ph-default'",
        [],
    )
    .expect("mark pruned");
    let photo_ops: Vec<SyncOutboxEntry> = fresh
        .list_sync_outbox_since(0)
        .expect("outbox")
        .into_iter()
        .filter(|e| e.table_name == "classroom_photos")
        .collect();
    assert_eq!(photo_ops.len(), 2);
    let insert_row: Value =
        serde_json::from_str(photo_ops[0].row_json.as_deref().expect("insert row_json"))
            .expect("parse insert json");
    let update_row: Value =
        serde_json::from_str(photo_ops[1].row_json.as_deref().expect("update row_json"))
            .expect("parse update json");
    assert_eq!(insert_row["file_pruned"], json!(0));
    assert_eq!(update_row["file_pruned"], json!(1));

    // 2. v10 -> v11 upgrade preserves existing Classroom Hub rows, backfills file_pruned = 0,
    //    emits zero outbox churn, and persists pruned state across Vault reopen.
    let v10_root = dir.path().join("LegacyV10Vault");
    fs::create_dir_all(v10_root.join(VAULT_ASSETS_DIRNAME)).expect("mkdir assets");
    fs::create_dir_all(v10_root.join(VAULT_INBOX_DIRNAME)).expect("mkdir inbox");
    fs::create_dir_all(v10_root.join(crate::vault::VAULT_CLASSROOM_PHOTOS_DIRNAME))
        .expect("mkdir classroom_photos");
    let db_path = v10_root.join(VAULT_DB_FILENAME);
    let outbox_count_before: i64;
    {
        let v10_conn = build_v10_database(&db_path);
        v10_conn
            .execute(
                "INSERT INTO classes (id, name, academic_year, coverage_radar_target, archived, created_at, updated_at)
                 VALUES ('cls-v10', 'K1 Cubs', '2025-26', 3, 0, '2025-09-01T00:00:00Z', '2025-09-01T00:00:00Z')",
                [],
            )
            .expect("v10 class");
        v10_conn
            .execute(
                "INSERT INTO semesters (id, name, start_date, end_date, archived, created_at, updated_at)
                 VALUES ('sem-v10', '2025-26 Fall', '2025-09-01', '2026-01-31', 1, '2025-09-01T00:00:00Z', '2025-09-01T00:00:00Z')",
                [],
            )
            .expect("v10 semester");
        v10_conn
            .execute(
                "INSERT INTO photo_activities (id, class_id, semester_id, name, description, cover_relative_path, cover_sha256, activity_date, category, created_at, updated_at)
                 VALUES ('act-v10', 'cls-v10', 'sem-v10', 'Field Trip', NULL, NULL, NULL, '2025-10-10', 'art', '2025-10-10T00:00:00Z', '2025-10-10T00:00:00Z')",
                [],
            )
            .expect("v10 activity");
        v10_conn
            .execute(
                "INSERT INTO classroom_photos (id, activity_id, relative_path, content_sha256, size_bytes, original_filename, captured_at, created_at, updated_at)
                 VALUES ('ph-v10', 'act-v10', 'classroom_photos/photos/ph-v10/trip.jpg', 'abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789', 4096, 'trip.jpg', NULL, '2025-10-10T00:00:00Z', '2025-10-10T00:00:00Z')",
                [],
            )
            .expect("v10 photo");
        outbox_count_before = v10_conn
            .query_row("SELECT COUNT(*) FROM sync_outbox", [], |r| r.get(0))
            .expect("outbox before");
    }

    let upgraded = Vault::open(&v10_root).expect("upgrade v10 -> v11");
    assert!(upgraded.migration_version().expect("upgraded version") >= 11);
    let outbox_after = upgraded.list_sync_outbox_since(0).expect("outbox after");
    assert_eq!(
        outbox_after.len() as i64,
        outbox_count_before,
        "v10 -> v11 migration must emit zero outbox churn"
    );

    let (filename, backfilled_pruned): (String, i64) = upgraded
        .conn()
        .query_row(
            "SELECT original_filename, file_pruned FROM classroom_photos WHERE id = 'ph-v10'",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .expect("v10 photo survives upgrade");
    assert_eq!(filename, "trip.jpg");
    assert_eq!(backfilled_pruned, 0);

    upgraded
        .conn()
        .execute(
            "UPDATE classroom_photos SET file_pruned = 1 WHERE id = 'ph-v10'",
            [],
        )
        .expect("update file_pruned after upgrade");
    drop(upgraded);

    let reopened = Vault::open(&v10_root).expect("reopen v11 vault");
    assert!(reopened.migration_version().expect("reopened version") >= 11);
    let persisted_pruned: i64 = reopened
        .conn()
        .query_row(
            "SELECT file_pruned FROM classroom_photos WHERE id = 'ph-v10'",
            [],
            |r| r.get(0),
        )
        .expect("persisted file_pruned");
    assert_eq!(persisted_pruned, 1);
}

fn build_v11_database(db_path: &Path) -> Connection {
    let conn = build_v10_database(db_path);
    conn.execute_batch(include_str!("../migrations/0011_classroom_photo_pruning.sql"))
        .expect("apply v11");
    conn.execute(
        "INSERT INTO schema_migrations (version, applied_at) VALUES (11, '2026-01-01T00:00:00Z')",
        [],
    )
    .expect("record v11 migration");
    conn
}

#[test]
fn migration_12_adds_reflections_pulses_and_include_in_planning_with_zero_outbox_churn() {
    let dir = TempDir::new().expect("temp dir");

    // 1. Fresh Vault: schema 12, Self-Help seeded out of planning, empty outbox, CHECKs enforced.
    let fresh = Vault::create(&dir.path().join("FreshV12")).expect("create v12 vault");
    assert_eq!(fresh.migration_version().expect("fresh version"), 12);
    assert!(
        fresh.list_sync_outbox_since(0).expect("fresh outbox").is_empty(),
        "fresh v12 vault must start with empty outbox"
    );
    let conn = fresh.conn();
    let planning_flags: Vec<(String, i64)> = conn
        .prepare("SELECT name, include_in_planning FROM learning_domains ORDER BY name")
        .unwrap()
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(planning_flags.len(), 6);
    for (name, flag) in &planning_flags {
        assert_eq!(*flag, i64::from(name != "Self-Help"), "{name} include_in_planning");
    }
    assert!(conn
        .execute(
            "UPDATE learning_domains SET include_in_planning = 2 WHERE name = 'Social'",
            [],
        )
        .is_err());
    conn.execute_batch(
        "INSERT INTO classes (id, name, academic_year, coverage_radar_target, archived, created_at, updated_at)
         VALUES ('cls-12', 'K2 Bears', NULL, 3, 0, '2026-03-01T00:00:00Z', '2026-03-01T00:00:00Z');",
    )
    .expect("class");
    assert!(conn
        .execute(
            "INSERT INTO class_pulses (class_id, body_markdown, teacher_edited, created_at, updated_at)
             VALUES ('cls-12', '', 2, '2026-03-01T00:00:00Z', '2026-03-01T00:00:00Z')",
            [],
        )
        .is_err());
    assert!(
        conn.execute(
            "INSERT INTO lesson_reflections (id, lesson_id, class_id, taught_on, created_at, updated_at)
             VALUES ('lr-orphan', 'missing-lesson', NULL, '2026-03-01', '2026-03-01T00:00:00Z', '2026-03-01T00:00:00Z')",
            [],
        )
        .is_err(),
        "lesson_reflections.lesson_id must reference lessons"
    );

    // Toggling include_in_planning emits a learning_domains update carrying the flag.
    conn.execute(
        "UPDATE learning_domains SET include_in_planning = 1 WHERE name = 'Self-Help'",
        [],
    )
    .expect("toggle self-help");
    let domain_ops: Vec<SyncOutboxEntry> = fresh
        .list_sync_outbox_since(0)
        .expect("outbox")
        .into_iter()
        .filter(|e| e.table_name == "learning_domains")
        .collect();
    assert_eq!(domain_ops.len(), 1);
    let row: Value = serde_json::from_str(domain_ops[0].row_json.as_deref().unwrap()).unwrap();
    assert_eq!(row["include_in_planning"], json!(1));
    assert_eq!(row["name"], json!("Self-Help"));

    // 2. v11 -> v12 upgrade: existing domains/lessons/classes survive, Self-Help (renamed with
    //    odd casing/whitespace under a non-starter id) is backfilled to 0 with zero outbox churn.
    let v11_root = dir.path().join("LegacyV11Vault");
    fs::create_dir_all(v11_root.join(VAULT_ASSETS_DIRNAME)).expect("mkdir assets");
    fs::create_dir_all(v11_root.join(VAULT_INBOX_DIRNAME)).expect("mkdir inbox");
    fs::create_dir_all(v11_root.join(crate::vault::VAULT_CLASSROOM_PHOTOS_DIRNAME))
        .expect("mkdir classroom_photos");
    let db_path = v11_root.join(VAULT_DB_FILENAME);
    let outbox_count_before: i64;
    {
        let v11_conn = build_v11_database(&db_path);
        v11_conn
            .execute_batch(
                "DELETE FROM learning_domains WHERE id = '5f537db0-0c29-5563-8456-6cda29b3ed8a';
                 INSERT INTO learning_domains (id, name, color_token, created_at)
                 VALUES ('ld-legacy-selfhelp', '  SELF-HELP ', 'teal', '2025-09-01T00:00:00Z'),
                        ('ld-phonics', 'Phonics', 'indigo', '2025-09-01T00:00:00Z');
                 INSERT INTO classes (id, name, academic_year, coverage_radar_target, archived, created_at, updated_at)
                 VALUES ('cls-v11', 'K1 Cubs', '2025-26', 3, 0, '2025-09-01T00:00:00Z', '2025-09-01T00:00:00Z');
                 INSERT INTO lessons (id, title, aims_markdown, cover_asset_id, created_at, updated_at)
                 VALUES ('ls-v11', 'Rain Song', '', NULL, '2025-09-01T00:00:00Z', '2025-09-01T00:00:00Z');",
            )
            .expect("seed v11");
        outbox_count_before = v11_conn
            .query_row("SELECT COUNT(*) FROM sync_outbox", [], |r| r.get(0))
            .expect("outbox before");
    }

    let mut upgraded = Vault::open(&v11_root).expect("upgrade v11 -> v12");
    assert_eq!(upgraded.migration_version().expect("upgraded version"), 12);
    assert_eq!(
        upgraded.list_sync_outbox_since(0).expect("outbox after").len() as i64,
        outbox_count_before,
        "v11 -> v12 migration must emit zero outbox churn"
    );
    let flags: Vec<(String, bool)> = upgraded
        .list_learning_domains()
        .expect("domains")
        .into_iter()
        .map(|d| (d.id, d.include_in_planning))
        .collect();
    assert!(flags.contains(&("ld-legacy-selfhelp".to_string(), false)));
    assert!(flags.contains(&("ld-phonics".to_string(), true)));

    // New tables work after upgrade and persist across reopen.
    let reflection = upgraded
        .create_lesson_reflection(crate::vault::CreateLessonReflectionInput {
            lesson_id: "ls-v11".to_string(),
            class_id: Some("cls-v11".to_string()),
            taught_on: Some("2026-03-02".to_string()),
            signals: vec![crate::vault::LessonReflectionSignal::WorkedWell],
            ..Default::default()
        })
        .expect("reflection after upgrade");
    upgraded
        .upsert_class_pulse(crate::vault::UpsertClassPulseInput {
            class_id: "cls-v11".to_string(),
            body_markdown: Some("- Loves rain songs".to_string()),
            ..Default::default()
        })
        .expect("pulse after upgrade");
    let new_ops: BTreeSet<String> = upgraded
        .list_sync_outbox_since(0)
        .expect("outbox")
        .into_iter()
        .map(|e| e.table_name)
        .collect();
    assert!(new_ops.contains("lesson_reflections"));
    assert!(new_ops.contains("class_pulses"));
    drop(upgraded);

    let reopened = Vault::open(&v11_root).expect("reopen v12 vault");
    assert_eq!(reopened.migration_version().expect("reopened version"), 12);
    assert_eq!(
        reopened
            .get_lesson_reflection(&reflection.id)
            .expect("reflection persisted")
            .taught_on,
        "2026-03-02"
    );
    assert_eq!(
        reopened
            .get_class_pulse("cls-v11")
            .expect("pulse")
            .expect("pulse persisted")
            .body_markdown,
        "- Loves rain songs"
    );
    let summary = reopened
        .get_lesson("ls-v11")
        .expect("lesson survives upgrade")
        .summary;
    assert_eq!(summary.title, "Rain Song");
    assert_eq!(summary.reflection_count, 1);
}
