use std::path::Path;

use crate::tauri_cmd::thumbnails::{QuickLookThumbnailer, ThumbnailError};

/// Production `QuickLookThumbnailer` backed by macOS `QLThumbnailGenerator`.
/// Non-macOS targets compile a clean unavailable stub so tests and cross-platform checks remain portable.
pub struct MacOsQuickLookThumbnailer;

#[cfg(target_os = "macos")]
mod macos_ffi {
    use std::ffi::CString;
    use std::os::unix::ffi::OsStrExt;
    use std::path::Path;
    use std::ptr;

    use crate::tauri_cmd::thumbnails::ThumbnailError;

    const LV_QL_STATUS_OK: i32 = 0;
    const LV_QL_STATUS_UNAVAILABLE: i32 = 1;

    extern "C" {
        fn lv_ql_generate_thumbnail_png(
            path_utf8: *const std::ffi::c_char,
            max_pixel_size: u32,
            out_data: *mut *mut u8,
            out_len: *mut usize,
        ) -> i32;
        fn lv_ql_free_buffer(data: *mut u8);
    }

    pub fn generate_png(path: &Path, max_pixel_size: u32) -> Result<Vec<u8>, ThumbnailError> {
        let c_path = CString::new(path.as_os_str().as_bytes()).map_err(|_| {
            ThumbnailError::Unavailable("Asset path contains interior NUL byte".to_string())
        })?;

        let mut data_ptr: *mut u8 = ptr::null_mut();
        let mut data_len: usize = 0;

        // SAFETY: `c_path` is a valid NUL-terminated UTF-8 path; `out_data` and `out_len` are
        // valid stack out-pointers. When status is `LV_QL_STATUS_OK`, `lv_ql_generate_thumbnail_png`
        // allocates a heap buffer of `data_len` bytes that we copy and immediately release via
        // `lv_ql_free_buffer`.
        let status = unsafe {
            lv_ql_generate_thumbnail_png(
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
            } else {
                Err(ThumbnailError::GenerationFailed(format!(
                    "Quick Look thumbnail encoding failed for {} (status {status})",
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
            macos_ffi::generate_png(path, max_pixel_size)
        }
        #[cfg(not(target_os = "macos"))]
        {
            let _ = (path, max_pixel_size);
            Err(ThumbnailError::Unavailable(
                "Quick Look thumbnails are only available on macOS".to_string(),
            ))
        }
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use tempfile::TempDir;

    use super::*;

    #[test]
    fn macos_quicklook_thumbnailer_returns_unavailable_for_corrupt_or_missing_office_file() {
        let dir = TempDir::new().expect("temp dir");
        let corrupt = dir.path().join("corrupt.docx");
        fs::write(&corrupt, b"not-a-valid-office-zip").expect("write corrupt");

        let thumbnailer = MacOsQuickLookThumbnailer;

        // Corrupt Office file must reject Finder icon fallback and return Unavailable (never Ok)
        let corrupt_result = thumbnailer.generate_png(&corrupt, 480);
        assert!(
            matches!(corrupt_result, Err(ThumbnailError::Unavailable(_))),
            "expected Unavailable for corrupt docx, got: {corrupt_result:?}"
        );

        // Missing file must return Unavailable cleanly
        let missing_result = thumbnailer.generate_png(&dir.path().join("nope.pptx"), 480);
        assert!(
            matches!(missing_result, Err(ThumbnailError::Unavailable(_))),
            "expected Unavailable for missing pptx, got: {missing_result:?}"
        );
    }
}
