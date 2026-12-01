mod import;

use std::fs;
use std::path::PathBuf;

use crate::db::{
    Asset, AssetKind, BulkUpdateAssetMetadataInput, CreateTextAssetInput, LessonDetail,
    LessonSummary, ListAssetsInput, NavSelection, Tag, UpdateAssetInput,
};
use crate::vault::{Vault, VaultError};

pub use import::{ImportAssetsResult, ImportFileAssetsInput};
pub(crate) use import::split_filename;
#[cfg(test)]
pub(crate) use import::import_lesson_files;

impl Vault {
    pub(crate) fn hydrate_asset(&self, asset: &mut Asset) {
        if asset.kind == AssetKind::Text {
            asset.is_missing = false;
            return;
        }
        let Some(ref relative_path) = asset.relative_path else {
            asset.is_missing = false;
            return;
        };
        let full_path = self.root.join(relative_path);
        match fs::metadata(&full_path) {
            Ok(meta) if meta.is_file() => {
                asset.is_missing = false;
                let disk_size = meta.len() as i64;
                if disk_size != asset.size_bytes {
                    asset.size_bytes = disk_size;
                    let _ = self.db.update_asset_size(&asset.id, disk_size);
                }
            }
            _ => {
                asset.is_missing = true;
            }
        }
    }

    pub(crate) fn hydrate_lesson_assets(
        &self,
        mut detail: LessonDetail,
    ) -> Result<LessonDetail, VaultError> {
        for asset in &mut detail.assets {
            self.hydrate_asset(asset);
        }
        if let Some(ref mut cover) = detail.summary.cover_asset {
            if let Some(hydrated) = detail.assets.iter().find(|a| a.id == cover.id) {
                *cover = hydrated.clone();
            } else {
                self.hydrate_asset(cover);
            }
        }
        Ok(detail)
    }

    pub fn get_asset(&self, asset_id: &str) -> Result<Asset, VaultError> {
        let mut asset = self.db.get_asset(asset_id)?;
        self.hydrate_asset(&mut asset);
        Ok(asset)
    }

    pub fn create_text_asset(
        &mut self,
        input: CreateTextAssetInput,
    ) -> Result<Asset, VaultError> {
        let mut asset = self.db.create_text_asset(input)?;
        self.hydrate_asset(&mut asset);
        Ok(asset)
    }

    pub fn update_asset(&self, input: UpdateAssetInput) -> Result<Asset, VaultError> {
        let mut asset = self.db.update_asset(input)?;
        self.hydrate_asset(&mut asset);
        Ok(asset)
    }

    pub fn set_asset_themes(
        &mut self,
        asset_id: &str,
        theme_ids: &[String],
    ) -> Result<Asset, VaultError> {
        let mut asset = self.db.set_asset_themes(asset_id, theme_ids)?;
        self.hydrate_asset(&mut asset);
        Ok(asset)
    }

    pub fn attach_tag_to_asset(
        &mut self,
        asset_id: &str,
        name: &str,
    ) -> Result<Asset, VaultError> {
        let mut asset = self.db.attach_tag_to_asset(asset_id, name)?;
        self.hydrate_asset(&mut asset);
        Ok(asset)
    }

    pub fn detach_tag_from_asset(
        &mut self,
        asset_id: &str,
        tag_id: &str,
    ) -> Result<Asset, VaultError> {
        let mut asset = self.db.detach_tag_from_asset(asset_id, tag_id)?;
        self.hydrate_asset(&mut asset);
        Ok(asset)
    }

    pub fn list_asset_lessons(&self, asset_id: &str) -> Result<Vec<LessonSummary>, VaultError> {
        let mut lessons = self.db.list_asset_lessons(asset_id)?;
        for summary in &mut lessons {
            if let Some(ref mut cover) = summary.cover_asset {
                self.hydrate_asset(cover);
            }
        }
        Ok(lessons)
    }

    pub fn list_assets(&self, input: ListAssetsInput) -> Result<Vec<Asset>, VaultError> {
        let mut assets = self.db.list_assets(input)?;
        for asset in &mut assets {
            self.hydrate_asset(asset);
        }
        Ok(assets)
    }

    pub fn list_scoped_asset_tags(&self, filter: NavSelection) -> Result<Vec<Tag>, VaultError> {
        self.db.list_scoped_asset_tags(filter)
    }

    pub fn link_assets_to_lesson(
        &mut self,
        lesson_id: &str,
        asset_ids: &[String],
    ) -> Result<LessonDetail, VaultError> {
        let detail = self.db.link_assets_to_lesson(lesson_id, asset_ids)?;
        self.hydrate_lesson_assets(detail)
    }

    pub fn bulk_update_asset_metadata(
        &mut self,
        input: BulkUpdateAssetMetadataInput,
    ) -> Result<Vec<Asset>, VaultError> {
        let mut assets = self.db.bulk_update_asset_metadata(input)?;
        for asset in &mut assets {
            self.hydrate_asset(asset);
        }
        Ok(assets)
    }

