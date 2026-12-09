use cubby_print::{
    count_selected_pages, estimate_file_page_count_opt, validate_cups_queue, validate_ipp_uri,
    validate_page_range, BatchItemInput, BatchItemOutcome, DriverDialect, DuplexMode,
    InputFileKind, OfficeDocumentKind, PrintSettings, PrinterConfig, SkippedBatchItem,
    SkippedItemKind,
};
use std::path::Path;

pub const MAX_SHEETS_PER_BATCH_LIMIT: u32 = 10_000;

/// A printable file row in the standalone batch-printer table.
#[derive(Debug, Clone)]
pub struct BatchRow {
    pub id: String,
    pub label: String,
    pub file_path: String,
    pub kind: InputFileKind,
    pub included: bool,
    pub base_page_count: u32,
    pub page_count_known: bool,
    pub settings: PrintSettings,
    pub copies_raw: String,
    pub copies_error: Option<String>,
    pub page_range_error: Option<String>,
    pub outcome: Option<BatchItemOutcome>,
}

impl BatchRow {
    /// Creates a new row for a printable file path, pre-computing its page count and default settings.
    pub fn from_printable_path(id: String, path: &Path, kind: InputFileKind) -> Self {
        let label = path
            .file_name()
            .and_then(|n| n.to_str())
            .map(ToString::to_string)
            .unwrap_or_else(|| path.display().to_string());
        let (base_page_count, page_count_known) = if matches!(kind, InputFileKind::Office(_)) {
            (1, false)
        } else {
            match estimate_file_page_count_opt(path) {
                Some(pages) => (pages.max(1), true),
                None => (1, false),
            }
        };
        let settings = PrintSettings::default_for_path(path);
        let copies_raw = settings.copies.to_string();

        Self {
            id,
            label,
            file_path: path.to_string_lossy().into_owned(),
            kind,
            included: true,
            base_page_count,
            page_count_known,
            settings,
            copies_raw,
            copies_error: None,
            page_range_error: None,
            outcome: None,
        }
    }

    /// Short display badge for the file type.
    pub fn kind_badge(&self) -> &'static str {
        match self.kind {
            InputFileKind::Pdf => "PDF",
            InputFileKind::Image => "Image",
            InputFileKind::Office(OfficeDocumentKind::Word) => "Word",
            InputFileKind::Office(OfficeDocumentKind::PowerPoint) => "PPT",
            InputFileKind::Office(OfficeDocumentKind::Excel) => "Excel",
            InputFileKind::Unsupported => "Other",
        }
    }

    /// Programmatically sets a valid copy count (`1..=999`), syncing `copies_raw` and clearing any error.
    pub fn set_copies(&mut self, copies: u16) {
        let clamped = copies.clamp(1, 999);
        self.settings.copies = clamped;
        self.copies_raw = clamped.to_string();
        self.copies_error = None;
    }

    /// Updates the row's raw copies input string and records any validation error immediately.
    ///
    /// Invalid values set `copies_error` rather than silently leaving a stale valid value printable.
    pub fn set_copies_raw(&mut self, raw: &str) {
        self.copies_raw = raw.to_string();
        match raw.trim().parse::<u16>() {
            Ok(val) if (1..=999).contains(&val) => {
                self.settings.copies = val;
                self.copies_error = None;
            }
            _ => {
                self.copies_error =
                    Some("Copies must be a whole number between 1 and 999.".to_string());
            }
        }
    }

    /// Updates the row's page range string and records any syntax validation error immediately.
    pub fn set_page_range(&mut self, raw: &str) {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            self.settings.page_range = None;
            self.page_range_error = None;
            return;
        }
        self.settings.page_range = Some(trimmed.to_string());
        self.page_range_error = validate_page_range(trimmed).err().map(|e| e.to_string());
    }

    /// Live estimated sheets for this row based on its page count, page range, duplex mode, and copies.
    pub fn estimated_sheets(&self) -> u32 {
        let selected_pages = match self.settings.page_range.as_deref() {
            Some(raw) if !raw.trim().is_empty() => match validate_page_range(raw) {
                Ok(segs) => count_selected_pages(&segs, Some(self.base_page_count)).max(1),
                Err(_) => self.base_page_count.max(1),
            },
            _ => self.base_page_count.max(1),
        };
        let sheets_per_copy = match self.settings.duplex_mode {
            DuplexMode::OneSided => selected_pages,
            DuplexMode::TwoSidedLongEdge | DuplexMode::TwoSidedShortEdge => {
                selected_pages.div_ceil(2)
            }
        };
        sheets_per_copy.saturating_mul(u32::from(self.settings.copies))
    }

    /// Converts this row to a `cubby-print` [`BatchItemInput`] for Phase 1 `prepare_batch`.
    pub fn to_batch_input(&self) -> BatchItemInput {
        BatchItemInput {
            id: self.id.clone(),
            label: self.label.clone(),
            file_path: self.file_path.clone(),
            settings: self.settings.clone(),
        }
    }
}

