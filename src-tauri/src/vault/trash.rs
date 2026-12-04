use std::path::{Path, PathBuf};
use std::sync::Mutex;

use thiserror::Error;

/// Conservative per-call batch budget for OS trash invocations (keeps batches
/// bounded on platforms that invoke external tools while remaining a single
/// call for typical sets of up to ~2,500 paths).
const MAX_BATCH_SCRIPT_BYTES: usize = 256 * 1024;
const PER_PATH_SCRIPT_OVERHEAD: usize = 20;

#[derive(Debug, Error)]
pub enum TrashError {
    #[error("Failed to move path to Trash ({path}): {message}")]
    Failed { path: PathBuf, message: String },
}

pub trait TrashAdapter: Send + Sync {
    fn trash_paths(&self, paths: &[PathBuf]) -> Result<(), TrashError>;

    fn trash_path(&self, path: &Path) -> Result<(), TrashError> {
        self.trash_paths(&[path.to_path_buf()])
    }
}

fn split_trash_batches(paths: &[PathBuf], max_script_bytes: usize) -> Vec<&[PathBuf]> {
    if paths.is_empty() {
        return Vec::new();
    }

    let mut batches = Vec::new();
    let mut start = 0usize;
    let mut current_bytes = 0usize;

    for (idx, path) in paths.iter().enumerate() {
        let entry_bytes = path
            .as_os_str()
            .len()
            .saturating_add(PER_PATH_SCRIPT_OVERHEAD);
        if idx > start && current_bytes.saturating_add(entry_bytes) > max_script_bytes {
            batches.push(&paths[start..idx]);
            start = idx;
            current_bytes = entry_bytes;
        } else {
            current_bytes = current_bytes.saturating_add(entry_bytes);
        }
    }

    batches.push(&paths[start..]);
    batches
}

fn build_system_trash_context() -> trash::TrashContext {
    #[allow(unused_mut)]
    let mut ctx = trash::TrashContext::new();
    #[cfg(target_os = "macos")]
    {
        use trash::macos::{DeleteMethod, TrashContextExtMacos};
        // Use NSFileManager in-process instead of AppleScript/Finder so Trash
        // works reliably in headless/sandboxed MCP processes without requiring
        // Finder Automation permissions.
        ctx.set_delete_method(DeleteMethod::NsFileManager);
    }
    ctx
}

#[derive(Debug, Default)]
pub struct SystemTrashAdapter;

impl TrashAdapter for SystemTrashAdapter {
    fn trash_paths(&self, paths: &[PathBuf]) -> Result<(), TrashError> {
        let ctx = build_system_trash_context();
        for batch in split_trash_batches(paths, MAX_BATCH_SCRIPT_BYTES) {
            ctx.delete_all(batch).map_err(|err| TrashError::Failed {
                path: batch[0].clone(),
                message: err.to_string(),
            })?;
        }
        Ok(())
    }
}

#[derive(Debug, Default)]
pub struct FakeTrashAdapter {
    trashed: Mutex<Vec<PathBuf>>,
    batches: Mutex<Vec<Vec<PathBuf>>>,
    fail_with: Mutex<Option<String>>,
}

impl FakeTrashAdapter {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn trashed_paths(&self) -> Vec<PathBuf> {
        self.trashed
            .lock()
            .expect("fake trash mutex")
            .clone()
    }

    pub fn trashed_batches(&self) -> Vec<Vec<PathBuf>> {
        self.batches
            .lock()
            .expect("fake trash batches mutex")
            .clone()
    }

    pub fn set_failure(&self, message: Option<String>) {
        *self.fail_with.lock().expect("fake trash fail mutex") = message;
    }
}

impl TrashAdapter for FakeTrashAdapter {
    fn trash_paths(&self, paths: &[PathBuf]) -> Result<(), TrashError> {
        if paths.is_empty() {
            return Ok(());
        }

        if let Some(message) = self.fail_with.lock().expect("fake trash fail mutex").clone() {
            return Err(TrashError::Failed {
                path: paths[0].clone(),
                message,
            });
        }

        for path in paths {
            if path.is_dir() {
                std::fs::remove_dir_all(path).map_err(|err| TrashError::Failed {
                    path: path.to_path_buf(),
                    message: err.to_string(),
                })?;
            } else if path.exists() {
                std::fs::remove_file(path).map_err(|err| TrashError::Failed {
                    path: path.to_path_buf(),
                    message: err.to_string(),
                })?;
            }
        }

        self.trashed
            .lock()
            .expect("fake trash mutex")
            .extend(paths.iter().cloned());
        self.batches
            .lock()
            .expect("fake trash batches mutex")
            .push(paths.to_vec());
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use tempfile::TempDir;

    use super::*;

    #[test]
    fn split_trash_batches_keeps_normal_batches_single_and_chunks_oversized_payloads() {
        assert!(split_trash_batches(&[], MAX_BATCH_SCRIPT_BYTES).is_empty());

        let normal: Vec<PathBuf> = (0..50)
            .map(|i| PathBuf::from(format!("/Users/teacher/Vault/inbox/sheet-{i:03}.pdf")))
            .collect();
        let single = split_trash_batches(&normal, MAX_BATCH_SCRIPT_BYTES);
        assert_eq!(single.len(), 1);
        assert_eq!(single[0].len(), 50);

        // Tight budget forces deterministic multi-batch splitting without dropping any item
        let chunked = split_trash_batches(&normal[..5], 130);
        assert!(chunked.len() >= 2);
        let flattened: Vec<PathBuf> = chunked
            .into_iter()
            .flat_map(|slice| slice.iter().cloned())
            .collect();
        assert_eq!(flattened, normal[..5]);
    }

    #[test]
    fn fake_trash_adapter_records_batches_skips_empty_and_aborts_whole_batch_on_failure() {
        let dir = TempDir::new().expect("tempdir");
        let a = dir.path().join("a.pdf");
        let b = dir.path().join("b.pdf");
        std::fs::write(&a, b"a").expect("write a");
        std::fs::write(&b, b"b").expect("write b");

        let fake = FakeTrashAdapter::new();
        fake.trash_paths(&[]).expect("empty batch is a no-op");
        assert!(fake.trashed_batches().is_empty());

        fake.set_failure(Some("Finder busy".to_string()));
        fake.trash_paths(&[a.clone(), b.clone()])
            .expect_err("configured failure should fail batch");
        assert!(a.exists() && b.exists());
        assert!(fake.trashed_paths().is_empty());
        assert!(fake.trashed_batches().is_empty());

        fake.set_failure(None);
        fake.trash_paths(&[a.clone(), b.clone()])
            .expect("batch trash succeeds");
        assert!(!a.exists() && !b.exists());
        assert_eq!(fake.trashed_paths(), vec![a.clone(), b.clone()]);
        assert_eq!(fake.trashed_batches(), vec![vec![a, b]]);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn system_trash_context_uses_ns_file_manager_on_macos() {
        use trash::macos::{DeleteMethod, TrashContextExtMacos};

        let ctx = build_system_trash_context();
        assert!(matches!(ctx.delete_method(), DeleteMethod::NsFileManager));
    }
}
