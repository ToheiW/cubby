pub mod db;
pub mod tauri_cmd;
pub mod vault;

use tauri::Manager;

use crate::tauri_cmd::AppState;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            let config_dir = app
                .path()
                .app_config_dir()
                .map_err(|e| format!("Failed to resolve app config directory: {e}"))?;
            app.manage(AppState::new(config_dir));
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            tauri_cmd::get_startup_vault_state,
            tauri_cmd::create_vault,
            tauri_cmd::open_vault,
            tauri_cmd::get_active_vault,
            tauri_cmd::is_command_key_pressed,
            tauri_cmd::list_themes,
            tauri_cmd::create_theme,
            tauri_cmd::update_theme,
            tauri_cmd::reorder_themes,
            tauri_cmd::delete_theme,
            tauri_cmd::list_lessons,
            tauri_cmd::get_lesson,
            tauri_cmd::create_lesson,
            tauri_cmd::create_lesson_from_assets,
            tauri_cmd::update_lesson,
            tauri_cmd::set_lesson_themes,
            tauri_cmd::set_lesson_cover_asset,
            tauri_cmd::delete_lesson,
            tauri_cmd::list_tags,
            tauri_cmd::attach_tag_to_lesson,
            tauri_cmd::detach_tag_from_lesson,
            tauri_cmd::attach_tag_to_asset,
            tauri_cmd::detach_tag_from_asset,
            tauri_cmd::add_prop,
            tauri_cmd::update_prop,
            tauri_cmd::reorder_props,
            tauri_cmd::delete_prop,
            tauri_cmd::list_assets,
            tauri_cmd::list_scoped_asset_tags,
            tauri_cmd::create_text_asset,
            tauri_cmd::update_asset,
            tauri_cmd::set_asset_themes,
            tauri_cmd::list_asset_lessons,
            tauri_cmd::import_assets,
            tauri_cmd::import_file_assets,
            tauri_cmd::link_assets_to_lesson,
            tauri_cmd::bulk_add_asset_tags,
            tauri_cmd::bulk_add_asset_themes,
            tauri_cmd::unlink_asset_from_lesson,
            tauri_cmd::trash_original_files,
            tauri_cmd::delete_asset,
            tauri_cmd::open_asset_in_default_app,
            tauri_cmd::reveal_asset_in_finder,
            tauri_cmd::estimate_bundle_size,
            tauri_cmd::export_bundle_zip,
        ])
        .run(tauri::generate_context!())
        .expect("error while running Lesson Asset & Prep Vault");
}
