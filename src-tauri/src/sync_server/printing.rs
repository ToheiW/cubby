//! Mac-to-iPhone mobile print provisioning and scheduled-week Office PDF cache seam (`ADR-0011`, `ADR-0015`).
//!
//! Keeps `sync_server` decoupled from macOS printer/converter side effects behind [`SyncPrintProvider`],
//! with [`MacSyncPrintProvider`] as the default production MacBook implementation.

use std::collections::HashSet;
use std::fmt;
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::time::SystemTime;

use chrono::{DateTime, Datelike, Duration, Local, NaiveDate, Utc};
use cubby_core::vault::{
    compute_file_sha256, AssetFilterKind, AssetKind, ListAssetsInput, Vault, VaultError,
};
use cubby_print::{
    extract_km_pjl_auth_from_macos_preset, inspect_printer_auth, is_office_path,
    validate_cups_queue, DriverDialect, KmPjlAuthBlock, LocalPrinterConfigStore,
    MacOsPrintRuntime, OfficePdfCache, PresetAuthStatus, PrintRuntime, PrinterConfig,
};
use serde::{Deserialize, Serialize};

/// Schema version for `GET /v1/sync/print-provisioning`.
pub const PRINT_PROVISIONING_SCHEMA_VERSION: u32 = 1;

/// Schema version for `GET /v1/sync/office-print-pdfs`.
pub const OFFICE_PDF_MANIFEST_SCHEMA_VERSION: u32 = 1;

/// Default TCP raw JetDirect/AppSocket port used for direct iPhone-to-copier PJL+PDF printing.
pub const DEFAULT_RAW_TCP_PORT: u16 = 9100;

/// Allowlisted `@PJL SET` keys permitted in extracted Konica Minolta authentication blocks.
const ALLOWED_KM_PJL_AUTH_KEYS: &[&str] = &[
    "KMDRIVER",
    "STRINGCODESET",
    "KMCOETYPE",
    "BOXHOLDTYPE",
    "KMUSERNAME",
    "KMUSERKEY2",
    "KMSECTIONNAME",
    "KMSECTIONKEY2",
    "KMCERTSERVTYPE",
    "KMCERTSERVNUM",
    "KMCERTSIMPLEAUTHREQ",
    "KMCERTDOMNAME",
    "KMCERTDEPTCODE",
    "KMCERTDEPTKEY2",
    "USERNAME",
    "KMBOXNAME",
    "KMBOXNUMBER",
    "KMSECURENAME",
    "KMSECUREKEY2",
    "KMEASYSECUREPRINT",
    "KMEASYSECURENAME",
    "KMEASYSECUREKEY2",
];

/// Subset of [`ALLOWED_KM_PJL_AUTH_KEYS`] that prove active Konica Minolta authentication or
/// secure-output credentials were emitted (excluding generic driver headers like `KMDRIVER`,
/// `STRINGCODESET`, `KMCOETYPE`, and `USERNAME`).
const KM_PJL_AUTH_PROOF_KEYS: &[&str] = &[
    "BOXHOLDTYPE",
    "KMUSERNAME",
    "KMUSERKEY2",
    "KMSECTIONNAME",
    "KMSECTIONKEY2",
    "KMCERTSERVTYPE",
    "KMCERTSERVNUM",
    "KMCERTSIMPLEAUTHREQ",
    "KMCERTDOMNAME",
    "KMCERTDEPTCODE",
    "KMCERTDEPTKEY2",
    "KMBOXNAME",
    "KMBOXNUMBER",
    "KMSECURENAME",
    "KMSECUREKEY2",
    "KMEASYSECUREPRINT",
    "KMEASYSECURENAME",
    "KMEASYSECUREKEY2",
];

/// Authentication readiness classification for a provisioned mobile printer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum MobilePrinterAuthStatus {
    Ready,
    MissingPreset,
    IncompleteCredentials,
    NotRequired,
}

