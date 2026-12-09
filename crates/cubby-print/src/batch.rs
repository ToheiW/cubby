use crate::cups::{
    build_lp_args_with_job_info, count_selected_pages, parse_cups_job_id, validate_cups_queue,
    validate_page_range, LpJobInfo,
};
use crate::error::PrintError;
use crate::ipp::{query_printer_status, DEFAULT_IPP_TIMEOUT};
use crate::office::OfficePdfCache;
use crate::preset::{inspect_printer_auth, load_preset_auth_options};
use crate::runtime::PrintRuntime;
use crate::types::{
    classify_input_path, BatchItemInput, BatchItemOutcome, BatchItemStatus, BatchPlan,
    BatchSubmitReport, CupsQueueState, DuplexMode, InputFileKind, PreparedBatchItem,
    PresetAuthInspection, PresetAuthStatus, PrinterConfig, PrinterStatus, SkippedBatchItem,
    SkippedItemKind,
};
use std::fs;
use std::path::Path;
use std::time::Duration;

/// Options controlling Phase 1 (`prepare_batch`).
#[derive(Debug, Clone)]
pub struct PrepareBatchOptions {
    /// Timeout for the live IPP preflight query (defaults to `DEFAULT_IPP_TIMEOUT`).
    pub ipp_timeout: Duration,
    /// Skip per-item copy and per-batch total sheet safety caps when true.
    pub override_safety_caps: bool,
    /// Skip live IPP preflight query even when `printer.ipp_uri` is configured.
    pub skip_preflight: bool,
    /// Optional out-of-Vault Office-to-PDF cache override (defaults to `OfficePdfCache::default_location()`).
    pub office_cache: Option<OfficePdfCache>,
}

impl Default for PrepareBatchOptions {
    fn default() -> Self {
        Self {
            ipp_timeout: DEFAULT_IPP_TIMEOUT,
            override_safety_caps: false,
            skip_preflight: false,
            office_cache: None,
        }
    }
}

/// Options controlling Phase 2 (`submit_batch`).
#[derive(Debug, Clone, Default)]
pub struct SubmitBatchOptions {
    /// Allow submitting even when IPP preflight reported blocking errors.
    pub override_preflight: bool,
}

fn enforce_preset_auth_hard_errors(
    printer: &PrinterConfig,
    inspection: &PresetAuthInspection,
) -> Result<(), PrintError> {
    if !inspection.is_hard_error() {
        return Ok(());
    }
    let preset_name = inspection
        .preset_name
        .clone()
        .or_else(|| printer.macos_preset_name.clone())
        .unwrap_or_default();

    if inspection.status == PresetAuthStatus::PresetNotFound {
        return Err(PrintError::PresetNotFound {
            queue: printer.cups_queue.clone(),
            preset_name,
        });
    }

    Err(PrintError::PresetAuthInvalid {
        queue: printer.cups_queue.clone(),
        preset_name,
        status: inspection.status,
        summary: inspection.summary.clone(),
        fix_hints: inspection.fix_hints.clone(),
    })
}

fn format_plan_preflight_block_reason(plan: &BatchPlan) -> String {
    let reasons = plan.preflight_blocking_reasons();
    let hints = plan.preflight_fix_hints();
    let base = if reasons.is_empty() {
        "printer preflight failed".to_string()
    } else {
        reasons.join("; ")
    };
    if hints.is_empty() {
        base
    } else {
        format!("{base} How to fix: {}", hints.join(" "))
    }
}

