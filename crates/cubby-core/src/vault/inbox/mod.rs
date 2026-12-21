mod intake;
mod scan;
mod triage;

pub(in crate::vault) use triage::prune_empty_inbox_ancestors;

use std::fs;
use std::path::{Path, PathBuf};

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::vault::assets::{detect_mime_and_kind, split_filename, AssetKind, DuplicateAssetMatch};
use crate::vault::{Asset, AssetGroup, Vault};

pub const VAULT_INBOX_DIRNAME: &str = "inbox";

const IGNORED_PARTIAL_EXTENSIONS: &[&str] = &["crdownload", "download", "part", "tmp"];

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct InboxItem {
    pub relative_path: String,
    pub filename: String,
    pub subfolder: Option<String>,
    pub title_suggestion: String,
    pub mime_type: String,
    pub kind: AssetKind,
    pub size_bytes: i64,
    pub modified_at: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub duplicate_matches: Vec<DuplicateAssetMatch>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct AddToInboxInput {
    pub source_paths: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct InboxIntakeResult {
    pub items: Vec<InboxItem>,
    pub added_count: usize,
    pub skipped_count: usize,
    pub verified_original_paths: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct FileInboxItemsInput {
    pub relative_paths: Vec<String>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub title: Option<String>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub notes_markdown: Option<String>,
    #[serde(default)]
    pub theme_ids: Vec<String>,
    #[serde(default)]
    pub tag_names: Vec<String>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub lesson_id: Option<String>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub group_id: Option<String>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub create_group_title: Option<String>,
    #[serde(default)]
    pub allow_unassigned: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct FileInboxItemsResult {
    pub assets: Vec<Asset>,
    pub created_group: Option<AssetGroup>,
}

pub(in crate::vault) fn should_ignore_inbox_entry(name: &str, is_dir: bool) -> bool {
    if name.starts_with('.') {
        return true;
    }
    if is_dir {
        return false;
    }
    if name.starts_with("~$") {
        return true;
    }
    if let Some(ext) = Path::new(name)
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase())
    {
        if IGNORED_PARTIAL_EXTENSIONS.contains(&ext.as_str()) {
            return true;
        }
    }
    false
}

pub(super) fn suggest_title_from_filename(filename: &str) -> String {
    let (stem, _) = split_filename(filename);
    let trimmed = stem.trim();
    if trimmed.is_empty() {
        filename.to_string()
    } else {
        trimmed.to_string()
    }
}

pub(super) fn format_modified_at(meta: &fs::Metadata) -> String {
    meta.modified()
        .ok()
        .map(|st| DateTime::<Utc>::from(st).to_rfc3339())
        .unwrap_or_default()
}

pub(super) fn build_inbox_item(
    relative_path: String,
    filename: String,
    meta: &fs::Metadata,
) -> InboxItem {
    let subfolder = relative_path
        .rsplit_once('/')
        .map(|(folder, _)| folder.to_string());
    let (mime_type, kind) = detect_mime_and_kind(&filename);
    InboxItem {
        relative_path,
        title_suggestion: suggest_title_from_filename(&filename),
        filename,
        subfolder,
        mime_type: mime_type.to_string(),
        kind,
        size_bytes: meta.len() as i64,
        modified_at: format_modified_at(meta),
        duplicate_matches: Vec::new(),
    }
}

impl Vault {
    pub fn inbox_dir(&self) -> PathBuf {
        self.root.join(VAULT_INBOX_DIRNAME)
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    #[cfg(unix)]
    use std::os::unix::fs::symlink;

    use tempfile::TempDir;

    use super::*;
    use crate::vault::{
        AssetPickerInput, CreateAssetGroupInput, CreateLessonInput, CreateTextAssetInput,
        CreateThemeInput, ListAssetsInput, ListLessonsInput, NavSelection, VaultError,
        VaultSnapshotInput, VAULT_ASSETS_DIRNAME, VAULT_DB_FILENAME,
    };

    #[test]
    fn create_and_open_vault_ensure_inbox_dir_idempotently_without_touching_existing_entities() {
        let dir = TempDir::new().expect("temp dir");
        let vault_root = dir.path().join("InboxLifecycleVault");

        // 1. Vault::create auto-creates vault/inbox/
        let mut vault = Vault::create(&vault_root).expect("create vault");
        assert!(vault_root.join(VAULT_INBOX_DIRNAME).is_dir());

        let theme = vault
            .create_theme(CreateThemeInput {
                name: "Winter".to_string(),
                icon: "snowflake".to_string(),
                color: "sky".to_string(),
            })
            .expect("create theme");
        let lesson = vault
            .create_lesson(CreateLessonInput {
                title: "Snowman Song".to_string(),
                theme_ids: vec![theme.id.clone()],
            })
            .expect("create lesson");
        vault
            .attach_tag_to_lesson(&lesson.summary.id, "Songs")
            .expect("attach tag");
        let asset = vault
            .create_text_asset(CreateTextAssetInput {
                title: "Snowman Chant".to_string(),
                theme_ids: Some(vec![theme.id.clone()]),
                ..Default::default()
            })
            .expect("create asset");
        let group = vault
            .create_asset_group(CreateAssetGroupInput {
                title: Some("Winter Pack".to_string()),
                asset_ids: vec![asset.id.clone()],
                theme_ids: vec![theme.id.clone()],
                tag_names: vec![],
            })
            .expect("create group");
        drop(vault);

        // 2. Simulate an older Vault that did not have vault/inbox/ on disk
        fs::remove_dir(vault_root.join(VAULT_INBOX_DIRNAME)).expect("remove inbox dir");
        assert!(!vault_root.join(VAULT_INBOX_DIRNAME).exists());

        let reopened = Vault::open(&vault_root).expect("reopen older vault");
        assert!(vault_root.join(VAULT_INBOX_DIRNAME).is_dir());
        assert!(vault_root.join(VAULT_DB_FILENAME).is_file());
        assert!(vault_root.join(VAULT_ASSETS_DIRNAME).is_dir());

        let snapshot = reopened
            .get_vault_snapshot(VaultSnapshotInput::default())
            .expect("snapshot");
        assert_eq!(snapshot.themes.len(), 1);
        assert_eq!(snapshot.tags.len(), 1);
        assert_eq!(snapshot.lessons.len(), 1);
        assert_eq!(snapshot.asset_library_items.len(), 1);
        assert_eq!(snapshot.vault.inbox_count, 0);
        assert!(snapshot.inbox_items.is_empty());
        assert_eq!(
            reopened.get_asset_group(&group.id).expect("group").id,
            group.id
        );
    }

    #[test]
    fn scan_inbox_recursively_detects_nested_files_metadata_and_ignores_hygiene_entries() {
        let dir = TempDir::new().expect("temp dir");
        let vault_root = dir.path().join("ScannerVault");
        let vault = Vault::create(&vault_root).expect("create vault");
        let inbox = vault.inbox_dir();

        // Top-level files
        fs::write(inbox.join("flashcard.png"), b"png-bytes").expect("write png");
        fs::write(inbox.join("syllabus.docx"), b"docx-bytes-1234").expect("write docx");
        fs::write(inbox.join("notes.txt"), b"plain text").expect("write txt");

        // Deeply nested files
        let nested_crafts = inbox.join("Teachers/Autumn/Senses/Crafts");
        fs::create_dir_all(&nested_crafts).expect("create nested crafts");
        fs::write(nested_crafts.join("leaf-cutout.pdf"), b"%PDF-1.4 cutout").expect("write pdf");

        let nested_music = inbox.join("Teachers/Winter");
        fs::create_dir_all(&nested_music).expect("create nested music");
        fs::write(nested_music.join("bells.mp3"), b"mp3-audio-data").expect("write mp3");
        fs::write(nested_music.join("Slides.PPTX"), b"pptx-data").expect("write pptx");

        // Ignored entries: dotfiles, dotdirs, Office lock files, partial downloads
        fs::write(inbox.join(".DS_Store"), b"finder").expect("write ds_store");
        fs::write(nested_crafts.join(".hidden.pdf"), b"hidden").expect("write hidden pdf");
        fs::create_dir_all(inbox.join(".git")).expect("create .git");
        fs::write(inbox.join(".git/config"), b"git-config").expect("write git config");
        fs::write(inbox.join("~$syllabus.docx"), b"lock").expect("write office lock");
        fs::write(nested_music.join("~$Slides.pptx"), b"lock2").expect("write nested lock");
        fs::write(inbox.join("worksheet.pdf.crdownload"), b"partial").expect("write crdownload");
        fs::write(inbox.join("photo.png.download"), b"partial").expect("write download");
        fs::write(inbox.join("track.mp3.part"), b"partial").expect("write part");
        fs::write(inbox.join("draft.tmp"), b"partial").expect("write tmp");
        fs::write(inbox.join("UPPER.TMP"), b"partial").expect("write upper tmp");

        // Symlinks (file and directory) must be ignored
        #[cfg(unix)]
        {
            let outside_file = dir.path().join("outside.pdf");
            fs::write(&outside_file, b"%PDF-1.4 outside").expect("write outside");
            symlink(&outside_file, inbox.join("linked.pdf")).expect("symlink file");

            let outside_dir = dir.path().join("outside_dir");
            fs::create_dir_all(&outside_dir).expect("create outside dir");
            fs::write(outside_dir.join("secret.pdf"), b"%PDF-1.4 secret").expect("write secret");
            symlink(&outside_dir, inbox.join("linked_dir")).expect("symlink dir");
        }

        let items = vault.scan_inbox().expect("scan inbox");
        let rel_paths: Vec<&str> = items.iter().map(|i| i.relative_path.as_str()).collect();
        assert_eq!(
            rel_paths,
            vec![
                "flashcard.png",
                "notes.txt",
                "syllabus.docx",
                "Teachers/Autumn/Senses/Crafts/leaf-cutout.pdf",
                "Teachers/Winter/bells.mp3",
                "Teachers/Winter/Slides.PPTX",
            ]
        );

        let png = &items[0];
        assert_eq!(png.filename, "flashcard.png");
        assert_eq!(png.subfolder, None);
        assert_eq!(png.title_suggestion, "flashcard");
        assert_eq!(png.mime_type, "image/png");
        assert_eq!(png.kind, AssetKind::Image);
        assert_eq!(png.size_bytes, 9);
        assert!(!png.modified_at.is_empty());

        let docx = &items[2];
        assert_eq!(docx.kind, AssetKind::Office);
        assert_eq!(
            docx.mime_type,
            "application/vnd.openxmlformats-officedocument.wordprocessingml.document"
        );
        assert_eq!(docx.size_bytes, 15);

        let pdf = &items[3];
        assert_eq!(
            pdf.subfolder.as_deref(),
            Some("Teachers/Autumn/Senses/Crafts")
        );
        assert_eq!(pdf.title_suggestion, "leaf-cutout");
        assert_eq!(pdf.kind, AssetKind::Pdf);

        let mp3 = &items[4];
        assert_eq!(mp3.subfolder.as_deref(), Some("Teachers/Winter"));
        assert_eq!(mp3.kind, AssetKind::Audio);

        let pptx = &items[5];
        assert_eq!(pptx.kind, AssetKind::Office);
    }

    #[test]
    fn inbox_files_stay_filesystem_only_and_never_leak_into_organized_views_or_pickers() {
        let dir = TempDir::new().expect("temp dir");
        let vault = Vault::create(&dir.path().join("IsolationVault")).expect("create vault");
        let theme = vault
            .create_theme(CreateThemeInput {
                name: "Autumn".to_string(),
                icon: "leaf".to_string(),
                color: "amber".to_string(),
            })
            .expect("create theme");

        fs::write(vault.inbox_dir().join("untriaged-autumn.pdf"), b"%PDF-1.4")
            .expect("write inbox pdf");

        // Zero asset rows in vault.db
        let asset_rows: i64 = vault
            .conn()
            .query_row("SELECT COUNT(*) FROM assets", [], |row| row.get(0))
            .expect("count assets");
        assert_eq!(asset_rows, 0);

        // Excluded from All, Unassigned, Theme, search, and Asset Picker
        for nav in [
            NavSelection::All,
            NavSelection::Unassigned,
            NavSelection::Theme {
                theme_id: theme.id.clone(),
            },
        ] {
            let snap = vault
                .get_vault_snapshot(VaultSnapshotInput {
                    nav_selection: nav.clone(),
                    search_query: Some("untriaged".to_string()),
                    ..Default::default()
                })
                .expect("snapshot");
            assert_eq!(snap.vault.asset_count, 0);
            assert_eq!(snap.vault.inbox_count, 1);
            assert_eq!(snap.inbox_items.len(), 1);
            assert!(snap.assets.is_empty());
            assert!(snap.asset_library_items.is_empty());
            assert!(snap.lessons.is_empty());

            let picker = vault
                .get_asset_picker_items(AssetPickerInput {
                    filter: nav,
                    search_query: Some("untriaged".to_string()),
                    ..Default::default()
                })
                .expect("picker");
            assert!(picker.items.is_empty());
        }

        // NavSelection::Inbox returns empty organized collections while surfacing inbox_items
        let inbox_snap = vault
            .get_vault_snapshot(VaultSnapshotInput {
                nav_selection: NavSelection::Inbox,
                ..Default::default()
            })
            .expect("inbox snapshot");
        assert_eq!(inbox_snap.effective_nav_selection, NavSelection::Inbox);
        assert_eq!(inbox_snap.vault.inbox_count, 1);
        assert_eq!(inbox_snap.inbox_items.len(), 1);
        assert!(inbox_snap.lessons.is_empty());
        assert!(inbox_snap.assets.is_empty());
        assert!(inbox_snap.asset_library_items.is_empty());
        assert!(vault
            .list_lessons(ListLessonsInput {
                filter: NavSelection::Inbox,
                ..Default::default()
            })
            .expect("list lessons inbox")
            .is_empty());
        assert!(vault
            .list_assets(ListAssetsInput {
                filter: NavSelection::Inbox,
                ..Default::default()
            })
            .expect("list assets inbox")
            .is_empty());
    }

    #[test]
    fn resolve_inbox_file_path_strictly_enforces_inbox_containment() {
        let dir = TempDir::new().expect("temp dir");
        let vault = Vault::create(&dir.path().join("ContainmentVault")).expect("create vault");
        let inbox = vault.inbox_dir();

        fs::write(inbox.join("top.pdf"), b"%PDF-1.4 top").expect("write top");
        fs::create_dir_all(inbox.join("Sub/Nested")).expect("create sub");
        fs::write(inbox.join("Sub/Nested/card.png"), b"png").expect("write nested");

        let outside = dir.path().join("outside.pdf");
        fs::write(&outside, b"%PDF-1.4 outside").expect("write outside");

        // Valid paths resolve inside canonical vault/inbox/
        let resolved_top = vault
            .resolve_inbox_file_path("top.pdf")
            .expect("resolve top");
        assert!(resolved_top.is_file());
        assert!(resolved_top.starts_with(fs::canonicalize(&inbox).expect("canon inbox")));

        let resolved_nested = vault
            .resolve_inbox_file_path("Sub/Nested/card.png")
            .expect("resolve nested");
        assert!(resolved_nested.is_file());

        // Traversal, absolute paths, backslashes, empty paths, directories, missing files rejected
        for bad in [
            "",
            "   ",
            "../vault.db",
            "Sub/../../vault.db",
            "/etc/passwd",
            "Sub\\Nested\\card.png",
            "Sub/Nested",
            "./top.pdf",
            "top.pdf/",
            "/top.pdf",
        ] {
            let err = vault
                .resolve_inbox_file_path(bad)
                .expect_err(&format!("expected error for {bad:?}"));
            assert!(
                matches!(err, VaultError::Validation(_)),
                "expected Validation error for {bad:?}, got {err:?}"
            );
        }

        let missing_err = vault
            .resolve_inbox_file_path("does-not-exist.pdf")
            .expect_err("missing must fail");
        assert!(matches!(missing_err, VaultError::NotFound(_)));

        // Symlink inside inbox pointing outside must be rejected
        #[cfg(unix)]
        {
            symlink(&outside, inbox.join("escape.pdf")).expect("symlink outside");
            let sym_err = vault
                .resolve_inbox_file_path("escape.pdf")
                .expect_err("symlink escape must fail");
            assert!(matches!(sym_err, VaultError::Validation(_)));
        }

        // resolve_inbox_dir_path recreates inbox dir if deleted externally
        fs::remove_dir_all(&inbox).expect("remove inbox");
        assert!(vault.scan_inbox().expect("scan missing inbox").is_empty());
        let recreated = vault.resolve_inbox_dir_path().expect("resolve inbox dir");
        assert!(recreated.is_dir());
    }

    #[test]
    fn resolve_inbox_office_file_path_accepts_office_files_and_rejects_non_office_or_escapes() {
        let dir = TempDir::new().expect("temp dir");
        let vault = Vault::create(&dir.path().join("InboxOfficeVault")).expect("create vault");
        let inbox = vault.inbox_dir();
        let nested = inbox.join("Teachers/Winter");
        fs::create_dir_all(&nested).expect("create nested");

        for rel in [
            "plan.docx",
            "legacy.doc",
            "Teachers/Winter/slides.pptx",
            "Teachers/Winter/old.ppt",
            "sheet.xlsx",
            "old.xls",
        ] {
            fs::write(inbox.join(rel), b"office-bytes").expect("write office");
            let resolved = vault
                .resolve_inbox_office_file_path(rel)
                .unwrap_or_else(|e| panic!("expected {rel} to resolve, got {e}"));
            assert!(resolved.is_file());
        }

        // Non-Office files inside inbox are rejected
        fs::write(inbox.join("guide.pdf"), b"%PDF-1.4").expect("write pdf");
        fs::write(inbox.join("photo.png"), b"png").expect("write png");
        for non_office in ["guide.pdf", "photo.png"] {
            let err = vault
                .resolve_inbox_office_file_path(non_office)
                .expect_err("non-office must fail");
            assert!(matches!(err, VaultError::Validation(_)));
        }

        // Traversal and missing files are rejected
        assert!(matches!(
            vault.resolve_inbox_office_file_path("../vault.db"),
            Err(VaultError::Validation(_))
        ));
        assert!(matches!(
            vault.resolve_inbox_office_file_path("missing.docx"),
            Err(VaultError::NotFound(_))
        ));
    }

    #[test]
    fn file_inbox_item_promotes_file_with_metadata_lesson_link_and_prunes_empty_subfolders() {
        let dir = TempDir::new().expect("temp dir");
        let mut vault = Vault::create(&dir.path().join("FileSingleVault")).expect("create vault");
        let theme = vault
            .create_theme(CreateThemeInput {
                name: "Autumn".to_string(),
                icon: "leaf".to_string(),
                color: "amber".to_string(),
            })
            .expect("create theme");
        let lesson = vault
            .create_lesson(CreateLessonInput {
                title: "Leaf Rubbing".to_string(),
                theme_ids: vec![theme.id.clone()],
            })
            .expect("create lesson");

        let nested_dir = vault.inbox_dir().join("Teachers/Autumn/Crafts");
        fs::create_dir_all(&nested_dir).expect("create nested");
        let source_file = nested_dir.join("leaf-template.pdf");
        fs::write(&source_file, b"%PDF-1.4 leaf template bytes").expect("write pdf");

        let result = vault
            .file_inbox_items(FileInboxItemsInput {
                relative_paths: vec!["Teachers/Autumn/Crafts/leaf-template.pdf".to_string()],
                title: Some("Leaf Rubbing Template".to_string()),
                notes_markdown: Some("Print on heavy cardstock.".to_string()),
                theme_ids: vec![theme.id.clone()],
                tag_names: vec!["Craft".to_string(), "Worksheet".to_string()],
                lesson_id: Some(lesson.summary.id.clone()),
                ..Default::default()
            })
            .expect("file inbox item");

        assert_eq!(result.assets.len(), 1);
        assert!(result.created_group.is_none());
        let asset = &result.assets[0];
        assert_eq!(asset.title, "Leaf Rubbing Template");
        assert_eq!(asset.notes_markdown, "Print on heavy cardstock.");
        assert_eq!(asset.filename.as_deref(), Some("leaf-template.pdf"));
        assert_eq!(
            asset.relative_path.as_deref(),
            Some(format!("assets/{}/leaf-template.pdf", asset.id).as_str())
        );
        assert_eq!(asset.theme_ids, vec![theme.id.clone()]);
        let tag_names: Vec<&str> = asset.tags.iter().map(|t| t.name.as_str()).collect();
        assert_eq!(tag_names, vec!["Craft", "Worksheet"]);
        assert_eq!(asset.lesson_ids, vec![lesson.summary.id.clone()]);

        // File moved on disk and empty ancestor folders pruned, but vault/inbox/ remains
        let moved_path = vault.root.join(asset.relative_path.as_deref().unwrap());
        assert_eq!(fs::read(&moved_path).expect("read moved"), b"%PDF-1.4 leaf template bytes");
        assert!(!source_file.exists());
        assert!(!vault.inbox_dir().join("Teachers").exists());
        assert!(vault.inbox_dir().is_dir());
        assert!(vault.scan_inbox().expect("scan").is_empty());

        // Clearing Themes and Tags later keeps the Asset in assets/ under Unassigned, never in inbox/
        vault
            .set_asset_themes(&asset.id, &[])
            .expect("clear themes");
        for tag in &asset.tags {
            vault
                .detach_tag_from_asset(&asset.id, &tag.id)
                .expect("detach tag");
        }
        assert!(moved_path.is_file());
        assert!(vault.scan_inbox().expect("scan after clear").is_empty());
        let unassigned = vault
            .list_assets(ListAssetsInput {
                filter: NavSelection::Unassigned,
                ..Default::default()
            })
            .expect("list unassigned");
        assert_eq!(unassigned.len(), 1);
        assert_eq!(unassigned[0].id, asset.id);
    }

    #[test]
    fn file_inbox_item_into_existing_and_new_asset_groups_honors_adr_0006() {
        let dir = TempDir::new().expect("temp dir");
        let mut vault = Vault::create(&dir.path().join("GroupInboxVault")).expect("create vault");
        let winter = vault
            .create_theme(CreateThemeInput {
                name: "Winter".to_string(),
                icon: "snowflake".to_string(),
                color: "sky".to_string(),
            })
            .expect("winter");
        let autumn = vault
            .create_theme(CreateThemeInput {
                name: "Autumn".to_string(),
                icon: "leaf".to_string(),
                color: "amber".to_string(),
            })
            .expect("autumn");

        let seed_asset = vault
            .create_text_asset(CreateTextAssetInput {
                title: "Seed Note".to_string(),
                theme_ids: Some(vec![winter.id.clone()]),
                ..Default::default()
            })
            .expect("seed asset");
        let existing_group = vault
            .create_asset_group(CreateAssetGroupInput {
                title: Some("Winter Craft Kit".to_string()),
                asset_ids: vec![seed_asset.id.clone()],
                theme_ids: vec![winter.id.clone()],
                tag_names: vec!["Craft".to_string()],
            })
            .expect("existing group");

        fs::write(vault.inbox_dir().join("snowflake.png"), b"png-1").expect("write png 1");
        fs::write(vault.inbox_dir().join("acorn.png"), b"png-2").expect("write png 2");

        // 1. Add to existing Asset Group: group owns Themes/Tags, member has none
        let existing_res = vault
            .file_inbox_items(FileInboxItemsInput {
                relative_paths: vec!["snowflake.png".to_string()],
                theme_ids: vec![autumn.id.clone()],
                tag_names: vec!["IgnoredMemberTag".to_string()],
                group_id: Some(existing_group.id.clone()),
                ..Default::default()
            })
            .expect("file into existing group");
        assert!(existing_res.created_group.is_none());
        assert_eq!(existing_res.assets.len(), 1);
        let member = &existing_res.assets[0];
        assert_eq!(member.group_id.as_deref(), Some(existing_group.id.as_str()));
        assert!(member.theme_ids.is_empty());
        assert!(member.tags.is_empty());

        let reloaded_group = vault
            .get_asset_group(&existing_group.id)
            .expect("reload group");
        assert_eq!(reloaded_group.assets.len(), 2);
        assert_eq!(reloaded_group.theme_ids, vec![winter.id.clone()]);
        assert_eq!(
            reloaded_group
                .tags
                .iter()
                .map(|t| t.name.as_str())
                .collect::<Vec<_>>(),
            vec!["Craft"]
        );

        // 2. Create new Asset Group: staged Themes/Tags belong to the new Asset Group
        let new_group_res = vault
            .file_inbox_items(FileInboxItemsInput {
                relative_paths: vec!["acorn.png".to_string()],
                theme_ids: vec![autumn.id.clone()],
                tag_names: vec!["Flashcards".to_string()],
                create_group_title: Some("Autumn Cards".to_string()),
                ..Default::default()
            })
            .expect("file into new group");
        let created_group = new_group_res
            .created_group
            .expect("created group must be returned");
        assert_eq!(created_group.title, "Autumn Cards");
        assert_eq!(created_group.theme_ids, vec![autumn.id.clone()]);
        assert_eq!(
            created_group
                .tags
                .iter()
                .map(|t| t.name.as_str())
                .collect::<Vec<_>>(),
            vec!["Flashcards"]
        );
        assert_eq!(created_group.assets.len(), 1);
        assert_eq!(new_group_res.assets.len(), 1);
        assert_eq!(
            new_group_res.assets[0].group_id.as_deref(),
            Some(created_group.id.as_str())
        );
        assert!(new_group_res.assets[0].theme_ids.is_empty());
        assert!(new_group_res.assets[0].tags.is_empty());
    }

    #[test]
    fn file_inbox_item_move_to_unassigned_and_rollback_on_sqlite_failure() {
        let dir = TempDir::new().expect("temp dir");
        let mut vault = Vault::create(&dir.path().join("RollbackVault")).expect("create vault");
        fs::write(vault.inbox_dir().join("loose.pdf"), b"%PDF-1.4 loose").expect("write loose");
        fs::create_dir_all(vault.inbox_dir().join("Sub")).expect("create sub");
        fs::write(vault.inbox_dir().join("Sub/fail.pdf"), b"%PDF-1.4 fail").expect("write fail");

        // Move to Unassigned succeeds with zero Themes/Tags
        let unassigned_res = vault
            .file_inbox_items(FileInboxItemsInput {
                relative_paths: vec!["loose.pdf".to_string()],
                allow_unassigned: true,
                ..Default::default()
            })
            .expect("move to unassigned");
        assert_eq!(unassigned_res.assets.len(), 1);
        assert!(unassigned_res.assets[0].theme_ids.is_empty());
        assert!(unassigned_res.assets[0].tags.is_empty());
        assert_eq!(unassigned_res.assets[0].title, "loose");

        // Force SQLite failure during INSERT into assets
        vault
            .conn()
            .execute_batch(
                "CREATE TRIGGER fail_asset_insert BEFORE INSERT ON assets
                 BEGIN
                     SELECT RAISE(ABORT, 'simulated sqlite failure');
                 END;",
            )
            .expect("create trigger");

        let err = vault
            .file_inbox_items(FileInboxItemsInput {
                relative_paths: vec!["Sub/fail.pdf".to_string()],
                allow_unassigned: true,
                ..Default::default()
            })
            .expect_err("sqlite failure must abort filing");
        assert!(matches!(err, VaultError::Sqlite(_)));

        // File must be rolled back to vault/inbox/Sub/fail.pdf and no orphan asset dir left behind
        let restored = vault.inbox_dir().join("Sub/fail.pdf");
        assert_eq!(fs::read(&restored).expect("read restored"), b"%PDF-1.4 fail");
        let asset_dirs: Vec<_> = fs::read_dir(vault.root.join(VAULT_ASSETS_DIRNAME))
            .expect("read assets dir")
            .collect();
        // Only the previously succeeded unassigned asset directory should exist
        assert_eq!(asset_dirs.len(), 1);
    }

    #[test]
    fn trash_inbox_items_uses_trash_adapter_prunes_empty_subfolders_and_rejects_bad_paths() {
        use std::sync::Arc;
        use crate::vault::trash::FakeTrashAdapter;

        let dir = TempDir::new().expect("temp dir");
        let fake_trash = Arc::new(FakeTrashAdapter::new());
        let mut vault = Vault::create(&dir.path().join("TrashInboxVault"))
            .expect("create vault")
            .with_trash_adapter(fake_trash.clone());

        let nested = vault.inbox_dir().join("Old/2023/Drafts");
        fs::create_dir_all(&nested).expect("create nested");
        let file_a = nested.join("draft.pdf");
        fs::write(&file_a, b"%PDF-1.4 draft").expect("write draft");
        let canonical_file_a = fs::canonicalize(&file_a).expect("canon a");

        // Path traversal and missing files rejected cleanly for both trash and file
        for bad in ["../vault.db", "/etc/passwd", "Sub/../draft.pdf", "missing.pdf"] {
            assert!(vault.trash_inbox_items(&[bad.to_string()]).is_err());
            assert!(vault
                .file_inbox_items(FileInboxItemsInput {
                    relative_paths: vec![bad.to_string()],
                    allow_unassigned: true,
                    ..Default::default()
                })
                .is_err());
        }

        // Filing without classification and allow_unassigned=false is rejected
        let no_class_err = vault
            .file_inbox_items(FileInboxItemsInput {
                relative_paths: vec!["Old/2023/Drafts/draft.pdf".to_string()],
                ..Default::default()
            })
            .expect_err("unclassified filing without allow_unassigned must fail");
        assert!(matches!(no_class_err, VaultError::Validation(_)));
        assert!(file_a.is_file());

        // Trash moves via FakeTrashAdapter and prunes empty ancestor folders while keeping vault/inbox/
        let trashed_count = vault
            .trash_inbox_items(&["Old/2023/Drafts/draft.pdf".to_string()])
            .expect("trash inbox item");
        assert_eq!(trashed_count, 1);
        assert_eq!(fake_trash.trashed_paths(), vec![canonical_file_a]);
        assert!(!file_a.exists());
        assert!(!vault.inbox_dir().join("Old").exists());
        assert!(vault.inbox_dir().is_dir());
    }

    #[test]
    fn batch_file_inbox_items_promotes_multiple_files_with_themes_tags_lesson_and_prunes_empty_subfolders() {
        let dir = TempDir::new().expect("temp dir");
        let mut vault = Vault::create(&dir.path().join("BatchFileVault")).expect("create vault");
        let autumn = vault
            .create_theme(CreateThemeInput {
                name: "Autumn".to_string(),
                icon: "leaf".to_string(),
                color: "amber".to_string(),
            })
            .expect("autumn");
        let lesson = vault
            .create_lesson(CreateLessonInput {
                title: "Senses Walk".to_string(),
                theme_ids: vec![autumn.id.clone()],
            })
            .expect("lesson");

        let senses_dir = vault.inbox_dir().join("Teachers/Autumn/Senses");
        let sibling_dir = vault.inbox_dir().join("Teachers/Winter");
        fs::create_dir_all(&senses_dir).expect("create senses");
        fs::create_dir_all(&sibling_dir).expect("create winter");

        fs::write(senses_dir.join("01-leaves.pdf"), b"%PDF-1.4 leaves").expect("write leaves");
        fs::write(senses_dir.join("02-acorn.png"), b"png-acorn").expect("write acorn");
        fs::write(sibling_dir.join("snow.pdf"), b"%PDF-1.4 snow").expect("write snow");

        let result = vault
            .file_inbox_items(FileInboxItemsInput {
                relative_paths: vec![
                    "Teachers/Autumn/Senses/01-leaves.pdf".to_string(),
                    "Teachers/Autumn/Senses/02-acorn.png".to_string(),
                ],
                theme_ids: vec![autumn.id.clone()],
                tag_names: vec!["Worksheet".to_string(), "Craft".to_string()],
                lesson_id: Some(lesson.summary.id.clone()),
                ..Default::default()
            })
            .expect("batch file inbox items");

        assert!(result.created_group.is_none());
        assert_eq!(result.assets.len(), 2);
        let titles: Vec<&str> = result.assets.iter().map(|a| a.title.as_str()).collect();
        assert_eq!(titles, vec!["01-leaves", "02-acorn"]);

        for asset in &result.assets {
            assert_eq!(asset.theme_ids, vec![autumn.id.clone()]);
            let tags: Vec<&str> = asset.tags.iter().map(|t| t.name.as_str()).collect();
            assert_eq!(tags, vec!["Craft", "Worksheet"]);
            assert_eq!(asset.lesson_ids, vec![lesson.summary.id.clone()]);
            assert!(vault
                .root
                .join(asset.relative_path.as_deref().unwrap())
                .is_file());
        }

        // Empty Teachers/Autumn/Senses and Teachers/Autumn pruned, while Teachers/Winter remains
        assert!(!vault.inbox_dir().join("Teachers/Autumn").exists());
        assert!(vault.inbox_dir().join("Teachers/Winter/snow.pdf").is_file());
        assert_eq!(vault.scan_inbox().expect("scan").len(), 1);
    }

    #[test]
    fn batch_file_inbox_items_groups_into_new_and_existing_asset_groups_per_adr_0006() {
        let dir = TempDir::new().expect("temp dir");
        let mut vault = Vault::create(&dir.path().join("BatchGroupVault")).expect("create vault");
        let winter = vault
            .create_theme(CreateThemeInput {
                name: "Winter".to_string(),
                icon: "snowflake".to_string(),
                color: "sky".to_string(),
            })
            .expect("winter");
        let spring = vault
            .create_theme(CreateThemeInput {
                name: "Spring".to_string(),
                icon: "leaf".to_string(),
                color: "emerald".to_string(),
            })
            .expect("spring");

        let kit_dir = vault.inbox_dir().join("Teachers/Winter/Kit");
        fs::create_dir_all(&kit_dir).expect("create kit");
        fs::write(kit_dir.join("card-1.png"), b"png-1").expect("write 1");
        fs::write(kit_dir.join("card-2.png"), b"png-2").expect("write 2");
        fs::write(vault.inbox_dir().join("card-3.png"), b"png-3").expect("write 3");
        fs::write(vault.inbox_dir().join("card-4.png"), b"png-4").expect("write 4");

        // 1. Batch into a NEW Asset Group (staged Themes/Tags owned by the new group)
        let created_res = vault
            .file_inbox_items(FileInboxItemsInput {
                relative_paths: vec![
                    "Teachers/Winter/Kit/card-1.png".to_string(),
                    "Teachers/Winter/Kit/card-2.png".to_string(),
                ],
                theme_ids: vec![winter.id.clone()],
                tag_names: vec!["Flashcards".to_string()],
                create_group_title: Some("Winter Flashcards".to_string()),
                ..Default::default()
            })
            .expect("batch create group");

        let group = created_res.created_group.expect("created group");
        assert_eq!(group.title, "Winter Flashcards");
        assert_eq!(group.theme_ids, vec![winter.id.clone()]);
        assert_eq!(
            group.tags.iter().map(|t| t.name.as_str()).collect::<Vec<_>>(),
            vec!["Flashcards"]
        );
        assert_eq!(group.assets.len(), 2);
        assert_eq!(
            group
                .assets
                .iter()
                .map(|a| a.title.as_str())
                .collect::<Vec<_>>(),
            vec!["card-1", "card-2"]
        );
        assert_eq!(created_res.assets.len(), 2);
        for asset in &created_res.assets {
            assert_eq!(asset.group_id.as_deref(), Some(group.id.as_str()));
            assert!(asset.theme_ids.is_empty());
            assert!(asset.tags.is_empty());
        }
        assert!(!vault.inbox_dir().join("Teachers").exists());

        // 2. Batch into EXISTING Asset Group (ignores staged Themes/Tags; group owns them per ADR-0006)
        let append_res = vault
            .file_inbox_items(FileInboxItemsInput {
                relative_paths: vec!["card-3.png".to_string(), "card-4.png".to_string()],
                theme_ids: vec![spring.id.clone()],
                tag_names: vec!["IgnoredTag".to_string()],
                group_id: Some(group.id.clone()),
                ..Default::default()
            })
            .expect("batch add to existing group");

        assert!(append_res.created_group.is_none());
        assert_eq!(append_res.assets.len(), 2);
        for asset in &append_res.assets {
            assert_eq!(asset.group_id.as_deref(), Some(group.id.as_str()));
            assert!(asset.theme_ids.is_empty());
            assert!(asset.tags.is_empty());
        }

        let reloaded = vault.get_asset_group(&group.id).expect("reload group");
        assert_eq!(
            reloaded
                .assets
                .iter()
                .map(|a| a.title.as_str())
                .collect::<Vec<_>>(),
            vec!["card-1", "card-2", "card-3", "card-4"]
        );
        assert_eq!(reloaded.theme_ids, vec![winter.id.clone()]);
        assert_eq!(
            reloaded.tags.iter().map(|t| t.name.as_str()).collect::<Vec<_>>(),
            vec!["Flashcards"]
        );
    }

    #[test]
    fn batch_file_inbox_items_rolls_back_all_relocated_files_on_mid_batch_sqlite_failure() {
        let dir = TempDir::new().expect("temp dir");
        let mut vault =
            Vault::create(&dir.path().join("BatchRollbackVault")).expect("create vault");

        let nested = vault.inbox_dir().join("Teachers/Autumn/Senses");
        fs::create_dir_all(&nested).expect("create nested");
        let file_a = nested.join("01-first.pdf");
        let file_b = nested.join("02-second.pdf");
        let file_c = vault.inbox_dir().join("03-third.png");
        fs::write(&file_a, b"%PDF-1.4 first").expect("write a");
        fs::write(&file_b, b"%PDF-1.4 second").expect("write b");
        fs::write(&file_c, b"png-third").expect("write c");

        // Trigger fails specifically on the 2nd file in the batch
        vault
            .conn()
            .execute_batch(
                "CREATE TRIGGER fail_second_asset BEFORE INSERT ON assets
                 WHEN NEW.filename = '02-second.pdf'
                 BEGIN
                     SELECT RAISE(ABORT, 'simulated mid-batch failure');
                 END;",
            )
            .expect("create trigger");

        let err = vault
            .file_inbox_items(FileInboxItemsInput {
                relative_paths: vec![
                    "Teachers/Autumn/Senses/01-first.pdf".to_string(),
                    "Teachers/Autumn/Senses/02-second.pdf".to_string(),
                    "03-third.png".to_string(),
                ],
                allow_unassigned: true,
                ..Default::default()
            })
            .expect_err("mid-batch sqlite failure must abort entire batch");
        assert!(matches!(err, VaultError::Sqlite(_)));

        // All 3 files must be restored to their exact original vault/inbox/ paths
        assert_eq!(fs::read(&file_a).expect("read a"), b"%PDF-1.4 first");
        assert_eq!(fs::read(&file_b).expect("read b"), b"%PDF-1.4 second");
        assert_eq!(fs::read(&file_c).expect("read c"), b"png-third");

        // Zero Assets committed in SQLite and zero orphan asset directories left behind
        let asset_rows: i64 = vault
            .conn()
            .query_row("SELECT COUNT(*) FROM assets", [], |row| row.get(0))
            .expect("count assets");
        assert_eq!(asset_rows, 0);
        let asset_dirs: Vec<_> = fs::read_dir(vault.root.join(VAULT_ASSETS_DIRNAME))
            .expect("read assets dir")
            .collect();
        assert!(asset_dirs.is_empty());
    }

    #[test]
    fn batch_trash_inbox_items_validates_upfront_trashes_all_and_prunes_empty_subfolders() {
        use std::sync::Arc;
        use crate::vault::trash::FakeTrashAdapter;

        let dir = TempDir::new().expect("temp dir");
        let fake_trash = Arc::new(FakeTrashAdapter::new());
        let vault = Vault::create(&dir.path().join("BatchTrashVault"))
            .expect("create vault")
            .with_trash_adapter(fake_trash.clone());

        let nested = vault.inbox_dir().join("Teachers/Autumn/Senses");
        let sibling = vault.inbox_dir().join("Teachers/Spring");
        fs::create_dir_all(&nested).expect("create nested");
        fs::create_dir_all(&sibling).expect("create sibling");

        let file_a = nested.join("a.pdf");
        let file_b = nested.join("b.png");
        let file_keep = sibling.join("keep.pdf");
        fs::write(&file_a, b"%PDF-1.4 a").expect("write a");
        fs::write(&file_b, b"png-b").expect("write b");
        fs::write(&file_keep, b"%PDF-1.4 keep").expect("write keep");

        let canon_a = fs::canonicalize(&file_a).expect("canon a");
        let canon_b = fs::canonicalize(&file_b).expect("canon b");

        // Upfront validation: if any path in the batch is missing, zero files are trashed
        let err = vault
            .trash_inbox_items(&[
                "Teachers/Autumn/Senses/a.pdf".to_string(),
                "Teachers/Autumn/Senses/does-not-exist.pdf".to_string(),
            ])
            .expect_err("missing path must abort entire trash batch");
        assert!(matches!(err, VaultError::NotFound(_)));
        assert!(fake_trash.trashed_paths().is_empty());
        assert!(file_a.is_file());

        // Valid batch trashes all checked items and prunes empty ancestor folders
        let trashed = vault
            .trash_inbox_items(&[
                "Teachers/Autumn/Senses/a.pdf".to_string(),
                "Teachers/Autumn/Senses/b.png".to_string(),
            ])
            .expect("batch trash");
        assert_eq!(trashed, 2);
        assert_eq!(fake_trash.trashed_paths(), vec![canon_a.clone(), canon_b.clone()]);
        assert_eq!(fake_trash.trashed_batches(), vec![vec![canon_a, canon_b]]);
        assert!(!vault.inbox_dir().join("Teachers/Autumn").exists());
        assert!(file_keep.is_file());
        assert!(vault.inbox_dir().is_dir());
    }

    #[test]
    fn add_to_inbox_copies_loose_files_and_nested_folders_preserving_hierarchy_and_hygiene() {
        let dir = TempDir::new().expect("temp dir");
        let vault = Vault::create(&dir.path().join("IntakeVault")).expect("create vault");

        // External loose file
        let loose_pdf = dir.path().join("morning-song.pdf");
        fs::write(&loose_pdf, b"%PDF-1.4 morning song").expect("write loose pdf");

        // External nested folder with valid files + ignored hygiene entries + symlinks
        let archive = dir.path().join("Teachers");
        let crafts = archive.join("Autumn/Crafts");
        fs::create_dir_all(&crafts).expect("create nested dir");
        fs::write(archive.join("overview.docx"), b"docx-overview").expect("write docx");
        fs::write(crafts.join("leaf.png"), b"png-leaf-bytes").expect("write leaf png");
        fs::write(archive.join(".DS_Store"), b"finder-junk").expect("write ds_store");
        fs::create_dir_all(archive.join(".git")).expect("create .git");
        fs::write(archive.join(".git/HEAD"), b"ref: main").expect("write git head");
        fs::write(crafts.join("~$overview.docx"), b"lock").expect("write office lock");
        fs::write(crafts.join("partial.pdf.crdownload"), b"partial").expect("write crdownload");
        fs::write(crafts.join("temp.tmp"), b"temp").expect("write tmp");

        #[cfg(unix)]
        {
            let secret = dir.path().join("outside-secret.txt");
            fs::write(&secret, b"secret").expect("write secret");
            symlink(&secret, crafts.join("linked.txt")).expect("symlink file");
        }

        let result = vault
            .add_to_inbox(AddToInboxInput {
                source_paths: vec![
                    loose_pdf.to_string_lossy().into_owned(),
                    archive.to_string_lossy().into_owned(),
                ],
            })
            .expect("add to inbox");

        assert_eq!(result.added_count, 3);
        assert_eq!(result.skipped_count, 0);
        let rel_paths: Vec<&str> = result
            .items
            .iter()
            .map(|i| i.relative_path.as_str())
            .collect();
        assert_eq!(
            rel_paths,
            vec![
                "morning-song.pdf",
                "Teachers/overview.docx",
                "Teachers/Autumn/Crafts/leaf.png",
            ]
        );

        // Originals remain untouched (non-destructive copy)
        assert!(loose_pdf.is_file());
        assert!(archive.is_dir());
        assert!(crafts.join("leaf.png").is_file());

        // Ignored entries were NOT copied into vault/inbox/
        assert!(!vault.inbox_dir().join("Teachers/.DS_Store").exists());
        assert!(!vault.inbox_dir().join("Teachers/.git").exists());
        assert!(!vault
            .inbox_dir()
            .join("Teachers/Autumn/Crafts/~$overview.docx")
            .exists());
        assert!(!vault
            .inbox_dir()
            .join("Teachers/Autumn/Crafts/partial.pdf.crdownload")
            .exists());
        assert!(!vault
            .inbox_dir()
            .join("Teachers/Autumn/Crafts/linked.txt")
            .exists());

        // Verified originals contain both canonical top-level source paths
        let canon_pdf = fs::canonicalize(&loose_pdf)
            .expect("canon pdf")
            .to_string_lossy()
            .into_owned();
        let canon_archive = fs::canonicalize(&archive)
            .expect("canon archive")
            .to_string_lossy()
            .into_owned();
        assert_eq!(result.verified_original_paths, vec![canon_pdf, canon_archive]);

        // Scanner sees the exact same 3 files
        let scanned = vault.scan_inbox().expect("scan inbox");
        assert_eq!(scanned.len(), 3);
    }

    #[test]
    fn add_to_inbox_auto_suffixes_file_and_folder_collisions_and_skips_paths_inside_inbox() {
        let dir = TempDir::new().expect("temp dir");
        let vault = Vault::create(&dir.path().join("CollisionVault")).expect("create vault");

        let ext_file = dir.path().join("sheet.pdf");
        fs::write(&ext_file, b"%PDF-1.4 sheet").expect("write sheet");
        let ext_no_ext = dir.path().join("README");
        fs::write(&ext_no_ext, b"readme-content").expect("write readme");
        let ext_dir = dir.path().join("Winter");
        fs::create_dir_all(ext_dir.join("Songs")).expect("create winter songs");
        fs::write(ext_dir.join("Songs/bells.mp3"), b"mp3-bells").expect("write bells");

        // First intake
        let first = vault
            .add_to_inbox(AddToInboxInput {
                source_paths: vec![
                    ext_file.to_string_lossy().into_owned(),
                    ext_no_ext.to_string_lossy().into_owned(),
                    ext_dir.to_string_lossy().into_owned(),
                ],
            })
            .expect("first intake");
        assert_eq!(first.added_count, 3);

        // Second intake of same names -> -2 suffix
        let second = vault
            .add_to_inbox(AddToInboxInput {
                source_paths: vec![
                    ext_file.to_string_lossy().into_owned(),
                    ext_no_ext.to_string_lossy().into_owned(),
                    ext_dir.to_string_lossy().into_owned(),
                ],
            })
            .expect("second intake");
        let second_paths: Vec<&str> = second
            .items
            .iter()
            .map(|i| i.relative_path.as_str())
            .collect();
        assert_eq!(
            second_paths,
            vec!["sheet-2.pdf", "README-2", "Winter-2/Songs/bells.mp3"]
        );

        // Third intake -> -3 suffix
        let third = vault
            .add_to_inbox(AddToInboxInput {
                source_paths: vec![
                    ext_file.to_string_lossy().into_owned(),
                    ext_dir.to_string_lossy().into_owned(),
                ],
            })
            .expect("third intake");
        let third_paths: Vec<&str> = third
            .items
            .iter()
            .map(|i| i.relative_path.as_str())
            .collect();
        assert_eq!(
            third_paths,
            vec!["sheet-3.pdf", "Winter-3/Songs/bells.mp3"]
        );

        // Dropping files/folders already inside vault/inbox/ is safely skipped without duplicates
        let existing_inbox_file = vault.inbox_dir().join("sheet.pdf");
        let existing_inbox_dir = vault.inbox_dir().join("Winter");
        let skipped = vault
            .add_to_inbox(AddToInboxInput {
                source_paths: vec![
                    existing_inbox_file.to_string_lossy().into_owned(),
                    existing_inbox_dir.to_string_lossy().into_owned(),
                ],
            })
            .expect("skip inbox paths");
        assert_eq!(skipped.added_count, 0);
        assert_eq!(skipped.skipped_count, 2);
        assert!(skipped.items.is_empty());
        assert!(skipped.verified_original_paths.is_empty());
        assert!(!vault.inbox_dir().join("sheet-4.pdf").exists());
        assert!(!vault.inbox_dir().join("Winter-4").exists());
    }

    #[test]
    fn add_to_inbox_authorizes_verified_files_and_folders_for_trash_and_rejects_unverified() {
        use std::sync::Arc;
        use crate::vault::trash::FakeTrashAdapter;

        let dir = TempDir::new().expect("temp dir");
        let trash = Arc::new(FakeTrashAdapter::new());
        let vault = Vault::create(&dir.path().join("TrashVerifyVault"))
            .expect("create vault")
            .with_trash_adapter(trash.clone());

        let loose = dir.path().join("craft.png");
        fs::write(&loose, b"png-data").expect("write craft");

        let folder = dir.path().join("Pack");
        fs::create_dir_all(folder.join("Sub")).expect("create pack");
        fs::write(folder.join("Sub/card.pdf"), b"%PDF-1.4 card").expect("write card");

        let unverified = dir.path().join("not-imported.pdf");
        fs::write(&unverified, b"%PDF-1.4 nope").expect("write unverified");

        let result = vault
            .add_to_inbox(AddToInboxInput {
                source_paths: vec![
                    loose.to_string_lossy().into_owned(),
                    folder.to_string_lossy().into_owned(),
                ],
            })
            .expect("add to inbox");
        assert_eq!(result.verified_original_paths.len(), 2);

        // Unverified external path must be rejected
        let unverified_err = vault
            .trash_original_files(&[unverified.clone()])
            .expect_err("unverified path must fail");
        assert!(matches!(unverified_err, VaultError::UnverifiedTrashPath(_)));
        assert!(unverified.is_file());

        // Path inside the Vault must be rejected
        let inbox_copy = vault.inbox_dir().join("craft.png");
        let inside_err = vault
            .trash_original_files(&[inbox_copy.clone()])
            .expect_err("vault path must fail");
        assert!(matches!(inside_err, VaultError::UnverifiedTrashPath(_)));
        assert!(inbox_copy.is_file());

        // Verified loose file AND top-level dropped folder both trash cleanly
        let to_trash: Vec<PathBuf> = result
            .verified_original_paths
            .iter()
            .map(PathBuf::from)
            .collect();
        let trashed_count = vault
            .trash_original_files(&to_trash)
            .expect("trash verified file and folder");
        assert_eq!(trashed_count, 2);
        assert!(!loose.exists());
        assert!(!folder.exists());
        assert_eq!(trash.trashed_paths().len(), 2);

        // Copies in vault/inbox/ remain completely intact
        assert!(vault.inbox_dir().join("craft.png").is_file());
        assert!(vault.inbox_dir().join("Pack/Sub/card.pdf").is_file());
    }

    #[test]
    fn add_to_inbox_rejects_empty_folders_missing_paths_and_rolls_back_on_copy_failure() {
        let dir = TempDir::new().expect("temp dir");
        let vault = Vault::create(&dir.path().join("RollbackVault")).expect("create vault");

        // Folder with only ignored files fails cleanly
        let ignored_only = dir.path().join("EmptyArchive");
        fs::create_dir_all(&ignored_only).expect("create empty archive");
        fs::write(ignored_only.join(".DS_Store"), b"junk").expect("write ds_store");
        fs::write(ignored_only.join("~$temp.docx"), b"lock").expect("write lock");

        let empty_err = vault
            .add_to_inbox(AddToInboxInput {
                source_paths: vec![ignored_only.to_string_lossy().into_owned()],
            })
            .expect_err("folder with zero importable files must fail");
        assert!(matches!(empty_err, VaultError::Validation(_)));
        assert!(vault.scan_inbox().expect("scan").is_empty());

        // Missing path in batch fails upfront without copying earlier valid files
        let valid_first = dir.path().join("first.pdf");
        fs::write(&valid_first, b"%PDF-1.4 first").expect("write first");
        let missing = dir.path().join("missing.pdf");
        let missing_err = vault
            .add_to_inbox(AddToInboxInput {
                source_paths: vec![
                    valid_first.to_string_lossy().into_owned(),
                    missing.to_string_lossy().into_owned(),
                ],
            })
            .expect_err("missing source must fail");
        assert!(matches!(missing_err, VaultError::InvalidSourceFile(_)));
        assert!(vault.scan_inbox().expect("scan").is_empty());

        // Rollback when a mid-batch copy fails (e.g. unreadable second file on unix)
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;

            let unreadable = dir.path().join("unreadable.pdf");
            fs::write(&unreadable, b"%PDF-1.4 secret").expect("write unreadable");
            fs::set_permissions(&unreadable, fs::Permissions::from_mode(0o000))
                .expect("chmod 000");

            // Only run assertion if current user cannot read chmod 000 (non-root)
            if fs::read(&unreadable).is_err() {
                let err = vault
                    .add_to_inbox(AddToInboxInput {
                        source_paths: vec![
                            valid_first.to_string_lossy().into_owned(),
                            unreadable.to_string_lossy().into_owned(),
                        ],
                    })
                    .expect_err("unreadable file must fail and roll back");
                assert!(matches!(err, VaultError::Io(_)));
                assert!(
                    !vault.inbox_dir().join("first.pdf").exists(),
                    "first file must be rolled back on mid-batch copy failure"
                );
                assert!(vault.scan_inbox().expect("scan").is_empty());
            }

            // Restore permissions so TempDir cleanup succeeds
            let _ = fs::set_permissions(&unreadable, fs::Permissions::from_mode(0o644));
        }
    }
}
