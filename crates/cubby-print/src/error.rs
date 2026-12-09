use crate::types::PresetAuthStatus;
use std::path::PathBuf;
use thiserror::Error;

fn format_fix_hints(hints: &[String]) -> String {
    if hints.is_empty() {
        String::new()
    } else {
        format!(" How to fix: {}", hints.join(" "))
    }
}

/// Errors returned by the `cubby-print` core engine.
#[derive(Debug, Error)]
pub enum PrintError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    #[error("configuration serialization error: {0}")]
    ConfigFormat(#[from] serde_json::Error),

    #[error("plist parsing error: {0}")]
    Plist(String),

    #[error("macOS print preset '{preset_name}' was not found for CUPS queue '{queue}'")]
    PresetNotFound { queue: String, preset_name: String },

    #[error("{summary}{}", format_fix_hints(.fix_hints))]
    PresetAuthInvalid {
        queue: String,
        preset_name: String,
        status: PresetAuthStatus,
        summary: String,
        fix_hints: Vec<String>,
    },

    #[error("invalid copies value {0}: must be between 1 and 999")]
    InvalidCopies(u16),

    #[error("invalid page range '{0}': {1}")]
    InvalidPageRange(String, String),

    #[error("file not found or unreadable: {}", .0.display())]
    FileNotFound(PathBuf),

    #[error("safety cap exceeded: {0}")]
    SafetyCapExceeded(String),

    #[error("printer preflight blocked: {0}")]
    PreflightBlocked(String),

    #[error("IPP error: {0}")]
    Ipp(String),

    #[error("CUPS command failed: {0}")]
    Cups(String),

    #[error("Office conversion failed: {0}")]
    OfficeConversion(String),

    #[error("invalid printer configuration: {0}")]
    InvalidConfig(String),
}
