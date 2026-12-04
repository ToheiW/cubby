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
}

/// Production `QuickLookThumbnailer` backed by macOS `QLThumbnailGenerator`.
/// Non-macOS targets compile a clean unavailable stub so tests and cross-platform checks remain portable.
pub struct MacOsQuickLookThumbnailer;

#[cfg(target_os = "macos")]
mod macos_ffi {
    use std::ffi::CString;
    use std::os::unix::ffi::OsStrExt;
    use std::path::Path;
    use std::ptr;

    use super::ThumbnailError;

    const LV_QL_STATUS_OK: i32 = 0;
    const LV_QL_STATUS_UNAVAILABLE: i32 = 1;
    const LV_QL_STATUS_TIMEOUT: i32 = 3;
    const LV_QL_STATUS_CANCELLED: i32 = 4;

    extern "C" {
        fn lv_ql_generate_thumbnail_png_ex(
            path_utf8: *const std::ffi::c_char,
            max_pixel_size: u32,
            is_inbox: i32,
            out_data: *mut *mut u8,
            out_len: *mut usize,
        ) -> i32;
        fn lv_ql_cancel_inbox_thumbnail();
        fn lv_ql_free_buffer(data: *mut u8);
        fn lv_pdf_extract_text(
            path_utf8: *const std::ffi::c_char,
            max_chars: usize,
            out_data: *mut *mut u8,
            out_len: *mut usize,
        ) -> i32;
        fn lv_image_downscale_jpeg(
            path_utf8: *const std::ffi::c_char,
            max_pixel_size: u32,
            out_data: *mut *mut u8,
            out_len: *mut usize,
        ) -> i32;
        fn lv_pdf_render_thumbnail_jpeg(
            path_utf8: *const std::ffi::c_char,
            max_pixel_size: u32,
            out_data: *mut *mut u8,
            out_len: *mut usize,
        ) -> i32;
    }

    pub fn cancel_inbox_thumbnail() {
        // SAFETY: `lv_ql_cancel_inbox_thumbnail` synchronizes access to the active inbox request
        // and safely cancels/signals it if one is in flight.
        unsafe { lv_ql_cancel_inbox_thumbnail() };
    }

    pub fn generate_png(
        path: &Path,
        max_pixel_size: u32,
        is_inbox: bool,
    ) -> Result<Vec<u8>, ThumbnailError> {
        let c_path = CString::new(path.as_os_str().as_bytes()).map_err(|_| {
            ThumbnailError::Unavailable("Asset path contains interior NUL byte".to_string())
        })?;

        let mut data_ptr: *mut u8 = ptr::null_mut();
        let mut data_len: usize = 0;

        // SAFETY: `c_path` is a valid NUL-terminated UTF-8 path; `out_data` and `out_len` are
        // valid stack out-pointers. When status is `LV_QL_STATUS_OK`,
        // `lv_ql_generate_thumbnail_png_ex` allocates a heap buffer of `data_len` bytes that we
        // copy and immediately release via `lv_ql_free_buffer`.
        let status = unsafe {
            lv_ql_generate_thumbnail_png_ex(
                c_path.as_ptr(),
                max_pixel_size,
                if is_inbox { 1 } else { 0 },
                &mut data_ptr,
                &mut data_len,
            )
        };

        if status == LV_QL_STATUS_OK {
            if data_ptr.is_null() || data_len == 0 {
                if !data_ptr.is_null() {
                    unsafe { lv_ql_free_buffer(data_ptr) };
                }
                return Err(ThumbnailError::Unavailable(
                    "Quick Look returned empty thumbnail".to_string(),
                ));
            }
            let bytes = unsafe { std::slice::from_raw_parts(data_ptr, data_len).to_vec() };
            unsafe { lv_ql_free_buffer(data_ptr) };
            Ok(bytes)
        } else {
            if !data_ptr.is_null() {
                unsafe { lv_ql_free_buffer(data_ptr) };
            }
            if status == LV_QL_STATUS_UNAVAILABLE {
                Err(ThumbnailError::Unavailable(format!(
                    "Quick Look content thumbnail unavailable for {}",
                    path.display()
                )))
            } else if status == LV_QL_STATUS_TIMEOUT {
                Err(ThumbnailError::GenerationFailed(format!(
                    "Quick Look thumbnail timed out for {}",
                    path.display()
                )))
            } else if status == LV_QL_STATUS_CANCELLED {
                Err(ThumbnailError::GenerationFailed(format!(
                    "Quick Look thumbnail superseded for {}",
                    path.display()
                )))
            } else {
                Err(ThumbnailError::GenerationFailed(format!(
                    "Quick Look thumbnail encoding failed for {} (status {status})",
                    path.display()
                )))
            }
        }
    }