/// Networked printer configuration and opaque authentication payload provisioned from MacBook to iPhone.
///
/// Its [`fmt::Debug`] implementation redacts `pjl_auth_lines` so encrypted/opaque PJL auth lines
/// can never leak into logs or error reports.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProvisionedMobilePrinter {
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
    pub max_copies_per_item: u16,
    pub max_total_sheets_per_batch: u32,
    pub auth_status: MobilePrinterAuthStatus,
    pub auth_summary: String,
    #[serde(default)]
    pub pjl_auth_lines: Vec<String>,
}

fn default_raw_port() -> u16 {
    DEFAULT_RAW_TCP_PORT
}

impl fmt::Debug for ProvisionedMobilePrinter {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ProvisionedMobilePrinter")
            .field("id", &self.id)
            .field("name", &self.name)
            .field("host", &self.host)
            .field("raw_port", &self.raw_port)
            .field("ipp_uri", &self.ipp_uri)
            .field("driver_dialect", &self.driver_dialect)
            .field("is_default", &self.is_default)
            .field("max_copies_per_item", &self.max_copies_per_item)
            .field("max_total_sheets_per_batch", &self.max_total_sheets_per_batch)
            .field("auth_status", &self.auth_status)
            .field("auth_summary", &self.auth_summary)
            .field(
                "pjl_auth_lines",
                &format!("[REDACTED; {} lines]", self.pjl_auth_lines.len()),
            )
            .finish()
    }
}

/// Response body for `GET /v1/sync/print-provisioning`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MobilePrintProvisioningResponse {
    #[serde(default = "default_provisioning_schema_version")]
    pub schema_version: u32,
    pub provisioned_at: String,
    #[serde(default)]
    pub printers: Vec<ProvisionedMobilePrinter>,
}

fn default_provisioning_schema_version() -> u32 {
    PRINT_PROVISIONING_SCHEMA_VERSION
}

/// Single converted Office Asset entry in `GET /v1/sync/office-print-pdfs`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OfficePrintPdfEntry {
    pub asset_id: String,
    pub source_sha256: String,
    pub pdf_sha256: String,
    pub pdf_size_bytes: u64,
    pub converted_at: String,
}

/// Response body for `GET /v1/sync/office-print-pdfs?today=YYYY-MM-DD`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OfficePrintPdfManifest {
    #[serde(default = "default_office_manifest_schema_version")]
    pub schema_version: u32,
    pub today: String,
    pub current_week_start: String,
    pub next_week_start: String,
    #[serde(default)]
    pub entries: Vec<OfficePrintPdfEntry>,
}

fn default_office_manifest_schema_version() -> u32 {
    OFFICE_PDF_MANIFEST_SCHEMA_VERSION
}

/// Decoupled seam for MacBook mobile print provisioning and scheduled-week Office PDF caching.
pub trait SyncPrintProvider: Send + Sync {
    /// Reads all networked printers from `printers.json`, inspects auth readiness, and extracts
    /// opaque `@PJL` auth lines offline for Konica Minolta printers.
    fn provision_mobile_printers(&self) -> Result<MobilePrintProvisioningResponse, String>;

    /// Resolves all Office Assets scheduled in the current + next Timetable Week (respecting
    /// active slots, Lessons, Asset Groups, and Unscheduled Tray — plus any other Office Assets
    /// already present in Mac's out-of-Vault PDF cache), converts missing scheduled-week ones,
    /// and returns the manifest.
    fn list_scheduled_office_pdfs(
        &self,
        vault: &Vault,
        today_iso: &str,
    ) -> Result<OfficePrintPdfManifest, String>;

    /// Validates `asset_id` is a real Office Asset in `vault`, checks strict path confinement
    /// inside the out-of-Vault PDF cache, and returns `Some((pdf_path, pdf_sha256))` if cached.
    fn open_office_print_pdf(
        &self,
        vault: &Vault,
        asset_id: &str,
    ) -> Result<Option<(PathBuf, String)>, String>;
}

