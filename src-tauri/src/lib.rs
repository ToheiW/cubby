pub mod mcp;
pub mod quicklook;
pub mod session;
pub mod tauri_cmd;
pub mod vault;

use std::sync::Arc;

use tauri::Manager;

use crate::session::VaultSession;
use crate::tauri_cmd::{
    InboxWatcher, MacOsQuickLookThumbnailer, PendingDockDrops, PrintService, ThumbnailCache,
    VaultDbWatcher,
};
use crate::vault::trash::SystemTrashAdapter;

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

            app.manage(PrintService::for_macos(config_dir.clone(), app_cache_dir));
            app.manage(VaultSession::new(
                config_dir,
                export_dir,
                Arc::new(SystemTrashAdapter),
            ));
            app.manage(ThumbnailCache::new(
                thumbnail_cache_dir,
                Arc::new(MacOsQuickLookThumbnailer),
            ));
            app.manage(InboxWatcher::for_app(app.handle().clone()));
            app.manage(VaultDbWatcher::for_app(app.handle().clone()));
            app.manage(PendingDockDrops::new());
            Ok(())
        })
        .invoke_handler(specta_builder.invoke_handler())
        .build(tauri::generate_context!())
        .expect("error while building Lesson Asset & Prep Vault")
        .run(|app_handle, event| {
            #[cfg(any(target_os = "macos", target_os = "ios"))]
            if let tauri::RunEvent::Opened { urls } = event {
                tauri_cmd::handle_opened_urls(app_handle, &urls);
            }
            #[cfg(not(any(target_os = "macos", target_os = "ios")))]
            let _ = (app_handle, event);
        });
}
