pub mod db;
pub mod session;
pub mod tauri_cmd;
pub mod vault;

use std::sync::Arc;

use tauri::Manager;

use crate::session::VaultSession;
use crate::vault::trash::SystemTrashAdapter;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let specta_builder = tauri_cmd::specta_builder();

    #[cfg(debug_assertions)]
    specta_builder
        .export(tauri_cmd::typescript_exporter(), tauri_cmd::bindings_path())
        .expect("Failed to export TypeScript bindings");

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
            app.manage(VaultSession::new(
                config_dir,
                export_dir,
                Arc::new(SystemTrashAdapter),
            ));
            Ok(())
        })
        .invoke_handler(specta_builder.invoke_handler())
        .run(tauri::generate_context!())
        .expect("error while running Lesson Asset & Prep Vault");
}
