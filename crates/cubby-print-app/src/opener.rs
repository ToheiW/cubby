use std::path::Path;
use std::process::Command;

/// OS seam for opening skipped/manual files in the user's default macOS application.
pub trait FileOpener: Send + Sync {
    fn open_in_default_app(&self, path: &Path) -> Result<(), String>;
}

/// Production macOS implementation invoking `/usr/bin/open <path>`.
#[derive(Debug, Default, Clone, Copy)]
pub struct MacOsFileOpener;

impl FileOpener for MacOsFileOpener {
    fn open_in_default_app(&self, path: &Path) -> Result<(), String> {
        let status = Command::new("/usr/bin/open")
            .arg("--")
            .arg(path)
            .status()
            .map_err(|err| format!("failed to launch /usr/bin/open: {err}"))?;
        if status.success() {
            Ok(())
        } else {
            Err(format!("/usr/bin/open exited with status {status}"))
        }
    }
}
