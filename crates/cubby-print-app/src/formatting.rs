use crate::presets::LocalPrintPreset;
use cubby_print::{
    ColorMode, DuplexMode, MarkerSupplyStatus, PaperSize, PaperSource, PrintError, PrinterState,
    ScalingMode,
};

pub(crate) fn plural(count: impl Into<u64>, singular: &str, plural_word: &str) -> String {
    let n = count.into();
    if n == 1 {
        format!("{n} {singular}")
    } else {
        format!("{n} {plural_word}")
    }
}

pub(crate) fn truncate_label(text: &str, max_chars: usize) -> String {
    let mut chars = text.chars();
    let prefix: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{prefix}…")
    } else {
        prefix
    }
}

pub(crate) fn format_short_job_id(job_id: &str) -> String {
    if let Some((_, tail)) = job_id.rsplit_once('-') {
        if !tail.is_empty() && tail.chars().all(|c| c.is_ascii_digit()) {
            return format!("#{tail}");
        }
    }
    truncate_label(job_id, 16)
}

pub(crate) fn paper_size_label(size: PaperSize) -> &'static str {
    match size {
        PaperSize::A4 => "A4",
        PaperSize::A3 => "A3",
    }
}

pub(crate) fn paper_source_label(source: PaperSource) -> &'static str {
    match source {
        PaperSource::Auto => "Auto Tray",
        PaperSource::BypassTray => "Bypass Tray",
    }
}

pub(crate) fn color_mode_label(mode: ColorMode) -> &'static str {
    match mode {
        ColorMode::Color => "Color",
        ColorMode::Grayscale => "Grayscale",
    }
}

pub(crate) fn duplex_mode_label(mode: DuplexMode) -> &'static str {
    match mode {
        DuplexMode::OneSided => "1-Sided",
        DuplexMode::TwoSidedLongEdge => "2-Sided Long",
        DuplexMode::TwoSidedShortEdge => "2-Sided Short",
    }
}

pub(crate) fn scaling_mode_label(mode: ScalingMode) -> &'static str {
    match mode {
        ScalingMode::ActualSize => "Actual Size",
        ScalingMode::FitToPage => "Fit to Page",
    }
}

pub(crate) fn scaling_mode_short_label(mode: ScalingMode) -> &'static str {
    match mode {
        ScalingMode::ActualSize => "Actual",
        ScalingMode::FitToPage => "Fit",
    }
}

pub(crate) fn printer_state_label(state: PrinterState) -> &'static str {
    match state {
        PrinterState::Idle => "Ready",
        PrinterState::Processing => "Printing",
        PrinterState::Stopped => "Stopped",
        PrinterState::Unknown => "Unknown",
    }
}

/// Normalizes an IPP consumable marker level into a `0.0..=100.0` percentage.
///
/// When `high_level` is positive (e.g. `1000` on some printers), scales `level / high_level * 100`.
/// Returns `None` when the printer reports a missing or negative sentinel level (`-1`, `-2`, `-3`).
pub fn normalize_marker_pct(marker: &MarkerSupplyStatus) -> Option<f32> {
    let level = marker.level.filter(|l| *l >= 0)?;
    let pct = match marker.high_level {
        Some(high) if high > 0 => ((level as f32 / high as f32) * 100.0).round(),
        _ => level as f32,
    };
    Some(pct.clamp(0.0, 100.0))
}

pub(crate) fn format_profile_tooltip(preset: &LocalPrintPreset) -> String {
    let s = &preset.settings;
    format!(
        "{} • {} • {} • {} • {} • {}",
        paper_size_label(s.paper_size),
        paper_source_label(s.paper_source),
        plural(s.copies, "copy", "copies"),
        color_mode_label(s.color_mode),
        duplex_mode_label(s.duplex_mode),
        scaling_mode_label(s.scaling_mode),
    )
}

pub(crate) fn format_print_error(err: &PrintError) -> String {
    match err {
        PrintError::SafetyCapExceeded(msg) => format!("Safety limit reached: {msg}"),
        PrintError::PreflightBlocked(reason) => {
            format!("Printer check stopped batch: {reason}")
        }
        PrintError::PresetAuthInvalid {
            summary, fix_hints, ..
        } => {
            if fix_hints.is_empty() {
                format!("Authentication preset issue: {summary}")
            } else {
                format!(
                    "Authentication preset issue: {summary} How to fix: {}",
                    fix_hints.join(" ")
                )
            }
        }
        other => other.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_marker_pct_scales_against_high_level_and_clamps() {
        let scaled = MarkerSupplyStatus {
            name: "Cyan Toner".to_string(),
            marker_type: None,
            color: None,
            level: Some(120),
            low_level: Some(50),
            high_level: Some(1000),
        };
        assert_eq!(normalize_marker_pct(&scaled), Some(12.0));

        let unscaled = MarkerSupplyStatus {
            name: "Black Toner".to_string(),
            marker_type: None,
            color: None,
            level: Some(65),
            low_level: None,
            high_level: None,
        };
        assert_eq!(normalize_marker_pct(&unscaled), Some(65.0));

        let unknown = MarkerSupplyStatus {
            name: "Yellow Toner".to_string(),
            marker_type: None,
            color: None,
            level: Some(-2),
            low_level: None,
            high_level: Some(100),
        };
        assert_eq!(normalize_marker_pct(&unknown), None);

        let overflowing = MarkerSupplyStatus {
            name: "Magenta Toner".to_string(),
            marker_type: None,
            color: None,
            level: Some(1500),
            low_level: None,
            high_level: Some(1000),
        };
        assert_eq!(normalize_marker_pct(&overflowing), Some(100.0));
    }

    #[test]
    fn format_print_error_formats_safety_cap_and_preflight_cleanly() {
        let cap = PrintError::SafetyCapExceeded("too many copies".to_string());
        assert_eq!(format_print_error(&cap), "Safety limit reached: too many copies");

        let preflight = PrintError::PreflightBlocked("Paper Jam".to_string());
        assert_eq!(
            format_print_error(&preflight),
            "Printer check stopped batch: Paper Jam"
        );
    }
}
