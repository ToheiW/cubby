//! Pure-Rust, cross-platform (macOS + iOS) direct TCP 9100 PJL+PDF printing,
//! cross-platform IPP `Get-Printer-Attributes` telemetry over raw TCP,
//! Konica Minolta `@PJL` authentication block validation/redaction, and
//! (on macOS) offline `psToKMC759PS` PJL auth extraction.

use crate::cups::{sanitize_pjl_value, validate_page_range, DEFAULT_JOB_NAME};
use crate::error::PrintError;
use crate::ipp::{
    classify_printer_status, decode_get_printer_attributes, encode_get_printer_attributes,
};
use crate::types::{
    ColorMode, DriverDialect, DuplexMode, PaperSize, PaperSource, PresetAuthStatus, PrintSettings,
    PrinterConfig, PrinterStatus,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::fmt;
use std::io::{Read, Write};
use std::net::{Shutdown, TcpStream, ToSocketAddrs};
use std::time::Duration;

#[cfg(target_os = "macos")]
use crate::cups::validate_cups_queue;
#[cfg(target_os = "macos")]
use crate::preset::{inspect_printer_auth, load_preset_auth_options};
#[cfg(target_os = "macos")]
use crate::runtime::PrintRuntime;

/// Default raw TCP/JetDirect port for direct PJL+PDF printing.
pub const DEFAULT_RAW_TCP_PORT: u16 = 9100;

/// Default timeout for raw TCP 9100 job submission.
pub const DEFAULT_DIRECT_TCP_TIMEOUT: Duration = Duration::from_secs(15);

/// Maximum IPP HTTP response size (1 MiB) to guard against unbounded reads.
pub const MAX_DIRECT_IPP_RESPONSE_BYTES: usize = 1024 * 1024;

/// Universal Exit Language (UEL) escape sequence framing PJL jobs.
pub const PJL_UEL: &[u8] = b"\x1b%-12345X";

/// macOS Konica Minolta C759/C458 CUPS filter binary used offline to expand
/// encrypted macOS Print Preset options into `@PJL SET` directives.
pub const KM_FILTER_PATH: &str = "/Library/Printers/KONICAMINOLTA/C759/Filters/psToKMC759PS";

/// Allowlisted Konica Minolta `@PJL SET` authentication, header, and output-method keys
/// verified against `/Library/Printers/KONICAMINOLTA/C759/Plist/FilterCustomize.plist`.
///
/// Layout directives (`COPIES`, `QTY`, `PAPER`, `DUPLEX`, `PLANESINUSE`, `JOBNAME`, etc.)
/// are intentionally excluded so per-job settings always take precedence.
pub const KM_PJL_AUTH_ALLOWED_KEYS: &[&str] = &[
    "KMDRIVER",
    "STRINGCODESET",
    "KMCOETYPE",
    "USERNAME",
    "BOXHOLDTYPE",
    "BOXHOLD",
    "BOXNUM",
    "BOXFILENAME",
    "HOLD",
    "HOLDKEY",
    "KMUSERNAME",
    "KMUSERKEY2",
    "KMSECTIONNAME",
    "KMSECTIONKEY2",
    "KMCERTSELECTTYPE",
    "KMCERTSERVTYPE",
    "KMCERTSERVNUM",
    "KMCERTSIMPLEAUTHREQ",
    "KMCERTDOMNAME",
    "KMCERTDEPTCODE",
    "KMCERTDEPTKEY2",
    "KMNSENABLE",
    "KMNSUSER",
    "KMNSPASSWORD",
    "KMNSPROJECTCODE",
    "KMNSPROJECTPASS",
];

/// Sensitive Konica Minolta PJL keys whose values must ALWAYS be redacted in `Debug` and logs.
pub const KM_PJL_REDACTED_KEYS: &[&str] = &[
    "KMUSERKEY2",
    "KMSECTIONKEY2",
    "KMCERTDEPTKEY2",
    "HOLDKEY",
    "KMNSPASSWORD",
    "KMNSPROJECTPASS",
];

fn default_raw_port() -> u16 {
    DEFAULT_RAW_TCP_PORT
}

fn default_max_copies_per_item() -> u16 {
    100
}

fn default_max_total_sheets_per_batch() -> u32 {
    500
}

/// Direct network printer configuration provisioned for iOS or direct TCP 9100 printing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct DirectPrinterConfig {
    pub id: String,
    pub name: String,
    pub host: String,
    #[serde(default = "default_raw_port")]
    pub raw_port: u16,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ipp_uri: Option<String>,
    #[serde(default)]
    pub driver_dialect: DriverDialect,
    #[serde(default)]
    pub is_default: bool,
    #[serde(default = "default_max_copies_per_item")]
    pub max_copies_per_item: u16,
    #[serde(default = "default_max_total_sheets_per_batch")]
    pub max_total_sheets_per_batch: u32,
    #[serde(default)]
    pub requires_km_auth: bool,
}

/// Alias matching the iOS provisioning domain term.
pub type ProvisionedMobilePrinter = DirectPrinterConfig;

impl DirectPrinterConfig {
    /// Derives a [`DirectPrinterConfig`] from a desktop [`PrinterConfig`] and resolved network host.
    pub fn from_printer_config(
        printer: &PrinterConfig,
        host: impl Into<String>,
        raw_port: Option<u16>,
    ) -> Self {
        Self {
            id: printer.id.clone(),
            name: printer.name.clone(),
            host: host.into(),
            raw_port: raw_port.unwrap_or(DEFAULT_RAW_TCP_PORT),
            ipp_uri: printer.ipp_uri.clone(),
            driver_dialect: printer.driver_dialect,
            is_default: printer.is_default,
            max_copies_per_item: printer.max_copies_per_item,
            max_total_sheets_per_batch: printer.max_total_sheets_per_batch,
            requires_km_auth: printer.driver_dialect == DriverDialect::KonicaMinoltaC458,
        }
    }

    /// Returns true if this printer requires validated Konica Minolta PJL authentication.
    pub fn needs_km_auth(&self) -> bool {
        self.requires_km_auth || self.driver_dialect == DriverDialect::KonicaMinoltaC458
    }
}

/// Extracts the host portion of an `http://` or `ipp://` URI, if valid.
pub fn extract_host_from_ipp_uri(uri: &str) -> Option<String> {
    parse_ipp_endpoint(uri).ok().map(|e| e.host)
}

