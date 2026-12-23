use crate::vault::VaultError;

/// Platform seam for converting an A4 portrait HTML document into PDF bytes.
///
/// Desktop (`src-tauri`) provides a macOS `WKWebView` / `NSPrintOperation` implementation.
/// Headless tests and `vault_test_bridge` use [`StubBundlePdfRenderer`].
pub trait BundlePdfRenderer: Send + Sync {
    fn render_html_to_a4_pdf(&self, html: &str) -> Result<Vec<u8>, VaultError>;
}

/// Deterministic, offline PDF renderer stub for headless tests and `vault_test_bridge`.
///
/// Returns a valid minimal `%PDF-1.4` byte sequence whose uncompressed stream embeds the
/// exact UTF-8 HTML payload so tests can assert both PDF magic bytes (`%PDF-`) and rendered
/// document content without a GUI event loop.
#[derive(Debug, Default, Clone, Copy)]
pub struct StubBundlePdfRenderer;

impl BundlePdfRenderer for StubBundlePdfRenderer {
    fn render_html_to_a4_pdf(&self, html: &str) -> Result<Vec<u8>, VaultError> {
        let payload = html.as_bytes();
        let mut pdf = Vec::with_capacity(payload.len() + 512);
        let mut offsets: Vec<usize> = Vec::with_capacity(5);

        pdf.extend_from_slice(b"%PDF-1.4\n%\xE2\xE3\xCF\xD3\n");

        // 1 0 obj: Catalog
        offsets.push(pdf.len());
        pdf.extend_from_slice(b"1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n");

        // 2 0 obj: Pages
        offsets.push(pdf.len());
        pdf.extend_from_slice(b"2 0 obj\n<< /Type /Pages /Kids [3 0 R] /Count 1 >>\nendobj\n");

        // 3 0 obj: A4 portrait Page (595.28 x 841.89 pt)
        offsets.push(pdf.len());
        pdf.extend_from_slice(
            b"3 0 obj\n<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595.28 841.89] /Contents 4 0 R >>\nendobj\n",
        );

        // 4 0 obj: Uncompressed stream embedding the exact UTF-8 HTML payload
        offsets.push(pdf.len());
        pdf.extend_from_slice(
            format!("4 0 obj\n<< /Length {} >>\nstream\n", payload.len()).as_bytes(),
        );
        pdf.extend_from_slice(payload);
        pdf.extend_from_slice(b"\nendstream\nendobj\n");

        let xref_offset = pdf.len();
        pdf.extend_from_slice(format!("xref\n0 {}\n", offsets.len() + 1).as_bytes());
        pdf.extend_from_slice(b"0000000000 65535 f \n");
        for offset in offsets {
            pdf.extend_from_slice(format!("{offset:010} 00000 n \n").as_bytes());
        }

        pdf.extend_from_slice(
            format!("trailer\n<< /Size 5 /Root 1 0 R >>\nstartxref\n{xref_offset}\n%%EOF\n")
                .as_bytes(),
        );

        Ok(pdf)
    }
}