/// Seam for offline extraction of opaque `@PJL SET` auth lines for a Konica Minolta printer.
pub trait KmPjlAuthExtractor: Send + Sync {
    fn extract_km_pjl_auth(
        &self,
        runtime: &dyn PrintRuntime,
        printer: &PrinterConfig,
    ) -> Result<Vec<String>, String>;
}

/// Seam for resolving a CUPS queue's device URI (e.g., `lpstat -v <queue>`) when `ipp_uri` is absent.
pub trait CupsDeviceUriResolver: Send + Sync {
    fn resolve_device_uri(&self, cups_queue: &str) -> Option<String>;
}

/// Production macOS extractor that runs `/Library/Printers/KONICAMINOLTA/C759/Filters/psToKMC759PS`
/// strictly offline against a minimal dummy PostScript header to obtain opaque `@PJL SET` auth lines.
#[derive(Debug, Default)]
pub struct MacOsKmFilterExtractor;

impl KmPjlAuthExtractor for MacOsKmFilterExtractor {
    fn extract_km_pjl_auth(
        &self,
        runtime: &dyn PrintRuntime,
        printer: &PrinterConfig,
    ) -> Result<Vec<String>, String> {
        let block = extract_km_pjl_auth_from_macos_preset(runtime, printer)
            .map_err(|e| e.to_string())?;
        let lines = block.into_lines();
        if !has_km_auth_credential_directive(&lines) {
            return Err(
                "Konica Minolta offline auth filter produced no authentication credential PJL directives"
                    .to_string(),
            );
        }
        Ok(lines)
    }
}

/// Production macOS CUPS device URI resolver via `lpstat -v <queue>`.
#[derive(Debug, Default)]
pub struct MacOsCupsDeviceUriResolver;

impl CupsDeviceUriResolver for MacOsCupsDeviceUriResolver {
    fn resolve_device_uri(&self, cups_queue: &str) -> Option<String> {
        if validate_cups_queue(cups_queue).is_err() {
            return None;
        }
        let output = Command::new("/usr/bin/lpstat")
            .env("LC_ALL", "C")
            .arg("-v")
            .arg(cups_queue)
            .output()
            .ok()?;
        if !output.status.success() {
            return None;
        }
        let stdout = String::from_utf8_lossy(&output.stdout);
        parse_lpstat_device_uri(&stdout)
    }
}

/// Default production MacBook implementation of [`SyncPrintProvider`].
pub struct MacSyncPrintProvider {
    printer_store: LocalPrinterConfigStore,
    office_cache: OfficePdfCache,
    runtime: Arc<dyn PrintRuntime>,
    km_extractor: Arc<dyn KmPjlAuthExtractor>,
    device_uri_resolver: Arc<dyn CupsDeviceUriResolver>,
}

impl MacSyncPrintProvider {
    /// Constructs the default MacBook provider backed by `~/Library/Application Support/com.lessonvault.app/printers.json`
    /// and `~/Library/Caches/com.lessonvault.app/print-pdf-cache`.
    pub fn default_macos() -> Self {
        Self {
            printer_store: LocalPrinterConfigStore::default_location(),
            office_cache: OfficePdfCache::default_location(),
            runtime: Arc::new(MacOsPrintRuntime::new()),
            km_extractor: Arc::new(MacOsKmFilterExtractor),
            device_uri_resolver: Arc::new(MacOsCupsDeviceUriResolver),
        }
    }

    /// Constructs a provider with explicit store, cache, and runtime/extractor seams (ideal for tests).
    pub fn with_components(
        printer_store: LocalPrinterConfigStore,
        office_cache: OfficePdfCache,
        runtime: Arc<dyn PrintRuntime>,
        km_extractor: Arc<dyn KmPjlAuthExtractor>,
        device_uri_resolver: Arc<dyn CupsDeviceUriResolver>,
    ) -> Self {
        Self {
            printer_store,
            office_cache,
            runtime,
            km_extractor,
            device_uri_resolver,
        }
    }