/// Returns true if `key` is an allowlisted Konica Minolta PJL auth/header key.
pub fn is_allowed_km_pjl_key(key: &str) -> bool {
    KM_PJL_AUTH_ALLOWED_KEYS
        .iter()
        .any(|k| k.eq_ignore_ascii_case(key))
}

/// Returns true if a PJL key holds sensitive credentials and must be redacted.
pub fn is_sensitive_pjl_key(key: &str) -> bool {
    let upper = key.trim().to_ascii_uppercase();
    KM_PJL_REDACTED_KEYS.iter().any(|k| *k == upper)
        || upper.contains("KEY")
        || upper.contains("PASS")
        || upper.contains("SECRET")
}

/// Parses a single `@PJL SET <KEY> = <VALUE>` line, returning `(UPPER_KEY, raw_value)`.
fn parse_pjl_set_line(line: &str) -> Option<(String, &str)> {
    let trimmed = line.trim();
    if trimmed.len() < 9 {
        return None;
    }
    let prefix = &trimmed[..9];
    if !prefix.eq_ignore_ascii_case("@PJL SET ") {
        return None;
    }
    let rest = trimmed[9..].trim();
    let (key, value) = rest.split_once('=')?;
    let key = key.trim();
    if key.is_empty() || !key.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
        return None;
    }
    Some((key.to_ascii_uppercase(), value.trim()))
}

fn unquote_pjl_value(raw: &str) -> &str {
    let trimmed = raw.trim();
    if trimmed.len() >= 2 && trimmed.starts_with('"') && trimmed.ends_with('"') {
        &trimmed[1..trimmed.len() - 1]
    } else {
        trimmed
    }
}

fn redact_pjl_line(line: &str) -> String {
    if let Some((key, _)) = parse_pjl_set_line(line) {
        if is_sensitive_pjl_key(&key) {
            return format!("@PJL SET {key} = \"[REDACTED]\"");
        }
    }
    line.to_string()
}

/// Opaque, validated collection of Konica Minolta `@PJL SET ...` authentication and
/// output-method directives for direct TCP 9100 submission.
///
/// Its [`fmt::Debug`] implementation redacts all credential values (`[REDACTED]`).
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KmPjlAuthBlock {
    lines: Vec<String>,
}

impl KmPjlAuthBlock {
    /// Creates an empty auth block.
    pub fn empty() -> Self {
        Self { lines: Vec::new() }
    }

    /// Validates and constructs a [`KmPjlAuthBlock`] from raw `@PJL SET ...` lines.
    ///
    /// Rejects any line containing control characters (`\r`, `\n`, `\0`, `ESC`),
    /// non-`@PJL SET` commands, or keys outside [`KM_PJL_AUTH_ALLOWED_KEYS`].
    pub fn from_lines<I, S>(lines: I) -> Result<Self, PrintError>
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        let mut validated = Vec::new();
        for raw in lines {
            let s = raw.into();
            if s.bytes().any(|b| b < 0x20 || b == 0x7F) {
                return Err(PrintError::InvalidConfig(
                    "PJL auth line must not contain control characters or embedded newlines"
                        .to_string(),
                ));
            }
            let trimmed = s.trim();
            if trimmed.is_empty() {
                continue;
            }
            let Some((key, _val)) = parse_pjl_set_line(trimmed) else {
                return Err(PrintError::InvalidConfig(
                    "PJL auth line must be a valid '@PJL SET <KEY> = <VALUE>' directive"
                        .to_string(),
                ));
            };
            if !is_allowed_km_pjl_key(&key) {
                return Err(PrintError::InvalidConfig(format!(
                    "disallowed PJL directive key '{key}' in Konica Minolta auth block"
                )));
            }
            validated.push(trimmed.to_string());
        }
        Ok(Self { lines: validated })
    }

    /// Returns true if no PJL lines are present.
    pub fn is_empty(&self) -> bool {
        self.lines.is_empty()
    }

    /// Returns the raw validated `@PJL SET ...` lines (do NOT log these directly).
    pub fn lines(&self) -> &[String] {
        &self.lines
    }

    /// Consumes the block and returns the validated lines.
    pub fn into_lines(self) -> Vec<String> {
        self.lines
    }

    /// Returns lines with all sensitive credential values replaced by `[REDACTED]`.
    pub fn redacted_lines(&self) -> Vec<String> {
        self.lines.iter().map(|l| redact_pjl_line(l)).collect()
    }

    /// Returns the sorted list of PJL keys present (without values).
    pub fn detected_keys(&self) -> Vec<String> {
        let mut keys = BTreeSet::new();
        for line in &self.lines {
            if let Some((k, _)) = parse_pjl_set_line(line) {
                keys.insert(k);
            }
        }
        keys.into_iter().collect()
    }

    fn get_value(&self, target_key: &str) -> Option<&str> {
        self.lines.iter().rev().find_map(|line| {
            let (k, v) = parse_pjl_set_line(line)?;
            if k.eq_ignore_ascii_case(target_key) {
                Some(v)
            } else {
                None
            }
        })
    }

    fn has_key(&self, target_key: &str) -> bool {
        self.get_value(target_key).is_some()
    }
}

impl fmt::Debug for KmPjlAuthBlock {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("KmPjlAuthBlock")
            .field("lines", &self.redacted_lines())
            .finish()
    }
}

/// Validation status for a direct Konica Minolta PJL authentication block.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub enum KmPjlAuthStatus {
    /// Printer does not require Konica Minolta PJL authentication.
    NotRequired,
    /// Validated Konica Minolta PJL authentication directives are present and complete.
    Ready,
    /// Required Konica Minolta PJL auth lines are missing or contain only non-auth headers.
    MissingAuth,
    /// Konica Minolta auth mode is enabled, but required credential lines are missing or empty.
    IncompleteCredentials,
    /// Auth block contains malformed or disallowed PJL directives.
    InvalidDirective,
}

/// Secret-free diagnostic inspection of a [`KmPjlAuthBlock`] for a [`DirectPrinterConfig`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct KmPjlAuthInspection {
    pub status: KmPjlAuthStatus,
    pub summary: String,
    #[serde(default)]
    pub fix_hints: Vec<String>,
    #[serde(default)]
    pub detected_keys: Vec<String>,
    pub has_user_auth: bool,
    pub has_account_track: bool,
    pub has_secure_hold: bool,
}

