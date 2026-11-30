use std::path::{Path, PathBuf};
use std::sync::Mutex;

use thiserror::Error;

#[derive(Debug, Error)]
pub enum TrashError {
    #[error("Failed to move path to Trash ({path}): {message}")]
    Failed { path: PathBuf, message: String },
}

pub trait TrashAdapter: Send + Sync {
    fn trash_path(&self, path: &Path) -> Result<(), TrashError>;
}

#[derive(Debug, Default)]
pub struct SystemTrashAdapter;

impl TrashAdapter for SystemTrashAdapter {
    fn trash_path(&self, path: &Path) -> Result<(), TrashError> {
        trash::delete(path).map_err(|err| TrashError::Failed {
            path: path.to_path_buf(),
            message: err.to_string(),
        })
    }
}

#[derive(Debug, Default)]
pub struct FakeTrashAdapter {
    trashed: Mutex<Vec<PathBuf>>,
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

    pub fn set_failure(&self, message: Option<String>) {
        *self.fail_with.lock().expect("fake trash fail mutex") = message;
    }
}

impl TrashAdapter for FakeTrashAdapter {
    fn trash_path(&self, path: &Path) -> Result<(), TrashError> {
        if let Some(message) = self.fail_with.lock().expect("fake trash fail mutex").clone() {
            return Err(TrashError::Failed {
                path: path.to_path_buf(),
                message,
            });
        }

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

        self.trashed
            .lock()
            .expect("fake trash mutex")
            .push(path.to_path_buf());
        Ok(())
    }
}
