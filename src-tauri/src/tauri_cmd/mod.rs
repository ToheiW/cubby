pub mod classroom;
pub mod dock_drop;
pub mod inbox;
pub mod inbox_watcher;
pub mod modifiers;
pub mod opener;
pub mod printing;
pub mod quicklook;
pub mod share;
pub mod sync;
pub mod thumbnails;
pub mod vault_db_watcher;

use std::path::{Path, PathBuf};

use specta_typescript::{BigIntExportBehavior, Typescript};
use tauri::{AppHandle, Manager};
use tauri_specta::{collect_commands, Builder};

use crate::session::{
    StartupVaultState, VaultMutation, VaultReply, VaultRequest, VaultSession, VaultSessionReply,
};
use crate::sync_server::SyncServerManager;

pub use classroom::{
    get_classroom_avatar_path, get_classroom_photo_media_path, get_classroom_photo_path,
    get_face_enrolment_preview_data_url, get_local_image_preview_data_url,
    get_photo_activity_cover_path, get_student_avatar_path,
    resolve_classroom_avatar_path_for_session, resolve_classroom_photo_media_path_for_session,
    resolve_classroom_photo_path_for_session, resolve_face_enrolment_preview_for_session,
    resolve_photo_activity_cover_path_for_session, resolve_student_avatar_path_for_session,
    FACE_ANALYSIS_UPDATED_EVENT,
};
pub use dock_drop::{
    handle_opened_urls, take_pending_dock_drops, DockFilesDroppedPayload, PendingDockDrops,
    DOCK_FILES_DROPPED_EVENT,
};
pub use inbox::{
    open_inbox_file_in_default_app, open_inbox_folder_in_finder, reveal_inbox_file_in_finder,
};
pub use inbox_watcher::{InboxWatcher, INBOX_CHANGED_EVENT};
pub use modifiers::is_command_key_pressed;
pub use opener::{open_asset_in_default_app, reveal_asset_in_finder};
pub use printing::{
    get_printer_status, inspect_printer_preflight, list_cups_queues, list_macos_print_presets,
    list_macos_print_presets_with_auth, list_printers, prepare_print_batch, save_printers,
    submit_print_batch, PreparePrintBatchInput, PrintService, SubmitPrintBatchInput,
};
pub use quicklook::{
    close_asset_quick_look, open_asset_quick_look, open_inbox_quick_look,
    MacOsQuickLookThumbnailer, QuickLookMode,
};
pub use share::{
    copy_asset_group_to_clipboard, copy_asset_to_clipboard, copy_classroom_photos_to_clipboard,
    share_asset, share_asset_group, ShareAnchorRect, ShareOutcome, SharePayloadKind,
};
pub use sync::{
    get_local_sync_status, get_local_sync_status_for_session, list_paired_devices,
    list_paired_devices_for_session, regenerate_sync_pairing_code,
    regenerate_sync_pairing_code_for_session, revoke_paired_device,
    revoke_paired_device_for_session, set_local_sync_enabled, set_local_sync_enabled_for_session,
};
pub use thumbnails::{
    get_classroom_avatar_thumbnail, get_classroom_photo_thumbnail, get_image_asset_thumbnail,
    get_inbox_image_thumbnail, get_inbox_office_thumbnail, get_office_thumbnail, get_pdf_thumbnail,
    ThumbnailBucket, ThumbnailCache,
};
pub use vault_db_watcher::{VaultDbWatcher, VAULT_CHANGED_EVENT};

fn scope_asset_protocol(app: &AppHandle, vault_root: &Path) -> Result<(), String> {
    let scope = app.asset_protocol_scope();
    scope
        .allow_directory(vault_root, true)
        .map_err(|e| format!("Failed to scope asset protocol: {e}"))?;
    scope
        .forbid_directory(
            vault_root.join("classroom_photos").join("enrolments"),
            true,
        )
        .map_err(|e| format!("Failed to forbid biometric enrolments in asset protocol: {e}"))
}