    fn resolve_network_endpoint(&self, printer: &PrinterConfig) -> Option<(String, u16)> {
        if let Some(ref ipp_uri) = printer.ipp_uri {
            if let Some(ep) = parse_network_endpoint_from_uri(ipp_uri) {
                return Some(ep);
            }
        }
        let device_uri = self.device_uri_resolver.resolve_device_uri(&printer.cups_queue)?;
        parse_network_endpoint_from_uri(&device_uri)
    }

    fn build_office_entry(
        &self,
        asset_id: &str,
        source_path: &Path,
        pdf_path: &Path,
    ) -> Result<OfficePrintPdfEntry, String> {
        let Some(confined_pdf) = verify_confined_cache_pdf(self.office_cache.cache_dir(), pdf_path)?
        else {
            return Err(format!(
                "Cached PDF for asset '{asset_id}' is missing or invalid"
            ));
        };
        let meta = fs::metadata(&confined_pdf)
            .map_err(|e| format!("Failed to stat cached PDF for asset '{asset_id}': {e}"))?;
        let source_sha256 = compute_file_sha256(source_path)
            .map_err(|e| format!("Failed to hash source Office Asset '{asset_id}': {e}"))?;
        let pdf_sha256 = compute_file_sha256(&confined_pdf)
            .map_err(|e| format!("Failed to hash cached PDF for asset '{asset_id}': {e}"))?;
        let converted_at = format_system_time_rfc3339(meta.modified().unwrap_or_else(|_| SystemTime::now()));

        Ok(OfficePrintPdfEntry {
            asset_id: asset_id.to_string(),
            source_sha256,
            pdf_sha256,
            pdf_size_bytes: meta.len(),
            converted_at,
        })
    }
}

impl SyncPrintProvider for MacSyncPrintProvider {
    fn provision_mobile_printers(&self) -> Result<MobilePrintProvisioningResponse, String> {
        let configured = self
            .printer_store
            .load()
            .map_err(|e| format!("Failed to load local printer config: {e}"))?;

        let mut provisioned = Vec::new();
        for printer in configured {
            let Some((host, raw_port)) = self.resolve_network_endpoint(&printer) else {
                // Skip non-networked (e.g. USB-only) printers that cannot be reached directly from iPhone.
                continue;
            };

            let (auth_status, auth_summary, pjl_auth_lines) =
                match inspect_printer_auth(self.runtime.as_ref(), &printer) {
                    Err(_) => (
                        MobilePrinterAuthStatus::IncompleteCredentials,
                        format!(
                            "Failed to inspect macOS print preset for '{}' — check or re-save the preset in macOS Print settings.",
                            printer.name
                        ),
                        Vec::new(),
                    ),
                    Ok(inspection) => match inspection.status {
                        PresetAuthStatus::NotRequired => (
                            MobilePrinterAuthStatus::NotRequired,
                            inspection.summary,
                            Vec::new(),
                        ),
                        PresetAuthStatus::MissingPreset => (
                            MobilePrinterAuthStatus::MissingPreset,
                            inspection.summary,
                            Vec::new(),
                        ),
                        PresetAuthStatus::PresetNotFound
                        | PresetAuthStatus::NoAuthSettings
                        | PresetAuthStatus::AuthDisabled
                        | PresetAuthStatus::IncompleteCredentials => (
                            MobilePrinterAuthStatus::IncompleteCredentials,
                            inspection.summary,
                            Vec::new(),
                        ),
                        PresetAuthStatus::Ready => {
                            if printer.driver_dialect == DriverDialect::KonicaMinoltaC458 {
                                match self
                                    .km_extractor
                                    .extract_km_pjl_auth(self.runtime.as_ref(), &printer)
                                {
                                    Ok(lines) if has_km_auth_credential_directive(&lines) => {
                                        match KmPjlAuthBlock::from_lines(lines) {
                                            Ok(block) => (
                                                MobilePrinterAuthStatus::Ready,
                                                inspection.summary,
                                                block.into_lines(),
                                            ),
                                            Err(err) => (
                                                MobilePrinterAuthStatus::IncompleteCredentials,
                                                err.to_string(),
                                                Vec::new(),
                                            ),
                                        }
                                    }
                                    Ok(_) => (
                                        MobilePrinterAuthStatus::IncompleteCredentials,
                                        "Konica Minolta authentication preset produced no credential PJL directives."
                                            .to_string(),
                                        Vec::new(),
                                    ),
                                    Err(err) => (
                                        MobilePrinterAuthStatus::IncompleteCredentials,
                                        err,
                                        Vec::new(),
                                    ),
                                }
                            } else {
                                (
                                    MobilePrinterAuthStatus::Ready,
                                    inspection.summary,
                                    Vec::new(),
                                )
                            }
                        }
                    },
                };

            provisioned.push(ProvisionedMobilePrinter {
                id: printer.id,
                name: printer.name,
                host,
                raw_port,
                ipp_uri: printer.ipp_uri,
                driver_dialect: printer.driver_dialect,
                is_default: printer.is_default,
                max_copies_per_item: printer.max_copies_per_item,
                max_total_sheets_per_batch: printer.max_total_sheets_per_batch,
                auth_status,
                auth_summary,
                pjl_auth_lines,
            });
        }

        // Preserve single-default invariant if the configured default printer was non-networked.
        if !provisioned.is_empty() && !provisioned.iter().any(|p| p.is_default) {
            provisioned[0].is_default = true;
        }

        Ok(MobilePrintProvisioningResponse {
            schema_version: PRINT_PROVISIONING_SCHEMA_VERSION,
            provisioned_at: Utc::now().to_rfc3339(),
            printers: provisioned,
        })
    }

