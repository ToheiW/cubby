//! UniFFI mobile bridge exposing `cubby-core` (local Vault, embedded `McpServer` in
//! `McpMode::EmbeddedMobile`) and the pinned-TLS `PeerSyncClient` for Cubby iOS (`ADR-0016`).

pub mod classroom;
pub mod classroom_storage;
pub mod engine;
pub mod error;
pub mod face_cache;
pub mod models;
mod mutations;
pub mod photo_coverage;
pub mod planning;
pub mod printing;
mod read_models;
pub mod sync_client;
pub mod tls;

use std::path::Path;
use std::sync::{Arc, Once};

use cubby_core::vault::trash::SoftDeleteTrashAdapter;
use cubby_core::vault::Vault;

uniffi::setup_scaffolding!();

pub use classroom::*;
pub use classroom_storage::*;
pub use engine::CubbyMobileEngine;
pub use error::CubbyFfiError;
pub use face_cache::*;
pub use models::*;
pub use photo_coverage::*;
pub use planning::*;
pub use printing::*;
pub use sync_client::{PeerSyncClient, SyncCancellationToken, SyncProgressCallback};

/// Opens an existing Vault explicitly configured with [`SoftDeleteTrashAdapter`] so workspace
/// feature unification (e.g. `lesson-vault` enabling `cubby-core/desktop-trash`) never routes
/// mobile deletions into macOS Trash.
pub(crate) fn open_mobile_vault(vault_root: &Path) -> Result<Vault, CubbyFfiError> {
    let vault = Vault::open(vault_root)?;
    let trash = Arc::new(SoftDeleteTrashAdapter::for_vault(vault.root()));
    Ok(vault.with_trash_adapter(trash))
}

/// Creates a new Vault explicitly configured with [`SoftDeleteTrashAdapter`].
pub(crate) fn create_mobile_vault(vault_root: &Path) -> Result<Vault, CubbyFfiError> {
    let vault = Vault::create(vault_root)?;
    let trash = Arc::new(SoftDeleteTrashAdapter::for_vault(vault.root()));
    Ok(vault.with_trash_adapter(trash))
}

static SIGPIPE_INIT: Once = Once::new();

/// Installs process-wide Unix `SIGPIPE` ignore hygiene once so dropped Wi-Fi or TLS sockets
/// never terminate the iOS companion app with `SIGPIPE`.
pub fn init_process_hygiene() {
    SIGPIPE_INIT.call_once(|| {
        #[cfg(unix)]
        // SAFETY: Setting `SIG_IGN` for `SIGPIPE` is async-signal-safe and standard POSIX hygiene
        // for networked Rust static libraries embedded in iOS/macOS apps.
        unsafe {
            libc::signal(libc::SIGPIPE, libc::SIG_IGN);
        }
    });
}

/// Optional early initialization entrypoint for Swift app startup (`SIGPIPE` hygiene).
#[uniffi::export]
pub fn cubby_ffi_init() {
    init_process_hygiene();
}

/// Async factory opening or creating a private local Vault on Tokio's blocking thread pool so
/// Swift callers never perform synchronous SQLite initialization on `MainActor` or Swift's
/// cooperative thread pool.
#[uniffi::export(async_runtime = "tokio")]
pub async fn open_or_create_mobile_engine(
    vault_path: String,
) -> Result<Arc<CubbyMobileEngine>, CubbyFfiError> {
    init_process_hygiene();
    tokio::task::spawn_blocking(move || CubbyMobileEngine::open_or_create(vault_path))
        .await
        .map_err(|e| CubbyFfiError::Internal {
            message: format!("Open/create mobile engine task panicked: {e}"),
        })?
}

/// Async factory opening an existing private local Vault on Tokio's blocking thread pool.
#[uniffi::export(async_runtime = "tokio")]
pub async fn open_existing_mobile_engine(
    vault_path: String,
) -> Result<Arc<CubbyMobileEngine>, CubbyFfiError> {
    init_process_hygiene();
    tokio::task::spawn_blocking(move || CubbyMobileEngine::open_existing(vault_path))
        .await
        .map_err(|e| CubbyFfiError::Internal {
            message: format!("Open mobile engine task panicked: {e}"),
        })?
}