impl KmPjlAuthInspection {
    /// Returns true if printing is allowed with this auth state.
    pub fn is_ready(&self) -> bool {
        matches!(
            self.status,
            KmPjlAuthStatus::Ready | KmPjlAuthStatus::NotRequired
        )
    }

    /// Returns true if this auth failure is a non-overrideable hard block.
    pub fn is_hard_block(&self) -> bool {
        !self.is_ready()
    }
}

/// Strictly validates a [`KmPjlAuthBlock`] against a [`DirectPrinterConfig`].
///
/// Fails loudly whenever a Konica Minolta printer has missing, empty, header-only,
/// malformed, or incomplete authentication directives — never allowing silent unauthenticated
/// submission.
pub fn inspect_km_pjl_auth(
    printer: &DirectPrinterConfig,
    auth: Option<&KmPjlAuthBlock>,
) -> KmPjlAuthInspection {
    if !printer.needs_km_auth() {
        return KmPjlAuthInspection {
            status: KmPjlAuthStatus::NotRequired,
            summary: "Standard network printer — Konica Minolta PJL auth not required.".to_string(),
            fix_hints: Vec::new(),
            detected_keys: auth.map(KmPjlAuthBlock::detected_keys).unwrap_or_default(),
            has_user_auth: false,
            has_account_track: false,
            has_secure_hold: false,
        };
    }

    let Some(block) = auth.filter(|b| !b.is_empty()) else {
        return KmPjlAuthInspection {
            status: KmPjlAuthStatus::MissingAuth,
            summary: format!(
                "Konica Minolta printer '{}' is missing provisioned @PJL authentication credentials.",
                printer.name
            ),
            fix_hints: vec![
                "Sync with your paired MacBook after selecting a working macOS Print Preset with User Authentication / ID&Print enabled."
                    .to_string(),
            ],
            detected_keys: Vec::new(),
            has_user_auth: false,
            has_account_track: false,
            has_secure_hold: false,
        };
    };

    // Re-validate every line defensively (in case deserialized directly from untrusted JSON).
    for line in block.lines() {
        if line.bytes().any(|b| b < 0x20 || b == 0x7F) {
            return KmPjlAuthInspection {
                status: KmPjlAuthStatus::InvalidDirective,
                summary: "Provisioned @PJL auth block contains disallowed control characters."
                    .to_string(),
                fix_hints: vec![
                    "Re-sync with your paired MacBook to refresh provisioned printer credentials."
                        .to_string(),
                ],
                detected_keys: block.detected_keys(),
                has_user_auth: false,
                has_account_track: false,
                has_secure_hold: false,
            };
        }
        match parse_pjl_set_line(line) {
            Some((key, _)) if is_allowed_km_pjl_key(&key) => {}
            Some((key, _)) => {
                return KmPjlAuthInspection {
                    status: KmPjlAuthStatus::InvalidDirective,
                    summary: format!(
                        "Provisioned @PJL auth block contains disallowed directive '{key}'."
                    ),
                    fix_hints: vec![
                        "Re-sync with your paired MacBook to refresh provisioned printer credentials."
                            .to_string(),
                    ],
                    detected_keys: block.detected_keys(),
                    has_user_auth: false,
                    has_account_track: false,
                    has_secure_hold: false,
                };
            }
            None => {
                return KmPjlAuthInspection {
                    status: KmPjlAuthStatus::InvalidDirective,
                    summary: "Provisioned @PJL auth block contains a malformed PJL line."
                        .to_string(),
                    fix_hints: vec![
                        "Re-sync with your paired MacBook to refresh provisioned printer credentials."
                            .to_string(),
                    ],
                    detected_keys: block.detected_keys(),
                    has_user_auth: false,
                    has_account_track: false,
                    has_secure_hold: false,
                };
            }
        }
    }

    let detected_keys = block.detected_keys();

    let box_hold_type = block
        .get_value("BOXHOLDTYPE")
        .map(unquote_pjl_value)
        .map(str::trim);
    let is_private_user = box_hold_type.is_some_and(|v| v.eq_ignore_ascii_case("PRIVATE"));
    let is_public_user = box_hold_type.is_some_and(|v| v.eq_ignore_ascii_case("PUBLIC"));

    let has_km_username = block
        .get_value("KMUSERNAME")
        .is_some_and(|v| !unquote_pjl_value(v).trim().is_empty());
    let has_km_user_key = block
        .get_value("KMUSERKEY2")
        .is_some_and(|v| !unquote_pjl_value(v).trim().is_empty());

    let has_section_name = block
        .get_value("KMSECTIONNAME")
        .is_some_and(|v| !unquote_pjl_value(v).trim().is_empty());
    let has_section_key = block
        .get_value("KMSECTIONKEY2")
        .is_some_and(|v| !unquote_pjl_value(v).trim().is_empty());
    let has_account_track = has_section_name || has_section_key;

    let has_cert_dept = block
        .get_value("KMCERTDEPTCODE")
        .is_some_and(|v| !unquote_pjl_value(v).trim().is_empty());
    let has_ns_user = block
        .get_value("KMNSUSER")
        .is_some_and(|v| !unquote_pjl_value(v).trim().is_empty());

    let hold_mode = block.get_value("HOLD").map(unquote_pjl_value).map(str::trim);
    let has_secure_hold = hold_mode
        .is_some_and(|v| !v.is_empty() && !v.eq_ignore_ascii_case("OFF"))
        || block.has_key("HOLDKEY")
        || block.has_key("BOXHOLD");

    // 1. Private user auth explicitly set (or KMUSERNAME / KMUSERKEY2 partially present):
    //    both KMUSERNAME and KMUSERKEY2 must be non-empty.
    if is_private_user || (!is_public_user && (block.has_key("KMUSERNAME") || block.has_key("KMUSERKEY2")))
    {
        if !has_km_username || !has_km_user_key {
            let missing = match (has_km_username, has_km_user_key) {
                (false, false) => "both KMUSERNAME and KMUSERKEY2",
                (false, true) => "KMUSERNAME",
                (true, false) => "KMUSERKEY2",
                (true, true) => unreachable!(),
            };
            return KmPjlAuthInspection {
                status: KmPjlAuthStatus::IncompleteCredentials,
                summary: format!(
                    "Konica Minolta printer '{}' has incomplete User Authentication PJL lines (missing {missing}).",
                    printer.name
                ),
                fix_hints: vec![
                    "Verify your macOS Print Preset has both Username and Password saved, then re-sync with your paired MacBook."
                        .to_string(),
                ],
                detected_keys,
                has_user_auth: false,
                has_account_track,
                has_secure_hold,
            };
        }
    }

    let valid_user_auth = (has_km_username && has_km_user_key) || is_public_user;

    if valid_user_auth || has_account_track || has_cert_dept || has_ns_user || has_secure_hold {
        let mut active_parts = Vec::new();
        if valid_user_auth {
            active_parts.push("User Auth");
        }
        if has_account_track {
            active_parts.push("Account Track");
        }
        if has_cert_dept || has_ns_user {
            active_parts.push("Server Auth");
        }
        if has_secure_hold {
            active_parts.push("Secure/Box Hold");
        }
        return KmPjlAuthInspection {
            status: KmPjlAuthStatus::Ready,
            summary: format!("{} PJL credentials ready", active_parts.join(" + ")),
            fix_hints: Vec::new(),
            detected_keys,
            has_user_auth: valid_user_auth,
            has_account_track,
            has_secure_hold,
        };
    }

    KmPjlAuthInspection {
        status: KmPjlAuthStatus::MissingAuth,
        summary: format!(
            "Konica Minolta printer '{}' has no active @PJL authentication directives (header-only block).",
            printer.name
        ),
        fix_hints: vec![
            "Select a macOS Print Preset with active User Authentication / ID&Print on your MacBook and re-sync."
                .to_string(),
        ],
        detected_keys,
        has_user_auth: false,
        has_account_track: false,
        has_secure_hold: false,
    }
}