    fn list_scheduled_office_pdfs(
        &self,
        vault: &Vault,
        today_iso: &str,
    ) -> Result<OfficePrintPdfManifest, String> {
        let today = parse_iso_date(today_iso)?;
        let offset = i64::from(today.weekday().num_days_from_monday());
        let current_monday = today - Duration::days(offset);
        let next_monday = current_monday + Duration::days(7);

        let today_normalized = today.format("%Y-%m-%d").to_string();
        let current_week_start = current_monday.format("%Y-%m-%d").to_string();
        let next_week_start = next_monday.format("%Y-%m-%d").to_string();

        // 1. Collect all Office Assets scheduled in the current + next Timetable Week
        // (respecting Days Off, hidden rows, active slots, Lessons, Asset Groups, and Unscheduled Tray).
        let mut scheduled_office_items: Vec<(String, PathBuf)> = Vec::new();
        let mut seen_asset_ids: HashSet<String> = HashSet::new();

        for week_start in [&current_week_start, &next_week_start] {
            let batch = vault
                .resolve_timetable_week_print_batch(Some(week_start), true)
                .map_err(|e| format!("Failed to resolve Timetable Week '{week_start}': {e}"))?;

            for item in batch.printable_items {
                if item.kind != AssetKind::Office {
                    continue;
                }
                let path = PathBuf::from(&item.absolute_path);
                if !is_office_path(&path) || !path.is_file() {
                    continue;
                }
                if seen_asset_ids.insert(item.asset_id.clone()) {
                    scheduled_office_items.push((item.asset_id, path));
                }
            }
        }

        let mut entries: Vec<OfficePrintPdfEntry> = Vec::new();

        // 2. Convert missing scheduled-week Office Assets via `OfficePdfCache` and add to manifest.
        for (asset_id, source_path) in scheduled_office_items {
            match self
                .office_cache
                .get_or_convert(self.runtime.as_ref(), &source_path)
            {
                Ok(converted) => {
                    if let Ok(entry) =
                        self.build_office_entry(&asset_id, &source_path, &converted.pdf_path)
                    {
                        entries.push(entry);
                    }
                }
                Err(_) => {
                    // Single unconvertible Office Asset should not fail the entire sync manifest;
                    // iPhone will surface it under Skipped with Quick Look.
                }
            }
        }

        // 3. Also include any other Office Assets in the Vault that are ALREADY present in Mac's
        // out-of-Vault `OfficePdfCache` (without triggering conversion for unscheduled Assets).
        let all_office_assets = vault
            .list_assets(ListAssetsInput {
                kind: Some(AssetFilterKind::Office),
                ..Default::default()
            })
            .map_err(|e| format!("Failed to list Office Assets: {e}"))?;

        for asset in all_office_assets {
            if seen_asset_ids.contains(&asset.id) || asset.is_missing {
                continue;
            }
            let Some(ref rel_path) = asset.relative_path else {
                continue;
            };
            let source_path = vault.root().join(rel_path);
            if !is_office_path(&source_path) || !source_path.is_file() {
                continue;
            }
            let Ok((_, cache_filename)) = OfficePdfCache::cache_key_for_file(&source_path) else {
                continue;
            };
            let candidate = self.office_cache.cache_dir().join(&cache_filename);
            if let Ok(Some(confined_pdf)) =
                verify_confined_cache_pdf(self.office_cache.cache_dir(), &candidate)
            {
                if let Ok(entry) = self.build_office_entry(&asset.id, &source_path, &confined_pdf) {
                    seen_asset_ids.insert(asset.id);
                    entries.push(entry);
                }
            }
        }

        Ok(OfficePrintPdfManifest {
            schema_version: OFFICE_PDF_MANIFEST_SCHEMA_VERSION,
            today: today_normalized,
            current_week_start,
            next_week_start,
            entries,
        })
    }