pub fn execute_vault_request(
    session: &VaultSession,
    cache: &ThumbnailCache,
    request: VaultRequest,
) -> Result<VaultReply, String> {
    let deleted_cache_ids = match &request {
        VaultRequest::Mutate(VaultMutation::DeleteAsset { asset_id }) => vec![asset_id.clone()],
        VaultRequest::Mutate(VaultMutation::ReplaceAssetFile { input }) => {
            vec![input.asset_id.clone()]
        }
        VaultRequest::Mutate(VaultMutation::DeleteAssetGroup {
            group_id,
            delete_assets: true,
        }) => session
            .list_asset_group_member_ids(group_id)
            .unwrap_or_default(),
        VaultRequest::Mutate(VaultMutation::DeleteClassroomPhotos { photo_ids }) => photo_ids
            .iter()
            .map(|id| format!("photo-{id}"))
            .collect(),
        VaultRequest::Mutate(VaultMutation::ClearPhotoActivityCover { activity_id }) => {
            vec![format!("cover-{activity_id}")]
        }
        _ => Vec::new(),
    };

    let reply = session.execute(request).map_err(|e| e.to_string())?;

    if !deleted_cache_ids.is_empty() {
        cache.remove_for_assets(&deleted_cache_ids);
    }

    Ok(reply)
}

enum VaultRootTransition<'a> {
    Activated(&'a Path),
    Deactivated,
    Unchanged,
}

fn vault_root_transition(reply: &VaultReply) -> VaultRootTransition<'_> {
    match reply {
        VaultReply::Session(
            VaultSessionReply::Startup {
                data: StartupVaultState::Opened { vault },
            }
            | VaultSessionReply::CreateVault { data: vault }
            | VaultSessionReply::OpenVault { data: vault },
        ) => VaultRootTransition::Activated(Path::new(&vault.path)),
        VaultReply::Session(VaultSessionReply::Startup {
            data:
                StartupVaultState::None
                | StartupVaultState::Missing { .. }
                | StartupVaultState::Error { .. },
        }) => VaultRootTransition::Deactivated,
        _ => VaultRootTransition::Unchanged,
    }
}

pub fn sync_inbox_watcher_for_reply(watcher: &InboxWatcher, reply: &VaultReply) {
    match vault_root_transition(reply) {
        VaultRootTransition::Activated(vault_root) => {
            if let Err(err) = watcher.watch_vault_inbox(vault_root) {
                eprintln!(
                    "Failed to start Inbox watcher for {}: {err}",
                    vault_root.display()
                );
            }
        }
        VaultRootTransition::Deactivated => {
            watcher.stop();
        }
        VaultRootTransition::Unchanged => {}
    }
}

pub fn sync_vault_db_watcher_for_reply(watcher: &VaultDbWatcher, reply: &VaultReply) {
    match vault_root_transition(reply) {
        VaultRootTransition::Activated(vault_root) => {
            if let Err(err) = watcher.watch_vault(vault_root) {
                eprintln!(
                    "Failed to start Vault DB watcher for {}: {err}",
                    vault_root.display()
                );
            }
        }
        VaultRootTransition::Deactivated => {
            watcher.stop();
        }
        VaultRootTransition::Unchanged => {}
    }
}

pub fn sync_server_for_reply(manager: &SyncServerManager, reply: &VaultReply) {
    match vault_root_transition(reply) {
        VaultRootTransition::Activated(vault_root) => {
            manager.on_vault_changed(Some(vault_root));
        }
        VaultRootTransition::Deactivated => {
            manager.on_vault_changed(None);
        }
        VaultRootTransition::Unchanged => {}
    }
}

pub async fn run_vault_blocking<T, F>(task: F) -> Result<T, String>
where
    T: Send + 'static,
    F: FnOnce() -> Result<T, String> + Send + 'static,
{
    tauri::async_runtime::spawn_blocking(task)
        .await
        .map_err(|e| format!("Vault background task failed: {e}"))?
}

#[tauri::command]
#[specta::specta]
pub async fn vault_execute(app: AppHandle, request: VaultRequest) -> Result<VaultReply, String> {
    let app_for_task = app.clone();
    let reply = run_vault_blocking(move || {
        let session = app_for_task.state::<VaultSession>();
        let cache = app_for_task.state::<ThumbnailCache>();
        let inbox_watcher = app_for_task.state::<InboxWatcher>();
        let db_watcher = app_for_task.state::<VaultDbWatcher>();
        let sync_server = app_for_task.state::<SyncServerManager>();
        let reply = execute_vault_request(&session, &cache, request)?;
        sync_inbox_watcher_for_reply(&inbox_watcher, &reply);
        sync_vault_db_watcher_for_reply(&db_watcher, &reply);
        sync_server_for_reply(&sync_server, &reply);
        Ok(reply)
    })
    .await?;

    if let VaultRootTransition::Activated(vault_root) = vault_root_transition(&reply) {
        scope_asset_protocol(&app, vault_root)?;
    }

    Ok(reply)
}

