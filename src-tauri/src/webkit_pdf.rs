use std::io;
use std::path::PathBuf;

use cubby_core::vault::{BundlePdfRenderer, VaultError};

/// Default upper bound for native macOS `WKWebView` HTML-to-A4-PDF rendering.
pub const DEFAULT_WEBKIT_PDF_TIMEOUT_MS: u32 = 20_000;

const PDF_MAGIC_HEADER: &[u8] = b"%PDF-";

/// Native macOS `WKWebView` + `NSPrintOperation` (`NSPrintSaveJob`) implementation of
/// [`BundlePdfRenderer`].
///
/// Renders HTML offline onto an A4 portrait (`595.28 × 841.89` pt) multi-page PDF via a hidden
/// `WKWebView` dispatched to the macOS main thread, using a temporary file inside
/// `std::env::temp_dir()` (never inside the Vault) that is deleted before returning.
#[derive(Debug, Clone, Copy)]
pub struct MacOsWebKitPdfRenderer {
    timeout_ms: u32,
}

impl Default for MacOsWebKitPdfRenderer {
    fn default() -> Self {
        Self::new()
    }
}

impl MacOsWebKitPdfRenderer {
    pub fn new() -> Self {
        Self {
            timeout_ms: DEFAULT_WEBKIT_PDF_TIMEOUT_MS,
        }
    }

    pub fn with_timeout_ms(timeout_ms: u32) -> Self {
        Self {
            timeout_ms: timeout_ms.max(1),
        }
    }
}

struct TempPdfFileGuard {
    path: PathBuf,
}

impl TempPdfFileGuard {
    fn new_unique() -> Self {
        let filename = format!("cubby-bundle-pdf-{}.pdf", uuid::Uuid::new_v4());
        Self {
            path: std::env::temp_dir().join(filename),
        }
    }

    fn path(&self) -> &std::path::Path {
        &self.path
    }
}

impl Drop for TempPdfFileGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

fn validate_pdf_bytes(bytes: &[u8]) -> Result<(), VaultError> {
    if bytes.is_empty() {
        return Err(VaultError::Io(io::Error::new(
            io::ErrorKind::InvalidData,
            "macOS WebKit PDF renderer produced an empty PDF file",
        )));
    }
    if !bytes.starts_with(PDF_MAGIC_HEADER) {
        return Err(VaultError::Io(io::Error::new(
            io::ErrorKind::InvalidData,
            "macOS WebKit PDF renderer output is missing the %PDF- header",
        )));
    }
    Ok(())
}

#[cfg(target_os = "macos")]
mod macos_ffi {
    use std::ffi::{CStr, CString};
    use std::io;
    use std::os::unix::ffi::OsStrExt;
    use std::path::Path;
    use std::ptr;

    use cubby_core::vault::VaultError;

    const LV_WEBKIT_PDF_OK: i32 = 0;
    const LV_WEBKIT_PDF_ERR_INVALID_ARG: i32 = 1;
    const LV_WEBKIT_PDF_ERR_TIMEOUT: i32 = 3;

    extern "C" {
        fn lv_webkit_render_html_to_a4_pdf(
            html_utf8: *const std::ffi::c_char,
            output_path_utf8: *const std::ffi::c_char,
            timeout_ms: u32,
            out_error_utf8: *mut *mut std::ffi::c_char,
        ) -> i32;

        fn lv_webkit_free_string(ptr: *mut std::ffi::c_char);
    }

    struct CErrorStringGuard(*mut std::ffi::c_char);

    impl CErrorStringGuard {
        fn to_lossy_string(&self) -> Option<String> {
            if self.0.is_null() {
                return None;
            }
            // SAFETY: `self.0` is a NUL-terminated UTF-8 C string allocated by `strdup`
            // inside `lv_webkit_render_html_to_a4_pdf` and freed in `Drop`.
            let msg = unsafe { CStr::from_ptr(self.0) }
                .to_string_lossy()
                .trim()
                .to_string();
            if msg.is_empty() {
                None
            } else {
                Some(msg)
            }
        }
    }

    impl Drop for CErrorStringGuard {
        fn drop(&mut self) {
            if !self.0.is_null() {
                // SAFETY: `self.0` was allocated by `lv_webkit_render_html_to_a4_pdf`.
                unsafe { lv_webkit_free_string(self.0) };
                self.0 = ptr::null_mut();
            }
        }
    }