/// Live summary totals across checked rows in the batch.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct BatchSummary {
    pub included_files: usize,
    pub total_copies: u32,
    pub total_estimated_sheets: u32,
    pub has_unknown_office_pages: bool,
}

/// Computes live totals across all included rows.
pub fn compute_batch_summary(rows: &[BatchRow]) -> BatchSummary {
    let mut summary = BatchSummary::default();
    for row in rows.iter().filter(|r| r.included) {
        summary.included_files += 1;
        summary.total_copies = summary
            .total_copies
            .saturating_add(u32::from(row.settings.copies));
        summary.total_estimated_sheets = summary
            .total_estimated_sheets
            .saturating_add(row.estimated_sheets());
        if !row.page_count_known {
            summary.has_unknown_office_pages = true;
        }
    }
    summary
}

/// Builds a [`SkippedBatchItem`] for a missing or unsupported path added directly by the user.
pub fn skipped_item_for_path(id: String, path: &Path) -> SkippedBatchItem {
    let label = path
        .file_name()
        .and_then(|n| n.to_str())
        .map(ToString::to_string)
        .unwrap_or_else(|| path.display().to_string());
    let file_exists = path.is_file();
    if !file_exists {
        SkippedBatchItem {
            id,
            label,
            source_path: path.to_string_lossy().into_owned(),
            kind: SkippedItemKind::MissingFile,
            reason: format!("File not found: {}", path.display()),
            file_exists: false,
        }
    } else {
        let ext_label = path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| format!(".{e}"))
            .unwrap_or_else(|| "no extension".to_string());
        SkippedBatchItem {
            id,
            label,
            source_path: path.to_string_lossy().into_owned(),
            kind: SkippedItemKind::UnsupportedFormat,
            reason: format!("Unsupported format ({ext_label})"),
            file_exists: true,
        }
    }
}

/// Per-field validation errors for [`PrinterSetupDraft`].
///
/// Computed independently per field so fixing one input never clobbers errors on another.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SetupFieldErrors {
    pub cups_queue: Option<String>,
    pub ipp_uri: Option<String>,
    pub max_copies: Option<String>,
    pub max_sheets: Option<String>,
}

impl SetupFieldErrors {
    pub fn has_any(&self) -> bool {
        self.cups_queue.is_some()
            || self.ipp_uri.is_some()
            || self.max_copies.is_some()
            || self.max_sheets.is_some()
    }

    pub fn has_advanced_error(&self) -> bool {
        self.ipp_uri.is_some() || self.max_copies.is_some() || self.max_sheets.is_some()
    }

    pub fn first_message(&self) -> Option<&str> {
        self.cups_queue
            .as_deref()
            .or(self.ipp_uri.as_deref())
            .or(self.max_copies.as_deref())
            .or(self.max_sheets.as_deref())
    }
}

/// Editable draft for the built-in Printer Setup panel.
///
/// `max_copies_raw` and `max_sheets_raw` are the single source of truth for numeric safety limits,
/// ensuring invalid edits never silently fall back to stale integers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrinterSetupDraft {
    pub id: String,
    pub name: String,
    pub cups_queue: String,
    pub ipp_uri: String,
    pub macos_preset_name: String,
    pub driver_dialect: DriverDialect,
    pub is_default: bool,
    pub max_copies_raw: String,
    pub max_sheets_raw: String,
}

impl PrinterSetupDraft {
    pub fn from_config(config: &PrinterConfig) -> Self {
        Self {
            id: config.id.clone(),
            name: config.name.clone(),
            cups_queue: config.cups_queue.clone(),
            ipp_uri: config.ipp_uri.clone().unwrap_or_default(),
            macos_preset_name: config.macos_preset_name.clone().unwrap_or_default(),
            driver_dialect: config.driver_dialect,
            is_default: config.is_default,
            max_copies_raw: config.max_copies_per_item.to_string(),
            max_sheets_raw: config.max_total_sheets_per_batch.to_string(),
        }
    }

    pub fn new_blank() -> Self {
        Self {
            id: format!("printer-{}", &uuid::Uuid::new_v4().to_string()[..8]),
            name: String::new(),
            cups_queue: String::new(),
            ipp_uri: String::new(),
            macos_preset_name: String::new(),
            driver_dialect: DriverDialect::KonicaMinoltaC458,
            is_default: false,
            max_copies_raw: "100".to_string(),
            max_sheets_raw: "500".to_string(),
        }
    }

