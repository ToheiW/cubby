use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

fn default_true() -> bool {
    true
}

fn default_copies() -> u16 {
    1
}

fn default_max_copies_per_item() -> u16 {
    100
}

fn default_max_total_sheets_per_batch() -> u32 {
    500
}

/// Supported paper sizes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub enum PaperSize {
    #[default]
    A4,
    A3,
}

/// Paper source / input tray selection.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub enum PaperSource {
    #[default]
    Auto,
    BypassTray,
}

/// Color output mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub enum ColorMode {
    Grayscale,
    #[default]
    Color,
}

/// Single-sided or two-sided printing mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub enum DuplexMode {
    #[default]
    OneSided,
    TwoSidedLongEdge,
    TwoSidedShortEdge,
}

/// Page scaling behavior.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub enum ScalingMode {
    FitToPage,
    #[default]
    ActualSize,
}

/// Printer driver PPD dialect.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub enum DriverDialect {
    #[default]
    KonicaMinoltaC458,
    GenericCups,
}

/// Complete resolved print settings for a single print job.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct PrintSettings {
    #[serde(default)]
    pub paper_size: PaperSize,
    #[serde(default)]
    pub paper_source: PaperSource,
    #[serde(default = "default_copies")]
    pub copies: u16,
    #[serde(default)]
    pub color_mode: ColorMode,
    #[serde(default)]
    pub duplex_mode: DuplexMode,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page_range: Option<String>,
    #[serde(default)]
    pub scaling_mode: ScalingMode,
    #[serde(default = "default_true")]
    pub collate: bool,
}

impl Default for PrintSettings {
    fn default() -> Self {
        Self {
            paper_size: PaperSize::A4,
            paper_source: PaperSource::Auto,
            copies: 1,
            color_mode: ColorMode::Color,
            duplex_mode: DuplexMode::OneSided,
            page_range: None,
            scaling_mode: ScalingMode::ActualSize,
            collate: true,
        }
    }
}

impl PrintSettings {
    /// Returns sensible default settings for a given file path (images default to `FitToPage`).
    pub fn default_for_path(path: &Path) -> Self {
        let mut settings = Self::default();
        if is_image_path(path) {
            settings.scaling_mode = ScalingMode::FitToPage;
        }
        settings
    }
}

/// Returns true if the path's extension is a standard printable image format.
pub fn is_image_path(path: &Path) -> bool {
    matches!(
        path.extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase())
            .as_deref(),
        Some("png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "tif" | "tiff" | "heic" | "heif")
    )
}

/// Returns true if the path's extension is `.pdf` (case-insensitive).
pub fn is_pdf_path(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("pdf"))
}

/// Microsoft Office document family supported for PDF conversion.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub enum OfficeDocumentKind {
    Word,
    PowerPoint,
    Excel,
}

impl OfficeDocumentKind {
    /// Returns the Apple iWork fallback converter for this Office document family.
    pub fn fallback_iwork_tool(self) -> OfficeConverterTool {
        match self {
            OfficeDocumentKind::Word => OfficeConverterTool::ApplePages,
            OfficeDocumentKind::PowerPoint => OfficeConverterTool::AppleKeynote,
            OfficeDocumentKind::Excel => OfficeConverterTool::AppleNumbers,
        }
    }
}

/// Printable input classification for a file path.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum InputFileKind {
    Pdf,
    Image,
    Office(OfficeDocumentKind),
    Unsupported,
}

/// Classifies a file path into PDF, Image, convertible Microsoft Office document, or Unsupported.
pub fn classify_input_path(path: &Path) -> InputFileKind {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase());

    match ext.as_deref() {
        Some("pdf") => InputFileKind::Pdf,
        Some("docx" | "doc") => InputFileKind::Office(OfficeDocumentKind::Word),
        Some("pptx" | "ppt") => InputFileKind::Office(OfficeDocumentKind::PowerPoint),
        Some("xlsx" | "xls") => InputFileKind::Office(OfficeDocumentKind::Excel),
        _ if is_image_path(path) => InputFileKind::Image,
        _ => InputFileKind::Unsupported,
    }
}

/// Returns true if the path's extension is a supported Microsoft Office format
/// (`.docx`, `.doc`, `.pptx`, `.ppt`, `.xlsx`, `.xls`, case-insensitive).
pub fn is_office_path(path: &Path) -> bool {
    matches!(classify_input_path(path), InputFileKind::Office(_))
}

