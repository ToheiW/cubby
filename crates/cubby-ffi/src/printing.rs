//! UniFFI direct-printing DTOs, Vault print batch resolution, direct IPP 631 / TCP 9100
//! execution, and embedded `McpMode::EmbeddedMobile` [`MobilePrintBackend`] bridge (`ADR-0017`).

use std::collections::HashMap;
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use cubby_core::mcp::printing::{
    MobileBatchItemOutcome, MobileBatchItemStatus, MobilePrintBackend, MobilePrinterStatusReport,
    MobilePrinterSummary, MobileSubmitBatchRequest, MobileSubmitBatchResult,
};
use cubby_core::vault::print_types::{
    ColorMode as CoreColorMode, DuplexMode as CoreDuplexMode, PaperSize as CorePaperSize,
    PaperSource as CorePaperSource, PrintSettings as CorePrintSettings,
    PrintSettingsPatch as CorePrintSettingsPatch, ScalingMode as CoreScalingMode,
};
use cubby_core::vault::{
    compute_file_sha256, AssetKind, MarkWeekAssetsPrintedInput, PrepPrintState as CorePrepPrintState,
    ResolvePrintBatchInput, UpdateAssetPrintSettingsInput, Vault,
};
use cubby_print::{
    query_direct_printer_status as print_query_direct_printer_status, submit_raw_tcp_job,
    ColorMode as PrintColorMode, DirectPrinterConfig, DriverDialect as PrintDriverDialect,
    DuplexMode as PrintDuplexMode, KmPjlAuthBlock, PaperSize as PrintPaperSize,
    PaperSource as PrintPaperSource, PrintSettings as DirectPrintSettings,
    PrinterState as PrintPrinterState, PrinterStatus as PrintPrinterStatus,
    ScalingMode as PrintScalingMode, TcpDirectPrintTransport, DEFAULT_DIRECT_TCP_TIMEOUT,
};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::error::CubbyFfiError;
use crate::models::MobileAssetKind;

const DEFAULT_IPP_TIMEOUT_MS: u32 = 3_000;