    pub fn extract_pdf_text(path: &Path, max_chars: usize) -> Option<String> {
        let c_path = CString::new(path.as_os_str().as_bytes()).ok()?;
        let mut data_ptr: *mut u8 = ptr::null_mut();
        let mut data_len: usize = 0;

        // SAFETY: `c_path` is a valid NUL-terminated UTF-8 path; `out_data` and `out_len` are
        // valid stack out-pointers. Any allocated buffer is released via `lv_ql_free_buffer`.
        let status = unsafe {
            lv_pdf_extract_text(c_path.as_ptr(), max_chars, &mut data_ptr, &mut data_len)
        };

        if status != LV_QL_STATUS_OK {
            if !data_ptr.is_null() {
                unsafe { lv_ql_free_buffer(data_ptr) };
            }
            return None;
        }

        if data_ptr.is_null() || data_len == 0 {
            if !data_ptr.is_null() {
                unsafe { lv_ql_free_buffer(data_ptr) };
            }
            return Some(String::new());
        }

        let bytes = unsafe { std::slice::from_raw_parts(data_ptr, data_len).to_vec() };
        unsafe { lv_ql_free_buffer(data_ptr) };
        Some(String::from_utf8_lossy(&bytes).into_owned())
    }

    pub fn downscale_image_jpeg(path: &Path, max_pixel_size: u32) -> Option<Vec<u8>> {
        let c_path = CString::new(path.as_os_str().as_bytes()).ok()?;
        let mut data_ptr: *mut u8 = ptr::null_mut();
        let mut data_len: usize = 0;

        // SAFETY: `c_path` is a valid NUL-terminated UTF-8 path; `out_data` and `out_len` are
        // valid stack out-pointers. Any allocated buffer is released via `lv_ql_free_buffer`.
        let status = unsafe {
            lv_image_downscale_jpeg(c_path.as_ptr(), max_pixel_size, &mut data_ptr, &mut data_len)
        };

        if status != LV_QL_STATUS_OK || data_ptr.is_null() || data_len == 0 {
            if !data_ptr.is_null() {
                unsafe { lv_ql_free_buffer(data_ptr) };
            }
            return None;
        }

        let bytes = unsafe { std::slice::from_raw_parts(data_ptr, data_len).to_vec() };
        unsafe { lv_ql_free_buffer(data_ptr) };
        Some(bytes)
    }