/// Partial override patch applied on top of a base `PrintSettings` (e.g., from a Print Profile).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct PrintSettingsPatch {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub paper_size: Option<PaperSize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub paper_source: Option<PaperSource>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub copies: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color_mode: Option<ColorMode>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duplex_mode: Option<DuplexMode>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page_range: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scaling_mode: Option<ScalingMode>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub collate: Option<bool>,
}

impl PrintSettingsPatch {
    /// Returns true if no fields are set in this patch.
    pub fn is_empty(&self) -> bool {
        self.paper_size.is_none()
            && self.paper_source.is_none()
            && self.copies.is_none()
            && self.color_mode.is_none()
            && self.duplex_mode.is_none()
            && self.page_range.is_none()
            && self.scaling_mode.is_none()
            && self.collate.is_none()
    }

    /// Applies any set fields in this patch on top of `base`, returning a resolved `PrintSettings`.
    pub fn apply_to(&self, base: &PrintSettings) -> PrintSettings {
        PrintSettings {
            paper_size: self.paper_size.unwrap_or(base.paper_size),
            paper_source: self.paper_source.unwrap_or(base.paper_source),
            copies: self.copies.unwrap_or(base.copies),
            color_mode: self.color_mode.unwrap_or(base.color_mode),
            duplex_mode: self.duplex_mode.unwrap_or(base.duplex_mode),
            page_range: self
                .page_range
                .clone()
                .or_else(|| base.page_range.clone()),
            scaling_mode: self.scaling_mode.unwrap_or(base.scaling_mode),
            collate: self.collate.unwrap_or(base.collate),
        }
    }
}

/// Machine-local printer configuration stored outside the Vault.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct PrinterConfig {
    pub id: String,
    pub name: String,
    pub cups_queue: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ipp_uri: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub macos_preset_name: Option<String>,
    #[serde(default)]
    pub driver_dialect: DriverDialect,
    #[serde(default)]
    pub is_default: bool,
    #[serde(default = "default_max_copies_per_item")]
    pub max_copies_per_item: u16,
    #[serde(default = "default_max_total_sheets_per_batch")]
    pub max_total_sheets_per_batch: u32,
}

impl PrinterConfig {
    /// Returns the default configuration template for the school KONICA MINOLTA bizhub C458.
    pub fn default_c458() -> Self {
        Self {
            id: "school-c458".to_string(),
            name: "KONICA MINOLTA bizhub C458".to_string(),
            cups_queue: "KONICA_MINOLTA_bizhub_C458".to_string(),
            ipp_uri: Some("http://192.168.48.255:631/ipp".to_string()),
            macos_preset_name: None,
            driver_dialect: DriverDialect::KonicaMinoltaC458,
            is_default: true,
            max_copies_per_item: default_max_copies_per_item(),
            max_total_sheets_per_batch: default_max_total_sheets_per_batch(),
        }
    }
}

/// IPP printer operational state (`printer-state`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub enum PrinterState {
    Idle,
    Processing,
    Stopped,
    #[default]
    Unknown,
}

/// Status of a single paper input tray reported by IPP `printer-input-tray`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct InputTrayStatus {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub level: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_capacity: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<i32>,
}

/// Status of a single consumable / toner marker reported by IPP `marker-*`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct MarkerSupplyStatus {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub marker_type: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub level: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub low_level: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub high_level: Option<i32>,
}

/// Live IPP preflight telemetry and health classification for a printer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct PrinterStatus {
    pub printer_name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ipp_uri: Option<String>,
    pub reachable: bool,
    pub state: PrinterState,
    pub state_reasons: Vec<String>,
    pub alert_descriptions: Vec<String>,
    pub accepting_jobs: bool,
    pub queued_job_count: u32,
    pub input_trays: Vec<InputTrayStatus>,
    pub markers: Vec<MarkerSupplyStatus>,
    pub blocking_errors: Vec<String>,
    pub warnings: Vec<String>,
}

impl PrinterStatus {
    /// Returns true if any blocking preflight condition is present.
    pub fn is_blocked(&self) -> bool {
        !self.blocking_errors.is_empty()
    }
}