/// Builds a complete raw TCP 9100 PJL + PDF job stream ready for direct printer submission.
///
/// Enforces:
/// - non-empty PDF payload (starting with `%PDF-` within the first 1024 bytes)
/// - `copies` in `1..=999`
/// - valid `page_range` syntax if specified
/// - complete, validated [`KmPjlAuthBlock`] for Konica Minolta printers (HARD BLOCK if invalid/missing)
pub fn build_pjl_pdf_job_stream(
    printer: &DirectPrinterConfig,
    settings: &PrintSettings,
    job_name: &str,
    auth_block: Option<&KmPjlAuthBlock>,
    pdf_bytes: &[u8],
) -> Result<Vec<u8>, PrintError> {
    if pdf_bytes.is_empty() {
        return Err(PrintError::InvalidConfig(
            "PDF payload must not be empty".to_string(),
        ));
    }
    let header_window = &pdf_bytes[..pdf_bytes.len().min(1024)];
    if !header_window.windows(5).any(|w| w == b"%PDF-") {
        return Err(PrintError::InvalidConfig(
            "payload does not appear to be a valid PDF document (missing %PDF- header)".to_string(),
        ));
    }

    if settings.copies == 0 || settings.copies > 999 {
        return Err(PrintError::InvalidCopies(settings.copies));
    }

    if let Some(raw_range) = settings.page_range.as_deref() {
        if !raw_range.trim().is_empty() {
            validate_page_range(raw_range)?;
        }
    }

    // Hard-block Konica Minolta submission if auth is missing/invalid/incomplete.
    let auth_inspection = inspect_km_pjl_auth(printer, auth_block);
    if auth_inspection.is_hard_block() {
        return Err(PrintError::PresetAuthInvalid {
            queue: printer.id.clone(),
            preset_name: "provisioned-pjl-auth".to_string(),
            status: map_km_auth_status_to_preset_status(auth_inspection.status),
            summary: auth_inspection.summary,
            fix_hints: auth_inspection.fix_hints,
        });
    }

    let sanitized_name = {
        let s = sanitize_pjl_value(job_name);
        if s.is_empty() {
            DEFAULT_JOB_NAME.to_string()
        } else {
            s
        }
    };

    let mut stream = Vec::with_capacity(pdf_bytes.len() + 1024);

    // 1. UEL + @PJL JOB header
    stream.extend_from_slice(PJL_UEL);
    push_pjl_line(&mut stream, &format!("@PJL JOB NAME=\"{sanitized_name}\""));

    // 2. Konica Minolta driver header + validated auth PJL lines
    if printer.driver_dialect == DriverDialect::KonicaMinoltaC458 {
        let has_kmdriver = auth_block.is_some_and(|b| b.has_key("KMDRIVER"));
        let has_codeset = auth_block.is_some_and(|b| b.has_key("STRINGCODESET"));
        let has_coetype = auth_block.is_some_and(|b| b.has_key("KMCOETYPE"));

        if !has_kmdriver {
            push_pjl_line(&mut stream, "@PJL SET KMDRIVER = ON");
        }
        if !has_codeset {
            push_pjl_line(&mut stream, "@PJL SET STRINGCODESET = UTF8");
        }
        if !has_coetype {
            push_pjl_line(&mut stream, "@PJL SET KMCOETYPE = 2");
        }

        if let Some(block) = auth_block {
            for line in block.lines() {
                push_pjl_line(&mut stream, line);
            }
        }

        push_pjl_line(
            &mut stream,
            &format!("@PJL SET JOBNAME = \"{sanitized_name}\""),
        );
    } else if let Some(block) = auth_block {
        for line in block.lines() {
            push_pjl_line(&mut stream, line);
        }
    }

    // 3. Explicit per-job layout PJL directives
    // Emit only QTY (collated sets) or COPIES (uncollated) — never both — because PJL
    // controllers treat the last-seen copy directive as authoritative, so following
    // `QTY = N` with `COPIES = 1` resets the job back to 1 copy.
    if settings.collate {
        push_pjl_line(&mut stream, &format!("@PJL SET QTY = {}", settings.copies));
    } else {
        push_pjl_line(
            &mut stream,
            &format!("@PJL SET COPIES = {}", settings.copies),
        );
    }

    let paper = match settings.paper_size {
        PaperSize::A4 => "A4",
        PaperSize::A3 => "A3",
    };
    push_pjl_line(&mut stream, &format!("@PJL SET PAPER = {paper}"));

    match settings.paper_source {
        PaperSource::Auto => {
            push_pjl_line(&mut stream, "@PJL SET MEDIASOURCE = AUTO");
            push_pjl_line(&mut stream, "@PJL SET MANUALFEED = OFF");
        }
        PaperSource::BypassTray => {
            push_pjl_line(&mut stream, "@PJL SET MEDIASOURCE = MANUALFEED");
            push_pjl_line(&mut stream, "@PJL SET MANUALFEED = ON");
        }
    }

    match settings.color_mode {
        ColorMode::Grayscale => {
            push_pjl_line(&mut stream, "@PJL SET PLANESINUSE = 1");
            push_pjl_line(&mut stream, "@PJL SET RENDERMODE = GRAYSCALE");
        }
        ColorMode::Color => {
            push_pjl_line(&mut stream, "@PJL SET PLANESINUSE = 3");
            push_pjl_line(&mut stream, "@PJL SET RENDERMODE = COLOR");
        }
    }

    match settings.duplex_mode {
        DuplexMode::OneSided => {
            push_pjl_line(&mut stream, "@PJL SET DUPLEX = OFF");
        }
        DuplexMode::TwoSidedLongEdge => {
            push_pjl_line(&mut stream, "@PJL SET DUPLEX = ON");
            push_pjl_line(&mut stream, "@PJL SET BINDING = LONGEDGE");
        }
        DuplexMode::TwoSidedShortEdge => {
            push_pjl_line(&mut stream, "@PJL SET DUPLEX = ON");
            push_pjl_line(&mut stream, "@PJL SET BINDING = SHORTEDGE");
        }
    }

    let job_offset = if settings.copies > 1 && settings.collate {
        "ON"
    } else {
        "OFF"
    };
    push_pjl_line(&mut stream, &format!("@PJL SET JOBOFFSET = {job_offset}"));

    // 4. Enter PDF interpreter + raw PDF bytes + EOJ + UEL
    push_pjl_line(&mut stream, "@PJL ENTER LANGUAGE = PDF");
    stream.extend_from_slice(pdf_bytes);
    stream.extend_from_slice(b"\r\n");
    stream.extend_from_slice(PJL_UEL);
    push_pjl_line(&mut stream, "@PJL EOJ");
    stream.extend_from_slice(PJL_UEL);

    Ok(stream)
}

