use cubby_print::{
    default_app_config_dir, ColorMode, DuplexMode, PaperSize, PaperSource, PrintSettings,
    ScalingMode,
};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

/// Filename of the standalone app's Vault-independent quick print presets stored alongside `printers.json`.
pub const LOCAL_PRESETS_FILENAME: &str = "print-app-presets.json";

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct LocalPresetsFile {
    #[serde(default = "default_version")]
    version: u32,
    #[serde(default)]
    presets: Vec<LocalPrintPreset>,
}

fn default_version() -> u32 {
    1
}

/// A named quick-apply print preset stored locally alongside machine printer config
/// (completely independent of any Cubby Vault).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalPrintPreset {
    pub id: String,
    pub name: String,
    pub settings: PrintSettings,
}

impl LocalPrintPreset {
    /// Built-in default preset chips shown on first launch before the user customizes presets.
    pub fn built_in_defaults() -> Vec<Self> {
        vec![
            Self {
                id: "preset-a4-worksheet".to_string(),
                name: "A4 Worksheet".to_string(),
                settings: PrintSettings {
                    paper_size: PaperSize::A4,
                    paper_source: PaperSource::Auto,
                    copies: 20,
                    color_mode: ColorMode::Grayscale,
                    duplex_mode: DuplexMode::TwoSidedLongEdge,
                    page_range: None,
                    scaling_mode: ScalingMode::ActualSize,
                    collate: true,
                },
            },
            Self {
                id: "preset-a3-poster".to_string(),
                name: "A3 Poster".to_string(),
                settings: PrintSettings {
                    paper_size: PaperSize::A3,
                    paper_source: PaperSource::Auto,
                    copies: 1,
                    color_mode: ColorMode::Color,
                    duplex_mode: DuplexMode::OneSided,
                    page_range: None,
                    scaling_mode: ScalingMode::FitToPage,
                    collate: true,
                },
            },
            Self {
                id: "preset-cardstock-bypass".to_string(),
                name: "Cardstock Bypass".to_string(),
                settings: PrintSettings {
                    paper_size: PaperSize::A4,
                    paper_source: PaperSource::BypassTray,
                    copies: 1,
                    color_mode: ColorMode::Color,
                    duplex_mode: DuplexMode::OneSided,
                    page_range: None,
                    scaling_mode: ScalingMode::ActualSize,
                    collate: true,
                },
            },
            Self {
                id: "preset-quick-handout".to_string(),
                name: "Quick Handout".to_string(),
                settings: PrintSettings {
                    paper_size: PaperSize::A4,
                    paper_source: PaperSource::Auto,
                    copies: 1,
                    color_mode: ColorMode::Grayscale,
                    duplex_mode: DuplexMode::TwoSidedLongEdge,
                    page_range: None,
                    scaling_mode: ScalingMode::ActualSize,
                    collate: true,
                },
            },
        ]
    }
}

/// Persistent out-of-Vault store for the standalone app's quick local preset chips.
#[derive(Debug, Clone)]
pub struct LocalPrintPresetStore {
    path: PathBuf,
}

impl LocalPrintPresetStore {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    pub fn default_location() -> Self {
        Self::new(default_app_config_dir().join(LOCAL_PRESETS_FILENAME))
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Loads saved local presets, or returns [`LocalPrintPreset::built_in_defaults`] if the file does not exist yet.
    pub fn load_or_default(&self) -> Result<Vec<LocalPrintPreset>, String> {
        if !self.path.exists() {
            return Ok(LocalPrintPreset::built_in_defaults());
        }
        let raw = fs::read_to_string(&self.path)
            .map_err(|err| format!("failed to read local presets: {err}"))?;
        if raw.trim().is_empty() {
            return Ok(LocalPrintPreset::built_in_defaults());
        }
        let parsed: LocalPresetsFile = serde_json::from_str(&raw)
            .map_err(|err| format!("failed to parse local presets: {err}"))?;
        if parsed.presets.is_empty() {
            Ok(LocalPrintPreset::built_in_defaults())
        } else {
            Ok(parsed.presets)
        }
    }

    /// Persists local presets atomically via temp file + rename.
    pub fn save(&self, presets: &[LocalPrintPreset]) -> Result<(), String> {
        if let Some(parent) = self.path.parent() {
            fs::create_dir_all(parent)
                .map_err(|err| format!("failed to create preset config dir: {err}"))?;
        }
        let payload = LocalPresetsFile {
            version: 1,
            presets: presets.to_vec(),
        };
        let bytes = serde_json::to_vec_pretty(&payload)
            .map_err(|err| format!("failed to serialize local presets: {err}"))?;

        let tmp_name = format!(
            ".{}.tmp.{}",
            self.path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or(LOCAL_PRESETS_FILENAME),
            uuid::Uuid::new_v4()
        );
        let tmp_path = self.path.with_file_name(tmp_name);
        fs::write(&tmp_path, bytes)
            .map_err(|err| format!("failed to write temp preset file: {err}"))?;
        fs::rename(&tmp_path, &self.path)
            .map_err(|err| format!("failed to commit preset file: {err}"))?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn loads_built_in_defaults_when_file_missing_and_persists_custom_presets() {
        let dir = TempDir::new().unwrap();
        let store = LocalPrintPresetStore::new(dir.path().join(LOCAL_PRESETS_FILENAME));

        let defaults = store.load_or_default().unwrap();
        assert_eq!(defaults.len(), 4);
        assert_eq!(defaults[0].name, "A4 Worksheet");
        assert_eq!(defaults[1].settings.paper_size, PaperSize::A3);
        assert_eq!(defaults[2].settings.paper_source, PaperSource::BypassTray);

        let mut custom = defaults;
        custom.push(LocalPrintPreset {
            id: "preset-custom".to_string(),
            name: "Quiz Double".to_string(),
            settings: PrintSettings {
                copies: 25,
                duplex_mode: DuplexMode::TwoSidedLongEdge,
                ..PrintSettings::default()
            },
        });
        store.save(&custom).unwrap();

        let reloaded = store.load_or_default().unwrap();
        assert_eq!(reloaded.len(), 5);
        assert_eq!(reloaded[4].name, "Quiz Double");
        assert_eq!(reloaded[4].settings.copies, 25);
    }
}