    fn open_office_print_pdf(
        &self,
        vault: &Vault,
        asset_id: &str,
    ) -> Result<Option<(PathBuf, String)>, String> {
        validate_asset_id(asset_id)?;

        let asset = match vault.get_asset(asset_id) {
            Ok(asset) => asset,
            Err(VaultError::NotFound { .. }) => return Ok(None),
            Err(err) => return Err(format!("Failed to load Asset '{asset_id}': {err}")),
        };

        if asset.kind != AssetKind::Office || asset.is_missing {
            return Ok(None);
        }
        let Some(ref rel_path) = asset.relative_path else {
            return Ok(None);
        };

        let source_path = vault.root().join(rel_path);
        if !is_office_path(&source_path) || !source_path.is_file() {
            return Ok(None);
        }

        let (_, cache_filename) = match OfficePdfCache::cache_key_for_file(&source_path) {
            Ok(pair) => pair,
            Err(_) => return Ok(None),
        };

        if !is_single_normal_pdf_filename(&cache_filename) {
            return Err("Invalid Office PDF cache filename".to_string());
        }

        let candidate = self.office_cache.cache_dir().join(&cache_filename);
        let Some(confined_pdf) =
            verify_confined_cache_pdf(self.office_cache.cache_dir(), &candidate)?
        else {
            return Ok(None);
        };

        let sha256 = compute_file_sha256(&confined_pdf)
            .map_err(|e| format!("Failed to hash cached Office PDF: {e}"))?;
        Ok(Some((confined_pdf, sha256)))
    }
}

/// Validates an Asset ID path segment, rejecting path-traversal characters, separators, or control chars.
pub fn validate_asset_id(asset_id: &str) -> Result<(), String> {
    if asset_id.is_empty()
        || asset_id.len() > 128
        || asset_id == "."
        || asset_id == ".."
        || asset_id.contains("..")
        || asset_id.contains('/')
        || asset_id.contains('\\')
        || asset_id
            .chars()
            .any(|c| c.is_whitespace() || c.is_control())
    {
        return Err(
            "Invalid assetId: must be 1..=128 non-whitespace characters without path separators or traversal"
                .to_string(),
        );
    }
    Ok(())
}