/// Status classification of a printer's macOS Print Preset authentication setup.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub enum PresetAuthStatus {
    /// Driver dialect does not require a Konica Minolta authentication preset.
    NotRequired,
    /// Active Konica Minolta authentication / secure output settings were verified.
    Ready,
    /// No macOS print preset is selected on a Konica Minolta C458 printer.
    MissingPreset,
    /// The configured macOS print preset name was not found for this queue.
    PresetNotFound,
    /// The preset exists, but contains no Konica Minolta auth/output keys (e.g. a layout-only preset).
    NoAuthSettings,
    /// Konica Minolta auth keys exist in the preset, but all auth & secure output modes are disabled.
    AuthDisabled,
    /// Auth is partially enabled, but required credentials or options are missing or conflicting.
    IncompleteCredentials,
}

/// Safe, secret-free diagnostic report for a printer's or preset's authentication settings.
///
/// Never includes encrypted credentials (`UserKey`, `SectionKey`, `SecureKey`, etc.).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct PresetAuthInspection {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preset_name: Option<String>,
    pub status: PresetAuthStatus,
    pub summary: String,
    #[serde(default)]
    pub fix_hints: Vec<String>,
    pub has_user_auth: bool,
    pub has_account_track: bool,
    pub has_name_server_auth: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_method: Option<String>,
    pub has_private_user_name: bool,
    pub has_user_key: bool,
    #[serde(default)]
    pub detected_auth_keys: Vec<String>,
}

impl PresetAuthInspection {
    /// Returns true when printing is ready (either valid active auth or auth not required).
    pub fn is_ready(&self) -> bool {
        matches!(
            self.status,
            PresetAuthStatus::Ready | PresetAuthStatus::NotRequired
        )
    }

    /// Returns true when a configured preset is missing, empty of auth keys, disabled, or incomplete.
    pub fn is_hard_error(&self) -> bool {
        matches!(
            self.status,
            PresetAuthStatus::PresetNotFound
                | PresetAuthStatus::NoAuthSettings
                | PresetAuthStatus::AuthDisabled
                | PresetAuthStatus::IncompleteCredentials
        )
    }

    /// Returns true if any auth issue was detected (hard error or missing C458 preset).
    pub fn has_problem(&self) -> bool {
        !self.is_ready()
    }
}

/// A saved macOS Print Preset paired with its Konica Minolta authentication inspection.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct MacOsPresetInfo {
    pub name: String,
    pub auth: PresetAuthInspection,
}

/// Local macOS CUPS queue health checked via `lpstat -p` and `lpstat -a`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct CupsQueueState {
    pub queue_name: String,
    pub exists: bool,
    pub enabled: bool,
    pub accepting_requests: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status_detail: Option<String>,
    #[serde(default)]
    pub blocking_errors: Vec<String>,
    #[serde(default)]
    pub fix_hints: Vec<String>,
}

impl CupsQueueState {
    /// Returns true if the local CUPS queue has any blocking issue (missing, disabled/paused, or rejecting).
    pub fn is_blocked(&self) -> bool {
        !self.blocking_errors.is_empty()
    }
}

/// Combined fast local preflight diagnostics (preset auth + local CUPS queue state).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct PrinterPreflightDiagnostics {
    pub auth: PresetAuthInspection,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cups_queue: Option<CupsQueueState>,
}

impl PrinterPreflightDiagnostics {
    /// Returns true if any blocking auth or local CUPS queue issue is detected.
    pub fn is_blocked(&self) -> bool {
        self.auth.has_problem()
            || self
                .cups_queue
                .as_ref()
                .is_some_and(CupsQueueState::is_blocked)
    }
}

/// Input item requested for batch preparation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct BatchItemInput {
    pub id: String,
    pub label: String,
    pub file_path: String,
    pub settings: PrintSettings,
}

/// A validated item ready for CUPS submission.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct PreparedBatchItem {
    pub id: String,
    pub label: String,
    pub source_path: String,
    pub printable_path: String,
    pub settings: PrintSettings,
    pub estimated_pages: u32,
    pub estimated_sheets: u32,
}

/// Reason category for an item classified as skipped during batch preparation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub enum SkippedItemKind {
    MissingFile,
    UnsupportedFormat,
    ConversionFailed,
}

/// An input item that could not be prepared for CUPS printing and should be surfaced
/// in the "Skipped / Print manually" section.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct SkippedBatchItem {
    pub id: String,
    pub label: String,
    pub source_path: String,
    pub kind: SkippedItemKind,
    pub reason: String,
    pub file_exists: bool,
}

/// Output of Phase 1 (`prepare_batch`): validated items, skipped items, sheet estimate, and preflight telemetry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct BatchPlan {
    pub printer: PrinterConfig,
    pub items: Vec<PreparedBatchItem>,
    #[serde(default)]
    pub skipped_items: Vec<SkippedBatchItem>,
    pub total_estimated_sheets: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub printer_status: Option<PrinterStatus>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auth_inspection: Option<PresetAuthInspection>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cups_queue_state: Option<CupsQueueState>,
    pub preflight_blocked: bool,
}

