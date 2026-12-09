use crate::error::PrintError;
use crate::preset::PresetAuthOptions;
use crate::types::{
    ColorMode, DriverDialect, DuplexMode, PaperSize, PaperSource, PrintSettings, PrinterConfig,
    ScalingMode,
};

/// A validated inclusive 1-based page range segment (`start..=end`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PageRangeSegment {
    pub start: u32,
    pub end: u32,
}

impl PageRangeSegment {
    /// Returns the number of pages covered by this segment (inclusive).
    pub fn page_count(&self) -> u32 {
        if self.start > self.end {
            return 0;
        }
        self.end.saturating_sub(self.start).saturating_add(1)
    }
}

/// Validates a CUPS queue name against path traversal, option injection, and control characters.
pub fn validate_cups_queue(queue: &str) -> Result<(), PrintError> {
    if queue.is_empty() {
        return Err(PrintError::InvalidConfig(
            "CUPS queue name must not be empty".to_string(),
        ));
    }
    if queue.starts_with('-') || queue.starts_with('.') {
        return Err(PrintError::InvalidConfig(format!(
            "invalid CUPS queue name '{queue}': must not start with '-' or '.'"
        )));
    }
    if queue.contains("..") {
        return Err(PrintError::InvalidConfig(format!(
            "invalid CUPS queue name '{queue}': must not contain '..'"
        )));
    }
    for byte in queue.bytes() {
        if !(0x21..=0x7E).contains(&byte) || matches!(byte, b'/' | b'\\' | b'#') {
            return Err(PrintError::InvalidConfig(format!(
                "invalid CUPS queue name '{queue}': contains disallowed character"
            )));
        }
    }
    Ok(())
}

/// Validates a CUPS page-range string (e.g. `"1-3, 5, 8-10"`) and returns parsed segments.
pub fn validate_page_range(spec: &str) -> Result<Vec<PageRangeSegment>, PrintError> {
    let trimmed = spec.trim();
    if trimmed.is_empty() {
        return Err(PrintError::InvalidPageRange(
            spec.to_string(),
            "page range must not be empty".to_string(),
        ));
    }

    let mut segments = Vec::new();
    for raw_part in trimmed.split(',') {
        let part = raw_part.trim();
        if part.is_empty() {
            return Err(PrintError::InvalidPageRange(
                spec.to_string(),
                "empty segment in page range".to_string(),
            ));
        }

        if let Some((start_str, end_str)) = part.split_once('-') {
            let start = parse_positive_page(spec, start_str.trim())?;
            let end = parse_positive_page(spec, end_str.trim())?;
            if start > end {
                return Err(PrintError::InvalidPageRange(
                    spec.to_string(),
                    format!("range start {start} exceeds end {end}"),
                ));
            }
            segments.push(PageRangeSegment { start, end });
        } else {
            let page = parse_positive_page(spec, part)?;
            segments.push(PageRangeSegment {
                start: page,
                end: page,
            });
        }
    }

    Ok(segments)
}

fn parse_positive_page(full_spec: &str, token: &str) -> Result<u32, PrintError> {
    if token.is_empty() {
        return Err(PrintError::InvalidPageRange(
            full_spec.to_string(),
            "missing page number".to_string(),
        ));
    }
    let page: u32 = token.parse().map_err(|_| {
        PrintError::InvalidPageRange(
            full_spec.to_string(),
            format!("'{token}' is not a valid page number"),
        )
    })?;
    if page == 0 {
        return Err(PrintError::InvalidPageRange(
            full_spec.to_string(),
            "page numbers must start at 1".to_string(),
        ));
    }
    Ok(page)
}

/// Normalizes a validated page range into a compact CUPS string (`"1-3,5,8-10"`).
pub fn normalize_page_range(segments: &[PageRangeSegment]) -> String {
    segments
        .iter()
        .map(|s| {
            if s.start == s.end {
                s.start.to_string()
            } else {
                format!("{}-{}", s.start, s.end)
            }
        })
        .collect::<Vec<_>>()
        .join(",")
}

/// Estimates how many pages from a document with `doc_pages` total pages are selected by `segments`.
pub fn count_selected_pages(segments: &[PageRangeSegment], doc_pages: Option<u32>) -> u32 {
    let mut intervals: Vec<(u32, u32)> = segments
        .iter()
        .filter_map(|seg| {
            let end = match doc_pages {
                Some(max_pages) => seg.end.min(max_pages),
                None => seg.end,
            };
            (seg.start <= end).then_some((seg.start, end))
        })
        .collect();

    if intervals.is_empty() {
        return 0;
    }

    intervals.sort_unstable_by_key(|&(start, end)| (start, end));

    let mut total: u32 = 0;
    let (mut cur_start, mut cur_end) = intervals[0];
    for (start, end) in intervals.into_iter().skip(1) {
        if start <= cur_end.saturating_add(1) {
            cur_end = cur_end.max(end);
        } else {
            total = total.saturating_add(cur_end.saturating_sub(cur_start).saturating_add(1));
            cur_start = start;
            cur_end = end;
        }
    }
    total.saturating_add(cur_end.saturating_sub(cur_start).saturating_add(1))
}

