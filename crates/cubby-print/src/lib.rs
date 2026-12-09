//! Vault-independent macOS CUPS batch printing engine.

pub mod batch;
pub mod config;
pub mod cups;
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
    build_lp_args, count_selected_pages, normalize_page_range, parse_cups_job_id,
    validate_cups_queue, validate_page_range, PageRangeSegment,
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
    extract_preset_auth_options, is_sensitive_key, list_macos_presets, list_preset_names,
    load_preset_auth_options, PresetAuthOptions, KM_AUTH_OPTION_KEYS, REDACTED_OPTION_KEYS,
};
pub use runtime::PrintRuntime;
pub use runtime_macos::{validate_ipp_uri, MacOsPrintRuntime, MAX_IPP_RESPONSE_BYTES};
pub use types::{
    classify_input_path, is_image_path, is_office_path, is_pdf_path, BatchItemInput,
    BatchItemOutcome, BatchItemStatus, BatchPlan, BatchSubmitReport, ColorMode, DriverDialect,
    DuplexMode, InputFileKind, InputTrayStatus, MarkerSupplyStatus, OfficeConvertRequest,
    OfficeConverterTool, OfficeDocumentKind, PaperSize, PaperSource, PreparedBatchItem,
    PrintSettings, PrintSettingsPatch, PrinterConfig, PrinterState, PrinterStatus, ScalingMode,
    SkippedBatchItem, SkippedItemKind,
};
