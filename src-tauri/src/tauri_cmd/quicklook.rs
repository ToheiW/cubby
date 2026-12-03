use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use specta::Type;
use tauri::{AppHandle, Manager};

use crate::session::VaultSession;
use crate::tauri_cmd::thumbnails::{QuickLookThumbnailer, ThumbnailError};

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, Type, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum QuickLookMode {
    #[default]
    Open,
    Toggle,
    Sync,
}

#[cfg(target_os = "macos")]
impl QuickLookMode {
    fn to_ffi_code(self) -> i32 {
        match self {
            Self::Open => 0,
            Self::Toggle => 1,
            Self::Sync => 2,
        }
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

    use crate::tauri_cmd::quicklook::QuickLookMode;
    use crate::tauri_cmd::thumbnails::ThumbnailError;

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
        fn lv_ql_open_preview_panel(path_utf8: *const std::ffi::c_char, mode: i32) -> i32;
        fn lv_ql_close_preview_panel();
    }

    pub fn path_to_cstring(path: &Path) -> Result<CString, String> {
        CString::new(path.as_os_str().as_bytes())
            .map_err(|_| "Asset path contains interior NUL byte".to_string())
    }

    pub fn open_preview_panel(c_path: &CString, mode: QuickLookMode) -> Result<(), String> {
        // SAFETY: `c_path` is a valid NUL-terminated UTF-8 path; `lv_ql_open_preview_panel`
        // copies it into an `NSString`/`NSURL` before returning.
        let status = unsafe { lv_ql_open_preview_panel(c_path.as_ptr(), mode.to_ffi_code()) };
        if status == LV_QL_STATUS_OK {
            Ok(())
        } else {
            Err(format!("Failed to open Quick Look preview panel (status {status})"))
        }
    }

    pub fn close_preview_panel() {
        // SAFETY: `lv_ql_close_preview_panel` checks `sharedPreviewPanelExists` before touching
        // AppKit panel state and dispatches to the main queue if needed.
        unsafe { lv_ql_close_preview_panel() };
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
}

pub fn resolve_quick_look_path(
    session: &VaultSession,
    asset_id: &str,
) -> Result<PathBuf, String> {
    session
        .resolve_asset_path(asset_id)
        .map_err(|e| e.to_string())
}

pub fn resolve_inbox_quick_look_path(
    session: &VaultSession,
    relative_path: &str,
) -> Result<PathBuf, String> {
    session
        .resolve_inbox_file_path(relative_path)
        .map_err(|e| e.to_string())
}

fn dispatch_open_preview_panel(
    app: AppHandle,
    path: PathBuf,
    mode: QuickLookMode,
) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        let c_path = macos_ffi::path_to_cstring(&path)?;
        app.run_on_main_thread(move || {
            let _ = macos_ffi::open_preview_panel(&c_path, mode);
        })
        .map_err(|e| format!("Failed to dispatch Quick Look panel on main thread: {e}"))?;
        Ok(())
    }

    #[cfg(not(target_os = "macos"))]
    {
        let _ = (app, path, mode);
        Err("Quick Look is only available on macOS".to_string())
    }
}

#[cfg(test)]
fn close_preview_panel_now() {
    #[cfg(target_os = "macos")]
    {
        macos_ffi::close_preview_panel();
    }
}

#[tauri::command]
#[specta::specta]
pub async fn open_asset_quick_look(
    app: AppHandle,
    asset_id: String,
    mode: QuickLookMode,
) -> Result<(), String> {
    let app_for_task = app.clone();
    let path = super::run_vault_blocking(move || {
        let session = app_for_task.state::<VaultSession>();
        resolve_quick_look_path(&session, &asset_id)
    })
    .await?;
    dispatch_open_preview_panel(app, path, mode)
}

#[tauri::command]
#[specta::specta]
pub async fn open_inbox_quick_look(
    app: AppHandle,
    relative_path: String,
    mode: QuickLookMode,
) -> Result<(), String> {
    let app_for_task = app.clone();
    let path = super::run_vault_blocking(move || {
        let session = app_for_task.state::<VaultSession>();
        resolve_inbox_quick_look_path(&session, &relative_path)
    })
    .await?;
    dispatch_open_preview_panel(app, path, mode)
}

