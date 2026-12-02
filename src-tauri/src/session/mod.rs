mod asset_groups;
mod assets;
mod bundle;
mod lessons;
mod lifecycle;
mod props;
pub mod protocol;
mod snapshot;
mod tags;
mod themes;

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use crate::vault::config::VaultConfigStore;
use crate::vault::trash::TrashAdapter;
use crate::vault::{Vault, VaultError};

pub use protocol::{
    StartupVaultState, VaultMutation, VaultMutationReply, VaultQuery, VaultQueryReply, VaultReply,
    VaultRequest, VaultSessionCmd, VaultSessionReply, VaultSnapshot, VaultSnapshotInput,
};

pub struct VaultSession {
    pub(super) vault: Mutex<Option<Vault>>,
    pub(super) config_store: VaultConfigStore,
    pub(super) export_dir: PathBuf,
    pub(super) trash: Arc<dyn TrashAdapter>,
    pub(super) export_date_override: Option<String>,
}

impl VaultSession {
    pub fn new(config_dir: PathBuf, export_dir: PathBuf, trash: Arc<dyn TrashAdapter>) -> Self {
        Self {
            vault: Mutex::new(None),
            config_store: VaultConfigStore::new(config_dir),
            export_dir,
            trash,
            export_date_override: None,
        }
    }

    pub fn with_export_date_override(mut self, export_date: Option<String>) -> Self {
        self.export_date_override = export_date;
        self
    }

    pub fn execute(&self, request: VaultRequest) -> Result<VaultReply, VaultError> {
        match request {
            VaultRequest::Session(cmd) => self.execute_session(cmd).map(VaultReply::Session),
            VaultRequest::Query(query) => self.execute_query(query).map(VaultReply::Query),
            VaultRequest::Mutate(mutation) => self.execute_mutation(mutation).map(VaultReply::Mutate),
        }
    }

    pub fn resolve_asset_path(&self, asset_id: &str) -> Result<PathBuf, VaultError> {
        self.with_vault(|vault| vault.resolve_asset_path(asset_id))
    }

    fn execute_query(&self, query: VaultQuery) -> Result<VaultQueryReply, VaultError> {
        match query {
            VaultQuery::ListThemes => self
                .list_themes()
                .map(|data| VaultQueryReply::ListThemes { data }),
            VaultQuery::ListTags => self
                .list_tags()
                .map(|data| VaultQueryReply::ListTags { data }),
            VaultQuery::ListScopedAssetTags { filter } => self
                .list_scoped_asset_tags(filter)
                .map(|data| VaultQueryReply::ListScopedAssetTags { data }),
            VaultQuery::ListLessons { input } => self
                .list_lessons(input)
                .map(|data| VaultQueryReply::ListLessons { data }),
            VaultQuery::GetLesson { id } => self
                .get_lesson(&id)
                .map(|data| VaultQueryReply::GetLesson { data }),
            VaultQuery::ListAssets { input } => self
                .list_assets(input)
                .map(|data| VaultQueryReply::ListAssets { data }),
            VaultQuery::ListAssetLessons { asset_id } => self
                .list_asset_lessons(&asset_id)
                .map(|data| VaultQueryReply::ListAssetLessons { data }),
            VaultQuery::GetAssetGroup { id } => self
                .get_asset_group(&id)
                .map(|data| VaultQueryReply::GetAssetGroup { data }),
            VaultQuery::ListAssetGroups { input } => self
                .list_asset_groups(input)
                .map(|data| VaultQueryReply::ListAssetGroups { data }),
            VaultQuery::ListAssetLibraryItems { input } => self
                .list_asset_library_items(input)
                .map(|data| VaultQueryReply::ListAssetLibraryItems { data }),
            VaultQuery::ListAssetGroupLessons { group_id } => self
                .list_asset_group_lessons(&group_id)
                .map(|data| VaultQueryReply::ListAssetGroupLessons { data }),
            VaultQuery::EstimateBundleSize { lesson_ids } => self
                .estimate_bundle_size(&lesson_ids)
                .map(|data| VaultQueryReply::EstimateBundleSize { data }),
            VaultQuery::GetVaultSnapshot { input } => self
                .get_vault_snapshot(input)
                .map(|data| VaultQueryReply::GetVaultSnapshot { data }),
        }
    }

    fn execute_mutation(&self, mutation: VaultMutation) -> Result<VaultMutationReply, VaultError> {
        match mutation {
            VaultMutation::CreateTheme { input } => self
                .create_theme(input)
                .map(|data| VaultMutationReply::CreateTheme { data }),
            VaultMutation::UpdateTheme { input } => self
                .update_theme(input)
                .map(|data| VaultMutationReply::UpdateTheme { data }),
            VaultMutation::ReorderThemes { ordered_ids } => self
                .reorder_themes(&ordered_ids)
                .map(|data| VaultMutationReply::ReorderThemes { data }),
            VaultMutation::DeleteTheme { id } => self
                .delete_theme(&id)
                .map(|data| VaultMutationReply::DeleteTheme { data }),

            VaultMutation::CreateLesson { input } => self
                .create_lesson(input)
                .map(|data| VaultMutationReply::CreateLesson { data }),
            VaultMutation::CreateLessonFromAssets { input } => self
                .create_lesson_from_assets(input)
                .map(|data| VaultMutationReply::CreateLessonFromAssets { data }),
            VaultMutation::UpdateLesson { input } => self
                .update_lesson(input)
                .map(|data| VaultMutationReply::UpdateLesson { data }),
            VaultMutation::SetLessonThemes {
                lesson_id,
                theme_ids,
            } => self
                .set_lesson_themes(&lesson_id, &theme_ids)
                .map(|data| VaultMutationReply::SetLessonThemes { data }),
            VaultMutation::SetLessonCoverAsset {
                lesson_id,
                asset_id,
            } => self
                .set_lesson_cover_asset(&lesson_id, asset_id.as_deref())
                .map(|data| VaultMutationReply::SetLessonCoverAsset { data }),
            VaultMutation::DeleteLesson { id } => self
                .delete_lesson(&id)
                .map(|data| VaultMutationReply::DeleteLesson { data }),

            VaultMutation::AttachTagToLesson { lesson_id, name } => self
                .attach_tag_to_lesson(&lesson_id, &name)
                .map(|data| VaultMutationReply::AttachTagToLesson { data }),
            VaultMutation::DetachTagFromLesson { lesson_id, tag_id } => self
                .detach_tag_from_lesson(&lesson_id, &tag_id)
                .map(|data| VaultMutationReply::DetachTagFromLesson { data }),
            VaultMutation::AttachTagToAsset { asset_id, name } => self
                .attach_tag_to_asset(&asset_id, &name)
                .map(|data| VaultMutationReply::AttachTagToAsset { data }),
            VaultMutation::DetachTagFromAsset { asset_id, tag_id } => self
                .detach_tag_from_asset(&asset_id, &tag_id)
                .map(|data| VaultMutationReply::DetachTagFromAsset { data }),

            VaultMutation::AddProp { lesson_id, label } => self
                .add_prop(&lesson_id, &label)
                .map(|data| VaultMutationReply::AddProp { data }),
            VaultMutation::UpdateProp { id, label } => self
                .update_prop(&id, &label)
                .map(|data| VaultMutationReply::UpdateProp { data }),
            VaultMutation::ReorderProps {
                lesson_id,
                ordered_ids,
            } => self
                .reorder_props(&lesson_id, &ordered_ids)
                .map(|data| VaultMutationReply::ReorderProps { data }),
            VaultMutation::DeleteProp { id } => self
                .delete_prop(&id)
                .map(|data| VaultMutationReply::DeleteProp { data }),

            VaultMutation::CreateTextAsset { input } => self
                .create_text_asset(input)
                .map(|data| VaultMutationReply::CreateTextAsset { data }),
            VaultMutation::ImportFileAssets { input } => self
                .import_file_assets(input)
                .map(|data| VaultMutationReply::ImportFileAssets { data }),
            VaultMutation::UpdateAsset { input } => self
                .update_asset(input)
                .map(|data| VaultMutationReply::UpdateAsset { data }),
            VaultMutation::SetAssetThemes {
                asset_id,
                theme_ids,
            } => self
                .set_asset_themes(&asset_id, &theme_ids)
                .map(|data| VaultMutationReply::SetAssetThemes { data }),
            VaultMutation::LinkAssetsToLesson {
                lesson_id,
                asset_ids,
            } => self
                .link_assets_to_lesson(&lesson_id, &asset_ids)
                .map(|data| VaultMutationReply::LinkAssetsToLesson { data }),
            VaultMutation::UnlinkAssetFromLesson {
                lesson_id,
                asset_id,
            } => self
                .unlink_asset_from_lesson(&lesson_id, &asset_id)
                .map(|data| VaultMutationReply::UnlinkAssetFromLesson { data }),
            VaultMutation::BulkUpdateAssetMetadata { input } => self
                .bulk_update_asset_metadata(input)
                .map(|data| VaultMutationReply::BulkUpdateAssetMetadata { data }),
            VaultMutation::TrashOriginalFiles { paths } => self
                .trash_original_files(&paths)
                .map(|data| VaultMutationReply::TrashOriginalFiles { data }),
            VaultMutation::DeleteAsset { asset_id } => self
                .delete_asset(&asset_id)
                .map(|data| VaultMutationReply::DeleteAsset { data }),

            VaultMutation::CreateAssetGroup { input } => self
                .create_asset_group(input)
                .map(|data| VaultMutationReply::CreateAssetGroup { data }),
            VaultMutation::UpdateAssetGroup { input } => self
                .update_asset_group(input)
                .map(|data| VaultMutationReply::UpdateAssetGroup { data }),
            VaultMutation::SetAssetGroupThemes {
                group_id,
                theme_ids,
            } => self
                .set_asset_group_themes(&group_id, &theme_ids)
                .map(|data| VaultMutationReply::SetAssetGroupThemes { data }),
            VaultMutation::AttachTagToAssetGroup { group_id, name } => self
                .attach_tag_to_asset_group(&group_id, &name)
                .map(|data| VaultMutationReply::AttachTagToAssetGroup { data }),
            VaultMutation::DetachTagFromAssetGroup { group_id, tag_id } => self
                .detach_tag_from_asset_group(&group_id, &tag_id)
                .map(|data| VaultMutationReply::DetachTagFromAssetGroup { data }),
            VaultMutation::AddAssetsToGroup {
                group_id,
                asset_ids,
            } => self
                .add_assets_to_group(&group_id, &asset_ids)
                .map(|data| VaultMutationReply::AddAssetsToGroup { data }),
            VaultMutation::ReorderAssetGroupMembers {
                group_id,
                ordered_ids,
            } => self
                .reorder_asset_group_members(&group_id, &ordered_ids)
                .map(|data| VaultMutationReply::ReorderAssetGroupMembers { data }),
            VaultMutation::SetAssetGroupCover { group_id, asset_id } => self
                .set_asset_group_cover(&group_id, asset_id.as_deref())
                .map(|data| VaultMutationReply::SetAssetGroupCover { data }),
            VaultMutation::RemoveAssetFromGroup { group_id, asset_id } => self
                .remove_asset_from_group(&group_id, &asset_id)
                .map(|data| VaultMutationReply::RemoveAssetFromGroup { data }),
            VaultMutation::UngroupAssetGroup { group_id } => self
                .ungroup_asset_group(&group_id)
                .map(|data| VaultMutationReply::UngroupAssetGroup { data }),
            VaultMutation::DeleteAssetGroup {
                group_id,
                delete_assets,
            } => self
                .delete_asset_group(&group_id, delete_assets)
                .map(|data| VaultMutationReply::DeleteAssetGroup { data }),
            VaultMutation::LinkAssetGroupsToLesson {
                lesson_id,
                group_ids,
            } => self
                .link_asset_groups_to_lesson(&lesson_id, &group_ids)
                .map(|data| VaultMutationReply::LinkAssetGroupsToLesson { data }),
            VaultMutation::UnlinkAssetGroupFromLesson {
                lesson_id,
                group_id,
            } => self
                .unlink_asset_group_from_lesson(&lesson_id, &group_id)
                .map(|data| VaultMutationReply::UnlinkAssetGroupFromLesson { data }),

            VaultMutation::ExportBundleZip { lesson_ids } => self
                .export_bundle_zip(&lesson_ids)
                .map(|data| VaultMutationReply::ExportBundleZip { data }),
        }
    }

