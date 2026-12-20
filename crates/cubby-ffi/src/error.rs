use cubby_core::sync_client::PeerSyncError;
use cubby_core::vault::VaultError;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, uniffi::Error)]
pub enum CubbyFfiError {
    #[error("Vault folder does not exist: {message}")]
    VaultNotFound { message: String },

    #[error("Invalid Vault: {message}")]
    InvalidVault { message: String },

    #[error("Validation error: {message}")]
    Validation { message: String },

    #[error("Not found: {message}")]
    NotFound { message: String },

    #[error("I/O error: {message}")]
    Io { message: String },

    #[error("Database error: {message}")]
    Database { message: String },

    #[error("TLS certificate fingerprint mismatch: {message}")]
    TlsPinMismatch { message: String },

    #[error("Unauthorized: {message}")]
    Unauthorized { message: String },

    #[error("Vault mismatch: {message}")]
    VaultMismatch { message: String },

    #[error("Network error: {message}")]
    Network { message: String },

    #[error("Integrity verification failed: {message}")]
    IntegrityError { message: String },

    #[error("Operation cancelled: {message}")]
    Cancelled { message: String },

    #[error("Internal error: {message}")]
    Internal { message: String },
}

impl From<VaultError> for CubbyFfiError {
    fn from(err: VaultError) -> Self {
        match err {
            VaultError::VaultNotFound(path) => Self::VaultNotFound {
                message: path.display().to_string(),
            },
            VaultError::InvalidVault(path) => Self::InvalidVault {
                message: path.display().to_string(),
            },
            VaultError::AlreadyExists(path) => Self::Validation {
                message: format!("A Vault already exists at {}", path.display()),
            },
            VaultError::Validation(message) => Self::Validation { message },
            VaultError::NotFound(message) => Self::NotFound { message },
            VaultError::Io(e) => Self::Io {
                message: e.to_string(),
            },
            VaultError::Sqlite(e) => Self::Database {
                message: e.to_string(),
            },
            VaultError::Config(e) => Self::Validation {
                message: e.to_string(),
            },
            VaultError::Trash(e) => Self::Io {
                message: e.to_string(),
            },
            VaultError::InvalidSourceFile(path) => Self::Validation {
                message: format!("Source file does not exist or is not a file: {}", path.display()),
            },
            VaultError::UnverifiedTrashPath(path) => Self::Validation {
                message: format!("Unverified trash path: {}", path.display()),
            },
            VaultError::AssetFileMissing(path) => Self::NotFound {
                message: format!("Asset file is missing from disk: {}", path.display()),
            },
            VaultError::EmptyBundle => Self::Validation {
                message: "Cannot export an empty Bundle".to_string(),
            },
            VaultError::Zip(e) => Self::Internal {
                message: e.to_string(),
            },
            VaultError::DuplicatePhotoInActivity { .. } => Self::Validation {
                message: "This photo is already in this Photo Activity.".to_string(),
            },
            VaultError::NoActiveVault => Self::VaultNotFound {
                message: "No active Vault is currently open".to_string(),
            },
            VaultError::LockPoisoned => Self::Internal {
                message: "Application state lock poisoned".to_string(),
            },
        }
    }
}

impl From<PeerSyncError> for CubbyFfiError {
    fn from(err: PeerSyncError) -> Self {
        match err {
            PeerSyncError::Vault(v) => Self::from(v),
            PeerSyncError::Validation(message) => Self::Validation { message },
            PeerSyncError::NotFound(message) => Self::NotFound { message },
            PeerSyncError::Io(message) => Self::Io { message },
            PeerSyncError::TlsPinMismatch(message) => Self::TlsPinMismatch { message },
            PeerSyncError::Unauthorized(message) => Self::Unauthorized { message },
            PeerSyncError::VaultMismatch(message) => Self::VaultMismatch { message },
            PeerSyncError::Network(message) => Self::Network { message },
            PeerSyncError::Integrity(message) => Self::IntegrityError { message },
            PeerSyncError::Cancelled(message) => Self::Cancelled { message },
            PeerSyncError::Internal(message) => Self::Internal { message },
        }
    }
}