impl BatchPlan {
    /// Collects all human-readable blocking preflight reasons across IPP telemetry,
    /// local CUPS queue health, and Konica Minolta authentication preset checks.
    pub fn preflight_blocking_reasons(&self) -> Vec<String> {
        let mut reasons = Vec::new();
        if let Some(ref status) = self.printer_status {
            for err in &status.blocking_errors {
                if !err.trim().is_empty() && !reasons.contains(err) {
                    reasons.push(err.clone());
                }
            }
        }
        if let Some(ref queue) = self.cups_queue_state {
            for err in &queue.blocking_errors {
                if !err.trim().is_empty() && !reasons.contains(err) {
                    reasons.push(err.clone());
                }
            }
        }
        if let Some(ref auth) = self.auth_inspection {
            if auth.has_problem() && !auth.summary.trim().is_empty() {
                if !reasons.contains(&auth.summary) {
                    reasons.push(auth.summary.clone());
                }
            }
        }
        reasons
    }

    /// Collects all actionable fix hints associated with blocking preflight diagnostics.
    pub fn preflight_fix_hints(&self) -> Vec<String> {
        let mut hints = Vec::new();
        if let Some(ref queue) = self.cups_queue_state {
            for hint in &queue.fix_hints {
                if !hint.trim().is_empty() && !hints.contains(hint) {
                    hints.push(hint.clone());
                }
            }
        }
        if let Some(ref auth) = self.auth_inspection {
            if auth.has_problem() {
                for hint in &auth.fix_hints {
                    if !hint.trim().is_empty() && !hints.contains(hint) {
                        hints.push(hint.clone());
                    }
                }
            }
        }
        hints
    }
}

/// Per-item outcome status after Phase 2 (`submit_batch`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub enum BatchItemStatus {
    Submitted,
    Failed,
    Unsent,
}

/// Per-item submission result recorded in `BatchSubmitReport`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct BatchItemOutcome {
    pub id: String,
    pub label: String,
    pub status: BatchItemStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cups_job_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// Result of Phase 2 (`submit_batch`) across all items in a `BatchPlan`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct BatchSubmitReport {
    pub printer_id: String,
    pub printer_name: String,
    pub halted_on_error: bool,
    pub outcomes: Vec<BatchItemOutcome>,
}

impl BatchSubmitReport {
    /// Builds a retry `BatchPlan` containing only the `Failed` and `Unsent` items from `original_plan`,
    /// preserving original order and never duplicating `Submitted` items.
    /// Returns `None` if every item succeeded.
    pub fn retry_plan(&self, original_plan: &BatchPlan) -> Option<BatchPlan> {
        let remaining_ids: std::collections::HashSet<&str> = self
            .outcomes
            .iter()
            .filter(|o| matches!(o.status, BatchItemStatus::Failed | BatchItemStatus::Unsent))
            .map(|o| o.id.as_str())
            .collect();

        if remaining_ids.is_empty() {
            return None;
        }

        let remaining_items: Vec<PreparedBatchItem> = original_plan
            .items
            .iter()
            .filter(|item| remaining_ids.contains(item.id.as_str()))
            .cloned()
            .collect();

        if remaining_items.is_empty() {
            return None;
        }

        let total_estimated_sheets = remaining_items.iter().map(|i| i.estimated_sheets).sum();

        Some(BatchPlan {
            printer: original_plan.printer.clone(),
            items: remaining_items,
            skipped_items: Vec::new(),
            total_estimated_sheets,
            printer_status: original_plan.printer_status.clone(),
            auth_inspection: original_plan.auth_inspection.clone(),
            cups_queue_state: original_plan.cups_queue_state.clone(),
            preflight_blocked: original_plan.preflight_blocked,
        })
    }
}

/// Supported external Office-to-PDF converter tools invoked through `PrintRuntime`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub enum OfficeConverterTool {
    LibreOffice,
    ApplePages,
    AppleKeynote,
    AppleNumbers,
}

/// Request passed to `PrintRuntime::run_office_converter`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OfficeConvertRequest {
    pub tool: OfficeConverterTool,
    pub tool_path: Option<PathBuf>,
    pub input_path: PathBuf,
    pub output_pdf_path: PathBuf,
}
