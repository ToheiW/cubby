use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use specta::Type;
use tauri::{AppHandle, Emitter, Manager, State, Url};

pub const DOCK_FILES_DROPPED_EVENT: &str = "dock-files-dropped";

#[derive(Debug, Clone, Serialize, Deserialize, Type, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct DockFilesDroppedPayload {
    pub paths: Vec<String>,
    pub cold_launch: bool,
}

#[derive(Debug, Default)]
struct PendingDockDropsState {
    frontend_ready: bool,
    queued_paths: Vec<String>,
}

#[derive(Debug, Default)]
pub struct PendingDockDrops {
    state: Mutex<PendingDockDropsState>,
}

impl PendingDockDrops {
    pub fn new() -> Self {
        Self::default()
    }

    /// Buffers dropped paths while the frontend is still starting up (cold launch),
    /// or returns a live warm-drop payload once the frontend has signaled readiness
    /// via `take_pending()`.
    pub fn enqueue_or_dispatch(&self, paths: Vec<String>) -> Option<DockFilesDroppedPayload> {
        let filtered: Vec<String> = paths
            .into_iter()
            .filter(|path| !path.trim().is_empty())
            .collect();
        if filtered.is_empty() {
            return None;
        }

        let mut guard = self.state.lock().expect("pending dock drops mutex");
        if guard.frontend_ready {
            Some(DockFilesDroppedPayload {
                paths: filtered,
                cold_launch: false,
            })
        } else {
            guard.queued_paths.extend(filtered);
            None
        }
    }

    /// Marks the frontend ready to receive live `dock-files-dropped` events and
    /// drains any paths buffered during cold launch.
    pub fn take_pending(&self) -> Vec<String> {
        let mut guard = self.state.lock().expect("pending dock drops mutex");
        guard.frontend_ready = true;
        std::mem::take(&mut guard.queued_paths)
    }
}

pub fn urls_to_local_paths(urls: &[Url]) -> Vec<String> {
    urls.iter()
        .filter(|url| url.scheme() == "file")
        .filter_map(|url| url.to_file_path().ok())
        .map(|path| path.to_string_lossy().into_owned())
        .collect()
}

pub fn handle_opened_urls(app_handle: &AppHandle, urls: &[Url]) {
    let paths = urls_to_local_paths(urls);
    if paths.is_empty() {
        return;
    }

    let pending = app_handle.state::<PendingDockDrops>();
    if let Some(payload) = pending.enqueue_or_dispatch(paths) {
        let _ = app_handle.emit(DOCK_FILES_DROPPED_EVENT, payload);
    }
}

#[tauri::command]
#[specta::specta]
pub fn take_pending_dock_drops(
    pending: State<'_, PendingDockDrops>,
) -> Result<Vec<String>, String> {
    Ok(pending.take_pending())
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::Path;

    use super::*;

    #[test]
    fn pending_dock_drops_buffers_cold_launch_then_dispatches_warm_drops_live() {
        let queue = PendingDockDrops::new();

        // Before frontend drains: paths are buffered (cold launch)
        assert_eq!(
            queue.enqueue_or_dispatch(vec!["/tmp/one.pdf".to_string()]),
            None
        );
        assert_eq!(
            queue.enqueue_or_dispatch(vec![
                "/tmp/two.png".to_string(),
                "   ".to_string(),
                "/tmp/Teachers".to_string()
            ]),
            None
        );

        // First drain returns all buffered paths and marks frontend ready
        let drained = queue.take_pending();
        assert_eq!(
            drained,
            vec![
                "/tmp/one.pdf".to_string(),
                "/tmp/two.png".to_string(),
                "/tmp/Teachers".to_string(),
            ]
        );

        // Second drain is empty
        assert!(queue.take_pending().is_empty());

        // Subsequent drops dispatch immediately as warm drops (cold_launch: false)
        let warm = queue.enqueue_or_dispatch(vec!["/tmp/live.docx".to_string()]);
        assert_eq!(
            warm,
            Some(DockFilesDroppedPayload {
                paths: vec!["/tmp/live.docx".to_string()],
                cold_launch: false,
            })
        );

        // Empty / whitespace-only batches are ignored
        assert_eq!(queue.enqueue_or_dispatch(vec!["  ".to_string()]), None);
    }

    #[test]
    fn urls_to_local_paths_converts_file_urls_and_ignores_non_file_schemes() {
        let urls = vec![
            Url::parse("file:///Users/teacher/My%20Lessons/sheet.pdf").expect("file url"),
            Url::parse("https://example.com/ignored.pdf").expect("https url"),
            Url::parse("file:///Users/teacher/Teachers%20Archive/").expect("dir file url"),
        ];

        let paths = urls_to_local_paths(&urls);
        assert_eq!(
            paths,
            vec![
                "/Users/teacher/My Lessons/sheet.pdf".to_string(),
                "/Users/teacher/Teachers Archive/".to_string(),
            ]
        );
    }

    #[test]
    fn macos_info_plist_registers_alternate_handler_for_items_and_folders() {
        let plist_path = Path::new(env!("CARGO_MANIFEST_DIR")).join("Info.plist");
        let raw = fs::read_to_string(&plist_path).expect("read src-tauri/Info.plist");
        assert!(raw.contains("CFBundleDocumentTypes"));
        assert!(raw.contains("<string>public.item</string>"));
        assert!(raw.contains("<string>public.folder</string>"));
        assert!(raw.contains("<key>LSHandlerRank</key>"));
        assert!(raw.contains("<string>Alternate</string>"));
    }
}
