pub use cubby_core::face_analysis;
pub use cubby_core::face_inference;
pub use cubby_core::mcp;
pub mod quicklook;
pub use cubby_core::session;
pub mod sync_server;
pub mod tauri_cmd;
pub use cubby_core::vault;
pub mod webkit_pdf;

use std::sync::Arc;

use tauri::{Emitter, Manager};

use crate::session::VaultSession;
use crate::sync_server::SyncServerManager;
use crate::tauri_cmd::{
    InboxWatcher, MacOsQuickLookThumbnailer, PendingDockDrops, PrintService, ThumbnailCache,
    VaultDbWatcher, FACE_ANALYSIS_UPDATED_EVENT, VAULT_CHANGED_EVENT,
};
use crate::vault::trash::SystemTrashAdapter;
use crate::webkit_pdf::MacOsWebKitPdfRenderer;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let specta_builder = tauri_cmd::specta_builder();

    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            let config_dir = app
                .path()
                .app_config_dir()
                .map_err(|e| format!("Failed to resolve app config directory: {e}"))?;
            let export_dir = app
                .path()
                .download_dir()
                .map_err(|e| format!("Failed to resolve Downloads directory: {e}"))?;
            let app_cache_dir = app
                .path()
                .app_cache_dir()
                .map_err(|e| format!("Failed to resolve app cache directory: {e}"))?;
            let thumbnail_cache_dir = app_cache_dir.join("thumbnails");
            std::fs::create_dir_all(&thumbnail_cache_dir)
                .map_err(|e| format!("Failed to create thumbnail cache directory: {e}"))?;
            app.asset_protocol_scope()
                .allow_directory(&thumbnail_cache_dir, true)
                .map_err(|e| format!("Failed to scope asset protocol for thumbnails: {e}"))?;

            let face_cache_path = app_cache_dir.join("face_cache.db");
            let session = VaultSession::new(
                config_dir.clone(),
                export_dir,
                Arc::new(SystemTrashAdapter),
            )
            .with_face_cache_path(face_cache_path.clone())
            .with_bundle_pdf_renderer(Arc::new(MacOsWebKitPdfRenderer::new()));
            let app_handle_for_face = app.handle().clone();
            session.set_face_progress_callback(Some(Arc::new(move |activity_id| {
                let _ = app_handle_for_face.emit(FACE_ANALYSIS_UPDATED_EVENT, activity_id);
            })));

            let thumbnail_cache = ThumbnailCache::new(
                thumbnail_cache_dir,
                Arc::new(MacOsQuickLookThumbnailer),
            );
            let cache_for_sync = thumbnail_cache.clone();
            let app_handle_for_sync = app.handle().clone();

            app.manage(PrintService::for_macos(config_dir.clone(), app_cache_dir));
            app.manage(
                SyncServerManager::for_macos(config_dir, Arc::new(SystemTrashAdapter))
                    .with_face_cache_path(face_cache_path)
                    .with_on_asset_blob_installed(Arc::new(move |asset_id| {
                        cache_for_sync.remove_for_assets(&[asset_id.to_string()]);
                        let _ = app_handle_for_sync.emit(VAULT_CHANGED_EVENT, ());
                    })),
            );
            app.manage(session);
            app.manage(thumbnail_cache);
            app.manage(InboxWatcher::for_app(app.handle().clone()));
            app.manage(VaultDbWatcher::for_app(app.handle().clone()));
            app.manage(PendingDockDrops::new());
            Ok(())
        })
        .invoke_handler(specta_builder.invoke_handler())
        .build(tauri::generate_context!())
        .expect("error while building Lesson Asset & Prep Vault")
        .run(|app_handle, event| {
            match event {
                #[cfg(any(target_os = "macos", target_os = "ios"))]
                tauri::RunEvent::Opened { urls } => {
                    tauri_cmd::handle_opened_urls(app_handle, &urls);
                }
                tauri::RunEvent::Exit => {
                    let _ = app_handle.state::<SyncServerManager>().stop_listener();
                }
                _ => {}
            }
        });
}
