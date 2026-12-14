use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use specta::Type;
use tauri::{AppHandle, Manager, WebviewWindow};

use crate::session::VaultSession;
use crate::vault::{Asset, AssetKind, VaultError};

#[derive(Debug, Clone, Copy, Serialize, Deserialize, Type, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum SharePayloadKind {
    Files,
    Text,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ShareOutcome {
    pub kind: SharePayloadKind,
    pub item_count: u32,
    pub skipped_text_count: u32,
    pub skipped_missing_count: u32,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, Type, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ShareAnchorRect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SharePayload {
    Files {
        paths: Vec<PathBuf>,
        skipped_text_count: u32,
        skipped_missing_count: u32,
    },
    Text {
        content: String,
        item_count: u32,
        skipped_missing_count: u32,
    },
}

impl SharePayload {
    pub fn to_outcome(&self) -> ShareOutcome {
        match self {
            Self::Files {
                paths,
                skipped_text_count,
                skipped_missing_count,
            } => ShareOutcome {
                kind: SharePayloadKind::Files,
                item_count: paths.len() as u32,
                skipped_text_count: *skipped_text_count,
                skipped_missing_count: *skipped_missing_count,
            },
            Self::Text {
                item_count,
                skipped_missing_count,
                ..
            } => ShareOutcome {
                kind: SharePayloadKind::Text,
                item_count: *item_count,
                skipped_text_count: 0,
                skipped_missing_count: *skipped_missing_count,
            },
        }
    }
}

fn format_text_asset(asset: &Asset) -> Option<String> {
    let title = asset.title.trim();
    let notes = asset.notes_markdown.trim();
    match (title.is_empty(), notes.is_empty()) {
        (true, true) => None,
        (false, true) => Some(title.to_string()),
        (true, false) => Some(notes.to_string()),
        (false, false) => Some(format!("{title}\n\n{notes}")),
    }
}

pub fn resolve_asset_share_payload(
    session: &VaultSession,
    asset_id: &str,
) -> Result<SharePayload, String> {
    let asset = session.get_asset(asset_id).map_err(|e| e.to_string())?;
    if asset.kind == AssetKind::Text {
        let content = format_text_asset(&asset)
            .ok_or_else(|| "This text Asset has no content to share.".to_string())?;
        return Ok(SharePayload::Text {
            content,
            item_count: 1,
            skipped_missing_count: 0,
        });
    }

    let path = session
        .resolve_asset_path(asset_id)
        .map_err(|e| e.to_string())?;
    Ok(SharePayload::Files {
        paths: vec![path],
        skipped_text_count: 0,
        skipped_missing_count: 0,
    })
}

pub fn resolve_asset_group_share_payload(
    session: &VaultSession,
    group_id: &str,
) -> Result<SharePayload, String> {
    let group = session
        .get_asset_group(group_id)
        .map_err(|e| e.to_string())?;
    if group.assets.is_empty() {
        return Err("This Asset Group has no Assets to share.".to_string());
    }

    let mut file_paths = Vec::new();
    let mut text_blocks = Vec::new();
    let mut skipped_text_count: u32 = 0;
    let mut skipped_missing_count: u32 = 0;

    for member in &group.assets {
        if member.kind == AssetKind::Text {
            skipped_text_count += 1;
            if let Some(block) = format_text_asset(member) {
                text_blocks.push(block);
            }
            continue;
        }

        match session.resolve_asset_path(&member.id) {
            Ok(path) => file_paths.push(path),
            Err(VaultError::AssetFileMissing(_)) => skipped_missing_count += 1,
            Err(err) => return Err(err.to_string()),
        }
    }

    if !file_paths.is_empty() {
        return Ok(SharePayload::Files {
            paths: file_paths,
            skipped_text_count,
            skipped_missing_count,
        });
    }

    if !text_blocks.is_empty() {
        let item_count = text_blocks.len() as u32;
        return Ok(SharePayload::Text {
            content: text_blocks.join("\n\n---\n\n"),
            item_count,
            skipped_missing_count,
        });
    }

    Err("This Asset Group has no available files or text to share.".to_string())
}

pub fn resolve_classroom_photos_share_payload(
    session: &VaultSession,
    photo_ids: &[String],
) -> Result<SharePayload, String> {
    if photo_ids.is_empty() {
        return Err("Select at least one photo to copy.".to_string());
    }

    let mut file_paths = Vec::new();
    let mut skipped_missing_count: u32 = 0;

    for photo_id in photo_ids {
        match session.resolve_classroom_photo_path(photo_id) {
            Ok(Some(path)) => file_paths.push(path),
            Ok(None) => skipped_missing_count += 1,
            Err(err) => return Err(err.to_string()),
        }
    }

    if file_paths.is_empty() {
        return Err("None of the selected photo files are available on disk.".to_string());
    }

    Ok(SharePayload::Files {
        paths: file_paths,
        skipped_text_count: 0,
        skipped_missing_count,
    })
}

#[cfg(target_os = "macos")]
mod macos_ffi {
    use std::ffi::{c_char, c_void, CString};
    use std::os::unix::ffi::OsStrExt;
    use std::path::PathBuf;

    use super::{ShareAnchorRect, SharePayload};

    const LV_SHARE_OK: i32 = 0;

    extern "C" {
        fn lv_share_copy_files(paths_utf8: *const *const c_char, count: usize) -> i32;
        fn lv_share_copy_text(text_utf8: *const c_char) -> i32;
        fn lv_share_show_picker_files(
            ns_window_ptr: *mut c_void,
            paths_utf8: *const *const c_char,
            count: usize,
            x: f64,
            y: f64,
            width: f64,
            height: f64,
        ) -> i32;
        fn lv_share_show_picker_text(
            ns_window_ptr: *mut c_void,
            text_utf8: *const c_char,
            x: f64,
            y: f64,
            width: f64,
            height: f64,
        ) -> i32;
    }

    fn paths_to_cstrings(paths: &[PathBuf]) -> Result<Vec<CString>, String> {
        paths
            .iter()
            .map(|p| {
                CString::new(p.as_os_str().as_bytes())
                    .map_err(|_| "Asset path contains interior NUL byte".to_string())
            })
            .collect()
    }

    pub fn copy_payload(payload: &SharePayload) -> Result<(), String> {
        match payload {
            SharePayload::Files { paths, .. } => {
                let c_paths = paths_to_cstrings(paths)?;
                let ptrs: Vec<*const c_char> = c_paths.iter().map(|c| c.as_ptr()).collect();
                // SAFETY: `ptrs` points into `c_paths` which remain alive for the entire FFI call.
                let status = unsafe { lv_share_copy_files(ptrs.as_ptr(), ptrs.len()) };
                if status == LV_SHARE_OK {
                    Ok(())
                } else {
                    Err(format!("Failed to copy files to clipboard (status {status})"))
                }
            }
            SharePayload::Text { content, .. } => {
                let c_text = CString::new(content.as_bytes())
                    .map_err(|_| "Asset text contains interior NUL byte".to_string())?;
                // SAFETY: `c_text` is a valid NUL-terminated UTF-8 string.
                let status = unsafe { lv_share_copy_text(c_text.as_ptr()) };
                if status == LV_SHARE_OK {
                    Ok(())
                } else {
                    Err(format!("Failed to copy text to clipboard (status {status})"))
                }
            }
        }
    }

    pub fn show_share_picker(
        ns_window_ptr: usize,
        payload: &SharePayload,
        anchor: ShareAnchorRect,
    ) -> Result<(), String> {
        let win_ptr = ns_window_ptr as *mut c_void;
        match payload {
            SharePayload::Files { paths, .. } => {
                let c_paths = paths_to_cstrings(paths)?;
                let ptrs: Vec<*const c_char> = c_paths.iter().map(|c| c.as_ptr()).collect();
                // SAFETY: `ptrs` points into `c_paths`, alive for the call; `win_ptr` is the
                // AppKit `NSWindow*` (or NULL to fall back to key/main window), called on main thread.
                let status = unsafe {
                    lv_share_show_picker_files(
                        win_ptr,
                        ptrs.as_ptr(),
                        ptrs.len(),
                        anchor.x,
                        anchor.y,
                        anchor.width,
                        anchor.height,
                    )
                };
                if status == LV_SHARE_OK {
                    Ok(())
                } else {
                    Err(format!("Failed to open macOS Share Sheet (status {status})"))
                }
            }
            SharePayload::Text { content, .. } => {
                let c_text = CString::new(content.as_bytes())
                    .map_err(|_| "Asset text contains interior NUL byte".to_string())?;
                // SAFETY: `c_text` is a valid NUL-terminated UTF-8 string, called on main thread.
                let status = unsafe {
                    lv_share_show_picker_text(
                        win_ptr,
                        c_text.as_ptr(),
                        anchor.x,
                        anchor.y,
                        anchor.width,
                        anchor.height,
                    )
                };
                if status == LV_SHARE_OK {
                    Ok(())
                } else {
                    Err(format!("Failed to open macOS Share Sheet (status {status})"))
                }
            }
        }
    }
}

#[cfg(target_os = "macos")]
async fn run_on_main_thread_result<F>(
    app: &AppHandle,
    action: &'static str,
    f: F,
) -> Result<(), String>
where
    F: FnOnce() -> Result<(), String> + Send + 'static,
{
    let (tx, rx) = std::sync::mpsc::channel::<Result<(), String>>();
    app.run_on_main_thread(move || {
        let _ = tx.send(f());
    })
    .map_err(|e| format!("Failed to dispatch {action} on main thread: {e}"))?;

    let result = tauri::async_runtime::spawn_blocking(move || {
        rx.recv()
            .map_err(|_| format!("{action} did not return a result"))?
    })
    .await
    .map_err(|e| format!("{action} task failed: {e}"))?;
    result
}

async fn dispatch_copy_payload(app: AppHandle, payload: SharePayload) -> Result<ShareOutcome, String> {
    let outcome = payload.to_outcome();
    #[cfg(target_os = "macos")]
    {
        run_on_main_thread_result(&app, "clipboard copy", move || {
            macos_ffi::copy_payload(&payload)
        })
        .await?;
        Ok(outcome)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (app, outcome);
        Err("Clipboard file copy is only available on macOS".to_string())
    }
}

async fn dispatch_share_payload(
    app: AppHandle,
    window: WebviewWindow,
    payload: SharePayload,
    anchor: ShareAnchorRect,
) -> Result<ShareOutcome, String> {
    let outcome = payload.to_outcome();
    #[cfg(target_os = "macos")]
    {
        let ns_window_ptr = window
            .ns_window()
            .map(|ptr| ptr as usize)
            .unwrap_or(0);
        run_on_main_thread_result(&app, "Share Sheet", move || {
            macos_ffi::show_share_picker(ns_window_ptr, &payload, anchor)
        })
        .await?;
        Ok(outcome)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (app, window, anchor, outcome);
        Err("macOS Share Sheet is only available on macOS".to_string())
    }
}

#[tauri::command]
#[specta::specta]
pub async fn copy_asset_to_clipboard(
    app: AppHandle,
    asset_id: String,
) -> Result<ShareOutcome, String> {
    let app_for_task = app.clone();
    let payload = super::run_vault_blocking(move || {
        let session = app_for_task.state::<VaultSession>();
        resolve_asset_share_payload(&session, &asset_id)
    })
    .await?;
    dispatch_copy_payload(app, payload).await
}

#[tauri::command]
#[specta::specta]
pub async fn share_asset(
    app: AppHandle,
    window: WebviewWindow,
    asset_id: String,
    anchor: ShareAnchorRect,
) -> Result<ShareOutcome, String> {
    let app_for_task = app.clone();
    let payload = super::run_vault_blocking(move || {
        let session = app_for_task.state::<VaultSession>();
        resolve_asset_share_payload(&session, &asset_id)
    })
    .await?;
    dispatch_share_payload(app, window, payload, anchor).await
}

#[tauri::command]
#[specta::specta]
pub async fn copy_asset_group_to_clipboard(
    app: AppHandle,
    group_id: String,
) -> Result<ShareOutcome, String> {
    let app_for_task = app.clone();
    let payload = super::run_vault_blocking(move || {
        let session = app_for_task.state::<VaultSession>();
        resolve_asset_group_share_payload(&session, &group_id)
    })
    .await?;
    dispatch_copy_payload(app, payload).await
}

#[tauri::command]
#[specta::specta]
pub async fn share_asset_group(
    app: AppHandle,
    window: WebviewWindow,
    group_id: String,
    anchor: ShareAnchorRect,
) -> Result<ShareOutcome, String> {
    let app_for_task = app.clone();
    let payload = super::run_vault_blocking(move || {
        let session = app_for_task.state::<VaultSession>();
        resolve_asset_group_share_payload(&session, &group_id)
    })
    .await?;
    dispatch_share_payload(app, window, payload, anchor).await
}

#[tauri::command]
#[specta::specta]
pub async fn copy_classroom_photos_to_clipboard(
    app: AppHandle,
    photo_ids: Vec<String>,
) -> Result<ShareOutcome, String> {
    let app_for_task = app.clone();
    let payload = super::run_vault_blocking(move || {
        let session = app_for_task.state::<VaultSession>();
        resolve_classroom_photos_share_payload(&session, &photo_ids)
    })
    .await?;
    dispatch_copy_payload(app, payload).await
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::sync::Arc;

    use tempfile::TempDir;

    use super::*;
    use crate::session::{
        VaultMutation, VaultMutationReply, VaultReply, VaultRequest, VaultSessionCmd,
    };
    use crate::vault::trash::FakeTrashAdapter;
    use crate::vault::{
        Asset, AssetGroup, CreateAssetGroupInput, CreateTextAssetInput, ImportFileAssetsInput,
        UpdateAssetInput,
    };

    struct TestSessionHarness {
        _dir: TempDir,
        source_dir: PathBuf,
        session: VaultSession,
    }

    impl TestSessionHarness {
        fn new() -> Self {
            let dir = TempDir::new().expect("temp dir");
            let config_dir = dir.path().join("config");
            let export_dir = dir.path().join("exports");
            let vault_root = dir.path().join("ShareVault");
            let source_dir = dir.path().join("source");
            fs::create_dir_all(&source_dir).expect("create source dir");

            let session = VaultSession::new(config_dir, export_dir, Arc::new(FakeTrashAdapter::new()));
            session
                .execute(VaultRequest::Session(VaultSessionCmd::CreateVault {
                    path: vault_root.to_string_lossy().into_owned(),
                }))
                .expect("create vault");

            Self {
                _dir: dir,
                source_dir,
                session,
            }
        }

        fn import_file(&self, name: &str, bytes: &[u8]) -> Asset {
            let file_path = self.source_dir.join(name);
            fs::write(&file_path, bytes).expect("write fixture file");
            let reply = self
                .session
                .execute(VaultRequest::Mutate(VaultMutation::ImportFileAssets {
                    input: ImportFileAssetsInput {
                        source_paths: vec![file_path.to_string_lossy().into_owned()],
                        ..Default::default()
                    },
                }))
                .expect("import asset");
            match reply {
                VaultReply::Mutate(VaultMutationReply::ImportFileAssets { data }) => {
                    data.assets.into_iter().next().expect("imported asset")
                }
                other => panic!("unexpected reply: {other:?}"),
            }
        }

        fn create_text_asset(&self, title: &str, notes: &str) -> Asset {
            let reply = self
                .session
                .execute(VaultRequest::Mutate(VaultMutation::CreateTextAsset {
                    input: CreateTextAssetInput {
                        title: title.to_string(),
                        notes_markdown: notes.to_string(),
                        ..Default::default()
                    },
                }))
                .expect("create text asset");
            match reply {
                VaultReply::Mutate(VaultMutationReply::CreateTextAsset { data }) => data,
                other => panic!("unexpected reply: {other:?}"),
            }
        }

        fn update_asset_notes(&self, asset_id: &str, notes: &str) {
            self.session
                .execute(VaultRequest::Mutate(VaultMutation::UpdateAsset {
                    input: UpdateAssetInput {
                        id: asset_id.to_string(),
                        title: None,
                        notes_markdown: Some(notes.to_string()),
                    },
                }))
                .expect("update asset notes");
        }

        fn create_group(&self, title: &str, asset_ids: Vec<String>) -> AssetGroup {
            let reply = self
                .session
                .execute(VaultRequest::Mutate(VaultMutation::CreateAssetGroup {
                    input: CreateAssetGroupInput {
                        title: Some(title.to_string()),
                        asset_ids,
                        ..Default::default()
                    },
                }))
                .expect("create group");
            match reply {
                VaultReply::Mutate(VaultMutationReply::CreateAssetGroup { data }) => data,
                other => panic!("unexpected reply: {other:?}"),
            }
        }
    }

    #[test]
    fn single_file_asset_with_notes_resolves_to_file_only_payload() {
        let harness = TestSessionHarness::new();
        let asset = harness.import_file("weather-worksheet.pdf", b"%PDF-1.4 sample");
        harness.update_asset_notes(&asset.id, "Print double-sided for Monday.");

        let payload = resolve_asset_share_payload(&harness.session, &asset.id)
            .expect("resolve file asset payload");
        let expected_path = harness
            .session
            .resolve_asset_path(&asset.id)
            .expect("expected path");

        assert_eq!(
            payload,
            SharePayload::Files {
                paths: vec![expected_path],
                skipped_text_count: 0,
                skipped_missing_count: 0,
            }
        );
    }

    #[test]
    fn single_text_asset_resolves_title_and_notes() {
        let harness = TestSessionHarness::new();
        let with_notes = harness.create_text_asset("Rain Song", "Clap on the beat.\nRepeat twice.");
        let title_only = harness.create_text_asset("Quick Warmup", "   ");

        assert_eq!(
            resolve_asset_share_payload(&harness.session, &with_notes.id).expect("text payload"),
            SharePayload::Text {
                content: "Rain Song\n\nClap on the beat.\nRepeat twice.".to_string(),
                item_count: 1,
                skipped_missing_count: 0,
            }
        );
        assert_eq!(
            resolve_asset_share_payload(&harness.session, &title_only.id)
                .expect("title-only payload"),
            SharePayload::Text {
                content: "Quick Warmup".to_string(),
                item_count: 1,
                skipped_missing_count: 0,
            }
        );
    }

    #[test]
    fn single_missing_file_asset_returns_error() {
        let harness = TestSessionHarness::new();
        let asset = harness.import_file("missing.pdf", b"%PDF-1.4 gone");
        let path = harness
            .session
            .resolve_asset_path(&asset.id)
            .expect("initial path");
        fs::remove_file(&path).expect("delete file on disk");

        let err = resolve_asset_share_payload(&harness.session, &asset.id)
            .expect_err("missing file should fail");
        assert!(err.to_lowercase().contains("missing") || err.to_lowercase().contains("not found"));
    }

    #[test]
    fn all_file_asset_group_resolves_member_paths_in_order() {
        let harness = TestSessionHarness::new();
        let pdf = harness.import_file("template.pdf", b"%PDF-1.4 template");
        let img = harness.import_file("example.png", b"\x89PNG\r\n\x1a\n");
        let group = harness.create_group("Craft Kit", vec![pdf.id.clone(), img.id.clone()]);

        let payload = resolve_asset_group_share_payload(&harness.session, &group.id)
            .expect("group file payload");
        let pdf_path = harness.session.resolve_asset_path(&pdf.id).expect("pdf path");
        let img_path = harness.session.resolve_asset_path(&img.id).expect("img path");

        assert_eq!(
            payload,
            SharePayload::Files {
                paths: vec![pdf_path, img_path],
                skipped_text_count: 0,
                skipped_missing_count: 0,
            }
        );
    }

    #[test]
    fn mixed_asset_group_resolves_present_files_and_counts_skipped_items() {
        let harness = TestSessionHarness::new();
        let present = harness.import_file("sheet.pdf", b"%PDF-1.4 sheet");
        let missing = harness.import_file("lost.pdf", b"%PDF-1.4 lost");
        let text = harness.create_text_asset("Teacher Tip", "Use safety scissors.");
        let group = harness.create_group(
            "Mixed Kit",
            vec![present.id.clone(), text.id.clone(), missing.id.clone()],
        );

        let missing_path = harness
            .session
            .resolve_asset_path(&missing.id)
            .expect("missing path");
        fs::remove_file(&missing_path).expect("remove missing file");

        let payload = resolve_asset_group_share_payload(&harness.session, &group.id)
            .expect("mixed group payload");
        let present_path = harness
            .session
            .resolve_asset_path(&present.id)
            .expect("present path");

        assert_eq!(
            payload,
            SharePayload::Files {
                paths: vec![present_path],
                skipped_text_count: 1,
                skipped_missing_count: 1,
            }
        );
        assert_eq!(
            payload.to_outcome(),
            ShareOutcome {
                kind: SharePayloadKind::Files,
                item_count: 1,
                skipped_text_count: 1,
                skipped_missing_count: 1,
            }
        );
    }

    #[test]
    fn text_only_asset_group_resolves_combined_text() {
        let harness = TestSessionHarness::new();
        let first = harness.create_text_asset("Step 1", "Introduce vocabulary.");
        let second = harness.create_text_asset("Step 2", "Sing the chorus.");
        let group = harness.create_group("Circle Notes", vec![first.id.clone(), second.id.clone()]);

        let payload = resolve_asset_group_share_payload(&harness.session, &group.id)
            .expect("text group payload");
        assert_eq!(
            payload,
            SharePayload::Text {
                content: "Step 1\n\nIntroduce vocabulary.\n\n---\n\nStep 2\n\nSing the chorus."
                    .to_string(),
                item_count: 2,
                skipped_missing_count: 0,
            }
        );
    }

    #[test]
    fn empty_or_all_missing_asset_group_returns_error() {
        let harness = TestSessionHarness::new();
        let empty_group = harness.create_group("Empty", vec![]);
        assert!(resolve_asset_group_share_payload(&harness.session, &empty_group.id).is_err());

        let lost = harness.import_file("gone.pdf", b"%PDF-1.4");
        let missing_group = harness.create_group("All Missing", vec![lost.id.clone()]);
        let lost_path = harness.session.resolve_asset_path(&lost.id).expect("path");
        fs::remove_file(&lost_path).expect("delete");
        assert!(resolve_asset_group_share_payload(&harness.session, &missing_group.id).is_err());
    }

    #[test]
    fn classroom_photos_share_payload_resolves_paths_and_tracks_missing() {
        use crate::vault::{CreateClassInput, CreatePhotoActivityInput, CreateSemesterInput};

        let harness = TestSessionHarness::new();
        let class = match harness
            .session
            .execute(VaultRequest::Mutate(VaultMutation::CreateClass {
                input: CreateClassInput {
                    name: "K2 Bears".to_string(),
                    ..Default::default()
                },
            }))
            .expect("class")
        {
            VaultReply::Mutate(VaultMutationReply::CreateClass { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };
        let sem = match harness
            .session
            .execute(VaultRequest::Mutate(VaultMutation::CreateSemester {
                input: CreateSemesterInput {
                    name: "2026-27 Fall".to_string(),
                    ..Default::default()
                },
            }))
            .expect("sem")
        {
            VaultReply::Mutate(VaultMutationReply::CreateSemester { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };
        let act = match harness
            .session
            .execute(VaultRequest::Mutate(VaultMutation::CreatePhotoActivity {
                input: CreatePhotoActivityInput {
                    class_id: class.id,
                    semester_id: sem.id,
                    name: "Story Time".to_string(),
                    activity_date: "2026-10-12".to_string(),
                    ..Default::default()
                },
            }))
            .expect("act")
        {
            VaultReply::Mutate(VaultMutationReply::CreatePhotoActivity { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };

        let p1_src = harness.source_dir.join("p1.jpg");
        let p2_src = harness.source_dir.join("p2.jpg");
        fs::write(&p1_src, b"photo-1").expect("write p1");
        fs::write(&p2_src, b"photo-2").expect("write p2");

        let imported = match harness
            .session
            .execute(VaultRequest::Mutate(VaultMutation::ImportClassroomPhotos {
                source_paths: vec![
                    p1_src.to_string_lossy().into_owned(),
                    p2_src.to_string_lossy().into_owned(),
                ],
                activity_id: Some(act.id),
            }))
            .expect("import")
        {
            VaultReply::Mutate(VaultMutationReply::ImportClassroomPhotos { data }) => data.imported,
            other => panic!("unexpected: {other:?}"),
        };

        let p1_path = harness
            .session
            .resolve_classroom_photo_path(&imported[0].id)
            .expect("p1 path")
            .expect("some p1");
        let p2_path = harness
            .session
            .resolve_classroom_photo_path(&imported[1].id)
            .expect("p2 path")
            .expect("some p2");
        fs::remove_file(&p2_path).expect("remove p2 on disk");

        assert!(resolve_classroom_photos_share_payload(&harness.session, &[]).is_err());

        let payload = resolve_classroom_photos_share_payload(
            &harness.session,
            &[imported[0].id.clone(), imported[1].id.clone()],
        )
        .expect("payload");
        assert_eq!(
            payload,
            SharePayload::Files {
                paths: vec![p1_path],
                skipped_text_count: 0,
                skipped_missing_count: 1,
            }
        );
    }
}