    pub(super) fn with_vault<T, F>(&self, f: F) -> Result<T, VaultError>
    where
        F: FnOnce(&Vault) -> Result<T, VaultError>,
    {
        let guard = self.vault.lock().map_err(|_| VaultError::LockPoisoned)?;
        let vault = guard.as_ref().ok_or(VaultError::NoActiveVault)?;
        f(vault)
    }

    pub(super) fn with_vault_mut<T, F>(&self, f: F) -> Result<T, VaultError>
    where
        F: FnOnce(&mut Vault) -> Result<T, VaultError>,
    {
        let mut guard = self.vault.lock().map_err(|_| VaultError::LockPoisoned)?;
        let vault = guard.as_mut().ok_or(VaultError::NoActiveVault)?;
        f(vault)
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::Path;
    use std::sync::Arc;

    use tempfile::TempDir;

    use super::*;
    use crate::vault::config::VaultConfigStore;
    use crate::vault::trash::FakeTrashAdapter;
    use crate::vault::{
        AssetFilterKind, BulkUpdateAssetMetadataInput, CreateLessonFromAssetsInput,
        CreateLessonInput, CreateTextAssetInput, CreateThemeInput, ImportFileAssetsInput,
        ListAssetsInput, ListLessonsInput, NavSelection, UpdateAssetInput, UpdateLessonInput,
        UpdateThemeInput, VAULT_DB_FILENAME,
    };

    fn test_session(dir: &TempDir) -> (VaultSession, Arc<FakeTrashAdapter>) {
        let trash = Arc::new(FakeTrashAdapter::new());
        let session = VaultSession::new(
            dir.path().join("config"),
            dir.path().join("exports"),
            Arc::clone(&trash) as Arc<dyn TrashAdapter>,
        )
        .with_export_date_override(Some("2026-11-30".to_string()));
        (session, trash)
    }

    fn open_fresh_vault(dir: &TempDir, name: &str) -> (VaultSession, Arc<FakeTrashAdapter>, String) {
        let (session, trash) = test_session(dir);
        let vault_path = dir.path().join(name);
        let reply = session
            .execute(VaultRequest::Session(VaultSessionCmd::CreateVault {
                path: vault_path.to_string_lossy().into_owned(),
            }))
            .expect("create vault");
        let root = match reply {
            VaultReply::Session(VaultSessionReply::CreateVault { data }) => data.path,
            other => panic!("expected CreateVault reply, got: {other:?}"),
        };
        (session, trash, root)
    }

    #[test]
    fn startup_returns_none_when_no_last_vault_is_saved() {
        let dir = TempDir::new().expect("temp dir");
        let (session, _) = test_session(&dir);

        let reply = session
            .execute(VaultRequest::Session(VaultSessionCmd::Startup))
            .expect("startup");

        assert_eq!(
            reply,
            VaultReply::Session(VaultSessionReply::Startup {
                data: StartupVaultState::None,
            })
        );
    }

    #[test]
    fn startup_returns_missing_when_saved_vault_folder_does_not_exist() {
        let dir = TempDir::new().expect("temp dir");
        let (session, _) = test_session(&dir);
        let missing_dir = dir.path().join("DeletedVault");
        VaultConfigStore::new(dir.path().join("config"))
            .save_last_vault_path(&missing_dir)
            .expect("save config");

        let reply = session
            .execute(VaultRequest::Session(VaultSessionCmd::Startup))
            .expect("startup");

        assert_eq!(
            reply,
            VaultReply::Session(VaultSessionReply::Startup {
                data: StartupVaultState::Missing {
                    missing_path: missing_dir.to_string_lossy().into_owned(),
                },
            })
        );
    }

    #[test]
    fn startup_returns_error_when_saved_folder_is_invalid_or_corrupt() {
        let dir = TempDir::new().expect("temp dir");
        let (session, _) = test_session(&dir);
        let config = VaultConfigStore::new(dir.path().join("config"));

        let empty_dir = dir.path().join("NotAVault");
        fs::create_dir_all(&empty_dir).expect("create dir");
        config.save_last_vault_path(&empty_dir).expect("save");

        let reply = session
            .execute(VaultRequest::Session(VaultSessionCmd::Startup))
            .expect("startup");
        match reply {
            VaultReply::Session(VaultSessionReply::Startup {
                data: StartupVaultState::Error { path, message },
            }) => {
                assert_eq!(path, empty_dir.to_string_lossy());
                assert!(message.contains("missing vault.db"), "got: {message}");
            }
            other => panic!("expected StartupVaultState::Error, got: {other:?}"),
        }

        let corrupt_dir = dir.path().join("CorruptVault");
        fs::create_dir_all(&corrupt_dir).expect("create dir");
        fs::write(corrupt_dir.join(VAULT_DB_FILENAME), b"not sqlite").expect("write corrupt");
        config.save_last_vault_path(&corrupt_dir).expect("save");

        let reply = session
            .execute(VaultRequest::Session(VaultSessionCmd::Startup))
            .expect("startup");
        match reply {
            VaultReply::Session(VaultSessionReply::Startup {
                data: StartupVaultState::Error { path, message },
            }) => {
                assert_eq!(path, corrupt_dir.to_string_lossy());
                assert!(message.contains("SQLite error"), "got: {message}");
                assert!(!message.contains("Database error"), "got: {message}");
            }
            other => panic!("expected StartupVaultState::Error, got: {other:?}"),
        }
    }

    #[test]
    fn create_open_startup_persist_config_switch_vaults_and_inject_trash_adapter() {
        let dir = TempDir::new().expect("temp dir");
        let (session, trash) = test_session(&dir);

        let vault_a = dir.path().join("VaultA");
        let vault_b = dir.path().join("VaultB");

        let created_a = session
            .execute(VaultRequest::Session(VaultSessionCmd::CreateVault {
                path: vault_a.to_string_lossy().into_owned(),
            }))
            .expect("create vault A");
        let info_a = match created_a {
            VaultReply::Session(VaultSessionReply::CreateVault { data }) => data,
            other => panic!("expected CreateVault reply, got: {other:?}"),
        };
        assert_eq!(info_a.name, "VaultA");

        let src_a = dir.path().join("a.pdf");
        fs::write(&src_a, b"%PDF-1.4 a").expect("write src a");
        let canonical_src_a = fs::canonicalize(&src_a).expect("canonical src a");
        session
            .execute(VaultRequest::Mutate(VaultMutation::ImportFileAssets {
                input: ImportFileAssetsInput {
                    source_paths: vec![src_a.to_string_lossy().into_owned()],
                    move_originals: true,
                    ..Default::default()
                },
            }))
            .expect("import with move in vault A");
        assert_eq!(trash.trashed_paths(), vec![canonical_src_a.clone()]);

        let created_b = session
            .execute(VaultRequest::Session(VaultSessionCmd::CreateVault {
                path: vault_b.to_string_lossy().into_owned(),
            }))
            .expect("create vault B");
        match created_b {
            VaultReply::Session(VaultSessionReply::CreateVault { data }) => {
                assert_eq!(data.name, "VaultB");
                assert_eq!(data.asset_count, 0);
            }
            other => panic!("expected CreateVault reply, got: {other:?}"),
        }

        let reopened_a = session
            .execute(VaultRequest::Session(VaultSessionCmd::OpenVault {
                path: vault_a.to_string_lossy().into_owned(),
            }))
            .expect("open vault A");
        match reopened_a {
            VaultReply::Session(VaultSessionReply::OpenVault { data }) => {
                assert_eq!(data.name, "VaultA");
                assert_eq!(data.asset_count, 1);
            }
            other => panic!("expected OpenVault reply, got: {other:?}"),
        }

        let src_b = dir.path().join("b.pdf");
        fs::write(&src_b, b"%PDF-1.4 b").expect("write src b");
        let canonical_src_b = fs::canonicalize(&src_b).expect("canonical src b");
        session
            .execute(VaultRequest::Mutate(VaultMutation::ImportFileAssets {
                input: ImportFileAssetsInput {
                    source_paths: vec![src_b.to_string_lossy().into_owned()],
                    move_originals: true,
                    ..Default::default()
                },
            }))
            .expect("import with move after OpenVault");
        assert_eq!(
            trash.trashed_paths(),
            vec![canonical_src_a, canonical_src_b]
        );

        let (session_restarted, trash_restarted) = test_session(&dir);
        let startup = session_restarted
            .execute(VaultRequest::Session(VaultSessionCmd::Startup))
            .expect("startup reopened");
        match startup {
            VaultReply::Session(VaultSessionReply::Startup {
                data: StartupVaultState::Opened { vault },
            }) => {
                assert_eq!(vault.name, "VaultA");
                assert_eq!(vault.asset_count, 2);
            }
            other => panic!("expected StartupVaultState::Opened, got: {other:?}"),
        }

        let src_c = dir.path().join("c.pdf");
        fs::write(&src_c, b"%PDF-1.4 c").expect("write src c");
        let canonical_src_c = fs::canonicalize(&src_c).expect("canonical src c");
        session_restarted
            .execute(VaultRequest::Mutate(VaultMutation::ImportFileAssets {
                input: ImportFileAssetsInput {
                    source_paths: vec![src_c.to_string_lossy().into_owned()],
                    move_originals: true,
                    ..Default::default()
                },
            }))
            .expect("import with move after Startup");
        assert_eq!(trash_restarted.trashed_paths(), vec![canonical_src_c]);
    }

    #[test]
    fn rejects_queries_mutations_and_resolve_asset_path_without_active_vault() {
        let dir = TempDir::new().expect("temp dir");
        let (session, _) = test_session(&dir);

        let query_err = session
            .execute(VaultRequest::Query(VaultQuery::ListThemes))
            .expect_err("query without active vault");
        assert!(matches!(query_err, VaultError::NoActiveVault));

        let mutate_err = session
            .execute(VaultRequest::Mutate(VaultMutation::CreateTheme {
                input: CreateThemeInput {
                    name: "Weather".to_string(),
                    icon: "cloud".to_string(),
                    color: "sky".to_string(),
                },
            }))
            .expect_err("mutate without active vault");
        assert!(matches!(mutate_err, VaultError::NoActiveVault));

        let resolve_err = session
            .resolve_asset_path("any-asset")
            .expect_err("resolve without active vault");
        assert!(matches!(resolve_err, VaultError::NoActiveVault));
    }

    #[test]
    fn resolve_asset_path_verifies_file_backed_existence_and_rejects_text_or_missing_assets() {
        let dir = TempDir::new().expect("temp dir");
        let (session, _, vault_root) = open_fresh_vault(&dir, "ResolveVault");

        // Create text asset -> rejected with AssetFileMissing
        let text_asset = match session
            .execute(VaultRequest::Mutate(VaultMutation::CreateTextAsset {
                input: CreateTextAssetInput {
                    title: "Freeze Dance".to_string(),
                    notes_markdown: "Pause when music stops".to_string(),
                    ..Default::default()
                },
            }))
            .expect("create text asset")
        {
            VaultReply::Mutate(VaultMutationReply::CreateTextAsset { data }) => data,
            other => panic!("unexpected reply: {other:?}"),
        };
        let text_err = session
            .resolve_asset_path(&text_asset.id)
            .expect_err("text asset cannot resolve disk path");
        assert!(matches!(text_err, VaultError::AssetFileMissing(_)));

        // Import file asset -> resolves canonical existing path
        let src_pdf = dir.path().join("flashcards.pdf");
        fs::write(&src_pdf, b"%PDF-1.4 flashcards").expect("write pdf");
        let imported = match session
            .execute(VaultRequest::Mutate(VaultMutation::ImportFileAssets {
                input: ImportFileAssetsInput {
                    source_paths: vec![src_pdf.to_string_lossy().into_owned()],
                    ..Default::default()
                },
            }))
            .expect("import pdf")
        {
            VaultReply::Mutate(VaultMutationReply::ImportFileAssets { data }) => data,
            other => panic!("unexpected reply: {other:?}"),
        };
        let pdf_asset = &imported.assets[0];
        let resolved = session
            .resolve_asset_path(&pdf_asset.id)
            .expect("resolve present file asset");
        assert_eq!(
            resolved,
            Path::new(&vault_root).join(pdf_asset.relative_path.as_deref().unwrap())
        );
        assert!(resolved.is_file());

        // Externally delete file on disk -> rejected with AssetFileMissing
        fs::remove_file(&resolved).expect("unlink asset file");
        let missing_err = session
            .resolve_asset_path(&pdf_asset.id)
            .expect_err("externally deleted file must fail");
        assert!(matches!(missing_err, VaultError::AssetFileMissing(_)));

        // Nonexistent asset ID -> rejected with NotFound
        let unknown_err = session
            .resolve_asset_path("nonexistent-asset")
            .expect_err("unknown asset must fail");
        assert!(matches!(unknown_err, VaultError::NotFound(_)));
    }

    #[test]
    fn executes_all_domain_operations_across_themes_lessons_tags_props_assets_and_bundle() {
        let dir = TempDir::new().expect("temp dir");
        let (session, trash, _) = open_fresh_vault(&dir, "FullDomainVault");

        // Themes: create, update, reorder, list, delete
        let theme_a = match session
            .execute(VaultRequest::Mutate(VaultMutation::CreateTheme {
                input: CreateThemeInput {
                    name: "Weather".to_string(),
                    icon: "cloud".to_string(),
                    color: "sky".to_string(),
                },
            }))
            .expect("create theme A")
        {
            VaultReply::Mutate(VaultMutationReply::CreateTheme { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };
        let theme_b = match session
            .execute(VaultRequest::Mutate(VaultMutation::CreateTheme {
                input: CreateThemeInput {
                    name: "Music".to_string(),
                    icon: "music".to_string(),
                    color: "violet".to_string(),
                },
            }))
            .expect("create theme B")
        {
            VaultReply::Mutate(VaultMutationReply::CreateTheme { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };
        let updated_a = match session
            .execute(VaultRequest::Mutate(VaultMutation::UpdateTheme {
                input: UpdateThemeInput {
                    id: theme_a.id.clone(),
                    name: "Weather & Seasons".to_string(),
                    icon: Some("sun".to_string()),
                    color: Some("amber".to_string()),
                },
            }))
            .expect("update theme A")
        {
            VaultReply::Mutate(VaultMutationReply::UpdateTheme { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };
        assert_eq!(updated_a.name, "Weather & Seasons");

        let reordered = match session
            .execute(VaultRequest::Mutate(VaultMutation::ReorderThemes {
                ordered_ids: vec![theme_b.id.clone(), theme_a.id.clone()],
            }))
            .expect("reorder themes")
        {
            VaultReply::Mutate(VaultMutationReply::ReorderThemes { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };
        assert_eq!(
            reordered.iter().map(|t| t.id.as_str()).collect::<Vec<_>>(),
            vec![theme_b.id.as_str(), theme_a.id.as_str()]
        );

        let listed_themes = match session
            .execute(VaultRequest::Query(VaultQuery::ListThemes))
            .expect("list themes")
        {
            VaultReply::Query(VaultQueryReply::ListThemes { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };
        assert_eq!(listed_themes.len(), 2);

        // Lessons + Props + Tags
        let lesson = match session
            .execute(VaultRequest::Mutate(VaultMutation::CreateLesson {
                input: CreateLessonInput {
                    title: "Rainstorm Song".to_string(),
                    theme_ids: vec![theme_a.id.clone()],
                },
            }))
            .expect("create lesson")
        {
            VaultReply::Mutate(VaultMutationReply::CreateLesson { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };
        let lesson = match session
            .execute(VaultRequest::Mutate(VaultMutation::UpdateLesson {
                input: UpdateLessonInput {
                    id: lesson.summary.id.clone(),
                    title: None,
                    aims_markdown: Some("Practice rhythm dynamics".to_string()),
                },
            }))
            .expect("update lesson")
        {
            VaultReply::Mutate(VaultMutationReply::UpdateLesson { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };
        assert_eq!(lesson.summary.aims_markdown, "Practice rhythm dynamics");

        let lesson = match session
            .execute(VaultRequest::Mutate(VaultMutation::SetLessonThemes {
                lesson_id: lesson.summary.id.clone(),
                theme_ids: vec![theme_a.id.clone(), theme_b.id.clone()],
            }))
            .expect("set lesson themes")
        {
            VaultReply::Mutate(VaultMutationReply::SetLessonThemes { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };
        assert_eq!(lesson.summary.theme_ids.len(), 2);

        let prop1 = match session
            .execute(VaultRequest::Mutate(VaultMutation::AddProp {
                lesson_id: lesson.summary.id.clone(),
                label: "Rainstick".to_string(),
            }))
            .expect("add prop 1")
        {
            VaultReply::Mutate(VaultMutationReply::AddProp { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };
        let prop2 = match session
            .execute(VaultRequest::Mutate(VaultMutation::AddProp {
                lesson_id: lesson.summary.id.clone(),
                label: "Drum".to_string(),
            }))
            .expect("add prop 2")
        {
            VaultReply::Mutate(VaultMutationReply::AddProp { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };
        let _ = session
            .execute(VaultRequest::Mutate(VaultMutation::UpdateProp {
                id: prop2.id.clone(),
                label: "Hand Drum".to_string(),
            }))
            .expect("update prop");
        let reordered_props = match session
            .execute(VaultRequest::Mutate(VaultMutation::ReorderProps {
                lesson_id: lesson.summary.id.clone(),
                ordered_ids: vec![prop2.id.clone(), prop1.id.clone()],
            }))
            .expect("reorder props")
        {
            VaultReply::Mutate(VaultMutationReply::ReorderProps { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };
        assert_eq!(reordered_props[0].label, "Hand Drum");

        let tagged_lesson = match session
            .execute(VaultRequest::Mutate(VaultMutation::AttachTagToLesson {
                lesson_id: lesson.summary.id.clone(),
                name: "Songs".to_string(),
            }))
            .expect("attach tag to lesson")
        {
            VaultReply::Mutate(VaultMutationReply::AttachTagToLesson { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };
        assert_eq!(tagged_lesson.summary.tags.len(), 1);
        let song_tag_id = tagged_lesson.summary.tags[0].id.clone();

        // Assets: import file + create text + link + cover + bulk metadata + trash originals
        let src_img = dir.path().join("rain.png");
        fs::write(&src_img, b"fake-png-bytes").expect("write png");
        let canonical_img = fs::canonicalize(&src_img).expect("canonical png");
        let import_res = match session
            .execute(VaultRequest::Mutate(VaultMutation::ImportFileAssets {
                input: ImportFileAssetsInput {
                    source_paths: vec![src_img.to_string_lossy().into_owned()],
                    lesson_id: Some(lesson.summary.id.clone()),
                    move_originals: false,
                    ..Default::default()
                },
            }))
            .expect("import png")
        {
            VaultReply::Mutate(VaultMutationReply::ImportFileAssets { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };
        assert_eq!(import_res.assets.len(), 1);
        assert_eq!(import_res.verified_original_paths.len(), 1);
        let img_asset = import_res.assets[0].clone();

        let trashed_count = match session
            .execute(VaultRequest::Mutate(VaultMutation::TrashOriginalFiles {
                paths: import_res.verified_original_paths.clone(),
            }))
            .expect("trash originals")
        {
            VaultReply::Mutate(VaultMutationReply::TrashOriginalFiles { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };
        assert_eq!(trashed_count, 1);
        assert_eq!(trash.trashed_paths(), vec![canonical_img]);

        let text_asset = match session
            .execute(VaultRequest::Mutate(VaultMutation::CreateTextAsset {
                input: CreateTextAssetInput {
                    title: "Rain Chant".to_string(),
                    notes_markdown: "Clap on beat".to_string(),
                    ..Default::default()
                },
            }))
            .expect("create text asset")
        {
            VaultReply::Mutate(VaultMutationReply::CreateTextAsset { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };

        let updated_asset = match session
            .execute(VaultRequest::Mutate(VaultMutation::UpdateAsset {
                input: UpdateAssetInput {
                    id: text_asset.id.clone(),
                    title: Some("Rain Chant v2".to_string()),
                    notes_markdown: None,
                },
            }))
            .expect("update asset")
        {
            VaultReply::Mutate(VaultMutationReply::UpdateAsset { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };
        assert_eq!(updated_asset.title, "Rain Chant v2");

        // Atomic BulkUpdateAssetMetadata (tags + themes together)
        let bulk_updated = match session
            .execute(VaultRequest::Mutate(
                VaultMutation::BulkUpdateAssetMetadata {
                    input: BulkUpdateAssetMetadataInput {
                        asset_ids: vec![img_asset.id.clone(), text_asset.id.clone()],
                        tag_names: vec!["Circle Time".to_string()],
                        theme_ids: vec![theme_b.id.clone()],
                        ..Default::default()
                    },
                },
            ))
            .expect("bulk update asset metadata")
        {
            VaultReply::Mutate(VaultMutationReply::BulkUpdateAssetMetadata { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };
        assert_eq!(bulk_updated.len(), 2);
        assert!(bulk_updated
            .iter()
            .all(|a| a.theme_ids.contains(&theme_b.id) && a.tags.iter().any(|t| t.name == "Circle Time")));

        // Atomic rollback check via VaultSession
        let bulk_err = session.execute(VaultRequest::Mutate(
            VaultMutation::BulkUpdateAssetMetadata {
                input: BulkUpdateAssetMetadataInput {
                    asset_ids: vec![text_asset.id.clone()],
                    tag_names: vec!["ShouldRollback".to_string()],
                    theme_ids: vec!["missing-theme-id".to_string()],
                    ..Default::default()
                },
            },
        ));
        assert!(bulk_err.is_err());

        // SetAssetThemes, AttachTagToAsset, DetachTagFromAsset
        let asset_themed = match session
            .execute(VaultRequest::Mutate(VaultMutation::SetAssetThemes {
                asset_id: text_asset.id.clone(),
                theme_ids: vec![theme_a.id.clone()],
            }))
            .expect("set asset themes")
        {
            VaultReply::Mutate(VaultMutationReply::SetAssetThemes { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };
        assert_eq!(asset_themed.theme_ids, vec![theme_a.id.clone()]);

        let asset_tagged = match session
            .execute(VaultRequest::Mutate(VaultMutation::AttachTagToAsset {
                asset_id: text_asset.id.clone(),
                name: "Warmup".to_string(),
            }))
            .expect("attach tag to asset")
        {
            VaultReply::Mutate(VaultMutationReply::AttachTagToAsset { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };
        let warmup_id = asset_tagged
            .tags
            .iter()
            .find(|t| t.name == "Warmup")
            .unwrap()
            .id
            .clone();
        let _ = session
            .execute(VaultRequest::Mutate(VaultMutation::DetachTagFromAsset {
                asset_id: text_asset.id.clone(),
                tag_id: warmup_id,
            }))
            .expect("detach tag from asset");

        // Link, SetLessonCoverAsset, ListAssetLessons, CreateLessonFromAssets, Unlink
        let _ = session
            .execute(VaultRequest::Mutate(VaultMutation::LinkAssetsToLesson {
                lesson_id: lesson.summary.id.clone(),
                asset_ids: vec![text_asset.id.clone()],
            }))
            .expect("link asset");
        let covered = match session
            .execute(VaultRequest::Mutate(VaultMutation::SetLessonCoverAsset {
                lesson_id: lesson.summary.id.clone(),
                asset_id: Some(img_asset.id.clone()),
            }))
            .expect("set cover")
        {
            VaultReply::Mutate(VaultMutationReply::SetLessonCoverAsset { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };
        assert_eq!(covered.summary.cover_asset_id.as_deref(), Some(img_asset.id.as_str()));

        let asset_lessons = match session
            .execute(VaultRequest::Query(VaultQuery::ListAssetLessons {
                asset_id: img_asset.id.clone(),
            }))
            .expect("list asset lessons")
        {
            VaultReply::Query(VaultQueryReply::ListAssetLessons { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };
        assert_eq!(asset_lessons.len(), 1);

        let from_assets = match session
            .execute(VaultRequest::Mutate(
                VaultMutation::CreateLessonFromAssets {
                    input: CreateLessonFromAssetsInput {
                        asset_ids: vec![img_asset.id.clone()],
                        asset_group_ids: vec![],
                        theme_ids: None,
                    },
                },
            ))
            .expect("create lesson from assets")
        {
            VaultReply::Mutate(VaultMutationReply::CreateLessonFromAssets { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };
        assert_eq!(from_assets.assets.len(), 1);

        // Queries: ListTags, ListScopedAssetTags, ListLessons, GetLesson, ListAssets
        let all_tags = match session
            .execute(VaultRequest::Query(VaultQuery::ListTags))
            .expect("list tags")
        {
            VaultReply::Query(VaultQueryReply::ListTags { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };
        assert!(!all_tags.iter().any(|t| t.name == "ShouldRollback"));

        let scoped_tags = match session
            .execute(VaultRequest::Query(VaultQuery::ListScopedAssetTags {
                filter: NavSelection::All,
            }))
            .expect("list scoped asset tags")
        {
            VaultReply::Query(VaultQueryReply::ListScopedAssetTags { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };
        assert!(scoped_tags.iter().any(|t| t.name == "Circle Time"));

        let listed_lessons = match session
            .execute(VaultRequest::Query(VaultQuery::ListLessons {
                input: ListLessonsInput::default(),
            }))
            .expect("list lessons")
        {
            VaultReply::Query(VaultQueryReply::ListLessons { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };
        assert_eq!(listed_lessons.len(), 2);

        let fetched_lesson = match session
            .execute(VaultRequest::Query(VaultQuery::GetLesson {
                id: lesson.summary.id.clone(),
            }))
            .expect("get lesson")
        {
            VaultReply::Query(VaultQueryReply::GetLesson { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };
        assert_eq!(fetched_lesson.summary.id, lesson.summary.id);

        let listed_assets = match session
            .execute(VaultRequest::Query(VaultQuery::ListAssets {
                input: ListAssetsInput {
                    kind: Some(AssetFilterKind::Image),
                    ..Default::default()
                },
            }))
            .expect("list assets")
        {
            VaultReply::Query(VaultQueryReply::ListAssets { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };
        assert_eq!(listed_assets.len(), 1);

        // Bundle: EstimateBundleSize + ExportBundleZip (using export_dir & pinned date!)
        let estimate = match session
            .execute(VaultRequest::Query(VaultQuery::EstimateBundleSize {
                lesson_ids: vec![lesson.summary.id.clone()],
            }))
            .expect("estimate bundle")
        {
            VaultReply::Query(VaultQueryReply::EstimateBundleSize { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };
        assert_eq!(estimate.asset_count, 1);
        assert!(estimate.total_bytes > 0);

        let exported = match session
            .execute(VaultRequest::Mutate(VaultMutation::ExportBundleZip {
                lesson_ids: vec![lesson.summary.id.clone()],
            }))
            .expect("export bundle")
        {
            VaultReply::Mutate(VaultMutationReply::ExportBundleZip { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };
        assert_eq!(exported.zip_filename, "Week_Prep_2026-11-30.zip");
        assert!(Path::new(&exported.zip_path).is_file());
        assert!(Path::new(&exported.zip_path).starts_with(dir.path().join("exports")));

        // Detach/Unlink/Delete void mutations
        let _ = session
            .execute(VaultRequest::Mutate(VaultMutation::DetachTagFromLesson {
                lesson_id: lesson.summary.id.clone(),
                tag_id: song_tag_id,
            }))
            .expect("detach tag from lesson");
        let _ = session
            .execute(VaultRequest::Mutate(VaultMutation::UnlinkAssetFromLesson {
                lesson_id: lesson.summary.id.clone(),
                asset_id: text_asset.id.clone(),
            }))
            .expect("unlink asset");
        let _ = session
            .execute(VaultRequest::Mutate(VaultMutation::DeleteProp {
                id: prop1.id.clone(),
            }))
            .expect("delete prop");

        // ADR-0003: DeleteLesson leaves Assets intact and trashes zero paths
        let trash_before_delete_lesson = trash.trashed_paths().len();
        let del_lesson = session
            .execute(VaultRequest::Mutate(VaultMutation::DeleteLesson {
                id: from_assets.summary.id.clone(),
            }))
            .expect("delete lesson");
        assert_eq!(
            del_lesson,
            VaultReply::Mutate(VaultMutationReply::DeleteLesson { data: () })
        );
        assert_eq!(trash.trashed_paths().len(), trash_before_delete_lesson);

        // DeleteAsset trashes real Vault file via FakeTrashAdapter
        let del_asset = session
            .execute(VaultRequest::Mutate(VaultMutation::DeleteAsset {
                asset_id: img_asset.id.clone(),
            }))
            .expect("delete asset");
        assert_eq!(
            del_asset,
            VaultReply::Mutate(VaultMutationReply::DeleteAsset { data: () })
        );
        assert_eq!(trash.trashed_paths().len(), trash_before_delete_lesson + 1);

        let del_theme = session
            .execute(VaultRequest::Mutate(VaultMutation::DeleteTheme {
                id: theme_b.id.clone(),
            }))
            .expect("delete theme");
        assert_eq!(
            del_theme,
            VaultReply::Mutate(VaultMutationReply::DeleteTheme { data: () })
        );
    }

    #[test]
    fn vault_request_and_reply_round_trip_camel_case_json_with_void_null_and_defaults() {
        // Session Startup request & Missing reply use camelCase missingPath
        let startup_req: VaultRequest =
            serde_json::from_str(r#"{"channel":"session","payload":{"op":"startup"}}"#)
                .expect("deserialize startup");
        assert_eq!(startup_req, VaultRequest::Session(VaultSessionCmd::Startup));

        let missing_reply = VaultReply::Session(VaultSessionReply::Startup {
            data: StartupVaultState::Missing {
                missing_path: "/tmp/gone".to_string(),
            },
        });
        let missing_json = serde_json::to_value(&missing_reply).expect("serialize missing");
        assert_eq!(
            missing_json,
            serde_json::json!({
                "channel": "session",
                "payload": {
                    "op": "startup",
                    "data": {
                        "status": "missing",
                        "missingPath": "/tmp/gone"
                    }
                }
            })
        );
        assert_eq!(
            serde_json::from_value::<VaultReply>(missing_json).expect("roundtrip missing"),
            missing_reply
        );

        // Query ListLessons with omitted optional input & ListAssetLessons with camelCase assetId
        let list_lessons_default: VaultRequest =
            serde_json::from_str(r#"{"channel":"query","payload":{"op":"listLessons"}}"#)
                .expect("listLessons default");
        assert_eq!(
            list_lessons_default,
            VaultRequest::Query(VaultQuery::ListLessons {
                input: ListLessonsInput::default(),
            })
        );

        let list_asset_lessons: VaultRequest = serde_json::from_str(
            r#"{"channel":"query","payload":{"op":"listAssetLessons","assetId":"a-1"}}"#,
        )
        .expect("listAssetLessons");
        assert_eq!(
            list_asset_lessons,
            VaultRequest::Query(VaultQuery::ListAssetLessons {
                asset_id: "a-1".to_string(),
            })
        );

        // Mutate SetLessonCoverAsset with omitted assetId defaults to None
        let clear_cover: VaultRequest = serde_json::from_str(
            r#"{"channel":"mutate","payload":{"op":"setLessonCoverAsset","lessonId":"l-1"}}"#,
        )
        .expect("setLessonCoverAsset omitted");
        assert_eq!(
            clear_cover,
            VaultRequest::Mutate(VaultMutation::SetLessonCoverAsset {
                lesson_id: "l-1".to_string(),
                asset_id: None,
            })
        );

        // Void mutation reply carries explicit data: null
        let void_reply = VaultReply::Mutate(VaultMutationReply::DeleteTheme { data: () });
        let void_json = serde_json::to_value(&void_reply).expect("serialize void");
        assert_eq!(
            void_json,
            serde_json::json!({
                "channel": "mutate",
                "payload": {
                    "op": "deleteTheme",
                    "data": null
                }
            })
        );
        assert_eq!(
            serde_json::from_value::<VaultReply>(void_json).expect("roundtrip void"),
            void_reply
        );

        // Hydrated DTOs serialize camelCase keys (including flattened LessonDetail)
        let dir = TempDir::new().expect("temp dir");
        let (session, _, _) = open_fresh_vault(&dir, "JsonVault");

        let theme_reply = session
            .execute(VaultRequest::Mutate(VaultMutation::CreateTheme {
                input: CreateThemeInput {
                    name: "Shapes".to_string(),
                    icon: "shapes".to_string(),
                    color: "teal".to_string(),
                },
            }))
            .expect("create theme");
        let theme_json = serde_json::to_value(&theme_reply).expect("serialize theme");
        assert!(theme_json["payload"]["data"].get("sortOrder").is_some());
        assert!(theme_json["payload"]["data"].get("lessonCount").is_some());
        assert!(theme_json["payload"]["data"].get("assetCount").is_some());
        assert!(theme_json["payload"]["data"].get("sort_order").is_none());

        let lesson_reply = session
            .execute(VaultRequest::Mutate(VaultMutation::CreateLesson {
                input: CreateLessonInput {
                    title: "Shapes".to_string(),
                    theme_ids: vec![],
                },
            }))
            .expect("create lesson");
        let lesson_id = match &lesson_reply {
            VaultReply::Mutate(VaultMutationReply::CreateLesson { data }) => {
                data.summary.id.clone()
            }
            other => panic!("unexpected: {other:?}"),
        };
        let lesson_json = serde_json::to_value(&lesson_reply).expect("serialize lesson reply");
        let data = &lesson_json["payload"]["data"];
        assert_eq!(data["title"], serde_json::json!("Shapes"));
        assert!(data.get("aimsMarkdown").is_some());
        assert!(data.get("coverAssetId").is_some());
        assert!(data.get("themeIds").is_some());
        assert!(data.get("createdAt").is_some());
        assert!(data.get("updatedAt").is_some());
        assert!(data.get("props").is_some());
        assert!(data.get("assets").is_some());
        assert!(data.get("aims_markdown").is_none());
        assert!(data.get("summary").is_none());

        let prop_reply = session
            .execute(VaultRequest::Mutate(VaultMutation::AddProp {
                lesson_id: lesson_id.clone(),
                label: "Blocks".to_string(),
            }))
            .expect("add prop");
        let prop_json = serde_json::to_value(&prop_reply).expect("serialize prop");
        assert!(prop_json["payload"]["data"].get("lessonId").is_some());
        assert!(prop_json["payload"]["data"].get("sortOrder").is_some());
        assert!(prop_json["payload"]["data"].get("lesson_id").is_none());

        let asset_reply = session
            .execute(VaultRequest::Mutate(VaultMutation::CreateTextAsset {
                input: CreateTextAssetInput {
                    title: "Shape Song".to_string(),
                    lesson_id: Some(lesson_id.clone()),
                    ..Default::default()
                },
            }))
            .expect("create text asset");
        let asset_json = serde_json::to_value(&asset_reply).expect("serialize asset");
        assert!(asset_json["payload"]["data"].get("notesMarkdown").is_some());
        assert!(asset_json["payload"]["data"].get("mimeType").is_some());
        assert!(asset_json["payload"]["data"].get("sizeBytes").is_some());
        assert_eq!(asset_json["payload"]["data"]["isMissing"], serde_json::json!(false));
        assert!(asset_json["payload"]["data"].get("is_missing").is_none());

        let est_reply = session
            .execute(VaultRequest::Query(VaultQuery::EstimateBundleSize {
                lesson_ids: vec![lesson_id.clone()],
            }))
            .expect("estimate");
        let est_json = serde_json::to_value(&est_reply).expect("serialize estimate");
        assert!(est_json["payload"]["data"].get("totalBytes").is_some());
        assert!(est_json["payload"]["data"].get("assetCount").is_some());
        assert!(est_json["payload"]["data"].get("missingAssets").is_some());

        let exp_reply = session
            .execute(VaultRequest::Mutate(VaultMutation::ExportBundleZip {
                lesson_ids: vec![lesson_id],
            }))
            .expect("export");
        let exp_json = serde_json::to_value(&exp_reply).expect("serialize export");
        assert!(exp_json["payload"]["data"].get("zipPath").is_some());
        assert!(exp_json["payload"]["data"].get("zipFilename").is_some());
        assert!(exp_json["payload"]["data"].get("lessonCount").is_some());
        assert!(exp_json["payload"]["data"].get("zip_path").is_none());
    }

    fn execute_snapshot(session: &VaultSession, input: VaultSnapshotInput) -> VaultSnapshot {
        match session
            .execute(VaultRequest::Query(VaultQuery::GetVaultSnapshot { input }))
            .expect("get_vault_snapshot")
        {
            VaultReply::Query(VaultQueryReply::GetVaultSnapshot { data }) => data,
            other => panic!("expected GetVaultSnapshot reply, got: {other:?}"),
        }
    }

    #[test]
    fn get_vault_snapshot_returns_exact_counts_and_filtered_collections() {
        let dir = TempDir::new().expect("temp dir");
        let (session, _, _) = open_fresh_vault(&dir, "SnapshotVault");

        let weather = match session
            .execute(VaultRequest::Mutate(VaultMutation::CreateTheme {
                input: CreateThemeInput {
                    name: "Weather".to_string(),
                    icon: "cloud".to_string(),
                    color: "sky".to_string(),
                },
            }))
            .expect("create weather")
        {
            VaultReply::Mutate(VaultMutationReply::CreateTheme { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };
        let music = match session
            .execute(VaultRequest::Mutate(VaultMutation::CreateTheme {
                input: CreateThemeInput {
                    name: "Music".to_string(),
                    icon: "music".to_string(),
                    color: "violet".to_string(),
                },
            }))
            .expect("create music")
        {
            VaultReply::Mutate(VaultMutationReply::CreateTheme { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };

        let rain_lesson = match session
            .execute(VaultRequest::Mutate(VaultMutation::CreateLesson {
                input: CreateLessonInput {
                    title: "Rainstorm Song".to_string(),
                    theme_ids: vec![weather.id.clone()],
                },
            }))
            .expect("create rain lesson")
        {
            VaultReply::Mutate(VaultMutationReply::CreateLesson { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };
        session
            .execute(VaultRequest::Mutate(VaultMutation::AttachTagToLesson {
                lesson_id: rain_lesson.summary.id.clone(),
                name: "Songs".to_string(),
            }))
            .expect("attach tag to rain lesson");

        session
            .execute(VaultRequest::Mutate(VaultMutation::CreateLesson {
                input: CreateLessonInput {
                    title: "Drum Circle".to_string(),
                    theme_ids: vec![music.id.clone()],
                },
            }))
            .expect("create drum lesson");

        let weather_asset = match session
            .execute(VaultRequest::Mutate(VaultMutation::CreateTextAsset {
                input: CreateTextAssetInput {
                    title: "Rain Chant".to_string(),
                    theme_ids: Some(vec![weather.id.clone()]),
                    tag_names: vec!["Warmup".to_string()],
                    lesson_id: Some(rain_lesson.summary.id.clone()),
                    ..Default::default()
                },
            }))
            .expect("create weather asset")
        {
            VaultReply::Mutate(VaultMutationReply::CreateTextAsset { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };
        session
            .execute(VaultRequest::Mutate(VaultMutation::CreateTextAsset {
                input: CreateTextAssetInput {
                    title: "Drum Notes".to_string(),
                    theme_ids: Some(vec![music.id.clone()]),
                    tag_names: vec!["Rhythm".to_string()],
                    ..Default::default()
                },
            }))
            .expect("create music asset");

        let snapshot = execute_snapshot(
            &session,
            VaultSnapshotInput {
                nav_selection: NavSelection::Theme {
                    theme_id: weather.id.clone(),
                },
                asset_filter_kind: Some(AssetFilterKind::Text),
                ..Default::default()
            },
        );

        assert_eq!(snapshot.vault.name, "SnapshotVault");
        assert_eq!(snapshot.vault.theme_count, 2);
        assert_eq!(snapshot.vault.lesson_count, 2);
        assert_eq!(snapshot.vault.asset_count, 2);
        assert_eq!(
            snapshot.effective_nav_selection,
            NavSelection::Theme {
                theme_id: weather.id.clone()
            }
        );
        assert_eq!(snapshot.effective_active_tag_id, None);
        assert!(snapshot.effective_asset_filter_tag_ids.is_empty());
        assert_eq!(snapshot.themes.len(), 2);
        assert_eq!(snapshot.tags.len(), 3);
        assert_eq!(
            snapshot
                .scoped_asset_tags
                .iter()
                .map(|t| t.name.as_str())
                .collect::<Vec<_>>(),
            vec!["Warmup"]
        );
        assert_eq!(
            snapshot
                .lessons
                .iter()
                .map(|l| l.id.as_str())
                .collect::<Vec<_>>(),
            vec![rain_lesson.summary.id.as_str()]
        );
        assert_eq!(
            snapshot
                .assets
                .iter()
                .map(|a| a.id.as_str())
                .collect::<Vec<_>>(),
            vec![weather_asset.id.as_str()]
        );
        assert!(snapshot.active_lesson.is_none());
        assert!(snapshot.inspected_asset.is_none());
        assert!(snapshot.inspected_asset_lessons.is_empty());
        assert!(snapshot.bundle_items.is_empty());
        assert_eq!(snapshot.bundle_estimate.total_bytes, 0);
        assert_eq!(snapshot.bundle_estimate.asset_count, 0);
        assert!(snapshot.bundle_estimate.missing_assets.is_empty());
    }

    #[test]
    fn get_vault_snapshot_normalizes_stale_theme_and_tag_filters_in_single_pass() {
        let dir = TempDir::new().expect("temp dir");
        let (session, _, _) = open_fresh_vault(&dir, "NormalizeVault");

        let weather = match session
            .execute(VaultRequest::Mutate(VaultMutation::CreateTheme {
                input: CreateThemeInput {
                    name: "Weather".to_string(),
                    icon: "cloud".to_string(),
                    color: "sky".to_string(),
                },
            }))
            .expect("create weather")
        {
            VaultReply::Mutate(VaultMutationReply::CreateTheme { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };

        let lesson = match session
            .execute(VaultRequest::Mutate(VaultMutation::CreateLesson {
                input: CreateLessonInput {
                    title: "Sunny Day".to_string(),
                    theme_ids: vec![weather.id.clone()],
                },
            }))
            .expect("create lesson")
        {
            VaultReply::Mutate(VaultMutationReply::CreateLesson { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };
        let asset = match session
            .execute(VaultRequest::Mutate(VaultMutation::CreateTextAsset {
                input: CreateTextAssetInput {
                    title: "Sun Poem".to_string(),
                    tag_names: vec!["Warmup".to_string(), "Circle".to_string()],
                    ..Default::default()
                },
            }))
            .expect("create asset")
        {
            VaultReply::Mutate(VaultMutationReply::CreateTextAsset { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };

        let warmup_id = asset
            .tags
            .iter()
            .find(|t| t.name == "Warmup")
            .expect("Warmup tag")
            .id
            .clone();
        let circle_id = asset
            .tags
            .iter()
            .find(|t| t.name == "Circle")
            .expect("Circle tag")
            .id
            .clone();

        // Delete the Theme and query with stale Theme navSelection, stale activeTagId,
        // and mixed stale + duplicate assetFilterTagIds.
        session
            .execute(VaultRequest::Mutate(VaultMutation::DeleteTheme {
                id: weather.id.clone(),
            }))
            .expect("delete weather");

        let snapshot = execute_snapshot(
            &session,
            VaultSnapshotInput {
                nav_selection: NavSelection::Theme {
                    theme_id: weather.id.clone(),
                },
                active_tag_id: Some("deleted-tag-id".to_string()),
                asset_filter_tag_ids: vec![
                    "deleted-tag-a".to_string(),
                    circle_id.clone(),
                    warmup_id.clone(),
                    circle_id.clone(),
                    "deleted-tag-b".to_string(),
                ],
                ..Default::default()
            },
        );

        assert_eq!(snapshot.effective_nav_selection, NavSelection::All);
        assert_eq!(snapshot.effective_active_tag_id, None);
        assert_eq!(
            snapshot.effective_asset_filter_tag_ids,
            vec![circle_id.clone(), warmup_id.clone()]
        );
        // Queries executed using the normalized filters so lessons & assets are returned
        assert_eq!(
            snapshot
                .lessons
                .iter()
                .map(|l| l.id.as_str())
                .collect::<Vec<_>>(),
            vec![lesson.summary.id.as_str()]
        );
        assert_eq!(
            snapshot
                .assets
                .iter()
                .map(|a| a.id.as_str())
                .collect::<Vec<_>>(),
            vec![asset.id.as_str()]
        );
        assert_eq!(snapshot.scoped_asset_tags.len(), 2);
    }

    #[test]
    fn get_vault_snapshot_resolves_active_lesson_and_filtered_out_inspected_asset_and_handles_missing_ids() {
        let dir = TempDir::new().expect("temp dir");
        let (session, _, root) = open_fresh_vault(&dir, "FocusVault");

        let weather = match session
            .execute(VaultRequest::Mutate(VaultMutation::CreateTheme {
                input: CreateThemeInput {
                    name: "Weather".to_string(),
                    icon: "cloud".to_string(),
                    color: "sky".to_string(),
                },
            }))
            .expect("create weather")
        {
            VaultReply::Mutate(VaultMutationReply::CreateTheme { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };
        let music = match session
            .execute(VaultRequest::Mutate(VaultMutation::CreateTheme {
                input: CreateThemeInput {
                    name: "Music".to_string(),
                    icon: "music".to_string(),
                    color: "violet".to_string(),
                },
            }))
            .expect("create music")
        {
            VaultReply::Mutate(VaultMutationReply::CreateTheme { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };

        let lesson = match session
            .execute(VaultRequest::Mutate(VaultMutation::CreateLesson {
                input: CreateLessonInput {
                    title: "Rainstorm".to_string(),
                    theme_ids: vec![weather.id.clone()],
                },
            }))
            .expect("create lesson")
        {
            VaultReply::Mutate(VaultMutationReply::CreateLesson { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };

        let src_file = dir.path().join("poster.pdf");
        fs::write(&src_file, b"%PDF-1.4 weather poster").expect("write fixture");
        let imported = match session
            .execute(VaultRequest::Mutate(VaultMutation::ImportFileAssets {
                input: ImportFileAssetsInput {
                    source_paths: vec![src_file.to_string_lossy().into_owned()],
                    lesson_id: Some(lesson.summary.id.clone()),
                    group_id: None,
                    theme_ids: vec![weather.id.clone()],
                    tag_names: vec![],
                    move_originals: false,
                },
            }))
            .expect("import pdf")
        {
            VaultReply::Mutate(VaultMutationReply::ImportFileAssets { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };
        let asset = &imported.assets[0];

        // Delete the canonical file on disk so hydrated `is_missing` becomes true.
        let canonical = Path::new(&root).join(asset.relative_path.as_ref().expect("rel path"));
        fs::remove_file(&canonical).expect("unlink asset file");

        // Filter grid strictly to `music` theme + `Text` kind so `asset` is excluded from `assets`,
        // yet `inspected_asset` must still hydrate it and return its linked `inspected_asset_lessons`.
        let snapshot = execute_snapshot(
            &session,
            VaultSnapshotInput {
                nav_selection: NavSelection::Theme {
                    theme_id: music.id.clone(),
                },
                asset_filter_kind: Some(AssetFilterKind::Text),
                active_lesson_id: Some(lesson.summary.id.clone()),
                inspected_asset_id: Some(asset.id.clone()),
                ..Default::default()
            },
        );

        assert!(snapshot.assets.is_empty());
        let active = snapshot.active_lesson.expect("active lesson resolved");
        assert_eq!(active.summary.id, lesson.summary.id);
        assert_eq!(active.assets.len(), 1);
        assert!(active.assets[0].is_missing);

        let inspected = snapshot.inspected_asset.expect("inspected asset resolved");
        assert_eq!(inspected.id, asset.id);
        assert!(inspected.is_missing);
        assert_eq!(
            snapshot
                .inspected_asset_lessons
                .iter()
                .map(|l| l.id.as_str())
                .collect::<Vec<_>>(),
            vec![lesson.summary.id.as_str()]
        );

        // Missing active_lesson_id and inspected_asset_id resolve cleanly to None / empty vec.
        let missing_snapshot = execute_snapshot(
            &session,
            VaultSnapshotInput {
                active_lesson_id: Some("missing-lesson-id".to_string()),
                inspected_asset_id: Some("missing-asset-id".to_string()),
                ..Default::default()
            },
        );
        assert!(missing_snapshot.active_lesson.is_none());
        assert!(missing_snapshot.inspected_asset.is_none());
        assert!(missing_snapshot.inspected_asset_lessons.is_empty());
    }

    #[test]
    fn get_vault_snapshot_reconciles_bundle_items_in_user_order_and_computes_estimate() {
        let dir = TempDir::new().expect("temp dir");
        let (session, _, root) = open_fresh_vault(&dir, "BundleSnapshotVault");

        let first = match session
            .execute(VaultRequest::Mutate(VaultMutation::CreateLesson {
                input: CreateLessonInput {
                    title: "Alpha Lesson".to_string(),
                    theme_ids: vec![],
                },
            }))
            .expect("create first")
        {
            VaultReply::Mutate(VaultMutationReply::CreateLesson { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };
        let second = match session
            .execute(VaultRequest::Mutate(VaultMutation::CreateLesson {
                input: CreateLessonInput {
                    title: "Beta Lesson".to_string(),
                    theme_ids: vec![],
                },
            }))
            .expect("create second")
        {
            VaultReply::Mutate(VaultMutationReply::CreateLesson { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };
        let doomed = match session
            .execute(VaultRequest::Mutate(VaultMutation::CreateLesson {
                input: CreateLessonInput {
                    title: "Doomed Lesson".to_string(),
                    theme_ids: vec![],
                },
            }))
            .expect("create doomed")
        {
            VaultReply::Mutate(VaultMutationReply::CreateLesson { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };

        let present_src = dir.path().join("track.mp3");
        fs::write(&present_src, vec![0u8; 4096]).expect("write mp3");
        let missing_src = dir.path().join("lost.pdf");
        fs::write(&missing_src, b"%PDF-1.4 missing").expect("write pdf");

        session
            .execute(VaultRequest::Mutate(VaultMutation::ImportFileAssets {
                input: ImportFileAssetsInput {
                    source_paths: vec![present_src.to_string_lossy().into_owned()],
                    lesson_id: Some(second.summary.id.clone()),
                    group_id: None,
                    theme_ids: vec![],
                    tag_names: vec![],
                    move_originals: false,
                },
            }))
            .expect("import present");
        let missing_import = match session
            .execute(VaultRequest::Mutate(VaultMutation::ImportFileAssets {
                input: ImportFileAssetsInput {
                    source_paths: vec![missing_src.to_string_lossy().into_owned()],
                    lesson_id: Some(first.summary.id.clone()),
                    group_id: None,
                    theme_ids: vec![],
                    tag_names: vec![],
                    move_originals: false,
                },
            }))
            .expect("import missing")
        {
            VaultReply::Mutate(VaultMutationReply::ImportFileAssets { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };
        let missing_asset = &missing_import.assets[0];
        fs::remove_file(
            Path::new(&root).join(missing_asset.relative_path.as_ref().expect("rel path")),
        )
        .expect("unlink missing asset");

        // Delete the third lesson so its ID becomes stale in bundleLessonIds.
        session
            .execute(VaultRequest::Mutate(VaultMutation::DeleteLesson {
                id: doomed.summary.id.clone(),
            }))
            .expect("delete doomed");

        // Request bundle in reverse user order with duplicates and deleted IDs.
        let snapshot = execute_snapshot(
            &session,
            VaultSnapshotInput {
                bundle_lesson_ids: vec![
                    doomed.summary.id.clone(),
                    second.summary.id.clone(),
                    first.summary.id.clone(),
                    second.summary.id.clone(),
                    "nonexistent-lesson".to_string(),
                ],
                ..Default::default()
            },
        );

        assert_eq!(
            snapshot
                .bundle_items
                .iter()
                .map(|l| l.id.as_str())
                .collect::<Vec<_>>(),
            vec![second.summary.id.as_str(), first.summary.id.as_str()]
        );

        // Matches direct estimate_bundle_size on the surviving ordered IDs.
        let expected_estimate = match session
            .execute(VaultRequest::Query(VaultQuery::EstimateBundleSize {
                lesson_ids: vec![second.summary.id.clone(), first.summary.id.clone()],
            }))
            .expect("estimate")
        {
            VaultReply::Query(VaultQueryReply::EstimateBundleSize { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };
        assert_eq!(snapshot.bundle_estimate, expected_estimate);
        assert_eq!(snapshot.bundle_estimate.asset_count, 1);
        assert_eq!(snapshot.bundle_estimate.missing_assets.len(), 1);
        assert_eq!(
            snapshot.bundle_estimate.missing_assets[0].asset_id,
            missing_asset.id
        );

        // When all requested bundle IDs are deleted, returns empty items and zeroed estimate.
        let empty_bundle = execute_snapshot(
            &session,
            VaultSnapshotInput {
                bundle_lesson_ids: vec![doomed.summary.id, "also-missing".to_string()],
                ..Default::default()
            },
        );
        assert!(empty_bundle.bundle_items.is_empty());
        assert_eq!(empty_bundle.bundle_estimate.total_bytes, 0);
        assert_eq!(empty_bundle.bundle_estimate.asset_count, 0);
        assert!(empty_bundle.bundle_estimate.missing_assets.is_empty());
    }

    #[test]
    fn get_vault_snapshot_camel_case_json_roundtrip() {
        // Minimal request omitting optional `input` deserializes with defaults.
        let minimal_req: VaultRequest = serde_json::from_value(serde_json::json!({
            "channel": "query",
            "payload": { "op": "getVaultSnapshot" }
        }))
        .expect("deserialize minimal getVaultSnapshot request");
        assert_eq!(
            minimal_req,
            VaultRequest::Query(VaultQuery::GetVaultSnapshot {
                input: VaultSnapshotInput::default(),
            })
        );

        // Partial input omitting optional fields deserializes cleanly.
        let partial_req: VaultRequest = serde_json::from_value(serde_json::json!({
            "channel": "query",
            "payload": {
                "op": "getVaultSnapshot",
                "input": {
                    "navSelection": { "kind": "unassigned" },
                    "assetUnusedOnly": true,
                    "bundleLessonIds": ["l-1"]
                }
            }
        }))
        .expect("deserialize partial getVaultSnapshot request");
        assert_eq!(
            partial_req,
            VaultRequest::Query(VaultQuery::GetVaultSnapshot {
                input: VaultSnapshotInput {
                    nav_selection: NavSelection::Unassigned,
                    asset_unused_only: true,
                    bundle_lesson_ids: vec!["l-1".to_string()],
                    ..Default::default()
                },
            })
        );

        // Full reply serializes camelCase keys and round-trips cleanly.
        let dir = TempDir::new().expect("temp dir");
        let (session, _, _) = open_fresh_vault(&dir, "JsonSnapshotVault");
        let reply = session
            .execute(VaultRequest::Query(VaultQuery::GetVaultSnapshot {
                input: VaultSnapshotInput::default(),
            }))
            .expect("execute getVaultSnapshot");
        let json = serde_json::to_value(&reply).expect("serialize snapshot reply");
        assert_eq!(json["channel"], serde_json::json!("query"));
        assert_eq!(json["payload"]["op"], serde_json::json!("getVaultSnapshot"));
        let data = &json["payload"]["data"];
        for key in [
            "vault",
            "effectiveNavSelection",
            "effectiveActiveTagId",
            "effectiveAssetFilterTagIds",
            "themes",
            "tags",
            "scopedAssetTags",
            "lessons",
            "assets",
            "activeLesson",
            "inspectedAsset",
            "inspectedAssetLessons",
            "bundleItems",
            "bundleEstimate",
        ] {
            assert!(data.get(key).is_some(), "missing camelCase key `{key}`");
        }
        for bad_key in [
            "effective_nav_selection",
            "effective_active_tag_id",
            "effective_asset_filter_tag_ids",
            "scoped_asset_tags",
            "active_lesson",
            "inspected_asset",
            "inspected_asset_lessons",
            "bundle_items",
            "bundle_estimate",
        ] {
            assert!(
                data.get(bad_key).is_none(),
                "unexpected snake_case key `{bad_key}`"
            );
        }

        let roundtripped: VaultReply =
            serde_json::from_value(json).expect("roundtrip VaultReply::GetVaultSnapshot");
        assert_eq!(roundtripped, reply);
    }
}
