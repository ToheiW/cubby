use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use notify::{EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use tauri::{AppHandle, Emitter};

use crate::vault::VAULT_INBOX_DIRNAME;

pub const INBOX_CHANGED_EVENT: &str = "inbox-changed";
pub const DEFAULT_DEBOUNCE_WINDOW: Duration = Duration::from_millis(250);

enum DebounceSignal {
    FsChange,
    Stop,
}

struct ActiveWatch {
    dir: PathBuf,
    watcher: Option<RecommendedWatcher>,
    signal_tx: mpsc::Sender<DebounceSignal>,
    worker: Option<JoinHandle<()>>,
}

impl Drop for ActiveWatch {
    fn drop(&mut self) {
        // Stop receiving OS events first, then wake and join the debounce thread.
        self.watcher.take();
        let _ = self.signal_tx.send(DebounceSignal::Stop);
        if let Some(handle) = self.worker.take() {
            let _ = handle.join();
        }
    }
}

pub struct InboxWatcher {
    debounce: Duration,
    on_change: Arc<dyn Fn() + Send + Sync>,
    generation: Arc<AtomicU64>,
    state: Mutex<Option<ActiveWatch>>,
}

impl InboxWatcher {
    pub fn for_app(app_handle: AppHandle) -> Self {
        Self::with_debounce(
            DEFAULT_DEBOUNCE_WINDOW,
            Arc::new(move || {
                let _ = app_handle.emit(INBOX_CHANGED_EVENT, ());
            }),
        )
    }

    pub fn with_debounce(debounce: Duration, on_change: Arc<dyn Fn() + Send + Sync>) -> Self {
        Self {
            debounce,
            on_change,
            generation: Arc::new(AtomicU64::new(0)),
            state: Mutex::new(None),
        }
    }

    pub fn watch_vault_inbox(&self, vault_root: &Path) -> Result<(), String> {
        self.watch_dir(&vault_root.join(VAULT_INBOX_DIRNAME))
    }

    pub fn watch_dir(&self, dir: &Path) -> Result<(), String> {
        // Always tear down any previous watch and advance generation first so
        // retargeting never leaks notifications from the old directory.
        let my_gen = self.generation.fetch_add(1, Ordering::SeqCst) + 1;
        let previous = {
            let mut guard = self
                .state
                .lock()
                .map_err(|_| "Inbox watcher state lock poisoned".to_string())?;
            guard.take()
        };
        drop(previous);

        if !dir.is_dir() {
            return Err(format!(
                "Inbox directory does not exist: {}",
                dir.display()
            ));
        }

        let (tx, rx) = mpsc::channel::<DebounceSignal>();
        let event_tx = tx.clone();

        let mut watcher = notify::recommended_watcher(move |res: notify::Result<notify::Event>| {
            match res {
                Ok(event) => {
                    if matches!(event.kind, EventKind::Access(_)) {
                        return;
                    }
                    let _ = event_tx.send(DebounceSignal::FsChange);
                }
                Err(err) => {
                    eprintln!("Inbox watcher error: {err}");
                }
            }
        })
        .map_err(|e| format!("Failed to initialize Inbox filesystem watcher: {e}"))?;

        watcher
            .watch(dir, RecursiveMode::Recursive)
            .map_err(|e| format!("Failed to watch Inbox directory {}: {e}", dir.display()))?;

        let debounce = self.debounce;
        let on_change = Arc::clone(&self.on_change);
        let generation = Arc::clone(&self.generation);

        let worker = thread::Builder::new()
            .name("inbox-watcher-debounce".to_string())
            .spawn(move || {
                let mut pending = false;
                let mut deadline = Instant::now();

                loop {
                    if !pending {
                        match rx.recv() {
                            Ok(DebounceSignal::FsChange) => {
                                pending = true;
                                deadline = Instant::now() + debounce;
                            }
                            Ok(DebounceSignal::Stop) | Err(_) => break,
                        }
                    } else {
                        let remaining = deadline.saturating_duration_since(Instant::now());
                        match rx.recv_timeout(remaining) {
                            Ok(DebounceSignal::FsChange) => {
                                deadline = Instant::now() + debounce;
                            }
                            Ok(DebounceSignal::Stop) | Err(RecvTimeoutError::Disconnected) => {
                                break;
                            }
                            Err(RecvTimeoutError::Timeout) => {
                                pending = false;
                                if generation.load(Ordering::SeqCst) == my_gen {
                                    (on_change)();
                                }
                            }
                        }
                    }
                }
            })
            .map_err(|e| format!("Failed to spawn Inbox debounce thread: {e}"))?;

        let active = ActiveWatch {
            dir: dir.to_path_buf(),
            watcher: Some(watcher),
            signal_tx: tx,
            worker: Some(worker),
        };

        let mut guard = self
            .state
            .lock()
            .map_err(|_| "Inbox watcher state lock poisoned".to_string())?;
        // Only install if another concurrent watch_dir/stop hasn't superseded us.
        if self.generation.load(Ordering::SeqCst) == my_gen {
            *guard = Some(active);
        }

        Ok(())
    }

    pub fn stop(&self) {
        self.generation.fetch_add(1, Ordering::SeqCst);
        let previous = self
            .state
            .lock()
            .ok()
            .and_then(|mut guard| guard.take());
        drop(previous);
    }

    pub fn watched_dir(&self) -> Option<PathBuf> {
        self.state
            .lock()
            .ok()
            .and_then(|guard| guard.as_ref().map(|active| active.dir.clone()))
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::sync::mpsc;
    use std::thread;

    use tempfile::TempDir;

    use super::*;

    #[test]
    fn debounces_nested_burst_writes_notifies_on_deletes_and_retargets_cleanly() {
        let dir = TempDir::new().expect("temp dir");
        let inbox_a = dir.path().join("vault-a").join("inbox");
        let inbox_b = dir.path().join("vault-b").join("inbox");
        fs::create_dir_all(&inbox_a).expect("create inbox_a");
        fs::create_dir_all(&inbox_b).expect("create inbox_b");

        let (tx, rx) = mpsc::channel::<()>();
        let watcher = InboxWatcher::with_debounce(
            Duration::from_millis(150),
            Arc::new(move || {
                let _ = tx.send(());
            }),
        );

        // 1. Start watching inbox_a and perform a rapid nested burst of writes
        watcher.watch_dir(&inbox_a).expect("watch inbox_a");
        assert_eq!(watcher.watched_dir(), Some(inbox_a.clone()));
        // Give OS watcher (FSEvents) a brief moment to register
        thread::sleep(Duration::from_millis(120));

        let nested = inbox_a.join("Teachers").join("Autumn").join("Crafts");
        fs::create_dir_all(&nested).expect("create nested");
        for i in 0..40 {
            fs::write(nested.join(format!("sheet-{i:03}.pdf")), format!("pdf-{i}"))
                .expect("write burst file");
        }

        // Expect a settled notification after the debounce window
        rx.recv_timeout(Duration::from_secs(3))
            .expect("should receive debounced notification for burst writes");

        // Wait another quiet period and verify the 40-file burst did not flood notifications
        thread::sleep(Duration::from_millis(300));
        let extra_during_burst: Vec<()> = rx.try_iter().collect();
        assert!(
            extra_during_burst.len() <= 1,
            "expected burst of 40 writes to collapse into 1 settled notification (got {} total)",
            1 + extra_during_burst.len()
        );

        // 2. External delete triggers a new notification
        fs::remove_file(nested.join("sheet-000.pdf")).expect("delete file");
        rx.recv_timeout(Duration::from_secs(3))
            .expect("should receive notification for external delete");
        thread::sleep(Duration::from_millis(250));
        while rx.try_recv().is_ok() {}

        // 3. Retarget to inbox_b: writes to inbox_a must NOT fire, writes to inbox_b MUST fire
        watcher.watch_dir(&inbox_b).expect("retarget to inbox_b");
        assert_eq!(watcher.watched_dir(), Some(inbox_b.clone()));
        thread::sleep(Duration::from_millis(120));
        while rx.try_recv().is_ok() {}

        fs::write(inbox_a.join("ignored-old-vault.txt"), "old").expect("write old inbox");
        assert!(
            rx.recv_timeout(Duration::from_millis(450)).is_err(),
            "old watched directory should no longer emit notifications after retargeting"
        );

        fs::write(inbox_b.join("new-vault-file.pdf"), "new").expect("write new inbox");
        rx.recv_timeout(Duration::from_secs(3))
            .expect("new watched directory should emit notification");

        // 4. Stop watching -> writes to inbox_b no longer fire
        watcher.stop();
        assert_eq!(watcher.watched_dir(), None);
        thread::sleep(Duration::from_millis(120));
        while rx.try_recv().is_ok() {}

        fs::write(inbox_b.join("after-stop.pdf"), "stopped").expect("write after stop");
        assert!(
            rx.recv_timeout(Duration::from_millis(450)).is_err(),
            "stopped watcher must not emit notifications"
        );
    }

    #[test]
    fn handles_missing_directory_and_external_directory_removal_gracefully() {
        let dir = TempDir::new().expect("temp dir");
        let missing = dir.path().join("does-not-exist").join("inbox");
        let watcher = InboxWatcher::with_debounce(Duration::from_millis(100), Arc::new(|| {}));

        // Watching a missing directory returns Err without panicking and leaves watched_dir None
        let err = watcher
            .watch_dir(&missing)
            .expect_err("watching nonexistent dir should return Err");
        assert!(!err.is_empty());
        assert_eq!(watcher.watched_dir(), None);

        // Watching an existing directory that is later removed externally does not crash/panic
        let temp_inbox = dir.path().join("ephemeral").join("inbox");
        fs::create_dir_all(&temp_inbox).expect("create temp_inbox");
        watcher.watch_dir(&temp_inbox).expect("watch temp_inbox");
        thread::sleep(Duration::from_millis(100));
        fs::remove_dir_all(&temp_inbox).expect("remove watched dir externally");
        thread::sleep(Duration::from_millis(250));

        // Stopping or retargeting afterwards still works cleanly
        watcher.stop();
        assert_eq!(watcher.watched_dir(), None);
    }
}
