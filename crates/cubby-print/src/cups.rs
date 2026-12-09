use crate::error::PrintError;
use crate::preset::PresetAuthOptions;
use crate::types::{
    ColorMode, CupsQueueState, DriverDialect, DuplexMode, PaperSize, PaperSource, PrintSettings,
    PrinterConfig, ScalingMode,
};

/// Default sanitized job name emitted when an item has no usable label/filename.
pub const DEFAULT_JOB_NAME: &str = "Cubby Print Job";

/// Maximum character count for sanitized PJL job/user header values.
const MAX_PJL_HEADER_CHARS: usize = 64;

/// Optional per-job metadata passed to [`build_lp_args_with_job_info`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LpJobInfo {
    /// Human-readable job title (used for `lp -t` and Konica Minolta `PMJobName`).
    pub job_name: Option<String>,
    /// macOS login username override for Konica Minolta `jp.konicaminolta.printers.loginName`.
    /// When `None`, falls back to the `USER` / `LOGNAME` environment variable.
    pub login_name: Option<String>,
}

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

/// Sanitizes a free-form string for safe inclusion in Konica Minolta PJL header options
/// (`PMJobName`, `loginName`) and `lp -t`: strips control characters, quotes, and backslashes,
/// collapses internal whitespace to single spaces, and caps length.
pub fn sanitize_pjl_value(raw: &str) -> String {
    let mut cleaned = String::with_capacity(raw.len().min(MAX_PJL_HEADER_CHARS));
    let mut prev_space = true;
    for ch in raw.chars() {
        if ch.is_control() || matches!(ch, '"' | '\'' | '\\') {
            continue;
        }
        if ch.is_whitespace() {
            if !prev_space {
                cleaned.push(' ');
                prev_space = true;
            }
            continue;
        }
        cleaned.push(ch);
        prev_space = false;
        if cleaned.chars().count() >= MAX_PJL_HEADER_CHARS {
            break;
        }
    }
    cleaned.trim().to_string()
}

fn current_os_login_name() -> Option<String> {
    std::env::var("USER")
        .ok()
        .filter(|v| !v.trim().is_empty())
        .or_else(|| {
            std::env::var("LOGNAME")
                .ok()
                .filter(|v| !v.trim().is_empty())
        })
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
    build_lp_args_with_job_info(printer, settings, auth, &LpJobInfo::default())
}