pub fn typescript_exporter() -> Typescript {
    Typescript::default()
        .bigint(BigIntExportBehavior::Number)
        .header("// @ts-nocheck")
}

pub fn specta_builder() -> Builder<tauri::Wry> {
    Builder::<tauri::Wry>::new()
        .commands(collect_commands![
            vault_execute,
            modifiers::is_command_key_pressed,
            opener::open_asset_in_default_app,
            opener::reveal_asset_in_finder,
            inbox::open_inbox_folder_in_finder,
            inbox::open_inbox_file_in_default_app,
            inbox::reveal_inbox_file_in_finder,
            dock_drop::take_pending_dock_drops,
            thumbnails::get_office_thumbnail,
            thumbnails::get_inbox_office_thumbnail,
            thumbnails::get_pdf_thumbnail,
            thumbnails::get_image_asset_thumbnail,
            thumbnails::get_classroom_photo_thumbnail,
            thumbnails::get_classroom_avatar_thumbnail,
            thumbnails::get_inbox_image_thumbnail,
            quicklook::open_asset_quick_look,
            quicklook::open_inbox_quick_look,
            quicklook::close_asset_quick_look,
            share::copy_asset_to_clipboard,
            share::share_asset,
            share::copy_asset_group_to_clipboard,
            share::share_asset_group,
            share::copy_classroom_photos_to_clipboard,
            printing::list_printers,
            printing::save_printers,
            printing::list_cups_queues,
            printing::list_macos_print_presets,
            printing::list_macos_print_presets_with_auth,
            printing::inspect_printer_preflight,
            printing::get_printer_status,
            printing::prepare_print_batch,
            printing::submit_print_batch,
            sync::get_local_sync_status,
            sync::set_local_sync_enabled,
            sync::regenerate_sync_pairing_code,
            sync::list_paired_devices,
            sync::revoke_paired_device,
            classroom::get_student_avatar_path,
            classroom::get_classroom_avatar_path,
            classroom::get_classroom_photo_path,
            classroom::get_photo_activity_cover_path,
            classroom::get_classroom_photo_media_path,
            classroom::get_face_enrolment_preview_data_url,
            classroom::get_local_image_preview_data_url,
        ])
        .typ::<dock_drop::DockFilesDroppedPayload>()
}