fn job_name_for_item(item: &PreparedBatchItem) -> Option<String> {
    let label = item.label.trim();
    if !label.is_empty() {
        return Some(label.to_string());
    }
    Path::new(&item.printable_path)
        .file_name()
        .and_then(|n| n.to_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

/// Phase 1: Validates every file, page range, copy/sheet safety cap, saved macOS Print Preset
/// (including Konica Minolta auth readiness), local CUPS queue health, and live IPP preflight
/// before any `lp` command is invoked.
pub fn prepare_batch(
    runtime: &dyn PrintRuntime,
    printer: &PrinterConfig,
    items: &[BatchItemInput],
    options: &PrepareBatchOptions,
) -> Result<BatchPlan, PrintError> {
    validate_cups_queue(&printer.cups_queue)?;

    // Validate preset existence and active Konica Minolta authentication upfront.
    let auth_inspection = inspect_printer_auth(runtime, printer)?;
    enforce_preset_auth_hard_errors(printer, &auth_inspection)?;

    let office_cache = options
        .office_cache
        .clone()
        .unwrap_or_else(OfficePdfCache::default_location);

    let mut prepared_items = Vec::with_capacity(items.len());
    let mut skipped_items = Vec::new();
    let mut total_estimated_sheets: u32 = 0;

    for item in items {
        let path = Path::new(&item.file_path);
        if !path.is_file() {
            skipped_items.push(SkippedBatchItem {
                id: item.id.clone(),
                label: item.label.clone(),
                source_path: item.file_path.clone(),
                kind: SkippedItemKind::MissingFile,
                reason: format!("File not found or unreadable: {}", path.display()),
                file_exists: false,
            });
            continue;
        }

        let input_kind = classify_input_path(path);
        if matches!(input_kind, InputFileKind::Unsupported) {
            let ext_label = path
                .extension()
                .and_then(|e| e.to_str())
                .map(|e| format!(".{e}"))
                .unwrap_or_else(|| "file without extension".to_string());
            skipped_items.push(SkippedBatchItem {
                id: item.id.clone(),
                label: item.label.clone(),
                source_path: item.file_path.clone(),
                kind: SkippedItemKind::UnsupportedFormat,
                reason: format!("Unsupported file format for batch printing ({ext_label})"),
                file_exists: true,
            });
            continue;
        }

        if item.settings.copies == 0 || item.settings.copies > 999 {
            return Err(PrintError::InvalidCopies(item.settings.copies));
        }

        if !options.override_safety_caps && item.settings.copies > printer.max_copies_per_item {
            return Err(PrintError::SafetyCapExceeded(format!(
                "'{}' requests {} copies, which exceeds this printer's limit of {} copies per file",
                item.label, item.settings.copies, printer.max_copies_per_item
            )));
        }

        let range_segments = match item.settings.page_range.as_deref() {
            Some(raw) if !raw.trim().is_empty() => Some(validate_page_range(raw)?),
            _ => None,
        };

        let printable_path = match input_kind {
            InputFileKind::Pdf | InputFileKind::Image => path.to_path_buf(),
            InputFileKind::Office(_) => match office_cache.get_or_convert(runtime, path) {
                Ok(converted) => converted.pdf_path,
                Err(err) => {
                    skipped_items.push(SkippedBatchItem {
                        id: item.id.clone(),
                        label: item.label.clone(),
                        source_path: item.file_path.clone(),
                        kind: SkippedItemKind::ConversionFailed,
                        reason: err.to_string(),
                        file_exists: true,
                    });
                    continue;
                }
            },
            InputFileKind::Unsupported => unreachable!(),
        };

        let doc_pages = estimate_file_page_count_opt(&printable_path);
        let selected_pages = match range_segments {
            Some(ref segs) => count_selected_pages(segs, doc_pages).max(1),
            None => doc_pages.unwrap_or(1).max(1),
        };

        let sheets_per_copy = match item.settings.duplex_mode {
            DuplexMode::OneSided => selected_pages,
            DuplexMode::TwoSidedLongEdge | DuplexMode::TwoSidedShortEdge => {
                selected_pages.div_ceil(2)
            }
        };
        let estimated_sheets = sheets_per_copy.saturating_mul(u32::from(item.settings.copies));
        total_estimated_sheets = total_estimated_sheets.saturating_add(estimated_sheets);

        prepared_items.push(PreparedBatchItem {
            id: item.id.clone(),
            label: item.label.clone(),
            source_path: item.file_path.clone(),
            printable_path: printable_path.to_string_lossy().into_owned(),
            settings: item.settings.clone(),
            estimated_pages: selected_pages,
            estimated_sheets,
        });
    }

    if !options.override_safety_caps && total_estimated_sheets > printer.max_total_sheets_per_batch
    {
        return Err(PrintError::SafetyCapExceeded(format!(
            "this batch estimates {} sheets, which exceeds this printer's limit of {} sheets per batch",
            total_estimated_sheets, printer.max_total_sheets_per_batch
        )));
    }

    let cups_queue_state = if !options.skip_preflight {
        runtime
            .query_cups_queue_state(&printer.cups_queue)
            .ok()
            .flatten()
    } else {
        None
    };

    let printer_status = if !options.skip_preflight && printer.ipp_uri.is_some() {
        Some(query_printer_status(runtime, printer, options.ipp_timeout)?)
    } else {
        None
    };

    let ipp_blocked = printer_status.as_ref().is_some_and(PrinterStatus::is_blocked);
    let queue_blocked = cups_queue_state
        .as_ref()
        .is_some_and(CupsQueueState::is_blocked);
    let missing_auth_blocked =
        !options.skip_preflight && auth_inspection.status == PresetAuthStatus::MissingPreset;
    let preflight_blocked = ipp_blocked || queue_blocked || missing_auth_blocked;

    Ok(BatchPlan {
        printer: printer.clone(),
        items: prepared_items,
        skipped_items,
        total_estimated_sheets,
        printer_status,
        auth_inspection: Some(auth_inspection),
        cups_queue_state,
        preflight_blocked,
    })
}

/// Phase 2: Submits a prepared [`BatchPlan`] sequentially via `lp`, capturing each CUPS job ID.
///
/// Refuses to start if a configured macOS preset is broken/missing, or if `plan.preflight_blocked`
/// is true unless `options.override_preflight` is set.
/// Halts immediately on the first `lp` failure and marks all remaining items as [`BatchItemStatus::Unsent`].
pub fn submit_batch(
    runtime: &dyn PrintRuntime,
    plan: &BatchPlan,
    options: &SubmitBatchOptions,
) -> Result<BatchSubmitReport, PrintError> {
    validate_cups_queue(&plan.printer.cups_queue)?;

    // Always enforce hard errors for configured presets (even with override_preflight=true).
    let auth_inspection = inspect_printer_auth(runtime, &plan.printer)?;
    enforce_preset_auth_hard_errors(&plan.printer, &auth_inspection)?;

    if plan.preflight_blocked && !options.override_preflight {
        let reason = format_plan_preflight_block_reason(plan);
        return Err(PrintError::PreflightBlocked(reason));
    }

    let auth = match plan
        .printer
        .macos_preset_name
        .as_deref()
        .filter(|s| !s.trim().is_empty())
    {
        Some(preset_name) => Some(load_preset_auth_options(
            runtime,
            &plan.printer.cups_queue,
            preset_name,
        )?),
        None => None,
    };

    let login_name = runtime.current_login_name();
    let mut outcomes = Vec::with_capacity(plan.items.len());
    let mut halted_on_error = false;

    for item in &plan.items {
        if halted_on_error {
            outcomes.push(BatchItemOutcome {
                id: item.id.clone(),
                label: item.label.clone(),
                status: BatchItemStatus::Unsent,
                cups_job_id: None,
                error: None,
            });
            continue;
        }

        let job_info = LpJobInfo {
            job_name: job_name_for_item(item),
            login_name: login_name.clone(),
        };
        let args =
            build_lp_args_with_job_info(&plan.printer, &item.settings, auth.as_ref(), &job_info)?;
        let printable_path = Path::new(&item.printable_path);

        match runtime.submit_cups_job(&plan.printer.cups_queue, &args, printable_path) {
            Ok(stdout) => {
                let job_id = parse_cups_job_id(&stdout).or_else(|| {
                    let trimmed = stdout.trim();
                    if trimmed.is_empty() {
                        None
                    } else {
                        Some(trimmed.to_string())
                    }
                });
                outcomes.push(BatchItemOutcome {
                    id: item.id.clone(),
                    label: item.label.clone(),
                    status: BatchItemStatus::Submitted,
                    cups_job_id: job_id,
                    error: None,
                });
            }
            Err(err) => {
                halted_on_error = true;
                outcomes.push(BatchItemOutcome {
                    id: item.id.clone(),
                    label: item.label.clone(),
                    status: BatchItemStatus::Failed,
                    cups_job_id: None,
                    error: Some(err.to_string()),
                });
            }
        }
    }

    Ok(BatchSubmitReport {
        printer_id: plan.printer.id.clone(),
        printer_name: plan.printer.name.clone(),
        halted_on_error,
        outcomes,
    })
}

/// Estimates the page count of a printable file, returning `None` when a PDF's page count
/// cannot be determined heuristically (e.g. PDF 1.5+ compressed object streams without an
/// uncompressed `/Count` entry).
pub fn estimate_file_page_count_opt(path: &Path) -> Option<u32> {
    let is_pdf = path
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("pdf"));
    if !is_pdf {
        return Some(1);
    }

    let bytes = fs::read(path).ok()?;
    count_pdf_pages_heuristic(&bytes)
}

/// Estimates the page count of a printable file, defaulting to `1` when unknown.
pub fn estimate_file_page_count(path: &Path) -> u32 {
    estimate_file_page_count_opt(path).unwrap_or(1).max(1)
}

fn count_pdf_pages_heuristic(bytes: &[u8]) -> Option<u32> {
    let needle = b"/Type";
    let mut count = 0u32;
    let mut i = 0usize;

    while i + needle.len() < bytes.len() {
        if &bytes[i..i + needle.len()] == needle {
            let mut j = i + needle.len();
            while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                j += 1;
            }
            if bytes[j..].starts_with(b"/Page") {
                let after = j + 5;
                // Exclude `/Type /Pages` (the page tree node).
                let is_pages_node = after < bytes.len() && bytes[after].is_ascii_alphabetic();
                if !is_pages_node {
                    count = count.saturating_add(1);
                }
                i = after;
                continue;
            }
        }
        i += 1;
    }

    if count > 0 {
        return Some(count);
    }

    // Fallback: look for `/Count <N>` in an uncompressed `/Pages` root dictionary.
    let count_needle = b"/Count";
    let mut max_count: Option<u32> = None;
    let mut k = 0usize;
    while k + count_needle.len() < bytes.len() {
        if &bytes[k..k + count_needle.len()] == count_needle {
            let mut j = k + count_needle.len();
            if j < bytes.len() && bytes[j].is_ascii_whitespace() {
                while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                    j += 1;
                }
                let start = j;
                while j < bytes.len() && bytes[j].is_ascii_digit() {
                    j += 1;
                }
                if j > start {
                    if let Ok(num_str) = std::str::from_utf8(&bytes[start..j]) {
                        if let Ok(n) = num_str.parse::<u32>() {
                            if n > 0 {
                                max_count = Some(max_count.map_or(n, |cur| cur.max(n)));
                            }
                        }
                    }
                }
                k = j;
                continue;
            }
        }
        k += 1;
    }

    max_count
}