/// Builds the full `lp` argument vector including per-job metadata (job name & login name).
///
/// For `DriverDialect::KonicaMinoltaC458`, this also emits the `GENERAL` PJL trigger keys
/// required by `psToKMC759PS` (`PMSpoolFormat`, `PMJobName`, `loginName`) and sets both
/// `PageSize` and `media` so `cgpdftops` and the PPD agree on A3 vs A4 paper size.
pub fn build_lp_args_with_job_info(
    printer: &PrinterConfig,
    settings: &PrintSettings,
    auth: Option<&PresetAuthOptions>,
    job_info: &LpJobInfo,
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
    let mut has_login_name_in_auth = false;

    // 1. Emit extracted Konica Minolta auth/output options first.
    if let Some(auth_opts) = auth {
        for (key, value) in auth_opts.cups_option_pairs() {
            if key == "jp.konicaminolta.printers.loginName" && !value.trim().is_empty() {
                has_login_name_in_auth = true;
            }
            args.push("-o".to_string());
            args.push(format!("{key}={value}"));
        }
    }

    // 1b. Emit optional CUPS job title (`-t`) when a non-empty sanitized title is provided.
    let sanitized_job_name = job_info
        .job_name
        .as_deref()
        .map(sanitize_pjl_value)
        .filter(|s| !s.is_empty());
    if let Some(ref title) = sanitized_job_name {
        args.push("-t".to_string());
        args.push(title.clone());
    }

    // 2. Copies
    args.push("-n".to_string());
    args.push(settings.copies.to_string());

    // 3. Driver-specific PPD options (explicit per-job settings always override preset layout)
    match printer.driver_dialect {
        DriverDialect::KonicaMinoltaC458 => {
            // Konica Minolta GENERAL PJL trigger keys required by psToKMC759PS
            // (see /Library/Printers/KONICAMINOLTA/C759/Plist/FilterCustomize.plist).
            push_opt(
                &mut args,
                "com.apple.print.DocumentTicket.PMSpoolFormat=application/pdf",
            );
            let pm_job_name = sanitized_job_name
                .as_deref()
                .unwrap_or(DEFAULT_JOB_NAME);
            args.push("-o".to_string());
            args.push(format!("com.apple.print.JobInfo.PMJobName={pm_job_name}"));

            if !has_login_name_in_auth {
                let raw_login = job_info
                    .login_name
                    .clone()
                    .or_else(current_os_login_name);
                if let Some(login) = raw_login
                    .as_deref()
                    .map(sanitize_pjl_value)
                    .filter(|s| !s.is_empty())
                {
                    args.push("-o".to_string());
                    args.push(format!("jp.konicaminolta.printers.loginName={login}"));
                }
            }

            let (page_size, media) = match settings.paper_size {
                PaperSize::A4 => ("PageSize=A4JIS", "media=A4JIS"),
                PaperSize::A3 => ("PageSize=A3JIS", "media=A3JIS"),
            };
            push_opt(&mut args, page_size);
            push_opt(&mut args, media);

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

/// Parses `LC_ALL=C lpstat -p <queue>` and `LC_ALL=C lpstat -a <queue>` outputs into a structured
/// [`CupsQueueState`], returning `None` if `lpstat` failed for a non-destination reason (e.g. CUPS daemon error).
pub fn parse_lpstat_queue_state(
    queue_name: &str,
    p_success: bool,
    p_stdout: &str,
    p_stderr: &str,
    a_success: bool,
    a_stdout: &str,
) -> Option<CupsQueueState> {
    if !p_success {
        let lower_err = p_stderr.to_ascii_lowercase();
        let is_missing_dest = lower_err.contains("invalid destination")
            || lower_err.contains("unknown destination")
            || lower_err.contains("does not exist");
        if !is_missing_dest {
            return None;
        }
        return Some(CupsQueueState {
            queue_name: queue_name.to_string(),
            exists: false,
            enabled: false,
            accepting_requests: false,
            status_detail: Some(p_stderr.trim().to_string()).filter(|s| !s.is_empty()),
            blocking_errors: vec![format!(
                "Local macOS printer queue '{queue_name}' was not found on this Mac."
            )],
            fix_hints: vec![
                "Open System Settings -> Printers & Scanners and confirm this printer is installed."
                    .to_string(),
                "Or open Printer Settings in Cubby and select an installed macOS printer."
                    .to_string(),
            ],
        });
    }

    let p_lines: Vec<&str> = p_stdout
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    let first_p = p_lines.first().copied().unwrap_or("");
    let lower_p = first_p.to_ascii_lowercase();

    let enabled = !lower_p.contains("disabled since");
    let detail_p = p_lines
        .iter()
        .skip(1)
        .map(|s| s.trim())
        .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("reason unknown"))
        .collect::<Vec<_>>()
        .join("; ");

    let accepting_requests = if a_success {
        let first_a = a_stdout.lines().next().unwrap_or("").to_ascii_lowercase();
        !first_a.contains("not accepting requests")
    } else {
        true
    };
    let detail_a = if a_success && !accepting_requests {
        a_stdout
            .lines()
            .skip(1)
            .map(str::trim)
            .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("reason unknown"))
            .collect::<Vec<_>>()
            .join("; ")
    } else {
        String::new()
    };

    let mut blocking_errors = Vec::new();
    let mut fix_hints = Vec::new();

    if !enabled {
        let mut msg = format!(
            "Local macOS printer queue '{queue_name}' is paused/disabled — jobs will wait on your Mac and never reach the printer."
        );
        if !detail_p.is_empty() {
            msg.push_str(&format!(" ({detail_p})"));
        }
        blocking_errors.push(msg);
        fix_hints.push(
            "Open System Settings -> Printers & Scanners -> select this printer -> Printer Queue -> click Resume."
                .to_string(),
        );
        fix_hints.push(format!("Or run in Terminal: cupsenable {queue_name}"));
    }

    if !accepting_requests {
        let mut msg = format!(
            "Local macOS printer queue '{queue_name}' is not accepting print jobs."
        );
        if !detail_a.is_empty() {
            msg.push_str(&format!(" ({detail_a})"));
        }
        blocking_errors.push(msg);
        fix_hints.push(format!(
            "Re-enable job acceptance in System Settings -> Printers & Scanners, or run: cupsaccept {queue_name}"
        ));
    }

    let status_detail = if !detail_p.is_empty() {
        Some(detail_p)
    } else if !detail_a.is_empty() {
        Some(detail_a)
    } else if !first_p.is_empty() {
        Some(first_p.to_string())
    } else {
        None
    };

    Some(CupsQueueState {
        queue_name: queue_name.to_string(),
        exists: true,
        enabled,
        accepting_requests,
        status_detail,
        blocking_errors,
        fix_hints,
    })
}