/// Parses an optional `today` query parameter (`YYYY-MM-DD`), defaulting to MacBook's local date.
pub fn resolve_today_iso(today: Option<&str>) -> Result<String, String> {
    match today.map(str::trim).filter(|s| !s.is_empty()) {
        Some(raw) => {
            let parsed = parse_iso_date(raw)?;
            Ok(parsed.format("%Y-%m-%d").to_string())
        }
        None => Ok(Local::now().date_naive().format("%Y-%m-%d").to_string()),
    }
}

fn parse_iso_date(raw: &str) -> Result<NaiveDate, String> {
    let trimmed = raw.trim();
    NaiveDate::parse_from_str(trimmed, "%Y-%m-%d")
        .map_err(|_| format!("Invalid date '{trimmed}': expected ISO format YYYY-MM-DD"))
}

fn format_system_time_rfc3339(time: SystemTime) -> String {
    let dt: DateTime<Utc> = time.into();
    dt.to_rfc3339()
}

fn is_single_normal_pdf_filename(name: &str) -> bool {
    if !name.ends_with(".pdf") || name.starts_with('.') {
        return false;
    }
    let mut components = Path::new(name).components();
    matches!(components.next(), Some(Component::Normal(_))) && components.next().is_none()
}

/// Verifies `candidate` exists as a non-empty regular non-symlink file strictly confined within
/// `cache_dir` (preventing symlink escapes or path traversal).
pub fn verify_confined_cache_pdf(
    cache_dir: &Path,
    candidate: &Path,
) -> Result<Option<PathBuf>, String> {
    let meta = match fs::symlink_metadata(candidate) {
        Ok(m) => m,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(err) => return Err(format!("Failed to inspect cached Office PDF: {err}")),
    };

    if meta.file_type().is_symlink() {
        return Err("Cached Office PDF path must not be a symlink".to_string());
    }
    if !meta.is_file() || meta.len() == 0 {
        return Ok(None);
    }

    let canon_cache_dir = fs::canonicalize(cache_dir)
        .map_err(|e| format!("Failed to canonicalize Office PDF cache directory: {e}"))?;
    let canon_candidate = fs::canonicalize(candidate)
        .map_err(|e| format!("Failed to canonicalize cached Office PDF: {e}"))?;

    if !canon_candidate.starts_with(&canon_cache_dir) || canon_candidate == canon_cache_dir {
        return Err("Cached Office PDF path escapes allowed cache directory".to_string());
    }

    Ok(Some(canon_candidate))
}

