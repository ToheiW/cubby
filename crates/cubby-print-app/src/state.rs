use cubby_print::{
    count_selected_pages, estimate_file_page_count, validate_page_range, BatchItemInput,
    BatchItemOutcome, DriverDialect, DuplexMode, InputFileKind, OfficeDocumentKind, PrintSettings,
    PrinterConfig, SkippedBatchItem, SkippedItemKind,
};
use std::path::Path;

/// A printable file row in the standalone batch-printer table.
#[derive(Debug, Clone)]
pub struct BatchRow {
    pub id: String,
    pub label: String,
    pub file_path: String,
    pub kind: InputFileKind,
    pub included: bool,
    pub base_page_count: u32,
    pub settings: PrintSettings,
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
        let base_page_count = estimate_file_page_count(path);
        let settings = PrintSettings::default_for_path(path);

        Self {
            id,
            label,
            file_path: path.to_string_lossy().into_owned(),
            kind,
            included: true,
            base_page_count,
            settings,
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
}

/// Computes live totals across all included rows.
pub fn compute_batch_summary(rows: &[BatchRow]) -> BatchSummary {
    let mut summary = BatchSummary::default();
    for row in rows.iter().filter(|r| r.included) {
        summary.included_files += 1;
        summary.total_copies = summary.total_copies.saturating_add(u32::from(row.settings.copies));
        summary.total_estimated_sheets = summary
            .total_estimated_sheets
            .saturating_add(row.estimated_sheets());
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

/// Editable draft for the built-in Printer Setup panel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrinterSetupDraft {
    pub id: String,
    pub name: String,
    pub cups_queue: String,
    pub ipp_uri: String,
    pub macos_preset_name: String,
    pub driver_dialect: DriverDialect,
    pub is_default: bool,
    pub max_copies_per_item: u16,
    pub max_total_sheets_per_batch: u32,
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
            max_copies_per_item: config.max_copies_per_item,
            max_total_sheets_per_batch: config.max_total_sheets_per_batch,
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
            max_copies_per_item: 100,
            max_total_sheets_per_batch: 500,
        }
    }

    pub fn to_config(&self) -> Result<PrinterConfig, String> {
        let queue = self.cups_queue.trim().to_string();
        if queue.is_empty() {
            return Err("CUPS queue name is required".to_string());
        }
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
            max_copies_per_item: self.max_copies_per_item.clamp(1, 999),
            max_total_sheets_per_batch: self.max_total_sheets_per_batch.max(1),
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
        row1.settings.copies = 10;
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
        row2.settings.copies = 5;

        let summary = compute_batch_summary(&[row1, row2]);
        assert_eq!(summary.included_files, 1);
        assert_eq!(summary.total_copies, 10);
        assert_eq!(summary.total_estimated_sheets, 30);
    }
}