    pub fn unlink_asset_from_lesson(
        &mut self,
        lesson_id: &str,
        asset_id: &str,
    ) -> Result<LessonDetail, VaultError> {
        let detail = self.db.unlink_asset_from_lesson(lesson_id, asset_id)?;
        self.hydrate_lesson_assets(detail)
    }

    pub fn delete_asset(&mut self, asset_id: &str) -> Result<Asset, VaultError> {
        let existing = self.db.get_asset(asset_id)?;
        if let Some(ref relative_path) = existing.relative_path {
            let full_path = self.root.join(relative_path);
            if full_path.exists() {
                self.trash.trash_path(&full_path)?;
            }
            let asset_dir = self.asset_dir(&existing.id);
            if asset_dir.is_dir() {
                if let Ok(mut entries) = fs::read_dir(&asset_dir) {
                    if entries.next().is_none() {
                        let _ = fs::remove_dir(&asset_dir);
                    }
                }
            }
        }

        self.db.delete_asset(asset_id)
    }

    pub fn resolve_asset_path(&self, asset_id: &str) -> Result<PathBuf, VaultError> {
        let existing = self.db.get_asset(asset_id)?;
        let Some(ref relative_path) = existing.relative_path else {
            return Err(VaultError::AssetFileMissing(PathBuf::from(&existing.title)));
        };
        let full_path = self.root.join(relative_path);
        if !full_path.is_file() {
            return Err(VaultError::AssetFileMissing(full_path));
        }
        Ok(full_path)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use tempfile::TempDir;

    use super::*;
    use crate::db::{CreateAssetInput, CreateLessonInput, CreateThemeInput};
    use crate::vault::trash::FakeTrashAdapter;

    #[test]
    fn deletes_asset_to_trash_and_detects_missing_files_and_refreshes_size() {
        let dir = TempDir::new().expect("temp dir");
        let vault_root = dir.path().join("DeleteAndMissingVault");
        let source_dir = dir.path().join("Downloads");
        fs::create_dir_all(&source_dir).expect("source dir");

        let a_src = source_dir.join("sheet-a.pdf");
        let b_src = source_dir.join("sheet-b.png");
        fs::write(&a_src, b"aaa").expect("write a");
        fs::write(&b_src, b"bbbb").expect("write b");

        let fake_trash = Arc::new(FakeTrashAdapter::new());
        let mut vault = Vault::create(&vault_root)
            .expect("create vault")
            .with_trash_adapter(fake_trash.clone());

        let lesson = vault
            .create_lesson(CreateLessonInput {
                title: "Weather".to_string(),
                theme_ids: vec![],
            })
            .expect("create lesson");

        let imported = import_lesson_files(&mut vault, &lesson.summary.id, &[a_src, b_src])
            .expect("import");
        let asset_a = &imported.assets[0];
        let asset_b = &imported.assets[1];

        // Externally remove asset_a from disk and edit asset_b size on disk
        let path_a = vault.root().join(asset_a.relative_path.as_deref().unwrap());
        let path_b = vault.root().join(asset_b.relative_path.as_deref().unwrap());
        fs::remove_file(&path_a).expect("remove a externally");
        fs::write(&path_b, b"bbbb-edited-size").expect("edit b externally");

        let detail = vault.get_lesson(&lesson.summary.id).expect("get lesson");
        assert_eq!(detail.assets.len(), 2);
        assert!(detail.assets[0].is_missing);
        assert!(!detail.assets[1].is_missing);
        assert_eq!(detail.assets[1].size_bytes, 16);

        // Resolving missing asset path returns AssetFileMissing
        assert!(matches!(
            vault.resolve_asset_path(&asset_a.id),
            Err(VaultError::AssetFileMissing(_))
        ));
        assert_eq!(
            vault.resolve_asset_path(&asset_b.id).expect("resolve b"),
            path_b
        );

        // Deleting existing asset_b moves Vault file to Trash, cleans empty folder, and removes DB row
        let b_dir = vault.asset_dir(&asset_b.id);
        vault.delete_asset(&asset_b.id).expect("delete asset b");
        assert!(!path_b.exists());
        assert!(!b_dir.exists());
        assert_eq!(fake_trash.trashed_paths(), vec![path_b]);

        // Deleting already-missing asset_a removes DB row cleanly without crashing
        vault.delete_asset(&asset_a.id).expect("delete missing a");
        assert!(vault
            .get_lesson(&lesson.summary.id)
            .expect("get lesson")
            .assets
            .is_empty());
    }

    #[test]
    fn sets_clears_and_falls_back_lesson_cover_and_hydrates_missing_cover_state() {
        let dir = TempDir::new().expect("temp dir");
        let vault_root = dir.path().join("CoverVault");
        let source_dir = dir.path().join("Desktop");
        fs::create_dir_all(&source_dir).expect("source dir");

        let audio_src = source_dir.join("song.mp3");
        let pdf_src = source_dir.join("worksheet.pdf");
        let img_src = source_dir.join("flashcard.png");
        fs::write(&audio_src, b"audio-bytes").expect("write audio");
        fs::write(&pdf_src, b"%PDF-1.4").expect("write pdf");
        fs::write(&img_src, b"png-bytes").expect("write img");

        let fake_trash = Arc::new(FakeTrashAdapter::new());
        let (lesson_id, pdf_id, img_id) = {
            let mut vault = Vault::create(&vault_root)
                .expect("create vault")
                .with_trash_adapter(fake_trash.clone());
            let lesson = vault
                .create_lesson(CreateLessonInput {
                    title: "Cover Lesson".to_string(),
                    theme_ids: vec![],
                })
                .expect("create lesson");

            let imported = import_lesson_files(
                &mut vault,
                &lesson.summary.id,
                &[audio_src, pdf_src, img_src],
            )
            .expect("import");
            let pdf = &imported.assets[1];
            let img = &imported.assets[2];

            // Auto-selected cover should be earliest visual asset (pdf)
            let listed = vault
                .list_lessons(crate::db::ListLessonsInput::default())
                .expect("list lessons");
            assert_eq!(
                listed[0].cover_asset.as_ref().map(|a| a.id.as_str()),
                Some(pdf.id.as_str())
            );
            assert_eq!(
                listed[0].cover_asset.as_ref().map(|a| a.is_missing),
                Some(false)
            );

            // Explicitly set cover to image
            let updated = vault
                .set_lesson_cover_asset(&lesson.summary.id, Some(&img.id))
                .expect("set cover to img");
            assert_eq!(
                updated.summary.cover_asset.as_ref().map(|a| a.id.as_str()),
                Some(img.id.as_str())
            );

            (lesson.summary.id, pdf.id.clone(), img.id.clone())
        };

        // Reopen vault: explicit cover persists
        let mut reopened = Vault::open(&vault_root)
            .expect("reopen")
            .with_trash_adapter(fake_trash.clone());
        let detail = reopened.get_lesson(&lesson_id).expect("get lesson");
        assert_eq!(
            detail.summary.cover_asset_id.as_deref(),
            Some(img_id.as_str())
        );
        assert_eq!(
            detail.summary.cover_asset.as_ref().map(|a| a.id.as_str()),
            Some(img_id.as_str())
        );

        // Unlinking explicit cover falls back to pdf AND keeps img file intact on disk
        let img_path = reopened
            .root()
            .join(reopened.db().get_asset(&img_id).unwrap().relative_path.unwrap());
        let after_unlink = reopened
            .unlink_asset_from_lesson(&lesson_id, &img_id)
            .expect("unlink cover img");
        assert_eq!(after_unlink.summary.cover_asset_id, None);
        assert_eq!(
            after_unlink
                .summary
                .cover_asset
                .as_ref()
                .map(|a| a.id.as_str()),
            Some(pdf_id.as_str())
        );
        assert!(img_path.is_file(), "unlinking must not touch file on disk");
        assert!(fake_trash.trashed_paths().is_empty());

        // Externally remove pdf from disk -> cover_asset.is_missing is hydrated to true on both get & list
        let pdf_path = reopened.root().join(
            after_unlink
                .summary
                .cover_asset
                .as_ref()
                .unwrap()
                .relative_path
                .as_deref()
                .unwrap(),
        );
        fs::remove_file(&pdf_path).expect("remove pdf externally");

        let detail_missing = reopened.get_lesson(&lesson_id).expect("get missing");
        assert_eq!(
            detail_missing
                .summary
                .cover_asset
                .as_ref()
                .map(|a| a.is_missing),
            Some(true)
        );
        let listed_missing = reopened
            .list_lessons(crate::db::ListLessonsInput::default())
            .expect("list missing");
        assert_eq!(
            listed_missing[0]
                .cover_asset
                .as_ref()
                .map(|a| a.is_missing),
            Some(true)
        );
    }

    #[test]
    fn vault_bulk_tags_themes_create_lesson_from_assets_and_link_persist_across_reopen() {
        let dir = TempDir::new().expect("temp dir");
        let vault_root = dir.path().join("BulkWorkflowVault");
        let src_dir = dir.path().join("Downloads");
        fs::create_dir_all(&src_dir).expect("src dir");
        let pdf_src = src_dir.join("bingo.pdf");
        fs::write(&pdf_src, b"%PDF-1.4 bingo").expect("write pdf");

        let (created_lesson_id, existing_lesson_id, pdf_id, text_id, christmas_id) = {
            let mut vault = Vault::create(&vault_root).expect("create vault");
            let christmas = vault
                .create_theme(CreateThemeInput {
                    name: "Christmas".to_string(),
                    icon: "sparkles".to_string(),
                    color: "rose".to_string(),
                })
                .expect("create christmas");
            let seed_lesson = vault
                .create_lesson(CreateLessonInput {
                    title: "Existing Holiday Plan".to_string(),
                    theme_ids: vec![christmas.id.clone()],
                })
                .expect("create seed lesson");

            let imported = import_lesson_files(&mut vault, &seed_lesson.summary.id, &[pdf_src])
                .expect("import pdf");
            let pdf_asset = imported.assets[0].clone();

            let text_asset = vault
                .db_mut()
                .insert_asset(CreateAssetInput {
                    id: None,
                    title: "Freeze Dance".to_string(),
                    notes_markdown: "Freeze when bells stop.".to_string(),
                    filename: None,
                    relative_path: None,
                    mime_type: "text/markdown".to_string(),
                    kind: AssetKind::Text,
                    size_bytes: 0,
                    theme_ids: vec![],
                    tag_names: vec![],
                    lesson_id: None,
                })
                .expect("insert text asset");

            // Bulk add Tags and Themes atomically to both Assets
            let updated = vault
                .bulk_update_asset_metadata(BulkUpdateAssetMetadataInput {
                    asset_ids: vec![pdf_asset.id.clone(), text_asset.id.clone()],
                    tag_names: vec!["Worksheet".to_string(), "Game".to_string()],
                    theme_ids: vec![christmas.id.clone()],
                })
                .expect("bulk update asset metadata");
            assert_eq!(updated.len(), 2);
            assert!(!updated[0].is_missing);
            assert_eq!(updated[1].theme_ids, vec![christmas.id.clone()]);

            // Create new Lesson from both Assets in [text, pdf] order with shared themes (None)
            let created = vault
                .create_lesson_from_assets(crate::db::CreateLessonFromAssetsInput {
                    asset_ids: vec![text_asset.id.clone(), pdf_asset.id.clone()],
                    theme_ids: None,
                })
                .expect("create lesson from assets");
            assert_eq!(created.summary.theme_ids, vec![christmas.id.clone()]);
            assert_eq!(
                created.assets.iter().map(|a| a.id.as_str()).collect::<Vec<_>>(),
                vec![text_asset.id.as_str(), pdf_asset.id.as_str()]
            );
            assert_eq!(
                created.summary.cover_asset.as_ref().map(|a| a.id.as_str()),
                Some(pdf_asset.id.as_str())
            );
            assert!(!created.summary.cover_asset.as_ref().unwrap().is_missing);

            // Link both Assets to seed_lesson idempotently (pdf_asset is already linked!)
            let linked = vault
                .link_assets_to_lesson(
                    &seed_lesson.summary.id,
                    &[pdf_asset.id.clone(), text_asset.id.clone()],
                )
                .expect("link to existing lesson");
            assert_eq!(linked.assets.len(), 2);

            (
                created.summary.id,
                seed_lesson.summary.id,
                pdf_asset.id,
                text_asset.id,
                christmas.id,
            )
        };

        let reopened = Vault::open(&vault_root).expect("reopen vault");
        let created_detail = reopened.get_lesson(&created_lesson_id).expect("get created");
        assert_eq!(created_detail.summary.theme_ids, vec![christmas_id]);
        assert_eq!(
            created_detail
                .assets
                .iter()
                .map(|a| a.id.as_str())
                .collect::<Vec<_>>(),
            vec![text_id.as_str(), pdf_id.as_str()]
        );
        assert_eq!(
            created_detail
                .summary
                .tags
                .iter()
                .map(|t| t.name.as_str())
                .collect::<Vec<_>>(),
            vec!["Game", "Worksheet"]
        );

        let existing_detail = reopened
            .get_lesson(&existing_lesson_id)
            .expect("get existing");
        assert_eq!(existing_detail.assets.len(), 2);
    }

    #[test]
    fn links_existing_assets_to_another_lesson_hydrates_disk_state_and_updates_bundle_estimate() {
        let dir = TempDir::new().expect("temp dir");
        let vault_root = dir.path().join("LinkVault");
        let source_dir = dir.path().join("Downloads");
        fs::create_dir_all(&source_dir).expect("source dir");

        let pdf_src = source_dir.join("bingo.pdf");
        fs::write(&pdf_src, b"%PDF-1.4 bingo-bytes-1234567890").expect("write pdf");

        let mut vault = Vault::create(&vault_root).expect("create vault");
        let lesson_a = vault
            .create_lesson(CreateLessonInput {
                title: "Lesson A".to_string(),
                theme_ids: vec![],
            })
            .expect("create lesson a");
        let lesson_b = vault
            .create_lesson(CreateLessonInput {
                title: "Lesson B".to_string(),
                theme_ids: vec![],
            })
            .expect("create lesson b");

        let imported = import_lesson_files(&mut vault, &lesson_a.summary.id, &[pdf_src])
            .expect("import to lesson a");
        let pdf = &imported.assets[0];

        let before_estimate = vault
            .estimate_bundle_size(&[lesson_b.summary.id.clone()])
            .expect("before estimate");
        assert_eq!(before_estimate.asset_count, 0);

        let updated_b = vault
            .link_assets_to_lesson(&lesson_b.summary.id, &[pdf.id.clone()])
            .expect("link existing pdf to lesson b");
        assert_eq!(updated_b.assets.len(), 1);
        assert_eq!(updated_b.assets[0].id, pdf.id);
        assert!(!updated_b.assets[0].is_missing);
        assert_eq!(
            updated_b.summary.cover_asset.as_ref().map(|a| a.id.as_str()),
            Some(pdf.id.as_str())
        );

        let after_estimate = vault
            .estimate_bundle_size(&[lesson_b.summary.id.clone()])
            .expect("after estimate");
        assert_eq!(after_estimate.asset_count, 1);
        assert!(after_estimate.total_bytes > before_estimate.total_bytes);
    }

    #[test]
    fn creates_text_assets_standalone_and_inside_lesson_with_theme_snapshot_and_tags() {
        let dir = TempDir::new().expect("temp dir");
        let vault_root = dir.path().join("TextAssetVault");
        let mut vault = Vault::create(&vault_root).expect("create vault");

        let christmas = vault
            .create_theme(CreateThemeInput {
                name: "Christmas".to_string(),
                icon: "sparkles".to_string(),
                color: "rose".to_string(),
            })
            .expect("create christmas");
        let music = vault
            .create_theme(CreateThemeInput {
                name: "Music".to_string(),
                icon: "music".to_string(),
                color: "violet".to_string(),
            })
            .expect("create music");

        // Blank title rejected
        let blank_err = vault.create_text_asset(CreateTextAssetInput {
            title: "   ".to_string(),
            notes_markdown: "Some notes".to_string(),
            theme_ids: Some(vec![]),
            tag_names: vec![],
            lesson_id: None,
        });
        assert!(matches!(blank_err, Err(VaultError::Validation(_))));

        // Standalone text Asset with Theme and Tags
        let standalone = vault
            .create_text_asset(CreateTextAssetInput {
                title: "Christmas Freeze Dance".to_string(),
                notes_markdown: "Play jingle bells.\n\n- Freeze when music stops!".to_string(),
                theme_ids: Some(vec![christmas.id.clone()]),
                tag_names: vec![
                    "Game".to_string(),
                    "  Movement  ".to_string(),
                    "game".to_string(),
                ],
                lesson_id: None,
            })
            .expect("create standalone text asset");

        assert_eq!(standalone.kind, AssetKind::Text);
        assert_eq!(standalone.title, "Christmas Freeze Dance");
        assert_eq!(
            standalone.notes_markdown,
            "Play jingle bells.\n\n- Freeze when music stops!"
        );
        assert_eq!(standalone.filename, None);
        assert_eq!(standalone.relative_path, None);
        assert_eq!(standalone.mime_type, "text/markdown");
        assert_eq!(standalone.size_bytes, 0);
        assert!(!standalone.is_missing);
        assert_eq!(standalone.theme_ids, vec![christmas.id.clone()]);
        assert!(standalone.lesson_ids.is_empty());
        assert_eq!(
            standalone.tags.iter().map(|t| t.name.as_str()).collect::<Vec<_>>(),
            vec!["Game", "Movement"]
        );

        // Text Asset created inside a Lesson snapshots the Lesson's Themes when theme_ids is None
        let lesson = vault
            .create_lesson(CreateLessonInput {
                title: "Holiday Rhythm".to_string(),
                theme_ids: vec![christmas.id.clone()],
            })
            .expect("create lesson");

        let linked_text = vault
            .create_text_asset(CreateTextAssetInput {
                title: "Sleigh Bell Echo".to_string(),
                notes_markdown: "Teacher shakes rhythm; class echoes.".to_string(),
                theme_ids: None,
                tag_names: vec!["GAME".to_string(), "Warmup".to_string()],
                lesson_id: Some(lesson.summary.id.clone()),
            })
            .expect("create lesson text asset");

        assert_eq!(linked_text.theme_ids, vec![christmas.id.clone()]);
        assert_eq!(linked_text.lesson_ids, vec![lesson.summary.id.clone()]);
        assert_eq!(
            linked_text.tags.iter().map(|t| t.name.as_str()).collect::<Vec<_>>(),
            vec!["Game", "Warmup"]
        );

        // Explicit theme_ids inside a Lesson respects user removal of pre-populated Lesson Themes
        let explicit_empty = vault
            .create_text_asset(CreateTextAssetInput {
                title: "Theme-Free Rhythm".to_string(),
                notes_markdown: "Clap on beats 1 and 3.".to_string(),
                theme_ids: Some(vec![]),
                tag_names: vec![],
                lesson_id: Some(lesson.summary.id.clone()),
            })
            .expect("create explicit-empty-themes text asset");
        assert!(explicit_empty.theme_ids.is_empty());
        assert_eq!(explicit_empty.lesson_ids, vec![lesson.summary.id.clone()]);

        // Changing Lesson Themes later does NOT change the snapshotted Asset Themes
        vault
            .set_lesson_themes(&lesson.summary.id, &[music.id.clone()])
            .expect("change lesson themes");
        let refreshed = vault.get_asset(&linked_text.id).expect("get asset");
        assert_eq!(refreshed.theme_ids, vec![christmas.id]);

        let detail = vault.get_lesson(&lesson.summary.id).expect("get lesson");
        assert_eq!(detail.assets.len(), 2);
        assert_eq!(detail.assets[0].id, linked_text.id);
        assert_eq!(detail.assets[1].id, explicit_empty.id);
    }

    #[test]
    fn updates_asset_title_notes_and_themes_without_renaming_disk_file() {
        let dir = TempDir::new().expect("temp dir");
        let vault_root = dir.path().join("UpdateAssetVault");
        let source_dir = dir.path().join("Desktop");
        fs::create_dir_all(&source_dir).expect("source dir");
        let pdf_src = source_dir.join("scan_04_final_v2.pdf");
        fs::write(&pdf_src, b"%PDF-1.4 craft template").expect("write pdf");

        let (file_asset_id, text_asset_id, music_id) = {
            let mut vault = Vault::create(&vault_root).expect("create vault");
            let christmas = vault
                .create_theme(CreateThemeInput {
                    name: "Christmas".to_string(),
                    icon: "sparkles".to_string(),
                    color: "rose".to_string(),
                })
                .expect("create christmas");
            let music = vault
                .create_theme(CreateThemeInput {
                    name: "Music".to_string(),
                    icon: "music".to_string(),
                    color: "violet".to_string(),
                })
                .expect("create music");
            let lesson = vault
                .create_lesson(CreateLessonInput {
                    title: "Paper Tree".to_string(),
                    theme_ids: vec![christmas.id.clone()],
                })
                .expect("create lesson");

            let imported = import_lesson_files(&mut vault, &lesson.summary.id, &[pdf_src])
                .expect("import pdf");
            let file_asset = &imported.assets[0];
            let original_disk_path = vault
                .root()
                .join(file_asset.relative_path.as_deref().unwrap());

            // Update display title and notes on file Asset
            let updated_file = vault
                .update_asset(UpdateAssetInput {
                    id: file_asset.id.clone(),
                    title: Some("Folded Paper Tree Template".to_string()),
                    notes_markdown: Some("Print on **green** cardstock and pre-fold.".to_string()),
                })
                .expect("update file asset");

            assert_eq!(updated_file.title, "Folded Paper Tree Template");
            assert_eq!(
                updated_file.notes_markdown,
                "Print on **green** cardstock and pre-fold."
            );
            assert_eq!(
                updated_file.filename.as_deref(),
                Some("scan_04_final_v2.pdf")
            );
            assert_eq!(
                updated_file.relative_path, file_asset.relative_path,
                "disk path must never change when editing display title"
            );
            assert!(original_disk_path.is_file());

            // Blank title must fail validation
            let blank_err = vault.update_asset(UpdateAssetInput {
                id: file_asset.id.clone(),
                title: Some("   ".to_string()),
                notes_markdown: None,
            });
            assert!(matches!(blank_err, Err(VaultError::Validation(_))));

            // Update Themes on file Asset to Music only
            let rethemed = vault
                .set_asset_themes(&file_asset.id, &[music.id.clone()])
                .expect("set asset themes");
            assert_eq!(rethemed.theme_ids, vec![music.id.clone()]);

            // Create text Asset and clear its Themes -> lands in Unassigned
            let text_asset = vault
                .create_text_asset(CreateTextAssetInput {
                    title: "Snowball Toss".to_string(),
                    notes_markdown: "Use crumpled paper.".to_string(),
                    theme_ids: Some(vec![christmas.id.clone()]),
                    tag_names: vec![],
                    lesson_id: None,
                })
                .expect("create text asset");
            let updated_text = vault
                .update_asset(UpdateAssetInput {
                    id: text_asset.id.clone(),
                    title: Some("Indoor Snowball Toss".to_string()),
                    notes_markdown: Some("Use soft **cotton balls**.".to_string()),
                })
                .expect("update text asset");
            assert_eq!(updated_text.title, "Indoor Snowball Toss");
            assert_eq!(updated_text.notes_markdown, "Use soft **cotton balls**.");

            let unassigned_text = vault
                .set_asset_themes(&text_asset.id, &[])
                .expect("clear themes");
            assert!(unassigned_text.theme_ids.is_empty());

            (file_asset.id.clone(), text_asset.id, music.id)
        };

        let reopened = Vault::open(&vault_root).expect("reopen vault");
        let fetched_file = reopened.get_asset(&file_asset_id).expect("get file");
        assert_eq!(fetched_file.title, "Folded Paper Tree Template");
        assert_eq!(
            fetched_file.notes_markdown,
            "Print on **green** cardstock and pre-fold."
        );
        assert_eq!(
            fetched_file.filename.as_deref(),
            Some("scan_04_final_v2.pdf")
        );
        assert_eq!(fetched_file.theme_ids, vec![music_id]);

        let unassigned = reopened
            .list_assets(ListAssetsInput {
                filter: NavSelection::Unassigned,
                ..Default::default()
            })
            .expect("list unassigned");
        assert_eq!(unassigned.len(), 1);
        assert_eq!(unassigned[0].id, text_asset_id);
    }

    #[test]
    fn manages_asset_tags_lists_asset_lessons_and_deletes_shared_and_text_assets_cleanly() {
        let dir = TempDir::new().expect("temp dir");
        let vault_root = dir.path().join("AssetTagsAndDeleteVault");
        let source_dir = dir.path().join("Desktop");
        fs::create_dir_all(&source_dir).expect("source dir");
        let pdf_src = source_dir.join("bingo.pdf");
        let img_src = source_dir.join("cover.png");
        fs::write(&pdf_src, b"%PDF-1.4 bingo").expect("write pdf");
        fs::write(&img_src, b"png-bytes").expect("write png");

        let fake_trash = Arc::new(FakeTrashAdapter::new());
        let mut vault = Vault::create(&vault_root)
            .expect("create vault")
            .with_trash_adapter(fake_trash.clone());

        let lesson_a = vault
            .create_lesson(CreateLessonInput {
                title: "Morning Class".to_string(),
                theme_ids: vec![],
            })
            .expect("create lesson a");
        let lesson_b = vault
            .create_lesson(CreateLessonInput {
                title: "Afternoon Class".to_string(),
                theme_ids: vec![],
            })
            .expect("create lesson b");

        // Attach "SharedTag" to lesson_a
        vault
            .attach_tag_to_lesson(&lesson_a.summary.id, "SharedTag")
            .expect("attach shared tag to lesson");

        // Import pdf and img into lesson_a, and link img to lesson_b as well
        let imported = import_lesson_files(&mut vault, &lesson_a.summary.id, &[pdf_src, img_src])
            .expect("import");
        let pdf_id = imported.assets[0].id.clone();
        let img_id = imported.assets[1].id.clone();
        let img_path = vault
            .root()
            .join(imported.assets[1].relative_path.as_deref().unwrap());
        let img_dir = vault.asset_dir(&img_id);

        // Link img to lesson_b directly via lesson_assets
        vault
            .db()
            .conn()
            .execute(
                "INSERT INTO lesson_assets (lesson_id, asset_id, sort_order, created_at)
                 VALUES (?1, ?2, 0, '2026-01-01T00:00:00Z')",
                rusqlite::params![lesson_b.summary.id, img_id],
            )
            .expect("link img to lesson b");

        // Set img as explicit cover on lesson_a
        vault
            .set_lesson_cover_asset(&lesson_a.summary.id, Some(&img_id))
            .expect("set explicit cover");

        // Attach shared tag (case-insensitive) + asset-only tag to img
        let tagged = vault
            .attach_tag_to_asset(&img_id, "sharedtag")
            .expect("attach shared tag");
        assert_eq!(tagged.tags.len(), 1);
        assert_eq!(tagged.tags[0].name, "SharedTag");

        let tagged2 = vault
            .attach_tag_to_asset(&img_id, "AssetOnlyTag")
            .expect("attach asset only tag");
        let asset_only_tag_id = tagged2
            .tags
            .iter()
            .find(|t| t.name == "AssetOnlyTag")
            .expect("asset only tag")
            .id
            .clone();

        // Detach AssetOnlyTag -> immediately pruned because zero Lessons and zero Assets use it
        let after_detach = vault
            .detach_tag_from_asset(&img_id, &asset_only_tag_id)
            .expect("detach asset only tag");
        assert_eq!(after_detach.tags.len(), 1);
        assert_eq!(
            vault
                .list_tags()
                .expect("tags")
                .iter()
                .map(|t| t.name.as_str())
                .collect::<Vec<_>>(),
            vec!["SharedTag"]
        );

        // Re-attach an asset-only tag to verify delete_asset also prunes orphaned tags
        vault
            .attach_tag_to_asset(&img_id, "PruneOnDelete")
            .expect("attach prune tag");

        // list_asset_lessons returns both Morning Class and Afternoon Class
        let used_in = vault
            .list_asset_lessons(&img_id)
            .expect("list asset lessons");
        assert_eq!(used_in.len(), 2);
        let used_ids: Vec<&str> = used_in.iter().map(|l| l.id.as_str()).collect();
        assert!(used_ids.contains(&lesson_a.summary.id.as_str()));
        assert!(used_ids.contains(&lesson_b.summary.id.as_str()));

        // Delete img -> trashes file, removes empty asset dir, falls back lesson_a cover to pdf,
        // unlinks from lesson_b, prunes PruneOnDelete while keeping SharedTag
        vault.delete_asset(&img_id).expect("delete img");
        assert!(!img_path.exists());
        assert!(!img_dir.exists());
        assert_eq!(fake_trash.trashed_paths(), vec![img_path]);

        let refreshed_a = vault.get_lesson(&lesson_a.summary.id).expect("get a");
        assert_eq!(refreshed_a.summary.cover_asset_id, None);
        assert_eq!(
            refreshed_a
                .summary
                .cover_asset
                .as_ref()
                .map(|a| a.id.as_str()),
            Some(pdf_id.as_str())
        );
        assert_eq!(refreshed_a.assets.len(), 1);

        let refreshed_b = vault.get_lesson(&lesson_b.summary.id).expect("get b");
        assert!(refreshed_b.assets.is_empty());

        assert_eq!(
            vault
                .list_tags()
                .expect("tags after delete")
                .iter()
                .map(|t| t.name.as_str())
                .collect::<Vec<_>>(),
            vec!["SharedTag"]
        );

        // Create and delete a Text Asset -> never calls Trash, unlinks from Lesson, prunes orphan tag
        let text_asset = vault
            .create_text_asset(CreateTextAssetInput {
                title: "Freeze Game".to_string(),
                notes_markdown: "Freeze!".to_string(),
                theme_ids: None,
                tag_names: vec!["TextOnlyTag".to_string()],
                lesson_id: Some(lesson_b.summary.id.clone()),
            })
            .expect("create text asset");
        let trash_count_before = fake_trash.trashed_paths().len();
        vault.delete_asset(&text_asset.id).expect("delete text asset");
        assert_eq!(fake_trash.trashed_paths().len(), trash_count_before);
        assert!(vault.get_asset(&text_asset.id).is_err());
        assert!(vault
            .get_lesson(&lesson_b.summary.id)
            .expect("get b after text delete")
            .assets
            .is_empty());
        assert_eq!(
            vault
                .list_tags()
                .expect("tags after text delete")
                .iter()
                .map(|t| t.name.as_str())
                .collect::<Vec<_>>(),
            vec!["SharedTag"]
        );
    }

    #[test]
    fn vault_bulk_update_asset_metadata_hydrates_disk_state_rolls_back_and_persists_across_reopen()
    {
        let dir = TempDir::new().expect("temp dir");
        let vault_root = dir.path().join("BulkMetadataVault");
        let source_dir = dir.path().join("Sources");
        fs::create_dir_all(&source_dir).expect("source dir");

        let present_src = source_dir.join("present.pdf");
        let deleted_src = source_dir.join("missing.png");
        fs::write(&present_src, b"pdf-content").expect("write present");
        fs::write(&deleted_src, b"png-content").expect("write missing");

        let (present_id, missing_id, text_id, theme_id) = {
            let mut vault = Vault::create(&vault_root).expect("create vault");
            let theme = vault
                .create_theme(CreateThemeInput {
                    name: "Winter".to_string(),
                    icon: "snowflake".to_string(),
                    color: "sky".to_string(),
                })
                .expect("create theme");

            let imported = vault
                .import_file_assets(ImportFileAssetsInput {
                    source_paths: vec![
                        present_src.to_string_lossy().into_owned(),
                        deleted_src.to_string_lossy().into_owned(),
                    ],
                    theme_ids: vec![],
                    tag_names: vec![],
                    lesson_id: None,
                    move_originals: false,
                })
                .expect("import files");
            let present = imported.assets[0].clone();
            let missing = imported.assets[1].clone();
            let text_asset = vault
                .create_text_asset(CreateTextAssetInput {
                    title: "Snowman Game".to_string(),
                    notes_markdown: "Build a snowman".to_string(),
                    theme_ids: None,
                    tag_names: vec![],
                    lesson_id: None,
                })
                .expect("create text asset");

            // Externally remove one file before bulk metadata update to verify disk hydration
            fs::remove_file(
                vault
                    .root()
                    .join(missing.relative_path.as_deref().expect("relative path")),
            )
            .expect("unlink missing asset");

            // Invalid theme rolls back completely (zero partial tags/themes)
            let err = vault.bulk_update_asset_metadata(BulkUpdateAssetMetadataInput {
                asset_ids: vec![present.id.clone(), missing.id.clone()],
                tag_names: vec!["RolledBack".to_string()],
                theme_ids: vec![theme.id.clone(), "nonexistent-theme".to_string()],
            });
            assert!(matches!(err, Err(VaultError::NotFound(_))));
            assert!(vault.list_tags().expect("tags").is_empty());

            // Valid atomic update applies Tags + Themes and returns disk-hydrated Assets
            let updated = vault
                .bulk_update_asset_metadata(BulkUpdateAssetMetadataInput {
                    asset_ids: vec![present.id.clone(), missing.id.clone(), text_asset.id.clone()],
                    tag_names: vec![
                        "Holiday".to_string(),
                        "  holiday ".to_string(),
                        "Craft".to_string(),
                    ],
                    theme_ids: vec![theme.id.clone()],
                })
                .expect("bulk update");
            assert_eq!(updated.len(), 3);
            assert!(!updated[0].is_missing);
            assert!(updated[1].is_missing);
            assert!(!updated[2].is_missing);
            for asset in &updated {
                assert_eq!(asset.theme_ids, vec![theme.id.clone()]);
                assert_eq!(
                    asset.tags.iter().map(|t| t.name.as_str()).collect::<Vec<_>>(),
                    vec!["Craft", "Holiday"]
                );
            }

            (present.id, missing.id, text_asset.id, theme.id)
        };

        // Reopen Vault from disk and verify persistence + hydration
        let reopened = Vault::open(&vault_root).expect("reopen vault");
        for (asset_id, expect_missing) in [
            (&present_id, false),
            (&missing_id, true),
            (&text_id, false),
        ] {
            let asset = reopened.get_asset(asset_id).expect("get asset");
            assert_eq!(asset.is_missing, expect_missing);
            assert_eq!(asset.theme_ids, vec![theme_id.clone()]);
            assert_eq!(
                asset.tags.iter().map(|t| t.name.as_str()).collect::<Vec<_>>(),
                vec!["Craft", "Holiday"]
            );
        }
    }
}