fn push_pjl_line(buf: &mut Vec<u8>, line: &str) {
    buf.extend_from_slice(line.as_bytes());
    buf.extend_from_slice(b"\r\n");
}

fn map_km_auth_status_to_preset_status(status: KmPjlAuthStatus) -> PresetAuthStatus {
    match status {
        KmPjlAuthStatus::NotRequired => PresetAuthStatus::NotRequired,
        KmPjlAuthStatus::Ready => PresetAuthStatus::Ready,
        KmPjlAuthStatus::MissingAuth => PresetAuthStatus::NoAuthSettings,
        KmPjlAuthStatus::IncompleteCredentials | KmPjlAuthStatus::InvalidDirective => {
            PresetAuthStatus::IncompleteCredentials
        }
    }
}

/// Network transport seam for direct TCP 9100 submission and cross-platform IPP HTTP queries.
///
/// Production code uses [`TcpDirectPrintTransport`]; tests inject an in-memory fake.
pub trait DirectPrintTransport: Send + Sync {
    /// Streams a raw PJL+PDF job payload to `host:port` over TCP.
    fn send_raw_tcp(
        &self,
        host: &str,
        port: u16,
        payload: &[u8],
        timeout: Duration,
    ) -> Result<(), PrintError>;

    /// Executes an HTTP/1.1 POST (`Content-Type: application/ipp`) over TCP and returns
    /// the raw IPP response payload.
    fn send_ipp_http(
        &self,
        ipp_uri: &str,
        body: &[u8],
        timeout: Duration,
    ) -> Result<Vec<u8>, PrintError>;
}

/// Pure-Rust `std::net::TcpStream` implementation of [`DirectPrintTransport`]
/// with zero macOS-only or external process dependencies (compiles on macOS and iOS).
#[derive(Debug, Clone, Default)]
pub struct TcpDirectPrintTransport;

impl TcpDirectPrintTransport {
    pub fn new() -> Self {
        Self
    }
}

impl DirectPrintTransport for TcpDirectPrintTransport {
    fn send_raw_tcp(
        &self,
        host: &str,
        port: u16,
        payload: &[u8],
        timeout: Duration,
    ) -> Result<(), PrintError> {
        let trimmed_host = host.trim();
        let host_clean = trimmed_host
            .strip_prefix('[')
            .and_then(|s| s.strip_suffix(']'))
            .unwrap_or(trimmed_host);
        if host_clean.is_empty() {
            return Err(PrintError::InvalidConfig(
                "printer host must not be empty".to_string(),
            ));
        }
        if port == 0 {
            return Err(PrintError::InvalidConfig(
                "printer TCP port must be non-zero".to_string(),
            ));
        }

        let addrs: Vec<_> = (host_clean, port)
            .to_socket_addrs()
            .map_err(|e| {
                PrintError::Io(std::io::Error::new(
                    e.kind(),
                    format!("DNS/address lookup failed for {host_clean}:{port}: {e}"),
                ))
            })?
            .collect();

        if addrs.is_empty() {
            return Err(PrintError::Io(std::io::Error::new(
                std::io::ErrorKind::AddrNotAvailable,
                format!("no socket addresses resolved for {host_clean}:{port}"),
            )));
        }

        let mut stream = connect_any_timeout(&addrs, timeout)?;
        let _ = stream.set_write_timeout(Some(timeout));
        let _ = stream.set_read_timeout(Some(timeout));
        stream.write_all(payload)?;
        stream.flush()?;
        let _ = stream.shutdown(Shutdown::Write);
        Ok(())
    }

    fn send_ipp_http(
        &self,
        ipp_uri: &str,
        body: &[u8],
        timeout: Duration,
    ) -> Result<Vec<u8>, PrintError> {
        send_ipp_over_tcp(ipp_uri, body, timeout)
    }
}

/// Result of submitting a single direct TCP 9100 job.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct DirectJobSubmission {
    pub job_id: String,
    pub bytes_sent: usize,
}

