//! Vault-independent macOS CUPS batch printing engine.

pub mod batch;
pub mod config;
pub mod cups;
pub mod direct_pjl;
pub mod error;
pub mod ipp;
pub mod office;
pub mod preset;
pub mod runtime;
pub mod runtime_macos;
pub mod types;

pub use batch::{
    estimate_file_page_count, estimate_file_page_count_opt, prepare_batch, submit_batch,
    PrepareBatchOptions, SubmitBatchOptions,
};
pub use config::{
    default_app_cache_dir, default_app_config_dir, LocalPrinterConfigStore, APP_IDENTIFIER,
    PRINTERS_CONFIG_FILENAME,
};
pub use cups::{
    build_lp_args, build_lp_args_with_job_info, count_selected_pages, normalize_page_range,
    parse_cups_job_id, parse_lpstat_queue_state, sanitize_pjl_value, validate_cups_queue,
    validate_page_range, LpJobInfo, PageRangeSegment, DEFAULT_JOB_NAME,
};
#[cfg(target_os = "macos")]
pub use direct_pjl::extract_km_pjl_auth_from_macos_preset;
pub use direct_pjl::{
    build_pjl_pdf_job_stream, evaluate_direct_preflight, extract_host_from_ipp_uri,
    inspect_km_pjl_auth, is_allowed_km_pjl_key, is_sensitive_pjl_key,
    parse_km_pjl_auth_from_filter_output, query_direct_printer_status, submit_raw_tcp_job,
    DirectJobSubmission, DirectPreflightResult, DirectPrintTransport, DirectPrinterConfig,
    KmPjlAuthBlock, KmPjlAuthInspection, KmPjlAuthStatus, ProvisionedMobilePrinter,
    TcpDirectPrintTransport, DEFAULT_DIRECT_TCP_TIMEOUT, DEFAULT_RAW_TCP_PORT, KM_FILTER_PATH,
    KM_PJL_AUTH_ALLOWED_KEYS, KM_PJL_REDACTED_KEYS, MAX_DIRECT_IPP_RESPONSE_BYTES, PJL_UEL,
};
pub use error::PrintError;
pub use ipp::{
    classify_printer_status, decode_get_printer_attributes, encode_get_printer_attributes,
    query_printer_status, DecodedIppAttributes, DEFAULT_IPP_TIMEOUT, REQUESTED_IPP_ATTRIBUTES,
};
pub use office::{
    OfficeConversionResult, OfficePdfCache, DEFAULT_MAX_OFFICE_CACHE_BYTES,
    DEFAULT_MAX_OFFICE_CACHE_ENTRIES, OFFICE_PDF_CACHE_SUBDIR,
};
pub use preset::{
    extract_preset_auth_options, inspect_preset_auth_options, inspect_printer_auth,
    inspect_printer_preflight, is_sensitive_key, list_macos_presets, list_macos_presets_with_auth,
    list_preset_names, list_presets_with_auth, load_preset_auth_options, PresetAuthOptions,
    KM_AUTH_OPTION_KEYS, REDACTED_OPTION_KEYS,
};
pub use runtime::PrintRuntime;
pub use runtime_macos::{validate_ipp_uri, MacOsPrintRuntime, MAX_IPP_RESPONSE_BYTES};
pub use types::{
    classify_input_path, is_image_path, is_office_path, is_pdf_path, BatchItemInput,
    BatchItemOutcome, BatchItemStatus, BatchPlan, BatchSubmitReport, ColorMode, CupsQueueState,
    DriverDialect, DuplexMode, InputFileKind, InputTrayStatus, MacOsPresetInfo,
    MarkerSupplyStatus, OfficeConvertRequest, OfficeConverterTool, OfficeDocumentKind, PaperSize,
    PaperSource, PreparedBatchItem, PresetAuthInspection, PresetAuthStatus, PrintSettings,
    PrintSettingsPatch, PrinterConfig, PrinterPreflightDiagnostics, PrinterState, PrinterStatus,
    ScalingMode, SkippedBatchItem, SkippedItemKind,
};
