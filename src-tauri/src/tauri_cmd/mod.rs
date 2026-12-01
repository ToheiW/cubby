pub mod modifiers;
pub mod opener;

use std::path::{Path, PathBuf};

use specta_typescript::{BigIntExportBehavior, Typescript};
use tauri::{AppHandle, Manager, State};
use tauri_plugin_opener::OpenerExt;
use tauri_specta::{collect_commands, Builder};

use crate::session::{
    StartupVaultState, VaultMutationReply, VaultReply, VaultRequest, VaultSession,
    VaultSessionReply,
};

pub use modifiers::is_command_key_pressed;
pub use opener::{open_asset_in_default_app, reveal_asset_in_finder};

fn scope_asset_protocol(app: &AppHandle, vault_root: &Path) -> Result<(), String> {
    app.asset_protocol_scope()
        .allow_directory(vault_root, true)
        .map_err(|e| format!("Failed to scope asset protocol: {e}"))
}

#[tauri::command]
#[specta::specta]
pub fn vault_execute(
    app: AppHandle,
    session: State<'_, VaultSession>,
    request: VaultRequest,
) -> Result<VaultReply, String> {
    let reply = session.execute(request).map_err(|e| e.to_string())?;

    match &reply {
        VaultReply::Session(
            VaultSessionReply::Startup {
                data: StartupVaultState::Opened { vault },
            }
            | VaultSessionReply::CreateVault { data: vault }
            | VaultSessionReply::OpenVault { data: vault },
        ) => {
            scope_asset_protocol(&app, Path::new(&vault.path))?;
        }
        VaultReply::Mutate(VaultMutationReply::ExportBundleZip { data: result }) => {
            app.opener()
                .reveal_item_in_dir(&result.zip_path)
                .map_err(|e| {
                    format!(
                        "Exported Bundle to {}, but failed to reveal in Finder: {e}",
                        result.zip_path
                    )
                })?;
        }
        _ => {}
    }

    Ok(reply)
}

pub fn typescript_exporter() -> Typescript {
    Typescript::default()
        .bigint(BigIntExportBehavior::Number)
        .header("// @ts-nocheck")
}

pub fn specta_builder() -> Builder<tauri::Wry> {
    Builder::<tauri::Wry>::new().commands(collect_commands![
        vault_execute,
        modifiers::is_command_key_pressed,
        opener::open_asset_in_default_app,
        opener::reveal_asset_in_finder,
    ])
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
}