    /// Parses the current `max_copies_raw` value, falling back to `100` if invalid.
    pub fn max_copies_per_item(&self) -> u16 {
        self.max_copies_raw
            .trim()
            .parse::<u16>()
            .ok()
            .filter(|val| (1..=999).contains(val))
            .unwrap_or(100)
    }

    /// Parses the current `max_sheets_raw` value, falling back to `500` if invalid.
    pub fn max_total_sheets_per_batch(&self) -> u32 {
        self.max_sheets_raw
            .trim()
            .parse::<u32>()
            .ok()
            .filter(|val| (1..=MAX_SHEETS_PER_BATCH_LIMIT).contains(val))
            .unwrap_or(500)
    }

    /// Sets `max_copies_raw` from an integer limit.
    pub fn set_max_copies(&mut self, copies: u16) {
        self.max_copies_raw = copies.to_string();
    }

    /// Sets `max_sheets_raw` from an integer limit.
    pub fn set_max_sheets(&mut self, sheets: u32) {
        self.max_sheets_raw = sheets.to_string();
    }

    /// Returns true if any setting in the Advanced & Safety Limits section differs from defaults.
    pub fn has_non_default_advanced(&self) -> bool {
        self.driver_dialect != DriverDialect::KonicaMinoltaC458
            || !self.ipp_uri.trim().is_empty()
            || self.max_copies_raw.trim() != "100"
            || self.max_sheets_raw.trim() != "500"
    }

    /// Validates every editable field independently without clobbering sibling field errors.
    pub fn validate(&self) -> SetupFieldErrors {
        let mut errors = SetupFieldErrors::default();

        let queue = self.cups_queue.trim();
        if queue.is_empty() {
            errors.cups_queue = Some("Enter or select a macOS printer queue.".to_string());
        } else if let Err(err) = validate_cups_queue(queue) {
            let msg = err.to_string();
            errors.cups_queue = Some(
                msg.strip_prefix("invalid printer configuration: ")
                    .unwrap_or(&msg)
                    .to_string(),
            );
        }

        let ipp = self.ipp_uri.trim();
        if !ipp.is_empty() {
            if let Err(err) = validate_ipp_uri(ipp) {
                let msg = err.to_string();
                errors.ipp_uri = Some(
                    msg.strip_prefix("IPP error: ")
                        .unwrap_or(&msg)
                        .to_string(),
                );
            }
        }

        let copies_raw = self.max_copies_raw.trim();
        match copies_raw.parse::<u16>() {
            Ok(val) if (1..=999).contains(&val) => {}
            _ => {
                errors.max_copies = Some("Enter a whole number from 1 to 999.".to_string());
            }
        }

        let sheets_raw = self.max_sheets_raw.trim();
        match sheets_raw.parse::<u32>() {
            Ok(val) if (1..=MAX_SHEETS_PER_BATCH_LIMIT).contains(&val) => {}
            _ => {
                errors.max_sheets = Some("Enter a whole number from 1 to 10,000.".to_string());
            }
        }

        errors
    }