/// Validates safety caps and KM auth, constructs the PJL+PDF stream, and transmits it over TCP 9100.
pub fn submit_raw_tcp_job(
    transport: &dyn DirectPrintTransport,
    printer: &DirectPrinterConfig,
    settings: &PrintSettings,
    job_name: &str,
    auth_block: Option<&KmPjlAuthBlock>,
    pdf_bytes: &[u8],
    timeout: Duration,
) -> Result<DirectJobSubmission, PrintError> {
    if printer.host.trim().is_empty() {
        return Err(PrintError::InvalidConfig(format!(
            "printer '{}' has an empty host",
            printer.name
        )));
    }
    if printer.raw_port == 0 {
        return Err(PrintError::InvalidConfig(format!(
            "printer '{}' has invalid TCP port 0",
            printer.name
        )));
    }
    if settings.copies > printer.max_copies_per_item {
        return Err(PrintError::SafetyCapExceeded(format!(
            "'{}' requests {} copies, exceeding printer limit of {} copies per item",
            job_name, settings.copies, printer.max_copies_per_item
        )));
    }

    let payload = build_pjl_pdf_job_stream(printer, settings, job_name, auth_block, pdf_bytes)?;
    let bytes_sent = payload.len();
    transport.send_raw_tcp(&printer.host, printer.raw_port, &payload, timeout)?;

    Ok(DirectJobSubmission {
        job_id: format!("tcp9100-{}", uuid::Uuid::new_v4()),
        bytes_sent,
    })
}

/// Queries live IPP `Get-Printer-Attributes` telemetry over raw TCP/HTTP with zero subprocesses.
///
/// Transport/timeout errors return `Ok(PrinterStatus)` with `reachable = false` and a blocking
/// preflight error, matching desktop [`crate::query_printer_status`] semantics.
pub fn query_direct_printer_status(
    transport: &dyn DirectPrintTransport,
    printer: &DirectPrinterConfig,
    timeout: Duration,
) -> Result<PrinterStatus, PrintError> {
    let Some(ipp_uri) = printer.ipp_uri.as_deref() else {
        return Err(PrintError::InvalidConfig(format!(
            "printer '{}' does not have an IPP URI configured",
            printer.name
        )));
    };

    let req = encode_get_printer_attributes(ipp_uri, 1);
    let response_bytes = match transport.send_ipp_http(ipp_uri, &req, timeout) {
        Ok(bytes) => bytes,
        Err(err) => {
            return Ok(PrinterStatus {
                printer_name: printer.name.clone(),
                ipp_uri: Some(ipp_uri.to_string()),
                reachable: false,
                state: crate::types::PrinterState::Unknown,
                state_reasons: Vec::new(),
                alert_descriptions: Vec::new(),
                accepting_jobs: false,
                queued_job_count: 0,
                input_trays: Vec::new(),
                markers: Vec::new(),
                blocking_errors: vec![format!("Printer unreachable: {err}")],
                warnings: Vec::new(),
            });
        }
    };

    let decoded = decode_get_printer_attributes(&response_bytes)?;
    Ok(classify_printer_status(
        &printer.name,
        Some(ipp_uri.to_string()),
        decoded,
    ))
}

/// Combined preflight evaluation separating non-overrideable hard blocks from
/// overrideable transient IPP blocks and non-blocking warnings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct DirectPreflightResult {
    pub auth_inspection: KmPjlAuthInspection,
    /// Non-overrideable hard blocks (missing/invalid KM auth, invalid page ranges/copies, safety caps).
    pub hard_blocks: Vec<String>,
    /// Transient IPP reachability/state blocks (overrideable ONLY when `force == true`).
    pub overrideable_blocks: Vec<String>,
    /// Non-blocking printer alerts (low paper, low toner, toner filter full, etc.).
    pub warnings: Vec<String>,
}

impl DirectPreflightResult {
    /// Returns true if submission is permitted given `force`.
    /// Hard blocks can NEVER be bypassed even when `force == true`.
    pub fn can_submit(&self, force: bool) -> bool {
        self.hard_blocks.is_empty() && (force || self.overrideable_blocks.is_empty())
    }
}

/// Evaluates direct-printing preflight matching desktop classification:
/// - Missing/invalid KM auth, invalid copies/page ranges, safety-cap violations -> `hard_blocks` (NEVER overrideable)
/// - Unreachable / stopped / not-accepting-jobs IPP status -> `overrideable_blocks` (overrideable with `force: true`)
/// - Low paper / low toner / toner filter full -> `warnings` (non-blocking)
pub fn evaluate_direct_preflight(
    printer: &DirectPrinterConfig,
    auth_block: Option<&KmPjlAuthBlock>,
    printer_status: Option<&PrinterStatus>,
    items: &[(String, PrintSettings, u32)],
) -> DirectPreflightResult {
    let auth_inspection = inspect_km_pjl_auth(printer, auth_block);
    let mut hard_blocks = Vec::new();
    let mut overrideable_blocks = Vec::new();
    let mut warnings = Vec::new();

    if auth_inspection.is_hard_block() {
        hard_blocks.push(auth_inspection.summary.clone());
    }

    let mut total_sheets: u32 = 0;
    for (label, settings, estimated_sheets) in items {
        if settings.copies == 0 || settings.copies > 999 {
            hard_blocks.push(format!(
                "'{label}' has invalid copies value {} (must be 1..=999).",
                settings.copies
            ));
        } else if settings.copies > printer.max_copies_per_item {
            hard_blocks.push(format!(
                "'{label}' requests {} copies, exceeding maxCopiesPerItem ({}).",
                settings.copies, printer.max_copies_per_item
            ));
        }

        if let Some(raw_range) = settings.page_range.as_deref() {
            if !raw_range.trim().is_empty() {
                if let Err(err) = validate_page_range(raw_range) {
                    hard_blocks.push(format!("'{label}': {err}"));
                }
            }
        }

        total_sheets = total_sheets.saturating_add(*estimated_sheets);
    }

    if total_sheets > printer.max_total_sheets_per_batch {
        hard_blocks.push(format!(
            "Batch estimates {total_sheets} sheets, exceeding maxTotalSheetsPerBatch ({}).",
            printer.max_total_sheets_per_batch
        ));
    }

    if let Some(status) = printer_status {
        for err in &status.blocking_errors {
            if !err.trim().is_empty() && !overrideable_blocks.contains(err) {
                overrideable_blocks.push(err.clone());
            }
        }
        for warn in &status.warnings {
            if !warn.trim().is_empty() && !warnings.contains(warn) {
                warnings.push(warn.clone());
            }
        }
    }

    DirectPreflightResult {
        auth_inspection,
        hard_blocks,
        overrideable_blocks,
        warnings,
    }
}