#[tauri::command]
#[specta::specta]
pub fn close_asset_quick_look(app: AppHandle) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        app.run_on_main_thread(|| {
            macos_ffi::close_preview_panel();
        })
        .map_err(|e| format!("Failed to close Quick Look panel on main thread: {e}"))?;
        Ok(())
    }

    #[cfg(not(target_os = "macos"))]
    {
        let _ = app;
        Ok(())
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

    #[test]
    fn quicklook_panel_close_is_safe_when_panel_never_opened_and_path_resolution_supports_all_file_kinds() {
        use std::sync::Arc;

        use crate::session::{
            VaultMutation, VaultMutationReply, VaultReply, VaultRequest, VaultSession,
            VaultSessionCmd,
        };
        use crate::vault::trash::FakeTrashAdapter;
        use crate::vault::{CreateTextAssetInput, ImportFileAssetsInput};

        // Closing Quick Look before any panel exists must be a clean no-op (never instantiates panel).
        close_preview_panel_now();

        let dir = TempDir::new().expect("temp dir");
        let trash = Arc::new(FakeTrashAdapter::new());
        let session = VaultSession::new(
            dir.path().join("config"),
            dir.path().join("exports"),
            trash,
        );
        let vault_path = dir.path().join("QuickLookVault");
        session
            .execute(VaultRequest::Session(VaultSessionCmd::CreateVault {
                path: vault_path.to_string_lossy().into_owned(),
            }))
            .expect("create vault");

        let sample_files = [
            ("lesson.docx", b"fake-docx".as_slice()),
            ("deck.pdf", b"%PDF-1.4".as_slice()),
            ("photo.png", b"fake-png".as_slice()),
            ("song.mp3", b"fake-mp3".as_slice()),
            ("roster.csv", b"a,b\n1,2\n".as_slice()),
        ];
        let mut source_paths = Vec::new();
        for (name, bytes) in sample_files {
            let p = dir.path().join(name);
            fs::write(&p, bytes).expect("write fixture");
            source_paths.push(p.to_string_lossy().into_owned());
        }

        let imported = match session
            .execute(VaultRequest::Mutate(VaultMutation::ImportFileAssets {
                input: ImportFileAssetsInput {
                    source_paths,
                    ..Default::default()
                },
            }))
            .expect("import file assets")
        {
            VaultReply::Mutate(VaultMutationReply::ImportFileAssets { data }) => data.assets,
            other => panic!("unexpected reply: {other:?}"),
        };
        assert_eq!(imported.len(), 5);

        // Every non-missing file-backed Asset kind resolves cleanly for Quick Look.
        for asset in &imported {
            let resolved = resolve_quick_look_path(&session, &asset.id)
                .expect("non-missing file-backed asset must resolve for Quick Look");
            assert!(resolved.is_file(), "resolved path must exist on disk");
        }

        // Externally missing file is rejected cleanly.
        let office_path = resolve_quick_look_path(&session, &imported[0].id).expect("office path");
        fs::remove_file(&office_path).expect("delete office file on disk");
        assert!(resolve_quick_look_path(&session, &imported[0].id).is_err());

        // Text-only Asset is rejected cleanly.
        let text_asset = match session
            .execute(VaultRequest::Mutate(VaultMutation::CreateTextAsset {
                input: CreateTextAssetInput {
                    title: "Warmup Chant".to_string(),
                    notes_markdown: "Clap twice".to_string(),
                    ..Default::default()
                },
            }))
            .expect("create text asset")
        {
            VaultReply::Mutate(VaultMutationReply::CreateTextAsset { data }) => data,
            other => panic!("unexpected reply: {other:?}"),
        };
        assert!(resolve_quick_look_path(&session, &text_asset.id).is_err());
    }

    #[test]
    fn quicklook_mode_serializes_camel_case_and_sync_is_noop_when_panel_never_opened() {
        assert_eq!(
            serde_json::to_string(&QuickLookMode::Open).unwrap(),
            "\"open\""
        );
        assert_eq!(
            serde_json::to_string(&QuickLookMode::Toggle).unwrap(),
            "\"toggle\""
        );
        assert_eq!(
            serde_json::to_string(&QuickLookMode::Sync).unwrap(),
            "\"sync\""
        );
        assert_eq!(QuickLookMode::default(), QuickLookMode::Open);

        #[cfg(target_os = "macos")]
        {
            let dir = TempDir::new().expect("temp dir");
            let file = dir.path().join("sample.docx");
            fs::write(&file, b"sample").expect("write sample");
            let c_path = macos_ffi::path_to_cstring(&file).expect("cstring");
            // Sync when panel has never been created must be a safe no-op without instantiating panel.
            macos_ffi::open_preview_panel(&c_path, QuickLookMode::Sync)
                .expect("sync should succeed as no-op when panel does not exist");
        }
    }

    #[test]
    fn inbox_quick_look_path_resolution_supports_all_file_kinds_and_rejects_escapes_or_missing() {
        #[cfg(unix)]
        use std::os::unix::fs::symlink;
        use std::sync::Arc;

        use crate::session::{VaultRequest, VaultSession, VaultSessionCmd};
        use crate::vault::trash::FakeTrashAdapter;

        let dir = TempDir::new().expect("temp dir");
        let trash = Arc::new(FakeTrashAdapter::new());
        let session = VaultSession::new(
            dir.path().join("config"),
            dir.path().join("exports"),
            trash,
        );
        let vault_path = dir.path().join("InboxQuickLookVault");
        session
            .execute(VaultRequest::Session(VaultSessionCmd::CreateVault {
                path: vault_path.to_string_lossy().into_owned(),
            }))
            .expect("create vault");

        let inbox_dir = vault_path.join("inbox");
        let nested_dir = inbox_dir.join("Teachers/Autumn");
        fs::create_dir_all(&nested_dir).expect("create nested dir");

        let sample_files = [
            "lesson.docx",
            "Teachers/Autumn/deck.pptx",
            "cards.pdf",
            "sun.png",
            "song.mp3",
            "roster.csv",
            "notes.rtf",
        ];
        for rel in sample_files {
            fs::write(inbox_dir.join(rel), b"sample-content").expect("write fixture");
            let resolved = resolve_inbox_quick_look_path(&session, rel)
                .unwrap_or_else(|e| panic!("expected {rel} to resolve for Quick Look, got {e}"));
            assert!(resolved.is_file());
        }

        // Rejects traversal, absolute paths, and missing files
        assert!(resolve_inbox_quick_look_path(&session, "../vault.db").is_err());
        assert!(resolve_inbox_quick_look_path(&session, "/etc/passwd").is_err());
        assert!(resolve_inbox_quick_look_path(&session, "missing.pdf").is_err());

        // Rejects symlink escaping vault/inbox/
        #[cfg(unix)]
        {
            let outside = dir.path().join("outside.pdf");
            fs::write(&outside, b"outside").expect("write outside");
            symlink(&outside, inbox_dir.join("escape.pdf")).expect("symlink outside");
            assert!(resolve_inbox_quick_look_path(&session, "escape.pdf").is_err());
        }
    }
}
