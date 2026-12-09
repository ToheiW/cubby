use crate::cups::validate_cups_queue;
use crate::error::PrintError;
use crate::runtime_macos::validate_ipp_uri;
use crate::types::PrinterConfig;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

/// Application identifier matching `src-tauri/tauri.conf.json` (`com.lessonvault.app`).
pub const APP_IDENTIFIER: &str = "com.lessonvault.app";

/// Filename of the shared out-of-Vault local printer configuration.
pub const PRINTERS_CONFIG_FILENAME: &str = "printers.json";

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PrinterConfigFile {
    #[serde(default = "default_version")]
    version: u32,
    #[serde(default)]
    printers: Vec<PrinterConfig>,
}

fn default_version() -> u32 {
    1
}

/// Returns the default shared macOS Application Support directory for Cubby / cubby-print-app / MCP.
pub fn default_app_config_dir() -> PathBuf {
    if let Ok(home) = std::env::var("HOME") {
        PathBuf::from(home)
            .join("Library")
            .join("Application Support")
            .join(APP_IDENTIFIER)
    } else {
        std::env::temp_dir().join(APP_IDENTIFIER)
    }
}

/// Returns the default shared macOS Caches directory for out-of-Vault converted PDFs.
pub fn default_app_cache_dir() -> PathBuf {
    if let Ok(home) = std::env::var("HOME") {
        PathBuf::from(home)
            .join("Library")
            .join("Caches")
            .join(APP_IDENTIFIER)
    } else {
        std::env::temp_dir().join(APP_IDENTIFIER)
    }
}

/// Persistent out-of-Vault store for machine-local printer configurations.
#[derive(Debug, Clone)]
pub struct LocalPrinterConfigStore {
    path: PathBuf,
}

impl LocalPrinterConfigStore {
    /// Creates a store backed by an explicit file path.
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    /// Creates a store at the shared default macOS Application Support location.
    pub fn default_location() -> Self {
        Self::new(default_app_config_dir().join(PRINTERS_CONFIG_FILENAME))
    }

    /// Returns the path to the backing JSON file.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Loads all configured printers. Returns an empty list if the file does not exist yet.
    pub fn load(&self) -> Result<Vec<PrinterConfig>, PrintError> {
        if !self.path.exists() {
            return Ok(Vec::new());
        }
        let raw = fs::read_to_string(&self.path)?;
        if raw.trim().is_empty() {
            return Ok(Vec::new());
        }
        let parsed: PrinterConfigFile = serde_json::from_str(&raw)?;
        Ok(normalize_printers(parsed.printers))
    }

    /// Persists the printer list atomically, enforcing single-default and non-empty ID/queue invariants.
    pub fn save(&self, printers: &[PrinterConfig]) -> Result<Vec<PrinterConfig>, PrintError> {
        let mut seen_ids = std::collections::HashSet::new();
        for printer in printers {
            if printer.id.trim().is_empty() {
                return Err(PrintError::InvalidConfig(
                    "printer id must not be empty".to_string(),
                ));
            }
            validate_cups_queue(&printer.cups_queue)?;
            if let Some(ref ipp_uri) = printer.ipp_uri {
                validate_ipp_uri(ipp_uri)
                    .map_err(|e| PrintError::InvalidConfig(e.to_string()))?;
            }
            if !seen_ids.insert(printer.id.as_str()) {
                return Err(PrintError::InvalidConfig(format!(
                    "duplicate printer id '{}'",
                    printer.id
                )));
            }
        }

        let normalized = normalize_printers(printers.to_vec());

        if let Some(parent) = self.path.parent() {
            fs::create_dir_all(parent)?;
        }

        let payload = PrinterConfigFile {
            version: 1,
            printers: normalized.clone(),
        };
        let bytes = serde_json::to_vec_pretty(&payload)?;

        let tmp_name = format!(
            ".{}.tmp.{}",
            self.path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or(PRINTERS_CONFIG_FILENAME),
            uuid::Uuid::new_v4()
        );
        let tmp_path = self.path.with_file_name(tmp_name);
        fs::write(&tmp_path, bytes)?;
        fs::rename(&tmp_path, &self.path)?;

        Ok(normalized)
    }

    /// Returns the default printer if any printers are configured.
    pub fn default_printer(&self) -> Result<Option<PrinterConfig>, PrintError> {
        let printers = self.load()?;
        Ok(printers
            .iter()
            .find(|p| p.is_default)
            .or_else(|| printers.first())
            .cloned())
    }

    /// Finds a printer by ID, display name, or CUPS queue name (case-insensitive for name/queue).
    pub fn find_printer(&self, selector: &str) -> Result<Option<PrinterConfig>, PrintError> {
        let printers = self.load()?;
        Ok(printers.into_iter().find(|p| {
            p.id == selector
                || p.name.eq_ignore_ascii_case(selector)
                || p.cups_queue.eq_ignore_ascii_case(selector)
        }))
    }
}

/// Ensures that when non-empty, exactly one printer has `is_default = true`.
/// If multiple printers have `is_default = true`, the last one wins (so newly promoted defaults take effect).
fn normalize_printers(mut printers: Vec<PrinterConfig>) -> Vec<PrinterConfig> {
    if printers.is_empty() {
        return printers;
    }

    let last_default_idx = printers
        .iter()
        .rposition(|p| p.is_default)
        .unwrap_or(0);

    for (idx, printer) in printers.iter_mut().enumerate() {
        printer.is_default = idx == last_default_idx;
    }

    printers
}
