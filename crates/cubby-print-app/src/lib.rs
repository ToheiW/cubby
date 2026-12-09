//! Standalone `gpui` + `gpui-kit` batch-printing desktop application.

pub mod app;
pub mod open_urls;
pub mod opener;
pub mod presets;
pub mod state;

pub use app::{PrintAppDeps, PrintBatchApp};
pub use open_urls::{deliver_open_paths, parse_cli_paths, parse_open_urls, OpenUrlQueue};
pub use opener::{FileOpener, MacOsFileOpener};
pub use presets::{LocalPrintPreset, LocalPrintPresetStore, LOCAL_PRESETS_FILENAME};
pub use state::{compute_batch_summary, BatchRow, BatchSummary, PrinterSetupDraft};