/// Builds the full `lp` argument vector (excluding `-d <queue>` and the trailing file path)
/// for a given printer, per-job settings, and optional preset auth options.
///
/// Preset auth options are emitted FIRST, followed by explicit per-job layout options so
/// per-job settings deterministically override any preset layout defaults.
pub fn build_lp_args(
    printer: &PrinterConfig,
    settings: &PrintSettings,
    auth: Option<&PresetAuthOptions>,
) -> Result<Vec<String>, PrintError> {
    if settings.copies == 0 || settings.copies > 999 {
        return Err(PrintError::InvalidCopies(settings.copies));
    }

    let normalized_range = match settings.page_range.as_deref() {
        Some(raw) if !raw.trim().is_empty() => {
            let segments = validate_page_range(raw)?;
            Some(normalize_page_range(&segments))
        }
        _ => None,
    };

    let mut args = Vec::new();

    // 1. Emit extracted Konica Minolta auth/output options first.
    if let Some(auth_opts) = auth {
        for (key, value) in auth_opts.cups_option_pairs() {
            args.push("-o".to_string());
            args.push(format!("{key}={value}"));
        }
    }

    // 2. Copies
    args.push("-n".to_string());
    args.push(settings.copies.to_string());

    // 3. Driver-specific PPD options (explicit per-job settings always override preset layout)
    match printer.driver_dialect {
        DriverDialect::KonicaMinoltaC458 => {
            let page_size = match settings.paper_size {
                PaperSize::A4 => "PageSize=A4JIS",
                PaperSize::A3 => "PageSize=A3JIS",
            };
            push_opt(&mut args, page_size);

            let input_slot = match settings.paper_source {
                PaperSource::Auto => "KMInputSlot=Auto",
                PaperSource::BypassTray => "KMInputSlot=BypassTray",
            };
            push_opt(&mut args, input_slot);

            match settings.color_mode {
                ColorMode::Grayscale => {
                    push_opt(&mut args, "SelectColor=Grayscale");
                    push_opt(&mut args, "ColorModel=Gray");
                }
                ColorMode::Color => {
                    push_opt(&mut args, "SelectColor=Color");
                    push_opt(&mut args, "ColorModel=CMYK");
                }
            }

            match settings.duplex_mode {
                DuplexMode::OneSided => {
                    push_opt(&mut args, "KMDuplex=Single");
                }
                DuplexMode::TwoSidedLongEdge => {
                    push_opt(&mut args, "KMDuplex=Double");
                    push_opt(&mut args, "Binding=LeftBinding");
                }
                DuplexMode::TwoSidedShortEdge => {
                    push_opt(&mut args, "KMDuplex=Double");
                    push_opt(&mut args, "Binding=TopBinding");
                }
            }

            let collate_enabled = settings.collate;
            push_opt(
                &mut args,
                if collate_enabled {
                    "KMCollate=True"
                } else {
                    "KMCollate=False"
                },
            );
            let offset_enabled = settings.copies > 1 && collate_enabled;
            push_opt(
                &mut args,
                if offset_enabled {
                    "Offset=True"
                } else {
                    "Offset=False"
                },
            );
        }
        DriverDialect::GenericCups => {
            let media = match settings.paper_size {
                PaperSize::A4 => "media=iso_a4_210x297mm",
                PaperSize::A3 => "media=iso_a3_297x420mm",
            };
            push_opt(&mut args, media);

            if settings.paper_source == PaperSource::BypassTray {
                push_opt(&mut args, "InputSlot=Manual");
            }

            let color = match settings.color_mode {
                ColorMode::Grayscale => "print-color-mode=monochrome",
                ColorMode::Color => "print-color-mode=color",
            };
            push_opt(&mut args, color);

            let sides = match settings.duplex_mode {
                DuplexMode::OneSided => "sides=one-sided",
                DuplexMode::TwoSidedLongEdge => "sides=two-sided-long-edge",
                DuplexMode::TwoSidedShortEdge => "sides=two-sided-short-edge",
            };
            push_opt(&mut args, sides);

            if settings.copies > 1 && settings.collate {
                push_opt(&mut args, "Collate=True");
            }
        }
    }

    // 4. Standard CUPS filter options
    if let Some(range) = normalized_range {
        args.push("-o".to_string());
        args.push(format!("page-ranges={range}"));
    }

    if settings.scaling_mode == ScalingMode::FitToPage {
        push_opt(&mut args, "fit-to-page");
    }

    Ok(args)
}

fn push_opt(args: &mut Vec<String>, option: &str) {
    args.push("-o".to_string());
    args.push(option.to_string());
}

/// Parses a CUPS job ID from standard `lp` stdout (e.g. `request id is KONICA_MINOLTA_bizhub_C458-42 (1 file(s))`).
pub fn parse_cups_job_id(stdout: &str) -> Option<String> {
    let trimmed = stdout.trim();
    if let Some(rest) = trimmed.strip_prefix("request id is ") {
        let token = rest.split_whitespace().next()?;
        if !token.is_empty() {
            return Some(token.to_string());
        }
    }
    None
}
