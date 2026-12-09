use std::path::PathBuf;
use std::sync::Arc;

use cubby_print::{
    list_macos_presets, list_macos_presets_with_auth, prepare_batch, query_printer_status,
    submit_batch, BatchItemInput, BatchPlan, BatchSubmitReport, LocalPrinterConfigStore,
    MacOsPresetInfo, MacOsPrintRuntime, OfficePdfCache, PrepareBatchOptions, PrintRuntime,
    PrinterConfig, PrinterPreflightDiagnostics, PrinterStatus, SubmitBatchOptions,
    DEFAULT_IPP_TIMEOUT, OFFICE_PDF_CACHE_SUBDIR, PRINTERS_CONFIG_FILENAME,
};
use serde::{Deserialize, Serialize};
use specta::Type;
use tauri::{AppHandle, Manager};

use super::run_vault_blocking;

#[derive(Debug, Clone, Serialize, Deserialize, Type, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PreparePrintBatchInput {
    pub printer: PrinterConfig,
    pub items: Vec<BatchItemInput>,
    #[serde(default)]
    #[specta(optional)]
    pub override_safety_caps: bool,
    #[serde(default)]
    #[specta(optional)]
    pub skip_preflight: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SubmitPrintBatchInput {
    pub plan: BatchPlan,
    #[serde(default)]
    #[specta(optional)]
    pub override_preflight: bool,
}

#[derive(Clone)]
pub struct PrintService {
    config_store: LocalPrinterConfigStore,
    office_cache: OfficePdfCache,
    runtime: Arc<dyn PrintRuntime>,
}

impl PrintService {
    pub fn new(config_dir: PathBuf, cache_dir: PathBuf, runtime: Arc<dyn PrintRuntime>) -> Self {
        Self {
            config_store: LocalPrinterConfigStore::new(config_dir.join(PRINTERS_CONFIG_FILENAME)),
            office_cache: OfficePdfCache::new(cache_dir.join(OFFICE_PDF_CACHE_SUBDIR)),
            runtime,
        }
    }

    pub fn for_macos(config_dir: PathBuf, cache_dir: PathBuf) -> Self {
        Self::new(config_dir, cache_dir, Arc::new(MacOsPrintRuntime))
    }

    pub fn list_printers(&self) -> Result<Vec<PrinterConfig>, String> {
        self.config_store.load().map_err(|e| e.to_string())
    }

    pub fn save_printers(&self, printers: &[PrinterConfig]) -> Result<Vec<PrinterConfig>, String> {
        self.config_store
            .save(printers)
            .map_err(|e| e.to_string())
    }

    pub fn list_cups_queues(&self) -> Result<Vec<String>, String> {
        self.runtime
            .list_cups_queues()
            .map_err(|e| e.to_string())
    }

    pub fn list_macos_print_presets(&self, cups_queue: &str) -> Result<Vec<String>, String> {
        list_macos_presets(self.runtime.as_ref(), cups_queue).map_err(|e| e.to_string())
    }

    pub fn list_macos_print_presets_with_auth(
        &self,
        cups_queue: &str,
    ) -> Result<Vec<MacOsPresetInfo>, String> {
        list_macos_presets_with_auth(self.runtime.as_ref(), cups_queue).map_err(|e| e.to_string())
    }

    pub fn inspect_printer_preflight(
        &self,
        printer: &PrinterConfig,
    ) -> Result<PrinterPreflightDiagnostics, String> {
        cubby_print::inspect_printer_preflight(self.runtime.as_ref(), printer)
            .map_err(|e| e.to_string())
    }

    pub fn get_printer_status(&self, printer: &PrinterConfig) -> Result<PrinterStatus, String> {
        query_printer_status(self.runtime.as_ref(), printer, DEFAULT_IPP_TIMEOUT)
            .map_err(|e| e.to_string())
    }

    pub fn prepare_print_batch(
        &self,
        input: PreparePrintBatchInput,
    ) -> Result<BatchPlan, String> {
        let options = PrepareBatchOptions {
            ipp_timeout: DEFAULT_IPP_TIMEOUT,
            override_safety_caps: input.override_safety_caps,
            skip_preflight: input.skip_preflight,
            office_cache: Some(self.office_cache.clone()),
        };
        prepare_batch(self.runtime.as_ref(), &input.printer, &input.items, &options)
            .map_err(|e| e.to_string())
    }

    pub fn submit_print_batch(
        &self,
        input: SubmitPrintBatchInput,
    ) -> Result<BatchSubmitReport, String> {
        let options = SubmitBatchOptions {
            override_preflight: input.override_preflight,
        };
        submit_batch(self.runtime.as_ref(), &input.plan, &options).map_err(|e| e.to_string())
    }
}

#[tauri::command]
#[specta::specta]
pub async fn list_printers(app: AppHandle) -> Result<Vec<PrinterConfig>, String> {
    let service = app.state::<PrintService>().inner().clone();
    run_vault_blocking(move || service.list_printers()).await
}

#[tauri::command]
#[specta::specta]
pub async fn save_printers(
    app: AppHandle,
    printers: Vec<PrinterConfig>,
) -> Result<Vec<PrinterConfig>, String> {
    let service = app.state::<PrintService>().inner().clone();
    run_vault_blocking(move || service.save_printers(&printers)).await
}

#[tauri::command]
#[specta::specta]
pub async fn list_cups_queues(app: AppHandle) -> Result<Vec<String>, String> {
    let service = app.state::<PrintService>().inner().clone();
    run_vault_blocking(move || service.list_cups_queues()).await
}

#[tauri::command]
#[specta::specta]
pub async fn list_macos_print_presets(
    app: AppHandle,
    cups_queue: String,
) -> Result<Vec<String>, String> {
    let service = app.state::<PrintService>().inner().clone();
    run_vault_blocking(move || service.list_macos_print_presets(&cups_queue)).await
}

#[tauri::command]
#[specta::specta]
pub async fn list_macos_print_presets_with_auth(
    app: AppHandle,
    cups_queue: String,
) -> Result<Vec<MacOsPresetInfo>, String> {
    let service = app.state::<PrintService>().inner().clone();
    run_vault_blocking(move || service.list_macos_print_presets_with_auth(&cups_queue)).await
}

#[tauri::command]
#[specta::specta]
pub async fn inspect_printer_preflight(
    app: AppHandle,
    printer: PrinterConfig,
) -> Result<PrinterPreflightDiagnostics, String> {
    let service = app.state::<PrintService>().inner().clone();
    run_vault_blocking(move || service.inspect_printer_preflight(&printer)).await
}

#[tauri::command]
#[specta::specta]
pub async fn get_printer_status(
    app: AppHandle,
    printer: PrinterConfig,
) -> Result<PrinterStatus, String> {
    let service = app.state::<PrintService>().inner().clone();
    run_vault_blocking(move || service.get_printer_status(&printer)).await
}

#[tauri::command]
#[specta::specta]
pub async fn prepare_print_batch(
    app: AppHandle,
    input: PreparePrintBatchInput,
) -> Result<BatchPlan, String> {
    let service = app.state::<PrintService>().inner().clone();
    run_vault_blocking(move || service.prepare_print_batch(input)).await
}

#[tauri::command]
#[specta::specta]
pub async fn submit_print_batch(
    app: AppHandle,
    input: SubmitPrintBatchInput,
) -> Result<BatchSubmitReport, String> {
    let service = app.state::<PrintService>().inner().clone();
    run_vault_blocking(move || service.submit_print_batch(input)).await
}
