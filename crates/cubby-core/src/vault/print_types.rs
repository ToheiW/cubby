//! Platform-independent print profile & settings value types.
//!
//! When the `printing` feature is enabled, these types are re-exported directly from
//! `cubby-print` so desktop `tauri-specta` bindings and CUPS batch printing share the
//! exact same Rust types. When `printing` is disabled (e.g. iOS / `--no-default-features`),
//! identical pure-Rust definitions and validation/page-counting helpers are compiled with
//! zero CUPS or `plist` dependencies.

#[cfg(feature = "printing")]
pub use cubby_print::{
    estimate_file_page_count, validate_page_range, ColorMode, DuplexMode, PaperSize, PaperSource,
    PrintSettings, PrintSettingsPatch, ScalingMode,
};

#[cfg(not(feature = "printing"))]
mod pure_rust {
    use std::fs;
    use std::path::Path;

    use serde::{Deserialize, Serialize};

    fn default_true() -> bool {
        true
    }

    fn default_copies() -> u16 {
        1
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

    /// A validated inclusive 1-based page range segment (`start..=end`).
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub struct PageRangeSegment {
        pub start: u32,
        pub end: u32,
    }

    fn parse_positive_page(full_spec: &str, token: &str) -> Result<u32, String> {
        if token.is_empty() {
            return Err(format!("invalid page range '{full_spec}': missing page number"));
        }
        let page: u32 = token.parse().map_err(|_| {
            format!("invalid page range '{full_spec}': '{token}' is not a valid page number")
        })?;
        if page == 0 {
            return Err(format!(
                "invalid page range '{full_spec}': page numbers must be >= 1"
            ));
        }
        Ok(page)
    }

    /// Validates a CUPS-style page-range string (e.g. `"1-3, 5, 8-10"`).
    pub fn validate_page_range(spec: &str) -> Result<Vec<PageRangeSegment>, String> {
        let trimmed = spec.trim();
        if trimmed.is_empty() {
            return Err(format!(
                "invalid page range '{spec}': page range must not be empty"
            ));
        }

        let mut segments = Vec::new();
        for raw_part in trimmed.split(',') {
            let part = raw_part.trim();
            if part.is_empty() {
                return Err(format!(
                    "invalid page range '{spec}': empty segment in page range"
                ));
            }

            if let Some((start_str, end_str)) = part.split_once('-') {
                let start = parse_positive_page(spec, start_str.trim())?;
                let end = parse_positive_page(spec, end_str.trim())?;
                if start > end {
                    return Err(format!(
                        "invalid page range '{spec}': range start {start} exceeds end {end}"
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

    /// Estimates the page count of a printable file, defaulting to `1` when unknown.
    pub fn estimate_file_page_count(path: &Path) -> u32 {
        let is_pdf = path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("pdf"));
        if !is_pdf {
            return 1;
        }

        let Ok(bytes) = fs::read(path) else {
            return 1;
        };
        count_pdf_pages_heuristic(&bytes).unwrap_or(1).max(1)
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
}

#[cfg(not(feature = "printing"))]
pub use pure_rust::{
    estimate_file_page_count, validate_page_range, ColorMode, DuplexMode, PaperSize, PaperSource,
    PrintSettings, PrintSettingsPatch, ScalingMode,
};
