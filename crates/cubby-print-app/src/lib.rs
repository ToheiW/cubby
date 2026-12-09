//! Standalone `gpui` + `gpui-kit` batch-printing desktop application.

pub mod app;
pub mod opener;
pub mod presets;
pub mod state;

pub use app::{PrintAppDeps, PrintBatchApp};
pub use opener::{FileOpener, MacOsFileOpener};
pub use presets::{LocalPrintPreset, LocalPrintPresetStore, LOCAL_PRESETS_FILENAME};
pub use state::{compute_batch_summary, BatchRow, BatchSummary, PrinterSetupDraft};
