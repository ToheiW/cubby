use crate::error::PrintError;
use crate::types::{CupsQueueState, OfficeConvertRequest, OfficeConverterTool};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Single OS/network seam isolating all non-deterministic printing side effects.
///
/// Production code uses [`crate::MacOsPrintRuntime`]; tests inject an in-memory fake.
pub trait PrintRuntime: Send + Sync {
    /// Submits a single file to CUPS via `lp -d <queue> <args...> -- <file_path>`.
    /// Returns the raw stdout line (e.g. `request id is KONICA_MINOLTA_bizhub_C458-42 (1 file(s))`).
    fn submit_cups_job(
        &self,
        queue: &str,
        args: &[String],
        file_path: &Path,
    ) -> Result<String, PrintError>;

    /// Discovers installed CUPS printer queue names (e.g. via `lpstat -e`).
    fn list_cups_queues(&self) -> Result<Vec<String>, PrintError>;

    /// Executes an HTTP POST with `Content-Type: application/ipp` to `ipp_uri`
    /// and returns the raw IPP response payload.
    fn send_ipp_request(
        &self,
        ipp_uri: &str,
        body: &[u8],
        timeout: Duration,
    ) -> Result<Vec<u8>, PrintError>;

    /// Reads the raw bytes of the macOS custom print presets plist for `cups_queue`
    /// (`~/Library/Preferences/com.apple.print.custompresets.forprinter.<queue>.plist`).
    /// Returns `Ok(None)` if the plist file does not exist.
    fn read_preset_plist(&self, cups_queue: &str) -> Result<Option<Vec<u8>>, PrintError>;

    /// Probes whether an Office-to-PDF conversion tool is installed and returns its executable/app path.
    fn probe_office_converter(&self, tool: OfficeConverterTool) -> Option<PathBuf>;

    /// Runs an Office-to-PDF conversion tool to convert `request.input_path` to `request.output_pdf_path`.
    fn run_office_converter(&self, request: &OfficeConvertRequest) -> Result<(), PrintError>;

    /// Inspects the local CUPS queue's state (existence, enabled/paused, accepting jobs).
    /// Returns `Ok(None)` if local CUPS state cannot be probed (or is not mocked in tests).
    fn query_cups_queue_state(&self, _cups_queue: &str) -> Result<Option<CupsQueueState>, PrintError> {
        Ok(None)
    }

    /// Returns the current macOS login username for Konica Minolta `jp.konicaminolta.printers.loginName`.
    /// Defaults to reading `USER` / `LOGNAME` environment variables.
    fn current_login_name(&self) -> Option<String> {
        std::env::var("USER")
            .ok()
            .filter(|v| !v.trim().is_empty())
            .or_else(|| {
                std::env::var("LOGNAME")
                    .ok()
                    .filter(|v| !v.trim().is_empty())
            })
    }

    /// Runs the Konica Minolta `psToKMC759PS` CUPS filter offline against a minimal dummy
    /// PostScript snippet (`%!PS-Adobe-3.0\n%%EOF\n`) with `PPD=/etc/cups/ppd/<cups_queue>.ppd`
    /// and the supplied `(key, value)` CUPS options, returning raw stdout bytes without printing.
    fn run_km_pjl_filter(
        &self,
        _cups_queue: &str,
        _options: &[(String, String)],
        _login_name: Option<&str>,
    ) -> Result<Vec<u8>, PrintError> {
        Err(PrintError::Cups(
            "Konica Minolta offline PJL filter is not supported in this runtime".to_string(),
        ))
    }
}
