//! Standalone `gpui` + `gpui-kit` batch-printing desktop application.

pub mod app;
mod batch_exec;
pub mod formatting;
pub mod open_urls;
pub mod opener;
pub mod presets;
mod rows;
mod setup;
pub mod state;
mod telemetry;

pub use app::{
    bind_keys, AddFiles, ClosePanel, PrintAppDeps, PrintBatch, PrintBatchApp, RefreshStatus,
    RemoveSelectedRow, SaveSetup, SelectNextRow, SelectPrevRow, ToggleSetup,
};
pub use formatting::normalize_marker_pct;
pub use open_urls::{deliver_open_paths, parse_cli_paths, parse_open_urls, OpenUrlQueue};
pub use opener::{FileOpener, MacOsFileOpener};
pub use presets::{LocalPrintPreset, LocalPrintPresetStore, LOCAL_PRESETS_FILENAME};
pub use state::{
    compute_batch_summary, BatchRow, BatchSummary, PrinterSetupDraft, SetupFieldErrors,
    MAX_SHEETS_PER_BATCH_LIMIT,
};