    pub fn to_config(&self) -> Result<PrinterConfig, String> {
        let errors = self.validate();
        if let Some(first_err) = errors.first_message() {
            return Err(first_err.to_string());
        }

        let queue = self.cups_queue.trim().to_string();
        let name = if self.name.trim().is_empty() {
            queue.clone()
        } else {
            self.name.trim().to_string()
        };
        let ipp_uri = {
            let trimmed = self.ipp_uri.trim();
            if trimmed.is_empty() {
                None
            } else {
                Some(trimmed.to_string())
            }
        };
        let macos_preset_name = {
            let trimmed = self.macos_preset_name.trim();
            if trimmed.is_empty() {
                None
            } else {
                Some(trimmed.to_string())
            }
        };
        let max_copies_per_item = self
            .max_copies_raw
            .trim()
            .parse::<u16>()
            .ok()
            .filter(|val| (1..=999).contains(val))
            .ok_or_else(|| "Enter a whole number from 1 to 999.".to_string())?;
        let max_total_sheets_per_batch = self
            .max_sheets_raw
            .trim()
            .parse::<u32>()
            .ok()
            .filter(|val| (1..=MAX_SHEETS_PER_BATCH_LIMIT).contains(val))
            .ok_or_else(|| "Enter a whole number from 1 to 10,000.".to_string())?;

        Ok(PrinterConfig {
            id: if self.id.trim().is_empty() {
                format!("printer-{}", &uuid::Uuid::new_v4().to_string()[..8])
            } else {
                self.id.trim().to_string()
            },
            name,
            cups_queue: queue,
            ipp_uri,
            macos_preset_name,
            driver_dialect: self.driver_dialect,
            is_default: self.is_default,
            max_copies_per_item,
            max_total_sheets_per_batch,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::TempDir;

    #[test]
    fn batch_summary_accounts_for_duplex_page_range_copies_and_included_flag() {
        let dir = TempDir::new().unwrap();
        let pdf_path = dir.path().join("packet.pdf");
        // 4-page minimal PDF heuristic
        fs::write(
            &pdf_path,
            b"%PDF-1.4\n/Type /Page\n/Type /Page\n/Type /Page\n/Type /Page\n",
        )
        .unwrap();

        let mut row1 = BatchRow::from_printable_path("r1".into(), &pdf_path, InputFileKind::Pdf);
        assert_eq!(row1.base_page_count, 4);
        assert!(row1.page_count_known);
        row1.set_copies(10);
        row1.settings.duplex_mode = DuplexMode::TwoSidedLongEdge;
        // 4 pages duplex = 2 sheets/copy * 10 copies = 20 sheets
        assert_eq!(row1.estimated_sheets(), 20);

        row1.set_page_range("1-3");
        assert!(row1.page_range_error.is_none());
        // 3 pages duplex = 2 sheets/copy * 10 copies = 20 sheets
        assert_eq!(row1.estimated_sheets(), 20);

        row1.settings.duplex_mode = DuplexMode::OneSided;
        // 3 pages one-sided * 10 copies = 30 sheets
        assert_eq!(row1.estimated_sheets(), 30);

        let mut row2 = BatchRow::from_printable_path("r2".into(), &pdf_path, InputFileKind::Pdf);
        row2.included = false;
        row2.set_copies(5);

        let summary = compute_batch_summary(&[row1, row2]);
        assert_eq!(summary.included_files, 1);
        assert_eq!(summary.total_copies, 10);
        assert_eq!(summary.total_estimated_sheets, 30);
    }

    #[test]
    fn compressed_pdf_with_unknown_page_count_marks_page_count_unknown() {
        let dir = TempDir::new().unwrap();
        let compressed_pdf = dir.path().join("compressed.pdf");
        // Minimal PDF 1.5 header with compressed stream and no uncompressed /Type /Page or /Count
        fs::write(&compressed_pdf, b"%PDF-1.5\n1 0 obj\n<< /Type /ObjStm >>\nendobj\n%%EOF")
            .unwrap();

        let row = BatchRow::from_printable_path("r-pdf".into(), &compressed_pdf, InputFileKind::Pdf);
        assert_eq!(row.base_page_count, 1);
        assert!(!row.page_count_known);
    }

    #[test]
    fn batch_row_validates_raw_copies_input_without_hiding_errors() {
        let dir = TempDir::new().unwrap();
        let pdf_path = dir.path().join("quiz.pdf");
        fs::write(&pdf_path, b"%PDF-1.4\n/Type /Page\n").unwrap();

        let mut row = BatchRow::from_printable_path("r1".into(), &pdf_path, InputFileKind::Pdf);
        row.set_copies_raw("0");
        assert!(row.copies_error.is_some());
        assert_eq!(row.copies_raw, "0");

        row.set_copies_raw("1000");
        assert!(row.copies_error.is_some());

        row.set_copies_raw("abc");
        assert!(row.copies_error.is_some());

        row.set_copies_raw("25");
        assert!(row.copies_error.is_none());
        assert_eq!(row.settings.copies, 25);
        assert_eq!(row.copies_raw, "25");
    }

    #[test]
    fn printer_setup_draft_validates_fields_independently_and_enforces_upper_bounds() {
        let mut draft = PrinterSetupDraft::from_config(&PrinterConfig::default_c458());
        draft.max_copies_raw = "0".to_string();
        draft.max_sheets_raw = "10001".to_string();
        draft.ipp_uri = "ftp://bad.example/ipp".to_string();

        let errs = draft.validate();
        assert!(errs.cups_queue.is_none());
        assert!(errs.ipp_uri.is_some());
        assert!(errs.max_copies.is_some());
        assert!(errs.max_sheets.is_some());
        assert!(errs.has_any());
        assert!(errs.has_advanced_error());
        assert!(draft.to_config().is_err());

        // Fixing max_sheets (at upper bound 10_000) does NOT clear max_copies or ipp_uri errors
        draft.max_sheets_raw = "10000".to_string();
        let errs2 = draft.validate();
        assert!(errs2.max_sheets.is_none());
        assert!(errs2.max_copies.is_some());
        assert!(errs2.ipp_uri.is_some());
        assert!(draft.to_config().is_err());

        // Fixing remaining errors yields valid config with parsed numbers
        draft.max_copies_raw = "45".to_string();
        draft.ipp_uri = "http://192.168.1.50:631/ipp".to_string();
        let cfg = draft.to_config().expect("valid config");
        assert_eq!(cfg.max_copies_per_item, 45);
        assert_eq!(cfg.max_total_sheets_per_batch, 10_000);
    }
}