/// Parses ONLY allowlisted Konica Minolta `@PJL SET` authentication/header lines from
/// raw `psToKMC759PS` filter stdout (stopping at `@PJL ENTER LANGUAGE`).
pub fn parse_km_pjl_auth_from_filter_output(stdout: &[u8]) -> Result<KmPjlAuthBlock, PrintError> {
    let mut kept = Vec::new();
    for raw_line in stdout.split(|&b| b == b'\n') {
        let line_bytes = raw_line.strip_suffix(b"\r").unwrap_or(raw_line);
        let text = String::from_utf8_lossy(line_bytes);
        let trimmed = text.trim();

        // Strip leading UEL if present on the first line.
        let cleaned = trimmed
            .strip_prefix("\x1b%-12345X")
            .unwrap_or(trimmed)
            .trim();

        if cleaned.to_ascii_uppercase().starts_with("@PJL ENTER LANGUAGE") {
            break;
        }
        if let Some((key, _)) = parse_pjl_set_line(cleaned) {
            if is_allowed_km_pjl_key(&key) {
                kept.push(cleaned.to_string());
            }
        }
    }
    KmPjlAuthBlock::from_lines(kept)
}

/// Extracts and validates a [`KmPjlAuthBlock`] on macOS by reading the saved macOS Print Preset
/// for `printer` and running `/Library/Printers/KONICAMINOLTA/C759/Filters/psToKMC759PS` offline
/// against a minimal dummy PostScript snippet (`%!PS-Adobe-3.0\n%%EOF\n`) — NEVER printing anything.
#[cfg(target_os = "macos")]
pub fn extract_km_pjl_auth_from_macos_preset(
    runtime: &dyn PrintRuntime,
    printer: &PrinterConfig,
) -> Result<KmPjlAuthBlock, PrintError> {
    validate_cups_queue(&printer.cups_queue)?;

    let preset_inspection = inspect_printer_auth(runtime, printer)?;
    if !preset_inspection.is_ready() {
        let preset_name = preset_inspection
            .preset_name
            .clone()
            .or_else(|| printer.macos_preset_name.clone())
            .unwrap_or_default();
        if preset_inspection.status == PresetAuthStatus::PresetNotFound {
            return Err(PrintError::PresetNotFound {
                queue: printer.cups_queue.clone(),
                preset_name,
            });
        }
        return Err(PrintError::PresetAuthInvalid {
            queue: printer.cups_queue.clone(),
            preset_name,
            status: preset_inspection.status,
            summary: preset_inspection.summary,
            fix_hints: preset_inspection.fix_hints,
        });
    }

    if preset_inspection.status == PresetAuthStatus::NotRequired {
        return Ok(KmPjlAuthBlock::empty());
    }

    let preset_name = printer
        .macos_preset_name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| PrintError::PresetAuthInvalid {
            queue: printer.cups_queue.clone(),
            preset_name: String::new(),
            status: PresetAuthStatus::MissingPreset,
            summary: format!(
                "No macOS Print Preset configured for Konica Minolta queue '{}'.",
                printer.cups_queue
            ),
            fix_hints: vec![
                "Select a saved macOS Print Preset with User Authentication / ID&Print in Printer Settings."
                    .to_string(),
            ],
        })?;

    let auth_opts = load_preset_auth_options(runtime, &printer.cups_queue, preset_name)?;
    let mut filter_options = auth_opts.cups_option_pairs();
    let has_login = filter_options
        .iter()
        .any(|(k, v)| k == "jp.konicaminolta.printers.loginName" && !v.trim().is_empty());

    let login_name = runtime.current_login_name();
    filter_options.push((
        "com.apple.print.DocumentTicket.PMSpoolFormat".to_string(),
        "application/pdf".to_string(),
    ));
    filter_options.push((
        "com.apple.print.JobInfo.PMJobName".to_string(),
        "CubbyAuthProbe".to_string(),
    ));
    if !has_login {
        if let Some(ref login) = login_name {
            let safe_login = sanitize_pjl_value(login);
            if !safe_login.is_empty() {
                filter_options.push((
                    "jp.konicaminolta.printers.loginName".to_string(),
                    safe_login,
                ));
            }
        }
    }

    let stdout =
        runtime.run_km_pjl_filter(&printer.cups_queue, &filter_options, login_name.as_deref())?;
    let auth_block = parse_km_pjl_auth_from_filter_output(&stdout)?;

    let direct_probe = DirectPrinterConfig::from_printer_config(
        printer,
        printer
            .ipp_uri
            .as_deref()
            .and_then(extract_host_from_ipp_uri)
            .unwrap_or_else(|| "127.0.0.1".to_string()),
        None,
    );
    let pjl_inspection = inspect_km_pjl_auth(&direct_probe, Some(&auth_block));
    if pjl_inspection.is_hard_block() {
        return Err(PrintError::PresetAuthInvalid {
            queue: printer.cups_queue.clone(),
            preset_name: preset_name.to_string(),
            status: map_km_auth_status_to_preset_status(pjl_inspection.status),
            summary: pjl_inspection.summary,
            fix_hints: pjl_inspection.fix_hints,
        });
    }

    Ok(auth_block)
}

// ---------------------------------------------------------------------------
// Shared cross-platform raw HTTP/1.1 IPP over TCP transport
// ---------------------------------------------------------------------------