pub fn bindings_path() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../src/lib/bindings.ts")
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    fn normalize_newlines(raw: &str) -> String {
        raw.replace("\r\n", "\n")
    }

    #[test]
    fn typescript_bindings_are_up_to_date() {
        let generated = specta_builder()
            .export_str(typescript_exporter())
            .expect("export TypeScript bindings");
        let path = bindings_path();
        let checked_in = fs::read_to_string(&path).unwrap_or_else(|err| {
            panic!(
                "Failed to read checked-in TypeScript bindings at {}: {err}. \
                 Regenerate them with: cargo test --manifest-path src-tauri/Cargo.toml regenerate_typescript_bindings -- --ignored",
                path.display()
            )
        });

        assert_eq!(
            normalize_newlines(&checked_in),
            normalize_newlines(&generated),
            "Checked-in {} is out of date with Rust tauri-specta bindings. \
             Regenerate with: cargo test --manifest-path src-tauri/Cargo.toml regenerate_typescript_bindings -- --ignored",
            path.display()
        );
    }

    #[test]
    #[ignore]
    fn regenerate_typescript_bindings() {
        let generated = specta_builder()
            .export_str(typescript_exporter())
            .expect("export TypeScript bindings");
        let path = bindings_path();
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).expect("create bindings parent dir");
        }
        fs::write(&path, normalize_newlines(&generated)).expect("write bindings.ts");
    }

    #[test]
    fn execute_vault_request_prunes_thumbnails_on_asset_and_group_delete_only() {
        use std::sync::Arc;
        use tempfile::TempDir;

        use crate::session::{
            VaultMutation, VaultMutationReply, VaultSessionCmd,
        };
        use crate::tauri_cmd::thumbnails::{
            resolve_and_get_office_thumbnail, QuickLookThumbnailer, ThumbnailError,
        };
        use crate::vault::trash::FakeTrashAdapter;
        use crate::vault::{CreateAssetGroupInput, ImportFileAssetsInput};

        struct StubThumbnailer;
        impl QuickLookThumbnailer for StubThumbnailer {
            fn generate_png(
                &self,
                _path: &Path,
                max_pixel_size: u32,
            ) -> Result<Vec<u8>, ThumbnailError> {
                let mut bytes = b"\x89PNG\r\n\x1a\n".to_vec();
                bytes.extend_from_slice(format!(":{max_pixel_size}").as_bytes());
                Ok(bytes)
            }
        }

        let dir = TempDir::new().expect("temp dir");
        let session = VaultSession::new(
            dir.path().join("config"),
            dir.path().join("exports"),
            Arc::new(FakeTrashAdapter::new()),
        );
        let cache_dir = dir.path().join("OSCache").join("thumbnails");
        let cache = ThumbnailCache::new(cache_dir.clone(), Arc::new(StubThumbnailer));

        let vault_path = dir.path().join("DeleteCacheVault");
        execute_vault_request(
            &session,
            &cache,
            VaultRequest::Session(VaultSessionCmd::CreateVault {
                path: vault_path.to_string_lossy().into_owned(),
            }),
        )
        .expect("create vault");

        // Import 4 Office files: standalone_del, standalone_no_cache, group_del_a/b, group_ungroup_c
        let mut paths = Vec::new();
        for name in [
            "standalone-del.docx",
            "no-cache.pptx",
            "group-del-a.docx",
            "group-del-b.xlsx",
            "group-ungroup.pptx",
        ] {
            let p = dir.path().join(name);
            fs::write(&p, format!("content-{name}")).expect("write fixture");
            paths.push(p.to_string_lossy().into_owned());
        }

        let imported = match execute_vault_request(
            &session,
            &cache,
            VaultRequest::Mutate(VaultMutation::ImportFileAssets {
                input: ImportFileAssetsInput {
                    source_paths: paths,
                    ..Default::default()
                },
            }),
        )
        .expect("import office assets")
        {
            VaultReply::Mutate(VaultMutationReply::ImportFileAssets { data }) => data.assets,
            other => panic!("unexpected reply: {other:?}"),
        };

        let standalone_del = &imported[0];
        let no_cache = &imported[1];
        let group_del_a = &imported[2];
        let group_del_b = &imported[3];
        let group_ungroup = &imported[4];

        // Generate cached PNGs (both buckets) for all except no_cache
        let standalone_thumb = resolve_and_get_office_thumbnail(
            &session,
            &cache,
            &standalone_del.id,
            ThumbnailBucket::Thumbnail,
        )
        .unwrap()
        .unwrap();
        let standalone_insp = resolve_and_get_office_thumbnail(
            &session,
            &cache,
            &standalone_del.id,
            ThumbnailBucket::Inspector,
        )
        .unwrap()
        .unwrap();
        let group_del_a_thumb = resolve_and_get_office_thumbnail(
            &session,
            &cache,
            &group_del_a.id,
            ThumbnailBucket::Thumbnail,
        )
        .unwrap()
        .unwrap();
        let group_del_b_insp = resolve_and_get_office_thumbnail(
            &session,
            &cache,
            &group_del_b.id,
            ThumbnailBucket::Inspector,
        )
        .unwrap()
        .unwrap();
        let group_ungroup_thumb = resolve_and_get_office_thumbnail(
            &session,
            &cache,
            &group_ungroup.id,
            ThumbnailBucket::Thumbnail,
        )
        .unwrap()
        .unwrap();

        // Create two Asset Groups
        let group_to_delete = match execute_vault_request(
            &session,
            &cache,
            VaultRequest::Mutate(VaultMutation::CreateAssetGroup {
                input: CreateAssetGroupInput {
                    title: Some("Delete Pack".to_string()),
                    asset_ids: vec![group_del_a.id.clone(), group_del_b.id.clone()],
                    theme_ids: vec![],
                    tag_names: vec![],
                },
            }),
        )
        .expect("create group_to_delete")
        {
            VaultReply::Mutate(VaultMutationReply::CreateAssetGroup { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };

        let group_to_ungroup = match execute_vault_request(
            &session,
            &cache,
            VaultRequest::Mutate(VaultMutation::CreateAssetGroup {
                input: CreateAssetGroupInput {
                    title: Some("Ungroup Pack".to_string()),
                    asset_ids: vec![group_ungroup.id.clone()],
                    theme_ids: vec![],
                    tag_names: vec![],
                },
            }),
        )
        .expect("create group_to_ungroup")
        {
            VaultReply::Mutate(VaultMutationReply::CreateAssetGroup { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };

        // 1. Delete standalone Office Asset -> prunes both buckets, keeps others intact
        execute_vault_request(
            &session,
            &cache,
            VaultRequest::Mutate(VaultMutation::DeleteAsset {
                asset_id: standalone_del.id.clone(),
            }),
        )
        .expect("delete standalone asset");

        assert!(!standalone_thumb.exists());
        assert!(!standalone_insp.exists());
        assert!(group_del_a_thumb.exists());
        assert!(group_del_b_insp.exists());
        assert!(group_ungroup_thumb.exists());

        // 2. Delete standalone Office Asset with zero cached files -> succeeds cleanly
        execute_vault_request(
            &session,
            &cache,
            VaultRequest::Mutate(VaultMutation::DeleteAsset {
                asset_id: no_cache.id.clone(),
            }),
        )
        .expect("delete asset without cache files must succeed");

        // 3. Delete Asset Group with delete_assets: false (ungroup) -> preserves member thumbnail
        execute_vault_request(
            &session,
            &cache,
            VaultRequest::Mutate(VaultMutation::DeleteAssetGroup {
                group_id: group_to_ungroup.id.clone(),
                delete_assets: false,
            }),
        )
        .expect("ungroup asset group");
        assert!(
            group_ungroup_thumb.exists(),
            "ungrouping must keep member cached thumbnails"
        );

        // 4. Delete Asset Group with delete_assets: true -> prunes all member thumbnails
        execute_vault_request(
            &session,
            &cache,
            VaultRequest::Mutate(VaultMutation::DeleteAssetGroup {
                group_id: group_to_delete.id.clone(),
                delete_assets: true,
            }),
        )
        .expect("delete asset group with assets");

        assert!(!group_del_a_thumb.exists());
        assert!(!group_del_b_insp.exists());
        assert!(group_ungroup_thumb.exists());

        // 5. Failed delete returns Err and preserves existing cached files
        assert!(execute_vault_request(
            &session,
            &cache,
            VaultRequest::Mutate(VaultMutation::DeleteAsset {
                asset_id: "nonexistent-id".to_string(),
            }),
        )
        .is_err());
        assert!(group_ungroup_thumb.exists());
    }

    #[test]
    fn sync_inbox_watcher_targets_active_vault_switches_and_stops_when_inactive() {
        use std::sync::Arc;
        use std::time::Duration;
        use tempfile::TempDir;

        use crate::session::VaultSessionCmd;
        use crate::tauri_cmd::thumbnails::{QuickLookThumbnailer, ThumbnailError};
        use crate::vault::trash::FakeTrashAdapter;
        use crate::vault::VAULT_INBOX_DIRNAME;

        struct NoopThumbnailer;
        impl QuickLookThumbnailer for NoopThumbnailer {
            fn generate_png(&self, _: &Path, _: u32) -> Result<Vec<u8>, ThumbnailError> {
                Ok(Vec::new())
            }
        }

        let dir = TempDir::new().expect("temp dir");
        let session = VaultSession::new(
            dir.path().join("config"),
            dir.path().join("exports"),
            Arc::new(FakeTrashAdapter::new()),
        );
        let cache = ThumbnailCache::new(dir.path().join("cache"), Arc::new(NoopThumbnailer));
        let watcher = InboxWatcher::with_debounce(Duration::from_millis(100), Arc::new(|| {}));

        // 1. Startup with no saved vault -> watcher stays stopped
        let startup_none = execute_vault_request(
            &session,
            &cache,
            VaultRequest::Session(VaultSessionCmd::Startup),
        )
        .expect("startup none");
        sync_inbox_watcher_for_reply(&watcher, &startup_none);
        assert_eq!(watcher.watched_dir(), None);

        // 2. Create Vault A -> watcher targets Vault A's inbox/
        let vault_a = dir.path().join("VaultA");
        let create_a = execute_vault_request(
            &session,
            &cache,
            VaultRequest::Session(VaultSessionCmd::CreateVault {
                path: vault_a.to_string_lossy().into_owned(),
            }),
        )
        .expect("create vault A");
        sync_inbox_watcher_for_reply(&watcher, &create_a);
        let expected_a = fs::canonicalize(vault_a.join(VAULT_INBOX_DIRNAME)).expect("canon A");
        assert_eq!(watcher.watched_dir(), Some(expected_a.clone()));

        // 3. Create Vault B -> watcher retargets to Vault B's inbox/
        let vault_b = dir.path().join("VaultB");
        let create_b = execute_vault_request(
            &session,
            &cache,
            VaultRequest::Session(VaultSessionCmd::CreateVault {
                path: vault_b.to_string_lossy().into_owned(),
            }),
        )
        .expect("create vault B");
        sync_inbox_watcher_for_reply(&watcher, &create_b);
        let expected_b = fs::canonicalize(vault_b.join(VAULT_INBOX_DIRNAME)).expect("canon B");
        assert_eq!(watcher.watched_dir(), Some(expected_b));

        // 4. Open Vault A -> watcher switches back to Vault A's inbox/
        let open_a = execute_vault_request(
            &session,
            &cache,
            VaultRequest::Session(VaultSessionCmd::OpenVault {
                path: vault_a.to_string_lossy().into_owned(),
            }),
        )
        .expect("open vault A");
        sync_inbox_watcher_for_reply(&watcher, &open_a);
        assert_eq!(watcher.watched_dir(), Some(expected_a));

        // 5. Startup when no vault is configured (fresh session) stops watcher
        let empty_session = VaultSession::new(
            dir.path().join("empty-config"),
            dir.path().join("exports"),
            Arc::new(FakeTrashAdapter::new()),
        );
        let startup_empty = execute_vault_request(
            &empty_session,
            &cache,
            VaultRequest::Session(VaultSessionCmd::Startup),
        )
        .expect("startup empty");
        sync_inbox_watcher_for_reply(&watcher, &startup_empty);
        assert_eq!(watcher.watched_dir(), None);
    }

    #[test]
    fn sync_vault_db_watcher_tracks_create_open_switch_and_empty_startup() {
        use std::sync::Arc;
        use std::time::Duration;
        use tempfile::TempDir;

        use crate::session::VaultSessionCmd;
        use crate::tauri_cmd::thumbnails::{QuickLookThumbnailer, ThumbnailError};
        use crate::vault::trash::FakeTrashAdapter;

        struct NoopThumbnailer;
        impl QuickLookThumbnailer for NoopThumbnailer {
            fn generate_png(&self, _: &Path, _: u32) -> Result<Vec<u8>, ThumbnailError> {
                Ok(Vec::new())
            }
        }

        let dir = TempDir::new().expect("temp dir");
        let session = Arc::new(VaultSession::new(
            dir.path().join("config"),
            dir.path().join("exports"),
            Arc::new(FakeTrashAdapter::new()),
        ));
        let cache = ThumbnailCache::new(dir.path().join("thumbs"), Arc::new(NoopThumbnailer));
        let session_for_reader = Arc::clone(&session);
        let watcher = VaultDbWatcher::with_debounce(
            Duration::from_millis(50),
            Arc::new(move || session_for_reader.data_version().ok().flatten()),
            Arc::new(|| {}),
        );

        // 1. Create Vault A -> watcher targets Vault A root
        let vault_a = dir.path().join("DbVaultA");
        let create_a = execute_vault_request(
            &session,
            &cache,
            VaultRequest::Session(VaultSessionCmd::CreateVault {
                path: vault_a.to_string_lossy().into_owned(),
            }),
        )
        .expect("create vault A");
        sync_vault_db_watcher_for_reply(&watcher, &create_a);
        let expected_a = fs::canonicalize(&vault_a).expect("canon A");
        assert_eq!(watcher.watched_dir(), Some(expected_a.clone()));

        // 2. Create Vault B -> watcher retargets to Vault B root
        let vault_b = dir.path().join("DbVaultB");
        let create_b = execute_vault_request(
            &session,
            &cache,
            VaultRequest::Session(VaultSessionCmd::CreateVault {
                path: vault_b.to_string_lossy().into_owned(),
            }),
        )
        .expect("create vault B");
        sync_vault_db_watcher_for_reply(&watcher, &create_b);
        let expected_b = fs::canonicalize(&vault_b).expect("canon B");
        assert_eq!(watcher.watched_dir(), Some(expected_b));

        // 3. Open Vault A -> watcher switches back to Vault A root
        let open_a = execute_vault_request(
            &session,
            &cache,
            VaultRequest::Session(VaultSessionCmd::OpenVault {
                path: vault_a.to_string_lossy().into_owned(),
            }),
        )
        .expect("open vault A");
        sync_vault_db_watcher_for_reply(&watcher, &open_a);
        assert_eq!(watcher.watched_dir(), Some(expected_a));

        // 4. Startup with no configured Vault stops watcher
        let empty_session = VaultSession::new(
            dir.path().join("empty-config"),
            dir.path().join("exports"),
            Arc::new(FakeTrashAdapter::new()),
        );
        let startup_empty = execute_vault_request(
            &empty_session,
            &cache,
            VaultRequest::Session(VaultSessionCmd::Startup),
        )
        .expect("startup empty");
        sync_vault_db_watcher_for_reply(&watcher, &startup_empty);
        assert_eq!(watcher.watched_dir(), None);
    }

    #[test]
    fn run_vault_blocking_keeps_caller_runtime_responsive_during_slow_trash() {
        use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
        use std::sync::Arc;
        use std::time::Duration;
        use tempfile::TempDir;

        use crate::session::VaultSessionCmd;
        use crate::tauri_cmd::thumbnails::{QuickLookThumbnailer, ThumbnailError};
        use crate::vault::trash::{TrashAdapter, TrashError};

        struct NoopThumbnailer;
        impl QuickLookThumbnailer for NoopThumbnailer {
            fn generate_png(&self, _: &Path, _: u32) -> Result<Vec<u8>, ThumbnailError> {
                Ok(Vec::new())
            }
        }

        struct SlowBatchTrashAdapter;
        impl TrashAdapter for SlowBatchTrashAdapter {
            fn trash_paths(&self, paths: &[PathBuf]) -> Result<(), TrashError> {
                std::thread::sleep(Duration::from_millis(120));
                for path in paths {
                    if path.exists() {
                        let _ = fs::remove_file(path);
                    }
                }
                Ok(())
            }
        }

        let dir = TempDir::new().expect("temp dir");
        let session = Arc::new(VaultSession::new(
            dir.path().join("config"),
            dir.path().join("exports"),
            Arc::new(SlowBatchTrashAdapter),
        ));
        let cache = ThumbnailCache::new(dir.path().join("thumbs"), Arc::new(NoopThumbnailer));

        let vault_path = dir.path().join("ResponsiveVault");
        execute_vault_request(
            &session,
            &cache,
            VaultRequest::Session(VaultSessionCmd::CreateVault {
                path: vault_path.to_string_lossy().into_owned(),
            }),
        )
        .expect("create vault");

        let inbox_dir = vault_path.join("inbox");
        let mut rels = Vec::new();
        for i in 0..5 {
            let name = format!("item-{i}.pdf");
            fs::write(inbox_dir.join(&name), b"%PDF-1.4").expect("write inbox file");
            rels.push(name);
        }

        let ticks = Arc::new(AtomicUsize::new(0));
        let done = Arc::new(AtomicBool::new(false));
        let ticks_for_loop = Arc::clone(&ticks);
        let done_for_loop = Arc::clone(&done);
        let session_for_task = Arc::clone(&session);

        tauri::async_runtime::block_on(async move {
            let trash_future = async {
                let res = run_vault_blocking(move || {
                    execute_vault_request(
                        &session_for_task,
                        &cache,
                        VaultRequest::Mutate(VaultMutation::TrashInboxItems {
                            relative_paths: rels,
                        }),
                    )
                })
                .await;
                done_for_loop.store(true, Ordering::SeqCst);
                res
            };

            let ui_heartbeat = async move {
                while !done.load(Ordering::SeqCst) {
                    ticks_for_loop.fetch_add(1, Ordering::SeqCst);
                    std::future::ready(()).await;
                    std::thread::sleep(Duration::from_millis(10));
                }
            };

            // Use tokio::join! via tauri::async_runtime::spawn so both poll concurrently
            let heartbeat_handle = tauri::async_runtime::spawn(ui_heartbeat);
            trash_future.await.expect("async trash succeeds");
            let _ = heartbeat_handle.await;
        });

        assert!(
            ticks.load(Ordering::SeqCst) >= 3,
            "expected async runtime to remain unblocked while slow Trash runs on blocking pool, got {} ticks",
            ticks.load(Ordering::SeqCst)
        );
    }
}