// ---------------------------------------------------------------------------
// UniFFI Print Enums & Value Records
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum FfiPrintPaperSize {
    A4,
    A3,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum FfiPrintPaperSource {
    Auto,
    BypassTray,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum FfiPrintColorMode {
    Grayscale,
    Color,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum FfiPrintDuplexMode {
    OneSided,
    TwoSidedLongEdge,
    TwoSidedShortEdge,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum FfiPrintScalingMode {
    ActualSize,
    FitToPage,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiPrintSettings {
    pub paper_size: FfiPrintPaperSize,
    pub paper_source: FfiPrintPaperSource,
    pub copies: u16,
    pub color_mode: FfiPrintColorMode,
    pub duplex_mode: FfiPrintDuplexMode,
    pub page_range: Option<String>,
    pub scaling_mode: FfiPrintScalingMode,
    pub collate: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, uniffi::Record)]
pub struct FfiPrintSettingsPatch {
    pub paper_size: Option<FfiPrintPaperSize>,
    pub paper_source: Option<FfiPrintPaperSource>,
    pub copies: Option<u16>,
    pub color_mode: Option<FfiPrintColorMode>,
    pub duplex_mode: Option<FfiPrintDuplexMode>,
    pub page_range: Option<String>,
    pub scaling_mode: Option<FfiPrintScalingMode>,
    pub collate: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiPrintProfile {
    pub id: String,
    pub name: String,
    pub settings: FfiPrintSettings,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, uniffi::Enum, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum FfiDriverDialect {
    KonicaMinoltaC458,
    GenericCups,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, uniffi::Enum, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum FfiPrinterAuthStatus {
    Ready,
    MissingPreset,
    IncompleteCredentials,
    NotRequired,
}

impl FfiPrinterAuthStatus {
    pub fn as_camel_case(self) -> &'static str {
        match self {
            Self::Ready => "ready",
            Self::MissingPreset => "missingPreset",
            Self::IncompleteCredentials => "incompleteCredentials",
            Self::NotRequired => "notRequired",
        }
    }

    pub fn is_usable(self) -> bool {
        matches!(self, Self::Ready | Self::NotRequired)
    }
}

/// Networked printer metadata + opaque PJL auth lines provisioned by the paired MacBook.
///
/// Implements a custom [`fmt::Debug`] that redacts `pjl_auth_lines` so credentials can never
/// appear in logs, error reports, or crash diagnostics.
#[derive(Clone, PartialEq, Eq, uniffi::Record, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FfiProvisionedPrinter {
    pub id: String,
    pub name: String,
    pub host: String,
    pub raw_port: u16,
    #[serde(default)]
    pub ipp_uri: Option<String>,
    pub driver_dialect: FfiDriverDialect,
    pub is_default: bool,
    pub max_copies_per_item: u16,
    pub max_total_sheets_per_batch: u32,
    pub auth_status: FfiPrinterAuthStatus,
    pub auth_summary: String,
    #[serde(default)]
    pub pjl_auth_lines: Vec<String>,
}

impl fmt::Debug for FfiProvisionedPrinter {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FfiProvisionedPrinter")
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

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FfiPrintProvisioningPayload {
    pub schema_version: u32,
    pub provisioned_at: String,
    #[serde(default)]
    pub printers: Vec<FfiProvisionedPrinter>,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FfiOfficePdfCacheEntry {
    pub asset_id: String,
    pub source_sha256: String,
    pub pdf_sha256: String,
    pub pdf_size_bytes: u64,
    pub converted_at: String,
    pub local_pdf_path: String,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiOfficePdfSyncResult {
    pub today: String,
    pub current_week_start: String,
    pub next_week_start: String,
    pub entries: Vec<FfiOfficePdfCacheEntry>,
    pub downloaded_count: u32,
    pub pruned_count: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum FfiPrintBatchTarget {
    TimetableDay {
        week_date: String,
        weekday: u8,
    },
    TimetableWeekRemaining {
        week_date: String,
    },
    Lesson {
        lesson_id: String,
        week_start_date: Option<String>,
    },
    AssetGroup {
        group_id: String,
        week_start_date: Option<String>,
    },
    Asset {
        asset_id: String,
        week_start_date: Option<String>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiPrintBatchSlotContext {
    pub weekday: u8,
    pub day_name: String,
    pub time_label: String,
    pub slot_label: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum FfiPrepPrintState {
    NeedsPrint,
    AlreadyPrinted,
    AlreadyMade,
    NoPrintNeeded,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiPrintBatchItem {
    pub asset_id: String,
    pub title: String,
    pub asset_kind: MobileAssetKind,
    pub local_file_path: String,
    pub source_sha256: Option<String>,
    pub profile_id: Option<String>,
    pub profile_name: Option<String>,
    pub effective_settings: FfiPrintSettings,
    pub default_settings: FfiPrintSettings,
    pub slot_contexts: Vec<FfiPrintBatchSlotContext>,
    pub prep_print_state: FfiPrepPrintState,
    pub default_checked: bool,
    pub estimated_pages: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiSkippedPrintItem {
    pub asset_id: String,
    pub title: String,
    pub asset_kind: MobileAssetKind,
    pub reason: String,
    pub local_file_path: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiResolvedPrintBatch {
    pub title: String,
    pub week_start_date: Option<String>,
    pub items: Vec<FfiPrintBatchItem>,
    pub skipped: Vec<FfiSkippedPrintItem>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum FfiPrinterState {
    Idle,
    Processing,
    Stopped,
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiPrinterTray {
    pub name: String,
    pub level: Option<i32>,
    pub max_capacity: Option<i32>,
    pub status: Option<i32>,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiPrinterMarker {
    pub name: String,
    pub color: Option<String>,
    pub level: Option<i32>,
    pub low_level: Option<i32>,
    pub high_level: Option<i32>,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiPrinterStatus {
    pub printer_id: String,
    pub ipp_configured: bool,
    pub reachable: bool,
    pub state: FfiPrinterState,
    pub accepting_jobs: bool,
    pub queued_job_count: u32,
    pub state_reasons: Vec<String>,
    pub alert_descriptions: Vec<String>,
    pub trays: Vec<FfiPrinterTray>,
    pub markers: Vec<FfiPrinterMarker>,
    pub blocking_errors: Vec<String>,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiDirectJobSubmission {
    pub bytes_sent: u64,
}

// ---------------------------------------------------------------------------
// Foreign Callback Interface for Embedded Mobile MCP Printing
// ---------------------------------------------------------------------------

/// Foreign callback implemented by Swift (`CubbyAppCore`) to supply Keychain-backed provisioned
/// printers, out-of-Vault Office PDF cache lookups, and on-device `PDFKit` page slicing/scaling
/// to `McpServer` in `McpMode::EmbeddedMobile`.
#[uniffi::export(with_foreign)]
pub trait MobilePrintHostCallback: Send + Sync {
    /// Returns provisioned printers including opaque PJL auth lines read from iOS Keychain.
    fn list_provisioned_printers(&self) -> Result<Vec<FfiProvisionedPrinter>, CubbyFfiError>;

    /// Resolves a verified cached Office PDF path for `asset_id` if present and matching the
    /// current Asset's `source_sha256`.
    fn resolve_cached_office_pdf(&self, asset_id: String) -> Option<String>;

    /// Prepares final PDF bytes on-device (page-range slicing, A4/A3 scaling, image wrapping)
    /// for a Vault Asset or cached Office PDF before Rust PJL+PDF framing and TCP 9100 streaming.
    fn prepare_pdf_for_print(
        &self,
        source_path: String,
        asset_kind: MobileAssetKind,
        settings: FfiPrintSettings,
    ) -> Result<Vec<u8>, CubbyFfiError>;
}

// ---------------------------------------------------------------------------
// Conversions between cubby-core, cubby-print, and UniFFI DTOs
// ---------------------------------------------------------------------------

impl From<CorePaperSize> for FfiPrintPaperSize {
    fn from(v: CorePaperSize) -> Self {
        match v {
            CorePaperSize::A4 => Self::A4,
            CorePaperSize::A3 => Self::A3,
        }
    }
}

impl From<FfiPrintPaperSize> for CorePaperSize {
    fn from(v: FfiPrintPaperSize) -> Self {
        match v {
            FfiPrintPaperSize::A4 => Self::A4,
            FfiPrintPaperSize::A3 => Self::A3,
        }
    }
}

impl From<CorePaperSource> for FfiPrintPaperSource {
    fn from(v: CorePaperSource) -> Self {
        match v {
            CorePaperSource::Auto => Self::Auto,
            CorePaperSource::BypassTray => Self::BypassTray,
        }
    }
}

impl From<FfiPrintPaperSource> for CorePaperSource {
    fn from(v: FfiPrintPaperSource) -> Self {
        match v {
            FfiPrintPaperSource::Auto => Self::Auto,
            FfiPrintPaperSource::BypassTray => Self::BypassTray,
        }
    }
}

impl From<CoreColorMode> for FfiPrintColorMode {
    fn from(v: CoreColorMode) -> Self {
        match v {
            CoreColorMode::Grayscale => Self::Grayscale,
            CoreColorMode::Color => Self::Color,
        }
    }
}

impl From<FfiPrintColorMode> for CoreColorMode {
    fn from(v: FfiPrintColorMode) -> Self {
        match v {
            FfiPrintColorMode::Grayscale => Self::Grayscale,
            FfiPrintColorMode::Color => Self::Color,
        }
    }
}

impl From<CoreDuplexMode> for FfiPrintDuplexMode {
    fn from(v: CoreDuplexMode) -> Self {
        match v {
            CoreDuplexMode::OneSided => Self::OneSided,
            CoreDuplexMode::TwoSidedLongEdge => Self::TwoSidedLongEdge,
            CoreDuplexMode::TwoSidedShortEdge => Self::TwoSidedShortEdge,
        }
    }
}

impl From<FfiPrintDuplexMode> for CoreDuplexMode {
    fn from(v: FfiPrintDuplexMode) -> Self {
        match v {
            FfiPrintDuplexMode::OneSided => Self::OneSided,
            FfiPrintDuplexMode::TwoSidedLongEdge => Self::TwoSidedLongEdge,
            FfiPrintDuplexMode::TwoSidedShortEdge => Self::TwoSidedShortEdge,
        }
    }
}

impl From<CoreScalingMode> for FfiPrintScalingMode {
    fn from(v: CoreScalingMode) -> Self {
        match v {
            CoreScalingMode::ActualSize => Self::ActualSize,
            CoreScalingMode::FitToPage => Self::FitToPage,
        }
    }
}

impl From<FfiPrintScalingMode> for CoreScalingMode {
    fn from(v: FfiPrintScalingMode) -> Self {
        match v {
            FfiPrintScalingMode::ActualSize => Self::ActualSize,
            FfiPrintScalingMode::FitToPage => Self::FitToPage,
        }
    }
}

impl From<CorePrintSettings> for FfiPrintSettings {
    fn from(s: CorePrintSettings) -> Self {
        Self {
            paper_size: s.paper_size.into(),
            paper_source: s.paper_source.into(),
            copies: s.copies,
            color_mode: s.color_mode.into(),
            duplex_mode: s.duplex_mode.into(),
            page_range: s.page_range,
            scaling_mode: s.scaling_mode.into(),
            collate: s.collate,
        }
    }
}

fn to_direct_print_settings(s: &FfiPrintSettings) -> DirectPrintSettings {
    DirectPrintSettings {
        paper_size: match s.paper_size {
            FfiPrintPaperSize::A4 => PrintPaperSize::A4,
            FfiPrintPaperSize::A3 => PrintPaperSize::A3,
        },
        paper_source: match s.paper_source {
            FfiPrintPaperSource::Auto => PrintPaperSource::Auto,
            FfiPrintPaperSource::BypassTray => PrintPaperSource::BypassTray,
        },
        copies: s.copies,
        color_mode: match s.color_mode {
            FfiPrintColorMode::Grayscale => PrintColorMode::Grayscale,
            FfiPrintColorMode::Color => PrintColorMode::Color,
        },
        duplex_mode: match s.duplex_mode {
            FfiPrintDuplexMode::OneSided => PrintDuplexMode::OneSided,
            FfiPrintDuplexMode::TwoSidedLongEdge => PrintDuplexMode::TwoSidedLongEdge,
            FfiPrintDuplexMode::TwoSidedShortEdge => PrintDuplexMode::TwoSidedShortEdge,
        },
        page_range: s.page_range.clone(),
        scaling_mode: match s.scaling_mode {
            FfiPrintScalingMode::ActualSize => PrintScalingMode::ActualSize,
            FfiPrintScalingMode::FitToPage => PrintScalingMode::FitToPage,
        },
        collate: s.collate,
    }
}

impl From<FfiPrintSettingsPatch> for CorePrintSettingsPatch {
    fn from(p: FfiPrintSettingsPatch) -> Self {
        Self {
            paper_size: p.paper_size.map(Into::into),
            paper_source: p.paper_source.map(Into::into),
            copies: p.copies,
            color_mode: p.color_mode.map(Into::into),
            duplex_mode: p.duplex_mode.map(Into::into),
            page_range: p.page_range,
            scaling_mode: p.scaling_mode.map(Into::into),
            collate: p.collate,
        }
    }
}

impl From<FfiDriverDialect> for PrintDriverDialect {
    fn from(d: FfiDriverDialect) -> Self {
        match d {
            FfiDriverDialect::KonicaMinoltaC458 => Self::KonicaMinoltaC458,
            FfiDriverDialect::GenericCups => Self::GenericCups,
        }
    }
}

impl From<CorePrepPrintState> for FfiPrepPrintState {
    fn from(s: CorePrepPrintState) -> Self {
        match s {
            CorePrepPrintState::NeedsPrint => Self::NeedsPrint,
            CorePrepPrintState::AlreadyPrinted => Self::AlreadyPrinted,
            CorePrepPrintState::AlreadyMade => Self::AlreadyMade,
            CorePrepPrintState::NoPrintNeeded => Self::NoPrintNeeded,
        }
    }
}

impl From<PrintPrinterState> for FfiPrinterState {
    fn from(s: PrintPrinterState) -> Self {
        match s {
            PrintPrinterState::Idle => Self::Idle,
            PrintPrinterState::Processing => Self::Processing,
            PrintPrinterState::Stopped => Self::Stopped,
            PrintPrinterState::Unknown => Self::Unknown,
        }
    }
}

fn to_direct_printer_config(p: &FfiProvisionedPrinter) -> DirectPrinterConfig {
    DirectPrinterConfig {
        id: p.id.clone(),
        name: p.name.clone(),
        host: p.host.clone(),
        raw_port: p.raw_port,
        ipp_uri: p.ipp_uri.clone(),
        driver_dialect: p.driver_dialect.into(),
        is_default: p.is_default,
        max_copies_per_item: p.max_copies_per_item,
        max_total_sheets_per_batch: p.max_total_sheets_per_batch,
        requires_km_auth: p.driver_dialect == FfiDriverDialect::KonicaMinoltaC458
            && p.auth_status != FfiPrinterAuthStatus::NotRequired,
    }
}

fn to_mobile_printer_summary(p: &FfiProvisionedPrinter) -> MobilePrinterSummary {
    let requires_km_auth = p.driver_dialect == FfiDriverDialect::KonicaMinoltaC458
        && p.auth_status != FfiPrinterAuthStatus::NotRequired;
    let auth_ready = !requires_km_auth
        || (p.auth_status == FfiPrinterAuthStatus::Ready && !p.pjl_auth_lines.is_empty());
    MobilePrinterSummary {
        id: p.id.clone(),
        name: p.name.clone(),
        host: p.host.clone(),
        raw_port: p.raw_port,
        ipp_uri: p.ipp_uri.clone(),
        is_default: p.is_default,
        max_copies_per_item: p.max_copies_per_item,
        max_total_sheets_per_batch: p.max_total_sheets_per_batch,
        requires_km_auth,
        auth_status: p.auth_status.as_camel_case().to_string(),
        auth_summary: p.auth_summary.clone(),
        auth_ready,
    }
}

fn weekday_label(weekday: u8) -> String {
    match weekday {
        1 => "Mon".to_string(),
        2 => "Tue".to_string(),
        3 => "Wed".to_string(),
        4 => "Thu".to_string(),
        5 => "Fri".to_string(),
        6 => "Sat".to_string(),
        7 => "Sun".to_string(),
        _ => format!("Day {weekday}"),
    }
}

// ---------------------------------------------------------------------------
// Vault Print Resolution & Mutations
// ---------------------------------------------------------------------------

pub fn list_print_profiles(vault: &Vault) -> Result<Vec<FfiPrintProfile>, CubbyFfiError> {
    let profiles = vault.list_print_profiles()?;
    Ok(profiles
        .into_iter()
        .map(|p| FfiPrintProfile {
            settings: p.to_print_settings().into(),
            id: p.id,
            name: p.name,
        })
        .collect())
}

pub fn resolve_print_batch(
    vault: &Vault,
    target: FfiPrintBatchTarget,
) -> Result<FfiResolvedPrintBatch, CubbyFfiError> {
    let profiles_by_id: HashMap<String, String> = vault
        .list_print_profiles()?
        .into_iter()
        .map(|p| (p.id, p.name))
        .collect();

    let (resolved, only_remaining) = match target {
        FfiPrintBatchTarget::TimetableDay { week_date, weekday } => (
            vault.resolve_print_batch(ResolvePrintBatchInput::TimetableDay {
                week_start_date: Some(week_date),
                weekday: Some(weekday),
                date: None,
            })?,
            false,
        ),
        FfiPrintBatchTarget::TimetableWeekRemaining { week_date } => (
            vault.resolve_print_batch(ResolvePrintBatchInput::TimetableWeek {
                week_start_date: Some(week_date),
                include_unscheduled: Some(true),
            })?,
            true,
        ),
        FfiPrintBatchTarget::Lesson {
            lesson_id,
            week_start_date,
        } => (
            vault.resolve_print_batch(ResolvePrintBatchInput::Lesson {
                lesson_id,
                week_start_date,
            })?,
            false,
        ),
        FfiPrintBatchTarget::AssetGroup {
            group_id,
            week_start_date,
        } => (
            vault.resolve_print_batch(ResolvePrintBatchInput::AssetGroup {
                group_id,
                week_start_date,
            })?,
            false,
        ),
        FfiPrintBatchTarget::Asset {
            asset_id,
            week_start_date,
        } => (
            vault.resolve_print_batch(ResolvePrintBatchInput::Asset {
                asset_id,
                week_start_date,
            })?,
            false,
        ),
    };

    let mut items = Vec::with_capacity(resolved.printable_items.len());
    for item in resolved.printable_items {
        if only_remaining && item.prep_print_state != CorePrepPrintState::NeedsPrint {
            continue;
        }
        let source_sha256 = if item.kind == AssetKind::Office {
            compute_file_sha256(Path::new(&item.absolute_path)).ok()
        } else {
            None
        };
        let profile_name = item
            .print_profile_id
            .as_deref()
            .and_then(|pid| profiles_by_id.get(pid).cloned());
        let effective: FfiPrintSettings = item.effective_print_settings.into();

        items.push(FfiPrintBatchItem {
            asset_id: item.asset_id,
            title: item.title,
            asset_kind: item.kind.into(),
            local_file_path: item.absolute_path,
            source_sha256,
            profile_id: item.print_profile_id,
            profile_name,
            effective_settings: effective.clone(),
            default_settings: effective,
            slot_contexts: item
                .slot_contexts
                .into_iter()
                .map(|ctx| FfiPrintBatchSlotContext {
                    weekday: ctx.weekday,
                    day_name: weekday_label(ctx.weekday),
                    time_label: ctx.time_label,
                    slot_label: ctx.slot_label,
                })
                .collect(),
            prep_print_state: item.prep_print_state.into(),
            default_checked: item.default_checked,
            estimated_pages: item.estimated_pages,
        });
    }

    let skipped = resolved
        .skipped_items
        .into_iter()
        .map(|s| FfiSkippedPrintItem {
            asset_id: s.asset_id,
            title: s.title,
            asset_kind: s.kind.into(),
            reason: s.reason,
            local_file_path: if s.file_exists { s.absolute_path } else { None },
        })
        .collect();

    Ok(FfiResolvedPrintBatch {
        title: if only_remaining {
            "Print Remaining".to_string()
        } else {
            resolved.title
        },
        week_start_date: resolved.week_start_date,
        items,
        skipped,
    })
}

pub fn update_asset_print_defaults(
    vault: &Vault,
    asset_id: String,
    profile_id: Option<String>,
    overrides: FfiPrintSettingsPatch,
) -> Result<(), CubbyFfiError> {
    let patch: CorePrintSettingsPatch = overrides.into();
    let print_overrides = if patch.is_empty() { None } else { Some(patch) };
    vault.update_asset_print_settings(UpdateAssetPrintSettingsInput {
        asset_id,
        print_profile_id: profile_id,
        print_overrides,
    })?;
    Ok(())
}

pub fn mark_print_prep_steps_complete(
    vault: &mut Vault,
    week_start_date: String,
    asset_ids: Vec<String>,
) -> Result<u32, CubbyFfiError> {
    let report = vault.mark_week_assets_printed_with_report(MarkWeekAssetsPrintedInput {
        week_start_date,
        asset_ids,
    })?;
    Ok(u32::try_from(report.marked_asset_ids.len()).unwrap_or(u32::MAX))
}

// ---------------------------------------------------------------------------
// Direct IPP 631 Telemetry & TCP 9100 PJL+PDF Submission
// ---------------------------------------------------------------------------

pub fn query_direct_printer_status(
    printer: &FfiProvisionedPrinter,
    timeout_ms: Option<u32>,
) -> FfiPrinterStatus {
    let config = to_direct_printer_config(printer);
    let ipp_configured = config
        .ipp_uri
        .as_deref()
        .map(str::trim)
        .is_some_and(|u| !u.is_empty());
    if !ipp_configured {
        return FfiPrinterStatus {
            printer_id: printer.id.clone(),
            ipp_configured: false,
            reachable: true,
            state: FfiPrinterState::Unknown,
            accepting_jobs: true,
            queued_job_count: 0,
            state_reasons: Vec::new(),
            alert_descriptions: Vec::new(),
            trays: Vec::new(),
            markers: Vec::new(),
            blocking_errors: Vec::new(),
            warnings: Vec::new(),
        };
    }

    let timeout = Duration::from_millis(u64::from(timeout_ms.unwrap_or(DEFAULT_IPP_TIMEOUT_MS)));
    let transport = TcpDirectPrintTransport;
    match print_query_direct_printer_status(&transport, &config, timeout) {
        Ok(status) => map_printer_status(&printer.id, true, status),
        Err(err) => FfiPrinterStatus {
            printer_id: printer.id.clone(),
            ipp_configured: true,
            reachable: false,
            state: FfiPrinterState::Unknown,
            accepting_jobs: false,
            queued_job_count: 0,
            state_reasons: Vec::new(),
            alert_descriptions: Vec::new(),
            trays: Vec::new(),
            markers: Vec::new(),
            blocking_errors: vec![err.to_string()],
            warnings: Vec::new(),
        },
    }
}

fn map_printer_status(
    printer_id: &str,
    ipp_configured: bool,
    status: PrintPrinterStatus,
) -> FfiPrinterStatus {
    FfiPrinterStatus {
        printer_id: printer_id.to_string(),
        ipp_configured,
        reachable: status.reachable,
        state: status.state.into(),
        accepting_jobs: status.accepting_jobs,
        queued_job_count: status.queued_job_count,
        state_reasons: status.state_reasons,
        alert_descriptions: status.alert_descriptions,
        trays: status
            .input_trays
            .into_iter()
            .map(|t| FfiPrinterTray {
                name: t.name,
                level: t.level,
                max_capacity: t.max_capacity,
                status: t.status,
            })
            .collect(),
        markers: status
            .markers
            .into_iter()
            .map(|m| FfiPrinterMarker {
                name: m.name,
                color: m.color,
                level: m.level,
                low_level: m.low_level,
                high_level: m.high_level,
            })
            .collect(),
        blocking_errors: status.blocking_errors,
        warnings: status.warnings,
    }
}

pub fn submit_direct_pjl_pdf_job(
    printer: &FfiProvisionedPrinter,
    job_name: &str,
    settings: &FfiPrintSettings,
    pdf_bytes: &[u8],
    timeout_ms: Option<u32>,
) -> Result<FfiDirectJobSubmission, CubbyFfiError> {
    let config = to_direct_printer_config(printer);
    let auth_block: Option<KmPjlAuthBlock> = if config.needs_km_auth() {
        if printer.auth_status != FfiPrinterAuthStatus::Ready {
            return Err(CubbyFfiError::Validation {
                message: format!(
                    "Printer '{}' is missing Konica Minolta authentication ({}). Re-sync with your MacBook.",
                    printer.name, printer.auth_summary
                ),
            });
        }
        Some(
            KmPjlAuthBlock::from_lines(printer.pjl_auth_lines.clone()).map_err(|e| {
                CubbyFfiError::Validation {
                    message: e.to_string(),
                }
            })?,
        )
    } else {
        None
    };

    let direct_settings = to_direct_print_settings(settings);
    let timeout = timeout_ms
        .map(|ms| Duration::from_millis(u64::from(ms)))
        .unwrap_or(DEFAULT_DIRECT_TCP_TIMEOUT);
    let transport = TcpDirectPrintTransport;
    let submission = submit_raw_tcp_job(
        &transport,
        &config,
        &direct_settings,
        job_name,
        auth_block.as_ref(),
        pdf_bytes,
        timeout,
    )
    .map_err(|e| CubbyFfiError::Network {
        message: e.to_string(),
    })?;

    Ok(FfiDirectJobSubmission {
        bytes_sent: submission.bytes_sent as u64,
    })
}

// ---------------------------------------------------------------------------
// Embedded MCP MobilePrintBackend Adapter (backed by Swift MobilePrintHostCallback)
// ---------------------------------------------------------------------------

pub struct FfiMobilePrintBackend {
    host: Arc<dyn MobilePrintHostCallback>,
}

impl FfiMobilePrintBackend {
    pub fn new(host: Arc<dyn MobilePrintHostCallback>) -> Self {
        Self { host }
    }

    fn find_printer(&self, printer_id: &str) -> Result<FfiProvisionedPrinter, String> {
        let printers = self
            .host
            .list_provisioned_printers()
            .map_err(|e| e.to_string())?;
        printers
            .into_iter()
            .find(|p| p.id == printer_id)
            .ok_or_else(|| {
                format!("Provisioned printer '{printer_id}' was not found. Re-sync with your MacBook.")
            })
    }
}

fn infer_asset_kind_from_path(path: &str) -> MobileAssetKind {
    let lower = path.to_ascii_lowercase();
    if lower.ends_with(".pdf") {
        MobileAssetKind::Pdf
    } else if lower.ends_with(".png")
        || lower.ends_with(".jpg")
        || lower.ends_with(".jpeg")
        || lower.ends_with(".heic")
        || lower.ends_with(".heif")
        || lower.ends_with(".webp")
        || lower.ends_with(".gif")
        || lower.ends_with(".tif")
        || lower.ends_with(".tiff")
        || lower.ends_with(".bmp")
    {
        MobileAssetKind::Image
    } else {
        // Cached Office PDFs are already `.pdf`; anything else defaults to Pdf.
        MobileAssetKind::Pdf
    }
}

impl MobilePrintBackend for FfiMobilePrintBackend {
    fn list_printers(&self) -> Result<Vec<MobilePrinterSummary>, String> {
        let printers = self
            .host
            .list_provisioned_printers()
            .map_err(|e| e.to_string())?;
        Ok(printers.iter().map(to_mobile_printer_summary).collect())
    }

    fn query_printer_status(&self, printer_id: &str) -> Result<MobilePrinterStatusReport, String> {
        let printer = self.find_printer(printer_id)?;
        let summary = to_mobile_printer_summary(&printer);
        let status = query_direct_printer_status(&printer, Some(DEFAULT_IPP_TIMEOUT_MS));

        let state_str = match status.state {
            FfiPrinterState::Idle => "idle",
            FfiPrinterState::Processing => "processing",
            FfiPrinterState::Stopped => "stopped",
            FfiPrinterState::Unknown => "unknown",
        }
        .to_string();

        let input_trays = status
            .trays
            .into_iter()
            .map(|t| {
                json!({
                    "name": t.name,
                    "level": t.level,
                    "maxCapacity": t.max_capacity,
                    "status": t.status,
                })
            })
            .collect();

        let markers = status
            .markers
            .into_iter()
            .map(|m| {
                json!({
                    "name": m.name,
                    "color": m.color,
                    "level": m.level,
                    "lowLevel": m.low_level,
                    "highLevel": m.high_level,
                })
            })
            .collect();

        let mut fix_hints = Vec::new();
        if !summary.is_auth_ready() {
            fix_hints.push(
                "Re-sync with your MacBook after verifying the Konica Minolta macOS Print Preset."
                    .to_string(),
            );
        }
        if !status.reachable {
            fix_hints.push(
                "Ensure your iPhone is connected to the school Wi-Fi network and the copier is powered on."
                    .to_string(),
            );
        }

        Ok(MobilePrinterStatusReport {
            printer: summary,
            ipp_configured: status.ipp_configured,
            reachable: status.reachable,
            state: state_str,
            accepting_jobs: status.accepting_jobs,
            queued_job_count: status.queued_job_count,
            state_reasons: status.state_reasons,
            alert_descriptions: status.alert_descriptions,
            input_trays,
            markers,
            blocking_errors: status.blocking_errors,
            warnings: status.warnings,
            fix_hints,
        })
    }

    fn resolve_cached_office_pdf(&self, asset_id: &str) -> Result<Option<PathBuf>, String> {
        Ok(self
            .host
            .resolve_cached_office_pdf(asset_id.to_string())
            .map(PathBuf::from))
    }

    fn submit_batch(
        &self,
        request: &MobileSubmitBatchRequest,
    ) -> Result<MobileSubmitBatchResult, String> {
        let printer = self.find_printer(&request.printer.id)?;
        let mut outcomes = Vec::with_capacity(request.items.len());
        let mut halted = false;

        for item in &request.items {
            if halted {
                outcomes.push(MobileBatchItemOutcome {
                    id: item.id.clone(),
                    asset_id: item.asset_id.clone(),
                    label: item.label.clone(),
                    status: MobileBatchItemStatus::Unsent,
                    job_id: None,
                    error: None,
                });
                continue;
            }

            let ffi_settings: FfiPrintSettings = item.settings.clone().into();
            let asset_kind = infer_asset_kind_from_path(&item.printable_path);

            let prepared_pdf = match self.host.prepare_pdf_for_print(
                item.printable_path.clone(),
                asset_kind,
                ffi_settings.clone(),
            ) {
                Ok(bytes) => bytes,
                Err(err) => {
                    halted = true;
                    outcomes.push(MobileBatchItemOutcome {
                        id: item.id.clone(),
                        asset_id: item.asset_id.clone(),
                        label: item.label.clone(),
                        status: MobileBatchItemStatus::Failed,
                        job_id: None,
                        error: Some(err.to_string()),
                    });
                    continue;
                }
            };

            match submit_direct_pjl_pdf_job(
                &printer,
                &item.label,
                &ffi_settings,
                &prepared_pdf,
                None,
            ) {
                Ok(_) => {
                    outcomes.push(MobileBatchItemOutcome {
                        id: item.id.clone(),
                        asset_id: item.asset_id.clone(),
                        label: item.label.clone(),
                        status: MobileBatchItemStatus::Submitted,
                        job_id: None,
                        error: None,
                    });
                }
                Err(err) => {
                    halted = true;
                    outcomes.push(MobileBatchItemOutcome {
                        id: item.id.clone(),
                        asset_id: item.asset_id.clone(),
                        label: item.label.clone(),
                        status: MobileBatchItemStatus::Failed,
                        job_id: None,
                        error: Some(err.to_string()),
                    });
                }
            }
        }

        Ok(MobileSubmitBatchResult {
            printer_id: printer.id,
            printer_name: printer.name,
            halted_on_error: halted,
            outcomes,
        })
    }
}

#[allow(dead_code)]
fn _ensure_asset_kind_exhaustive(kind: AssetKind) -> MobileAssetKind {
    kind.into()
}
