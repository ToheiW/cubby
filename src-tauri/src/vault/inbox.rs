use std::fs;
use std::path::{Component, Path, PathBuf};

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use specta::Type;

use crate::vault::assets::{detect_mime_and_kind, split_filename, AssetKind};
use crate::vault::{Vault, VaultError};

pub const VAULT_INBOX_DIRNAME: &str = "inbox";

const IGNORED_PARTIAL_EXTENSIONS: &[&str] = &["crdownload", "download", "part", "tmp"];

#[derive(Debug, Clone, Serialize, Deserialize, Type, PartialEq, Eq)]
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

fn suggest_title_from_filename(filename: &str) -> String {
    let (stem, _) = split_filename(filename);
    let trimmed = stem.trim();
    if trimmed.is_empty() {
        filename.to_string()
    } else {
        trimmed.to_string()
    }
}

fn format_modified_at(meta: &fs::Metadata) -> String {
    meta.modified()
        .ok()
        .map(|st| DateTime::<Utc>::from(st).to_rfc3339())
        .unwrap_or_default()
}

fn scan_dir_recursive(
    dir: &Path,
    prefix: &str,
    out: &mut Vec<InboxItem>,
) -> Result<(), VaultError> {
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(err) => return Err(VaultError::Io(err)),
    };

    for entry_res in entries {
        let entry = match entry_res {
            Ok(e) => e,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => continue,
            Err(err) => return Err(VaultError::Io(err)),
        };

        let file_type = match entry.file_type() {
            Ok(ft) => ft,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => continue,
            Err(err) => return Err(VaultError::Io(err)),
        };

        // Never follow symlinks (prevents directory cycles and out-of-Vault escapes).
        if file_type.is_symlink() {
            continue;
        }

        let name = entry.file_name().to_string_lossy().into_owned();
        if file_type.is_dir() {
            if should_ignore_inbox_entry(&name, true) {
                continue;
            }
            let next_prefix = if prefix.is_empty() {
                name
            } else {
                format!("{prefix}/{name}")
            };
            scan_dir_recursive(&entry.path(), &next_prefix, out)?;
        } else if file_type.is_file() {
            if should_ignore_inbox_entry(&name, false) {
                continue;
            }
            let meta = match fs::symlink_metadata(entry.path()) {
                Ok(m) if m.is_file() && !m.file_type().is_symlink() => m,
                Ok(_) => continue,
                Err(err) if err.kind() == std::io::ErrorKind::NotFound => continue,
                Err(err) => return Err(VaultError::Io(err)),
            };

            let relative_path = if prefix.is_empty() {
                name.clone()
            } else {
                format!("{prefix}/{name}")
            };
            let subfolder = if prefix.is_empty() {
                None
            } else {
                Some(prefix.to_string())
            };
            let (mime_type, kind) = detect_mime_and_kind(&name);

            out.push(InboxItem {
                relative_path,
                title_suggestion: suggest_title_from_filename(&name),
                filename: name,
                subfolder,
                mime_type: mime_type.to_string(),
                kind,
                size_bytes: meta.len() as i64,
                modified_at: format_modified_at(&meta),
            });
        }
    }

    Ok(())
}

fn validate_relative_inbox_path(relative_path: &str) -> Result<PathBuf, VaultError> {
    if relative_path.is_empty()
        || relative_path.trim().is_empty()
        || relative_path.starts_with('/')
        || relative_path.ends_with('/')
        || relative_path.contains('\\')
        || relative_path.contains('\0')
    {
        return Err(VaultError::Validation(format!(
            "Invalid Inbox file path: {relative_path}"
        )));
    }

    let mut clean = PathBuf::new();
    let mut component_count = 0usize;
    for comp in Path::new(relative_path).components() {
        match comp {
            Component::Normal(part) => {
                clean.push(part);
                component_count += 1;
            }
            _ => {
                return Err(VaultError::Validation(format!(
                    "Inbox file path must stay inside vault/inbox/: {relative_path}"
                )));
            }
        }
    }

    if component_count == 0 {
        return Err(VaultError::Validation(format!(
            "Invalid Inbox file path: {relative_path}"
        )));
    }

    Ok(clean)
}

impl Vault {
    pub fn inbox_dir(&self) -> PathBuf {
        self.root.join(VAULT_INBOX_DIRNAME)
    }

    pub fn scan_inbox(&self) -> Result<Vec<InboxItem>, VaultError> {
        let inbox_dir = self.inbox_dir();
        if !inbox_dir.exists() {
            return Ok(Vec::new());
        }

        let mut items = Vec::new();
        scan_dir_recursive(&inbox_dir, "", &mut items)?;
        items.sort_by(|a, b| {
            let a_sub = a.subfolder.as_deref().map(str::to_lowercase);
            let b_sub = b.subfolder.as_deref().map(str::to_lowercase);
            a_sub
                .cmp(&b_sub)
                .then_with(|| a.filename.to_lowercase().cmp(&b.filename.to_lowercase()))
                .then_with(|| a.relative_path.cmp(&b.relative_path))
        });
        Ok(items)
    }

    pub fn resolve_inbox_dir_path(&self) -> Result<PathBuf, VaultError> {
        let dir = self.inbox_dir();
        fs::create_dir_all(&dir)?;
        Ok(fs::canonicalize(&dir).unwrap_or(dir))
    }

    pub fn resolve_inbox_file_path(&self, relative_path: &str) -> Result<PathBuf, VaultError> {
        let rel = validate_relative_inbox_path(relative_path)?;
        let inbox_dir = self.inbox_dir();
        if !inbox_dir.is_dir() {
            return Err(VaultError::NotFound(format!(
                "Inbox file not found: {relative_path}"
            )));
        }

        let candidate = inbox_dir.join(&rel);
        let symlink_meta = match fs::symlink_metadata(&candidate) {
            Ok(meta) => meta,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                return Err(VaultError::NotFound(format!(
                    "Inbox file not found: {relative_path}"
                )));
            }
            Err(err) => return Err(VaultError::Io(err)),
        };

        if symlink_meta.file_type().is_symlink() || !symlink_meta.is_file() {
            return Err(VaultError::Validation(format!(
                "Inbox path must point to a regular file inside vault/inbox/: {relative_path}"
            )));
        }

        let canonical_inbox = fs::canonicalize(&inbox_dir)?;
        let canonical_candidate = fs::canonicalize(&candidate)?;
        if !canonical_candidate.starts_with(&canonical_inbox)
            || canonical_candidate == canonical_inbox
        {
            return Err(VaultError::Validation(format!(
                "Inbox path escapes vault/inbox/: {relative_path}"
            )));
        }

        Ok(canonical_candidate)
    }

    pub fn resolve_inbox_office_file_path(&self, relative_path: &str) -> Result<PathBuf, VaultError> {
        let path = self.resolve_inbox_file_path(relative_path)?;
        let filename = path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or(relative_path);
        let (_, kind) = detect_mime_and_kind(filename);
        if kind != AssetKind::Office {
            return Err(VaultError::Validation(format!(
                "Inbox file is not an Office document: {relative_path}"
            )));
        }
        Ok(path)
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
        CreateThemeInput, ListAssetsInput, ListLessonsInput, NavSelection, VaultSnapshotInput,
        VAULT_ASSETS_DIRNAME, VAULT_DB_FILENAME,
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
}