    pub fn render_pdf_thumbnail_jpeg(
        path: &Path,
        max_pixel_size: u32,
    ) -> Result<Vec<u8>, ThumbnailError> {
        let c_path = CString::new(path.as_os_str().as_bytes()).map_err(|_| {
            ThumbnailError::Unavailable("Asset path contains interior NUL byte".to_string())
        })?;

        let mut data_ptr: *mut u8 = ptr::null_mut();
        let mut data_len: usize = 0;

        // SAFETY: `c_path` is a valid NUL-terminated UTF-8 path; `out_data` and `out_len` are
        // valid stack out-pointers. Any allocated buffer is released via `lv_ql_free_buffer`.
        let status = unsafe {
            lv_pdf_render_thumbnail_jpeg(
                c_path.as_ptr(),
                max_pixel_size,
                &mut data_ptr,
                &mut data_len,
            )
        };

        if status == LV_QL_STATUS_OK {
            if data_ptr.is_null() || data_len == 0 {
                if !data_ptr.is_null() {
                    unsafe { lv_ql_free_buffer(data_ptr) };
                }
                return Err(ThumbnailError::Unavailable(
                    "CoreGraphics returned empty PDF thumbnail".to_string(),
                ));
            }
            let bytes = unsafe { std::slice::from_raw_parts(data_ptr, data_len).to_vec() };
            unsafe { lv_ql_free_buffer(data_ptr) };
            Ok(bytes)
        } else {
            if !data_ptr.is_null() {
                unsafe { lv_ql_free_buffer(data_ptr) };
            }
            if status == LV_QL_STATUS_UNAVAILABLE {
                Err(ThumbnailError::Unavailable(format!(
                    "CoreGraphics PDF thumbnail unavailable for {}",
                    path.display()
                )))
            } else {
                Err(ThumbnailError::GenerationFailed(format!(
                    "CoreGraphics PDF thumbnail rendering failed for {} (status {status})",
                    path.display()
                )))
            }
        }
    }
}

impl QuickLookThumbnailer for MacOsQuickLookThumbnailer {
    fn generate_png(&self, path: &Path, max_pixel_size: u32) -> Result<Vec<u8>, ThumbnailError> {
        #[cfg(target_os = "macos")]
        {
            macos_ffi::generate_png(path, max_pixel_size, false)
        }
        #[cfg(not(target_os = "macos"))]
        {
            let _ = (path, max_pixel_size);
            Err(ThumbnailError::Unavailable(
                "Quick Look thumbnails are only available on macOS".to_string(),
            ))
        }
    }

    fn generate_inbox_png(
        &self,
        path: &Path,
        max_pixel_size: u32,
    ) -> Result<Vec<u8>, ThumbnailError> {
        #[cfg(target_os = "macos")]
        {
            macos_ffi::generate_png(path, max_pixel_size, true)
        }
        #[cfg(not(target_os = "macos"))]
        {
            let _ = (path, max_pixel_size);
            Err(ThumbnailError::Unavailable(
                "Quick Look thumbnails are only available on macOS".to_string(),
            ))
        }
    }

    fn cancel_inbox_generation(&self) {
        #[cfg(target_os = "macos")]
        {
            macos_ffi::cancel_inbox_thumbnail();
        }
    }

    fn generate_pdf_jpeg(
        &self,
        path: &Path,
        max_pixel_size: u32,
    ) -> Result<Vec<u8>, ThumbnailError> {
        #[cfg(target_os = "macos")]
        {
            macos_ffi::render_pdf_thumbnail_jpeg(path, max_pixel_size)
        }
        #[cfg(not(target_os = "macos"))]
        {
            let _ = (path, max_pixel_size);
            Err(ThumbnailError::Unavailable(
                "Native PDF thumbnails are only available on macOS".to_string(),
            ))
        }
    }
}

/// Extracts embedded text from a PDF using native macOS PDFKit (`Quartz`), stopping after
/// `max_chars` (when non-zero) so multi-hundred-page PDFs stay bounded.
/// Returns `None` on non-macOS targets or when the PDF cannot be opened.
pub fn extract_pdf_text_native(path: &Path, max_chars: usize) -> Option<String> {
    #[cfg(target_os = "macos")]
    {
        macos_ffi::extract_pdf_text(path, max_chars)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (path, max_chars);
        None
    }
}

/// Downscales an image file to fit within `max_pixel_size` and encodes it as JPEG via macOS ImageIO.
/// Returns `None` on non-macOS targets or when decoding/encoding fails.
pub fn downscale_image_jpeg_native(path: &Path, max_pixel_size: u32) -> Option<Vec<u8>> {
    #[cfg(target_os = "macos")]
    {
        macos_ffi::downscale_image_jpeg(path, max_pixel_size)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (path, max_pixel_size);
        None
    }
}
