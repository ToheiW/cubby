use std::io;
use std::path::Path;

use thiserror::Error;

#[derive(Debug, Error)]
pub enum ThumbnailError {
    #[error("Content thumbnail unavailable: {0}")]
    Unavailable(String),

    #[error("Thumbnail generation failed: {0}")]
    GenerationFailed(String),

    #[error("Thumbnail cache I/O error: {0}")]
    Io(#[from] io::Error),
}

pub trait QuickLookThumbnailer: Send + Sync {
    fn generate_png(&self, path: &Path, max_pixel_size: u32) -> Result<Vec<u8>, ThumbnailError>;

    /// Generate a thumbnail for the single active Inbox preview pane. Implementations backed by
    /// macOS `QLThumbnailGenerator` can track and cancel superseded Inbox requests so browsing past
    /// large documents does not stall subsequent previews.
    fn generate_inbox_png(
        &self,
        path: &Path,
        max_pixel_size: u32,
    ) -> Result<Vec<u8>, ThumbnailError> {
        self.generate_png(path, max_pixel_size)
    }

    /// Cancel any in-flight Inbox thumbnail generation superseded by a newer selection.
    fn cancel_inbox_generation(&self) {}

    /// Generate a page-1 JPEG thumbnail for a PDF file. Defaults to unavailable so test fakes
    /// that only exercise Office thumbnails continue working unchanged.
    fn generate_pdf_jpeg(
        &self,
        _path: &Path,
        _max_pixel_size: u32,
    ) -> Result<Vec<u8>, ThumbnailError> {
        Err(ThumbnailError::Unavailable(
            "Native PDF thumbnails are unavailable".to_string(),
        ))
    }

    /// Optional platform-native PDF text extraction (e.g. macOS PDFKit).
    /// Returning `None` instructs callers to fall back to pure-Rust PDF stream scanning.
    fn extract_pdf_text(&self, _path: &Path, _max_chars: usize) -> Option<String> {
        None
    }

    /// Optional platform-native image downscaling to JPEG (e.g. macOS ImageIO).
    /// Returning `None` instructs callers to fall back to `generate_png`.
    fn downscale_image_jpeg(&self, _path: &Path, _max_pixel_size: u32) -> Option<Vec<u8>> {
        None
    }
}

/// Platform-independent fallback `QuickLookThumbnailer` that reports native previews as unavailable.
#[derive(Debug, Default, Clone, Copy)]
pub struct NoopQuickLookThumbnailer;

impl QuickLookThumbnailer for NoopQuickLookThumbnailer {
    fn generate_png(&self, _path: &Path, _max_pixel_size: u32) -> Result<Vec<u8>, ThumbnailError> {
        Err(ThumbnailError::Unavailable(
            "Native Quick Look thumbnails are unavailable".to_string(),
        ))
    }
}
