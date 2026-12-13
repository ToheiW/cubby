use std::env;
use std::path::{Path, PathBuf};

use serde_json::json;
use thiserror::Error;

use crate::mcp::{SERVER_NAME, SERVER_VERSION};
use crate::vault::config::VaultConfigStore;
use crate::vault::VaultError;

pub const LESSON_VAULT_ENV_VAR: &str = "LESSON_VAULT_PATH";
pub const APP_IDENTIFIER: &str = "com.lessonvault.app";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CliAction {
    Run { vault_path: Option<PathBuf> },
    PrintConfig { vault_path: Option<PathBuf> },
    Help,
    Version,
}

#[derive(Debug, Error)]
pub enum CliError {
    #[error("{0}")]
    InvalidArguments(String),

    #[error("No Vault path configured. Pass --vault <path>, set {LESSON_VAULT_ENV_VAR}, or open a Vault in Cubby first.")]
    NoVaultConfigured,

    #[error("Failed to read Cubby config: {0}")]
    ConfigRead(#[from] VaultError),
}

pub fn parse_args<I>(args: I) -> Result<CliAction, CliError>
where
    I: IntoIterator<Item = String>,
{
    let mut vault_path: Option<PathBuf> = None;
    let mut print_config = false;
    let mut iter = args.into_iter();

    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "--help" | "-h" => return Ok(CliAction::Help),
            "--version" | "-V" => return Ok(CliAction::Version),
            "--print-config" => {
                print_config = true;
            }
            "--vault" => {
                let value = iter.next().ok_or_else(|| {
                    CliError::InvalidArguments("Missing path value after --vault".to_string())
                })?;
                if value.trim().is_empty() {
                    return Err(CliError::InvalidArguments(
                        "--vault path cannot be empty".to_string(),
                    ));
                }
                vault_path = Some(PathBuf::from(value));
            }
            other => {
                if let Some(value) = other.strip_prefix("--vault=") {
                    if value.trim().is_empty() {
                        return Err(CliError::InvalidArguments(
                            "--vault path cannot be empty".to_string(),
                        ));
                    }
                    vault_path = Some(PathBuf::from(value));
                } else {
                    return Err(CliError::InvalidArguments(format!(
                        "Unknown argument: {other}. Run with --help for usage."
                    )));
                }
            }
        }
    }

    if print_config {
        Ok(CliAction::PrintConfig { vault_path })
    } else {
        Ok(CliAction::Run { vault_path })
    }
}

pub fn default_app_config_dir() -> Option<PathBuf> {
    #[cfg(target_os = "macos")]
    {
        env::var_os("HOME").map(|home| {
            PathBuf::from(home)
                .join("Library")
                .join("Application Support")
                .join(APP_IDENTIFIER)
        })
    }

    #[cfg(target_os = "windows")]
    {
        env::var_os("APPDATA").map(|appdata| PathBuf::from(appdata).join(APP_IDENTIFIER))
    }

    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        if let Some(xdg) = env::var_os("XDG_CONFIG_HOME").filter(|v| !v.is_empty()) {
            return Some(PathBuf::from(xdg).join(APP_IDENTIFIER));
        }
        env::var_os("HOME").map(|home| PathBuf::from(home).join(".config").join(APP_IDENTIFIER))
    }
}

pub fn resolve_vault_path(
    cli_vault: Option<PathBuf>,
    env_vault: Option<String>,
    config_dir: Option<&Path>,
) -> Result<PathBuf, CliError> {
    if let Some(path) = cli_vault {
        return Ok(path);
    }

    if let Some(raw_env) = env_vault {
        let trimmed = raw_env.trim();
        if !trimmed.is_empty() {
            return Ok(PathBuf::from(trimmed));
        }
    }

    if let Some(dir) = config_dir {
        let store = VaultConfigStore::new(dir.to_path_buf());
        if let Some(saved) = store.load_last_vault_path()? {
            if !saved.as_os_str().is_empty() {
                return Ok(saved);
            }
        }
    }

    Err(CliError::NoVaultConfigured)
}

pub fn render_mcp_config_json(
    exe_path: &Path,
    vault_path: Option<&Path>,
) -> Result<String, serde_json::Error> {
    let args: Vec<String> = match vault_path {
        Some(path) => vec!["--vault".to_string(), path.to_string_lossy().into_owned()],
        None => Vec::new(),
    };

    let payload = json!({
        "mcpServers": {
            "lesson-vault": {
                "command": exe_path.to_string_lossy(),
                "args": args
            }
        }
    });

    serde_json::to_string_pretty(&payload)
}

pub fn help_text() -> String {
    format!(
        "{SERVER_NAME} {SERVER_VERSION}\n\
Headless Model Context Protocol (MCP) stdio server for a Lesson Asset & Prep Vault.\n\
\n\
USAGE:\n\
    {SERVER_NAME} [OPTIONS]\n\
\n\
OPTIONS:\n\
    --vault <PATH>     Open the Vault at <PATH> (overrides {LESSON_VAULT_ENV_VAR} and saved config)\n\
    --print-config     Print ready-to-paste mcpServers JSON configuration and exit\n\
    -h, --help         Print this help message and exit\n\
    -V, --version      Print version information and exit\n\
\n\
VAULT RESOLUTION ORDER:\n\
    1. --vault <PATH>\n\
    2. {LESSON_VAULT_ENV_VAR} environment variable\n\
    3. Cubby saved last_vault_path ({APP_IDENTIFIER}/config.json)\n"
    )
}

pub fn version_text() -> String {
    format!("{SERVER_NAME} {SERVER_VERSION}")
}
