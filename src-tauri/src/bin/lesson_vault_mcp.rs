use std::env;
use std::fs;
use std::io;
use std::path::PathBuf;
use std::process::ExitCode;

use std::sync::Arc;

use lesson_vault_lib::mcp::cli::{
    default_app_config_dir, help_text, parse_args, render_mcp_config_json, resolve_vault_path,
    version_text, CliAction, LESSON_VAULT_ENV_VAR,
};
use lesson_vault_lib::mcp::McpServer;
use lesson_vault_lib::quicklook::MacOsQuickLookThumbnailer;
use lesson_vault_lib::vault::Vault;

fn run() -> Result<(), String> {
    let action = parse_args(env::args().skip(1)).map_err(|err| err.to_string())?;

    match action {
        CliAction::Help => {
            print!("{}", help_text());
            Ok(())
        }
        CliAction::Version => {
            println!("{}", version_text());
            Ok(())
        }
        CliAction::PrintConfig { vault_path } => {
            let exe_path = env::current_exe()
                .ok()
                .map(|path| fs::canonicalize(&path).unwrap_or(path))
                .unwrap_or_else(|| PathBuf::from("lesson-vault-mcp"));
            let json = render_mcp_config_json(&exe_path, vault_path.as_deref())
                .map_err(|err| format!("Failed to render MCP configuration JSON: {err}"))?;
            println!("{json}");
            Ok(())
        }
        CliAction::Run { vault_path } => {
            let env_vault = env::var(LESSON_VAULT_ENV_VAR).ok();
            let config_dir = default_app_config_dir();
            let resolved_path = resolve_vault_path(vault_path, env_vault, config_dir.as_deref())
                .map_err(|err| err.to_string())?;

            let vault = Vault::open(&resolved_path).map_err(|err| {
                format!(
                    "Failed to open Vault at {}: {err}",
                    resolved_path.display()
                )
            })?;

            let mut server =
                McpServer::new(vault).with_thumbnailer(Arc::new(MacOsQuickLookThumbnailer));
            let stdin = io::stdin();
            let stdout = io::stdout();
            server
                .serve(stdin.lock(), stdout.lock())
                .map_err(|err| format!("MCP stdio I/O error: {err}"))
        }
    }
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("lesson-vault-mcp error: {message}");
            ExitCode::FAILURE
        }
    }
}