fn connect_any_timeout(
    addrs: &[std::net::SocketAddr],
    timeout: Duration,
) -> std::io::Result<TcpStream> {
    let mut last_err = None;
    for addr in addrs {
        match TcpStream::connect_timeout(addr, timeout) {
            Ok(stream) => return Ok(stream),
            Err(err) => last_err = Some(err),
        }
    }
    Err(last_err.unwrap_or_else(|| {
        std::io::Error::new(
            std::io::ErrorKind::AddrNotAvailable,
            "no socket addresses available",
        )
    }))
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct IppEndpoint {
    pub(crate) host: String,
    pub(crate) port: u16,
    pub(crate) path: String,
}

pub(crate) fn send_ipp_over_tcp(
    ipp_uri: &str,
    body: &[u8],
    timeout: Duration,
) -> Result<Vec<u8>, PrintError> {
    let endpoint = parse_ipp_endpoint(ipp_uri)?;
    let addrs: Vec<_> = format!("{}:{}", endpoint.host, endpoint.port)
        .to_socket_addrs()
        .map_err(|e| PrintError::Ipp(format!("DNS/address lookup failed: {e}")))?
        .collect();

    if addrs.is_empty() {
        return Err(PrintError::Ipp(format!(
            "no socket addresses resolved for {}",
            endpoint.host
        )));
    }

    let mut stream = connect_any_timeout(&addrs, timeout)
        .map_err(|e| PrintError::Ipp(format!("connect failed: {e}")))?;
    let _ = stream.set_read_timeout(Some(timeout));
    let _ = stream.set_write_timeout(Some(timeout));

    let request_head = format!(
        "POST {} HTTP/1.1\r\nHost: {}:{}\r\nContent-Type: application/ipp\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        endpoint.path,
        endpoint.host,
        endpoint.port,
        body.len()
    );
    let mut request = Vec::with_capacity(request_head.len() + body.len());
    request.extend_from_slice(request_head.as_bytes());
    request.extend_from_slice(body);
    stream
        .write_all(&request)
        .and_then(|_| stream.flush())
        .map_err(|e| PrintError::Ipp(format!("write failed: {e}")))?;

    let mut raw_response = Vec::new();
    stream
        .take((MAX_DIRECT_IPP_RESPONSE_BYTES as u64) + 1)
        .read_to_end(&mut raw_response)
        .map_err(|e| PrintError::Ipp(format!("read failed: {e}")))?;
    if raw_response.len() > MAX_DIRECT_IPP_RESPONSE_BYTES {
        return Err(PrintError::Ipp(format!(
            "IPP response exceeded maximum size of {MAX_DIRECT_IPP_RESPONSE_BYTES} bytes"
        )));
    }

    extract_http_response_body(&raw_response)
}

pub(crate) fn parse_ipp_endpoint(uri: &str) -> Result<IppEndpoint, PrintError> {
    if uri.bytes().any(|b| b <= 0x20 || b == 0x7F) {
        return Err(PrintError::Ipp(
            "IPP URI must not contain whitespace or control characters".to_string(),
        ));
    }
    if uri.contains('@') || uri.contains('#') {
        return Err(PrintError::Ipp(
            "IPP URI must not contain '@' userinfo or '#' fragments".to_string(),
        ));
    }

    let without_scheme = uri
        .strip_prefix("http://")
        .or_else(|| uri.strip_prefix("ipp://"))
        .ok_or_else(|| {
            PrintError::Ipp(format!(
                "unsupported IPP URI scheme (expected http:// or ipp://): {uri}"
            ))
        })?;

    let (authority, path) = match without_scheme.find('/') {
        Some(idx) => (&without_scheme[..idx], &without_scheme[idx..]),
        None => (without_scheme, "/ipp"),
    };

    if authority.is_empty() {
        return Err(PrintError::Ipp(format!("missing host in IPP URI: {uri}")));
    }

    let (host, port) = match authority.rsplit_once(':') {
        Some((h, p)) => {
            if h.is_empty() {
                return Err(PrintError::Ipp(format!("missing host in IPP URI: {uri}")));
            }
            let parsed_port: u16 = p
                .parse()
                .map_err(|_| PrintError::Ipp(format!("invalid port in IPP URI: {uri}")))?;
            if parsed_port == 0 {
                return Err(PrintError::Ipp(format!("invalid port 0 in IPP URI: {uri}")));
            }
            (h.to_string(), parsed_port)
        }
        None => (authority.to_string(), 631),
    };

    if host.is_empty() {
        return Err(PrintError::Ipp(format!("missing host in IPP URI: {uri}")));
    }

    Ok(IppEndpoint {
        host,
        port,
        path: path.to_string(),
    })
}

pub(crate) fn extract_http_response_body(raw: &[u8]) -> Result<Vec<u8>, PrintError> {
    let header_end = raw
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .ok_or_else(|| {
            PrintError::Ipp("malformed HTTP response (missing header separator)".into())
        })?;

    let header_text = String::from_utf8_lossy(&raw[..header_end]);
    let mut lines = header_text.lines();
    let status_line = lines
        .next()
        .ok_or_else(|| PrintError::Ipp("empty HTTP response".into()))?;
    let status_code: u16 = status_line
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .ok_or_else(|| PrintError::Ipp(format!("invalid HTTP status line: {status_line}")))?;

    if !(200..300).contains(&status_code) {
        return Err(PrintError::Ipp(format!(
            "HTTP {status_code} returned from IPP endpoint"
        )));
    }

    let is_chunked = lines.any(|line| {
        line.to_ascii_lowercase().starts_with("transfer-encoding:")
            && line.to_ascii_lowercase().contains("chunked")
    });

    let body = &raw[header_end + 4..];
    if is_chunked {
        decode_chunked_body(body)
    } else {
        Ok(body.to_vec())
    }
}

fn decode_chunked_body(mut data: &[u8]) -> Result<Vec<u8>, PrintError> {
    let mut out = Vec::new();
    loop {
        let Some(crlf) = data.windows(2).position(|w| w == b"\r\n") else {
            break;
        };
        let size_str = std::str::from_utf8(&data[..crlf])
            .map_err(|_| PrintError::Ipp("invalid chunked size header".into()))?
            .split(';')
            .next()
            .unwrap_or("")
            .trim();
        let chunk_size = usize::from_str_radix(size_str, 16)
            .map_err(|_| PrintError::Ipp(format!("invalid chunk size '{size_str}'")))?;
        data = &data[crlf + 2..];
        if chunk_size == 0 {
            break;
        }
        if data.len() < chunk_size {
            return Err(PrintError::Ipp("truncated chunked HTTP body".into()));
        }
        out.extend_from_slice(&data[..chunk_size]);
        data = &data[chunk_size..];
        if data.starts_with(b"\r\n") {
            data = &data[2..];
        }
    }
    Ok(out)
}