    pub fn render_to_file(
        html: &str,
        output_path: &Path,
        timeout_ms: u32,
    ) -> Result<(), VaultError> {
        let c_html = CString::new(html).map_err(|_| {
            VaultError::Validation("HTML document contains an interior NUL byte".to_string())
        })?;
        let c_output_path = CString::new(output_path.as_os_str().as_bytes()).map_err(|_| {
            VaultError::Validation("Temporary PDF output path contains an interior NUL byte".into())
        })?;

        let mut error_ptr: *mut std::ffi::c_char = ptr::null_mut();

        // SAFETY: `c_html` and `c_output_path` are valid NUL-terminated UTF-8 strings;
        // `error_ptr` is a valid stack out-pointer. Any non-null string written to `error_ptr`
        // is owned by `CErrorStringGuard` and freed via `lv_webkit_free_string`.
        let status = unsafe {
            lv_webkit_render_html_to_a4_pdf(
                c_html.as_ptr(),
                c_output_path.as_ptr(),
                timeout_ms,
                &mut error_ptr,
            )
        };
        let error_guard = CErrorStringGuard(error_ptr);

        if status == LV_WEBKIT_PDF_OK {
            return Ok(());
        }

        let detail = error_guard
            .to_lossy_string()
            .unwrap_or_else(|| format!("macOS WebKit PDF render failed (status {status})"));

        if status == LV_WEBKIT_PDF_ERR_INVALID_ARG {
            return Err(VaultError::Validation(detail));
        }

        let kind = if status == LV_WEBKIT_PDF_ERR_TIMEOUT {
            io::ErrorKind::TimedOut
        } else {
            io::ErrorKind::Other
        };
        Err(VaultError::Io(io::Error::new(kind, detail)))
    }
}

impl BundlePdfRenderer for MacOsWebKitPdfRenderer {
    fn render_html_to_a4_pdf(&self, html: &str) -> Result<Vec<u8>, VaultError> {
        if html.trim().is_empty() {
            return Err(VaultError::Validation(
                "Cannot render empty HTML document to A4 PDF".to_string(),
            ));
        }

        #[cfg(target_os = "macos")]
        {
            let temp_guard = TempPdfFileGuard::new_unique();
            macos_ffi::render_to_file(html, temp_guard.path(), self.timeout_ms)?;
            let bytes = std::fs::read(temp_guard.path())?;
            validate_pdf_bytes(&bytes)?;
            drop(temp_guard);
            Ok(bytes)
        }

        #[cfg(not(target_os = "macos"))]
        {
            let _ = self.timeout_ms;
            Err(VaultError::Io(io::Error::new(
                io::ErrorKind::Unsupported,
                "MacOsWebKitPdfRenderer is only supported on macOS",
            )))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_empty_html() {
        let renderer = MacOsWebKitPdfRenderer::new();
        let err = renderer
            .render_html_to_a4_pdf("   \n\t  ")
            .expect_err("empty HTML should fail");
        assert!(matches!(err, VaultError::Validation(_)));
    }

    #[test]
    fn rejects_html_with_interior_nul() {
        let renderer = MacOsWebKitPdfRenderer::new();
        let err = renderer
            .render_html_to_a4_pdf("<html><body>bad\0html</body></html>")
            .expect_err("interior NUL byte should fail");
        assert!(matches!(err, VaultError::Validation(_)));
    }

    #[test]
    fn validate_pdf_bytes_rejects_empty_and_non_pdf_payloads() {
        assert!(validate_pdf_bytes(b"").is_err());
        assert!(validate_pdf_bytes(b"<html>not a pdf</html>").is_err());
        assert!(validate_pdf_bytes(b"%PDF-1.4\n%%EOF\n").is_ok());
    }

    #[test]
    fn temp_pdf_guard_deletes_file_on_drop() {
        let guard = TempPdfFileGuard::new_unique();
        let path = guard.path().to_path_buf();
        std::fs::write(&path, b"%PDF-1.4\n").expect("write temp file");
        assert!(path.exists());
        drop(guard);
        assert!(!path.exists());
    }

    #[cfg(target_os = "macos")]
    #[test]
    #[ignore = "requires an active macOS AppKit/WebKit GUI session"]
    fn smoke_renders_multipage_bilingual_a4_pdf() {
        let mut body = String::from("<h1>Weekly Prep Guide · 每周备课指南</h1>");
        for idx in 1..=120 {
            body.push_str(&format!(
                "<p>Section {idx}: Bilingual English and 中文 CJK typography check — 春天来了，小朋友们一起唱歌跳舞。</p>"
            ));
        }
        let html = cubby_core::vault::wrap_a4_document_html(
            "Weekly Prep Guide",
            "Cubby Prep Guide",
            &body,
        );

        let renderer = MacOsWebKitPdfRenderer::new();
        let pdf = renderer
            .render_html_to_a4_pdf(&html)
            .expect("macOS WebKit should render bilingual HTML to A4 PDF");

        assert!(pdf.starts_with(b"%PDF-"));
        assert!(pdf.len() > 2_048);
    }
}
