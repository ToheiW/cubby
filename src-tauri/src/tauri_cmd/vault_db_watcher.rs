use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use notify::{EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use tauri::{AppHandle, Emitter, Manager};

use crate::session::VaultSession;
use crate::vault::VAULT_DB_FILENAME;

pub const VAULT_CHANGED_EVENT: &str = "vault-changed";
pub const DEFAULT_DEBOUNCE_WINDOW: Duration = Duration::from_millis(250);
const DEFAULT_DATA_VERSION_POLL_INTERVAL: Duration = Duration::from_millis(500);
const VAULT_DB_WAL_FILENAME: &str = "vault.db-wal";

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

fn is_vault_db_event(event: &notify::Event) -> bool {
    if matches!(event.kind, EventKind::Access(_)) {
        return false;
    }
    event.paths.iter().any(|path| {
        matches!(
            path.file_name().and_then(|name| name.to_str()),
            Some(VAULT_DB_FILENAME) | Some(VAULT_DB_WAL_FILENAME)
        )
    })
}

pub struct VaultDbWatcher {
    debounce: Duration,
    poll_interval: Duration,
    read_data_version: Arc<dyn Fn() -> Option<i64> + Send + Sync>,
    on_change: Arc<dyn Fn() + Send + Sync>,
    generation: Arc<AtomicU64>,
    state: Mutex<Option<ActiveWatch>>,
}

impl VaultDbWatcher {
    pub fn for_app(app_handle: AppHandle) -> Self {
        let app_for_version = app_handle.clone();
        Self {
            debounce: DEFAULT_DEBOUNCE_WINDOW,
            poll_interval: DEFAULT_DATA_VERSION_POLL_INTERVAL,
            read_data_version: Arc::new(move || {
                app_for_version
                    .state::<VaultSession>()
                    .data_version()
                    .ok()
                    .flatten()
            }),
            on_change: Arc::new(move || {
                // Fast post-sync FaceCache privacy purge & stale-reference hygiene before
                // notifying the desktop UI to refresh open views (ADR-0019).
                let _ = app_handle.state::<VaultSession>().reconcile_face_cache();
                let _ = app_handle.emit(VAULT_CHANGED_EVENT, ());
            }),
            generation: Arc::new(AtomicU64::new(0)),
            state: Mutex::new(None),
        }
    }

    pub fn with_debounce(
        debounce: Duration,
        read_data_version: Arc<dyn Fn() -> Option<i64> + Send + Sync>,
        on_change: Arc<dyn Fn() + Send + Sync>,
    ) -> Self {
        Self {
            debounce,
            poll_interval: debounce.min(DEFAULT_DATA_VERSION_POLL_INTERVAL),
            read_data_version,
            on_change,
            generation: Arc::new(AtomicU64::new(0)),
            state: Mutex::new(None),
        }
    }

    pub fn watch_vault(&self, vault_root: &Path) -> Result<(), String> {
        // Always tear down any previous watch and advance generation first so
        // retargeting never leaks notifications from the old Vault.
        let my_gen = self.generation.fetch_add(1, Ordering::SeqCst) + 1;
        let previous = {
            let mut guard = self
                .state
                .lock()
                .map_err(|_| "Vault DB watcher state lock poisoned".to_string())?;
            guard.take()
        };
        drop(previous);

        if !vault_root.is_dir() {
            return Err(format!(
                "Vault directory does not exist: {}",
                vault_root.display()
            ));
        }

        let mut last_seen_version = (self.read_data_version)();

        let (tx, rx) = mpsc::channel::<DebounceSignal>();
        let event_tx = tx.clone();

        let mut watcher =
            notify::recommended_watcher(move |res: notify::Result<notify::Event>| match res {
                Ok(event) => {
                    if is_vault_db_event(&event) {
                        let _ = event_tx.send(DebounceSignal::FsChange);
                    }
                }
                Err(err) => {
                    eprintln!("Vault DB watcher error: {err}");
                }
            })
            .map_err(|e| format!("Failed to initialize Vault DB filesystem watcher: {e}"))?;

        watcher
            .watch(vault_root, RecursiveMode::NonRecursive)
            .map_err(|e| {
                format!(
                    "Failed to watch Vault directory {}: {e}",
                    vault_root.display()
                )
            })?;

        let debounce = self.debounce;
        let poll_interval = self.poll_interval;
        let read_data_version = Arc::clone(&self.read_data_version);
        let on_change = Arc::clone(&self.on_change);
        let generation = Arc::clone(&self.generation);

        let worker = thread::Builder::new()
            .name("vault-db-watcher-debounce".to_string())
            .spawn(move || {
                let mut pending = false;
                let mut deadline = Instant::now();

                loop {
                    if !pending {
                        // Wait for an OS filesystem event on vault.db / vault.db-wal,
                        // with a lightweight periodic PRAGMA data_version fallback so
                        // macOS FSEvents (which only fires on fd close) still catches
                        // commits from long-lived WAL writers like lesson-vault-mcp.
                        match rx.recv_timeout(poll_interval) {
                            Ok(DebounceSignal::FsChange) => {
                                pending = true;
                                deadline = Instant::now() + debounce;
                            }
                            Ok(DebounceSignal::Stop) | Err(RecvTimeoutError::Disconnected) => {
                                break;
                            }
                            Err(RecvTimeoutError::Timeout) => {
                                if generation.load(Ordering::SeqCst) == my_gen {
                                    if let Some(current_version) = (read_data_version)() {
                                        match last_seen_version {
                                            Some(prev) if current_version != prev => {
                                                pending = true;
                                                deadline = Instant::now() + debounce;
                                            }
                                            None => {
                                                last_seen_version = Some(current_version);
                                            }
                                            _ => {}
                                        }
                                    }
                                }
                            }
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
                                    if let Some(current_version) = (read_data_version)() {
                                        match last_seen_version {
                                            Some(prev) if current_version != prev => {
                                                last_seen_version = Some(current_version);
                                                (on_change)();
                                            }
                                            None => {
                                                last_seen_version = Some(current_version);
                                            }
                                            _ => {}
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            })
            .map_err(|e| format!("Failed to spawn Vault DB debounce thread: {e}"))?;

        let active = ActiveWatch {
            dir: vault_root.to_path_buf(),
            watcher: Some(watcher),
            signal_tx: tx,
            worker: Some(worker),
        };

        let mut guard = self
            .state
            .lock()
            .map_err(|_| "Vault DB watcher state lock poisoned".to_string())?;
        // Only install if another concurrent watch_vault/stop hasn't superseded us.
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
    use crate::session::{VaultMutation, VaultRequest, VaultSessionCmd};
    use crate::vault::trash::FakeTrashAdapter;
    use crate::vault::{CreateThemeInput, Vault};

    #[test]
    fn notifies_once_on_external_commits_ignores_self_writes_and_retargets_cleanly() {
        let dir = TempDir::new().expect("temp dir");
        let session = Arc::new(VaultSession::new(
            dir.path().join("config"),
            dir.path().join("exports"),
            Arc::new(FakeTrashAdapter::new()),
        ));

        let vault_a_path = dir.path().join("VaultA");
        let vault_b_path = dir.path().join("VaultB");

        session
            .execute(VaultRequest::Session(VaultSessionCmd::CreateVault {
                path: vault_a_path.to_string_lossy().into_owned(),
            }))
            .expect("create vault A");
        let vault_a_root = fs::canonicalize(&vault_a_path).expect("canonical vault A");

        let (tx, rx) = mpsc::channel::<()>();
        let session_for_reader = Arc::clone(&session);
        let watcher = VaultDbWatcher::with_debounce(
            Duration::from_millis(150),
            Arc::new(move || session_for_reader.data_version().ok().flatten()),
            Arc::new(move || {
                let _ = tx.send(());
            }),
        );

        watcher.watch_vault(&vault_a_root).expect("watch vault A");
        assert_eq!(watcher.watched_dir(), Some(vault_a_root.clone()));
        // Give OS watcher (FSEvents) a brief moment to register
        thread::sleep(Duration::from_millis(120));

        // 1. Self-writes through Cubby's own VaultSession connection MUST NOT emit notifications
        for i in 0..5 {
            session
                .execute(VaultRequest::Mutate(VaultMutation::CreateTheme {
                    input: CreateThemeInput {
                        name: format!("Cubby Self Theme {i}"),
                        icon: "sun".to_string(),
                        color: "amber".to_string(),
                    },
                }))
                .expect("self write");
        }
        assert!(
            rx.recv_timeout(Duration::from_millis(450)).is_err(),
            "Cubby's own SQLite writes must not trigger vault-changed notifications"
        );

        // 2. Burst of external writes from a second Vault connection collapses into a debounced notification
        let external_a = Vault::open(&vault_a_root).expect("open external handle A");
        for i in 0..8 {
            external_a
                .create_theme(CreateThemeInput {
                    name: format!("External MCP Theme {i}"),
                    icon: "cloud".to_string(),
                    color: "sky".to_string(),
                })
                .expect("external write");
        }
        rx.recv_timeout(Duration::from_secs(3))
            .expect("should receive debounced notification for external commits");
        thread::sleep(Duration::from_millis(300));
        let extra: Vec<()> = rx.try_iter().collect();
        assert!(
            extra.len() <= 1,
            "expected burst of 8 external commits to collapse cleanly (got {} total)",
            1 + extra.len()
        );

        // 3. Another self-write after an external commit still must NOT fire
        session
            .execute(VaultRequest::Mutate(VaultMutation::CreateTheme {
                input: CreateThemeInput {
                    name: "Cubby Post-External Self Theme".to_string(),
                    icon: "star".to_string(),
                    color: "teal".to_string(),
                },
            }))
            .expect("post-external self write");
        assert!(
            rx.recv_timeout(Duration::from_millis(450)).is_err(),
            "self-write after external commit must not trigger vault-changed"
        );

        // 4. Switch to Vault B and retarget watcher: external writes to Vault A must NOT fire,
        //    external writes to Vault B MUST fire.
        session
            .execute(VaultRequest::Session(VaultSessionCmd::CreateVault {
                path: vault_b_path.to_string_lossy().into_owned(),
            }))
            .expect("create vault B");
        let vault_b_root = fs::canonicalize(&vault_b_path).expect("canonical vault B");
        watcher.watch_vault(&vault_b_root).expect("watch vault B");
        assert_eq!(watcher.watched_dir(), Some(vault_b_root.clone()));
        thread::sleep(Duration::from_millis(120));
        while rx.try_recv().is_ok() {}

        external_a
            .create_theme(CreateThemeInput {
                name: "Stale Vault A External Write".to_string(),
                icon: "leaf".to_string(),
                color: "emerald".to_string(),
            })
            .expect("external write to old vault A");
        assert!(
            rx.recv_timeout(Duration::from_millis(450)).is_err(),
            "old Vault A writes must not leak after retargeting to Vault B"
        );

        let external_b = Vault::open(&vault_b_root).expect("open external handle B");
        external_b
            .create_theme(CreateThemeInput {
                name: "Active Vault B External Write".to_string(),
                icon: "moon".to_string(),
                color: "indigo".to_string(),
            })
            .expect("external write to vault B");
        rx.recv_timeout(Duration::from_secs(3))
            .expect("external write to active Vault B should trigger notification");

        // 5. Stop watcher -> external writes to Vault B no longer fire
        watcher.stop();
        assert_eq!(watcher.watched_dir(), None);
        thread::sleep(Duration::from_millis(120));
        while rx.try_recv().is_ok() {}

        external_b
            .create_theme(CreateThemeInput {
                name: "After Stop External Write".to_string(),
                icon: "sun".to_string(),
                color: "amber".to_string(),
            })
            .expect("external write after stop");
        assert!(
            rx.recv_timeout(Duration::from_millis(450)).is_err(),
            "stopped watcher must not emit notifications"
        );
    }

    #[test]
    fn handles_missing_vault_directory_gracefully() {
        let dir = TempDir::new().expect("temp dir");
        let missing = dir.path().join("does-not-exist");
        let watcher = VaultDbWatcher::with_debounce(
            Duration::from_millis(100),
            Arc::new(|| Some(1)),
            Arc::new(|| {}),
        );

        let err = watcher
            .watch_vault(&missing)
            .expect_err("watching nonexistent vault dir should return Err");
        assert!(!err.is_empty());
        assert_eq!(watcher.watched_dir(), None);
    }
}