/// Formats `(key, value)` pairs for CUPS filter `argv[5]` (`cupsParseOptions`), quoting any
/// value containing whitespace, quotes, or backslashes so values are never split mid-token.
pub fn format_cups_filter_options(pairs: &[(String, String)]) -> String {
    pairs
        .iter()
        .map(|(k, v)| {
            let needs_quotes = v.is_empty()
                || v.chars()
                    .any(|c| c.is_whitespace() || matches!(c, '"' | '\'' | '\\'));
            if needs_quotes {
                let escaped = v.replace('\\', "\\\\").replace('"', "\\\"");
                format!("{k}=\"{escaped}\"")
            } else {
                format!("{k}={v}")
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Parses `@PJL SET <KEY>=<VALUE>` lines from `psToKMC759PS` stdout, retaining only allowlisted
/// Konica Minolta authentication/output-method directives and rejecting any line containing
/// control characters (such as embedded `ESC`, `CR`, or `NUL`).
pub fn parse_allowed_km_pjl_auth_lines(raw_output: &str) -> Vec<String> {
    let mut out = Vec::new();
    for raw_line in raw_output.lines() {
        let trimmed = raw_line.trim_end_matches('\r').trim();
        if trimmed.chars().any(char::is_control) {
            continue;
        }
        let Some(rest) = trimmed
            .strip_prefix("@PJL SET ")
            .or_else(|| trimmed.strip_prefix("@pjl set "))
        else {
            continue;
        };
        let Some((key_raw, _val_raw)) = rest.split_once('=') else {
            continue;
        };
        let key = key_raw.trim();
        if ALLOWED_KM_PJL_AUTH_KEYS
            .iter()
            .any(|allowed| allowed.eq_ignore_ascii_case(key))
        {
            let line = trimmed.to_string();
            if !out.contains(&line) {
                out.push(line);
            }
        }
    }
    out
}

/// Returns `true` iff `lines` contains at least one non-empty Konica Minolta credential or
/// auth-mode `@PJL SET` directive (not merely generic headers like `KMDRIVER`, `STRINGCODESET`,
/// `KMCOETYPE`, or `USERNAME`).
pub fn has_km_auth_credential_directive(lines: &[String]) -> bool {
    lines.iter().any(|line| {
        let trimmed = line.trim();
        if trimmed.chars().any(char::is_control) {
            return false;
        }
        let Some(rest) = trimmed
            .strip_prefix("@PJL SET ")
            .or_else(|| trimmed.strip_prefix("@pjl set "))
        else {
            return false;
        };
        let Some((key_raw, val_raw)) = rest.split_once('=') else {
            return false;
        };
        let key = key_raw.trim();
        let val = val_raw.trim().trim_matches('"').trim();
        !val.is_empty()
            && KM_PJL_AUTH_PROOF_KEYS
                .iter()
                .any(|proof| proof.eq_ignore_ascii_case(key))
    })
}

/// Parses `lpstat -v <queue>` output (`device for <queue>: <uri>`) and returns `<uri>`.
pub fn parse_lpstat_device_uri(stdout: &str) -> Option<String> {
    for line in stdout.lines() {
        let trimmed = line.trim();
        if let Some((_, uri)) = trimmed.split_once(": ") {
            let candidate = uri.trim();
            if !candidate.is_empty() {
                return Some(candidate.to_string());
            }
        }
    }
    None
}

/// Extracts `(host, raw_port)` from an IPP, HTTP, LPD, or AppSocket (`socket://`) URI.
/// Returns `None` for non-networked URIs (such as `usb://` or `file://`).
pub fn parse_network_endpoint_from_uri(uri: &str) -> Option<(String, u16)> {
    let trimmed = uri.trim();
    let (scheme, rest) = trimmed.split_once("://")?;
    let is_socket = scheme.eq_ignore_ascii_case("socket");
    let is_supported = is_socket
        || scheme.eq_ignore_ascii_case("ipp")
        || scheme.eq_ignore_ascii_case("ipps")
        || scheme.eq_ignore_ascii_case("http")
        || scheme.eq_ignore_ascii_case("https")
        || scheme.eq_ignore_ascii_case("lpd");
    if !is_supported {
        return None;
    }

    let authority = rest.split('/').next()?.split('?').next()?;
    let host_port = authority.rsplit('@').next()?;
    if host_port.is_empty() {
        return None;
    }

    let (host, parsed_port) = if let Some(bracket_rest) = host_port.strip_prefix('[') {
        let (ipv6, after) = bracket_rest.split_once(']')?;
        let port = after
            .strip_prefix(':')
            .and_then(|p| p.parse::<u16>().ok());
        (ipv6.trim(), port)
    } else if let Some((h, p)) = host_port.rsplit_once(':') {
        if let Ok(port) = p.parse::<u16>() {
            (h.trim(), Some(port))
        } else {
            (host_port.trim(), None)
        }
    } else {
        (host_port.trim(), None)
    };

    if host.is_empty() {
        return None;
    }

    let raw_port = if is_socket {
        parsed_port.unwrap_or(DEFAULT_RAW_TCP_PORT)
    } else {
        DEFAULT_RAW_TCP_PORT
    };

    Some((host.to_string(), raw_port))
}
