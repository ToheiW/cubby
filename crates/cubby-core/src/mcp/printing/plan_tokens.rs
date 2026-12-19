use std::collections::HashMap;
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use chrono::{DateTime, Utc};
use cubby_print::{default_app_cache_dir, BatchPlan};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

pub const DEFAULT_PLAN_TOKEN_TTL: Duration = Duration::from_secs(600);

/// Subdirectory under the shared out-of-Vault macOS app cache directory
/// (`~/Library/Caches/com.lessonvault.app/mcp-print-plans`) used to persist short-lived
/// single-use MCP print batch plans across stateless/restarted stdio server processes.
pub const PLAN_TOKEN_STORE_SUBDIR: &str = "mcp-print-plans";

/// How long `.consumed` marker files are retained after expiry so duplicate submissions
/// return `AlreadyConsumed` rather than `Unknown` before being pruned.
const CONSUMED_MARKER_RETENTION_SECS: i64 = 3600;
const STALE_TEMP_FILE_AGE: Duration = Duration::from_secs(3600);
const PLAN_RECORD_VERSION: u32 = 1;

/// Disk-backed store for short-lived, single-use print batch plan tokens.
///
/// Persists pending plans outside any Vault under the shared OS app cache directory so
/// `plan_*` and `submit_print_batch` work reliably even when an MCP client spawns a fresh
/// `lesson-vault-mcp` process per tool call or restarts the server between turns.
/// Single-use consumption is enforced atomically across processes via exclusive creation
/// (`O_CREAT | O_EXCL`) of a `<token>.consumed` marker file.
#[derive(Debug, Clone)]
pub struct PlanTokenStore {
    dir: PathBuf,
    ttl: Duration,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct StoredPlanRecord {
    #[serde(default = "default_plan_record_version")]
    version: u32,
    plan: BatchPlan,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    vault_root: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    week_start_date: Option<String>,
    #[serde(default)]
    item_asset_ids: HashMap<String, String>,
    expires_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ConsumedPlanMarker {
    #[serde(default = "default_plan_record_version")]
    version: u32,
    consumed_at: DateTime<Utc>,
    expires_at: DateTime<Utc>,
}

fn default_plan_record_version() -> u32 {
    PLAN_RECORD_VERSION
}

#[derive(Debug, Clone)]
pub struct ConsumedPlan {
    pub plan: BatchPlan,
    pub week_start_date: Option<String>,
    pub item_asset_ids: HashMap<String, String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlanTokenError {
    Unknown,
    AlreadyConsumed,
    Expired,
    VaultMismatch,
    Storage(String),
}

fn is_valid_plan_token(token: &str) -> bool {
    token
        .strip_prefix("print-plan-")
        .and_then(|suffix| Uuid::parse_str(suffix).ok())
        .is_some()
}

fn canonical_vault_root_string(vault_root: &Path) -> String {
    fs::canonicalize(vault_root)
        .unwrap_or_else(|_| vault_root.to_path_buf())
        .to_string_lossy()
        .into_owned()
}

fn open_private_new_file(path: &Path) -> io::Result<fs::File> {
    let mut opts = OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    opts.open(path)
}

impl PlanTokenStore {
    pub fn default_location(ttl: Duration) -> Self {
        Self::new_in_dir(default_app_cache_dir().join(PLAN_TOKEN_STORE_SUBDIR), ttl)
    }

    pub fn new(ttl: Duration) -> Self {
        Self::default_location(ttl)
    }

    pub fn new_in_dir(dir: impl Into<PathBuf>, ttl: Duration) -> Self {
        Self {
            dir: dir.into(),
            ttl,
        }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    pub fn set_dir(&mut self, dir: impl Into<PathBuf>) {
        self.dir = dir.into();
    }

    pub fn set_ttl(&mut self, ttl: Duration) {
        self.ttl = ttl;
    }

    fn plan_path(&self, token: &str) -> PathBuf {
        self.dir.join(format!("{token}.json"))
    }

    fn consumed_path(&self, token: &str) -> PathBuf {
        self.dir.join(format!("{token}.consumed"))
    }

    fn prune_stale_files(&self, now: DateTime<Utc>) {
        let Ok(entries) = fs::read_dir(&self.dir) else {
            return;
        };

        let retention = chrono::Duration::seconds(CONSUMED_MARKER_RETENTION_SECS);
        let sys_now = SystemTime::now();

        for entry in entries.flatten() {
            let path = entry.path();
            let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
                continue;
            };

            if name.starts_with('.') && name.contains(".tmp.") {
                let is_stale = entry
                    .metadata()
                    .and_then(|m| m.modified())
                    .ok()
                    .and_then(|mtime| sys_now.duration_since(mtime).ok())
                    .is_some_and(|age| age >= STALE_TEMP_FILE_AGE);
                if is_stale {
                    let _ = fs::remove_file(&path);
                }
                continue;
            }

            if name.ends_with(".json") {
                match fs::read_to_string(&path)
                    .ok()
                    .and_then(|raw| serde_json::from_str::<StoredPlanRecord>(&raw).ok())
                {
                    Some(record) if now >= record.expires_at => {
                        let _ = fs::remove_file(&path);
                    }
                    None => {
                        let is_stale = entry
                            .metadata()
                            .and_then(|m| m.modified())
                            .ok()
                            .and_then(|mtime| sys_now.duration_since(mtime).ok())
                            .is_some_and(|age| age >= STALE_TEMP_FILE_AGE);
                        if is_stale {
                            let _ = fs::remove_file(&path);
                        }
                    }
                    _ => {}
                }
                continue;
            }

            if name.ends_with(".consumed") {
                let expired_marker = match fs::read_to_string(&path)
                    .ok()
                    .and_then(|raw| serde_json::from_str::<ConsumedPlanMarker>(&raw).ok())
                {
                    Some(marker) => now >= marker.expires_at + retention,
                    None => entry
                        .metadata()
                        .and_then(|m| m.modified())
                        .ok()
                        .and_then(|mtime| sys_now.duration_since(mtime).ok())
                        .is_some_and(|age| age >= STALE_TEMP_FILE_AGE),
                };
                if expired_marker {
                    let _ = fs::remove_file(&path);
                }
            }
        }
    }

    fn load_record(
        &self,
        token: &str,
        expected_vault_root: Option<&Path>,
    ) -> Result<StoredPlanRecord, PlanTokenError> {
        if !is_valid_plan_token(token) {
            return Err(PlanTokenError::Unknown);
        }

        let consumed_path = self.consumed_path(token);
        if consumed_path.exists() {
            return Err(PlanTokenError::AlreadyConsumed);
        }

        let plan_path = self.plan_path(token);
        let raw = match fs::read_to_string(&plan_path) {
            Ok(raw) => raw,
            Err(err) if err.kind() == io::ErrorKind::NotFound => {
                if consumed_path.exists() {
                    return Err(PlanTokenError::AlreadyConsumed);
                }
                return Err(PlanTokenError::Unknown);
            }
            Err(err) => {
                return Err(PlanTokenError::Storage(format!(
                    "Failed to read stored print plan '{token}': {err}"
                )));
            }
        };

        let record: StoredPlanRecord = serde_json::from_str(&raw).map_err(|err| {
            PlanTokenError::Storage(format!(
                "Stored print plan '{token}' is corrupted: {err}"
            ))
        })?;

        if let (Some(stored_root), Some(expected_root)) =
            (record.vault_root.as_deref(), expected_vault_root)
        {
            if stored_root != canonical_vault_root_string(expected_root) {
                return Err(PlanTokenError::VaultMismatch);
            }
        }

        if Utc::now() >= record.expires_at {
            return Err(PlanTokenError::Expired);
        }

        Ok(record)
    }

    pub fn issue(&mut self, plan: BatchPlan) -> Result<(String, String), String> {
        self.issue_with_prep_context(plan, None, None, HashMap::new())
    }

    pub fn issue_with_prep_context(
        &mut self,
        plan: BatchPlan,
        vault_root: Option<&Path>,
        week_start_date: Option<String>,
        item_asset_ids: HashMap<String, String>,
    ) -> Result<(String, String), String> {
        fs::create_dir_all(&self.dir).map_err(|err| {
            format!(
                "Failed to create MCP print plan cache directory {}: {err}",
                self.dir.display()
            )
        })?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(&self.dir, fs::Permissions::from_mode(0o700));
        }

        let now = Utc::now();
        self.prune_stale_files(now);

        let token = format!("print-plan-{}", Uuid::new_v4());
        let ttl_chrono =
            chrono::Duration::from_std(self.ttl).unwrap_or_else(|_| chrono::Duration::seconds(600));
        let expires_at = now + ttl_chrono;
        let expires_at_rfc3339 = expires_at.to_rfc3339();

        let record = StoredPlanRecord {
            version: PLAN_RECORD_VERSION,
            plan,
            vault_root: vault_root.map(canonical_vault_root_string),
            week_start_date,
            item_asset_ids,
            expires_at,
        };
        let bytes = serde_json::to_vec(&record)
            .map_err(|err| format!("Failed to serialize print plan '{token}': {err}"))?;

        let tmp_path = self.dir.join(format!(".{token}.tmp.{}", Uuid::new_v4()));
        {
            let mut file = open_private_new_file(&tmp_path).map_err(|err| {
                format!(
                    "Failed to create temporary print plan file {}: {err}",
                    tmp_path.display()
                )
            })?;
            if let Err(err) = file.write_all(&bytes) {
                let _ = fs::remove_file(&tmp_path);
                return Err(format!(
                    "Failed to write temporary print plan file {}: {err}",
                    tmp_path.display()
                ));
            }
        }

        let plan_path = self.plan_path(&token);
        if let Err(err) = fs::rename(&tmp_path, &plan_path) {
            let _ = fs::remove_file(&tmp_path);
            return Err(format!(
                "Failed to persist print plan '{}': {err}",
                plan_path.display()
            ));
        }

        Ok((token, expires_at_rfc3339))
    }

    pub fn inspect(
        &self,
        token: &str,
        expected_vault_root: Option<&Path>,
    ) -> Result<BatchPlan, PlanTokenError> {
        self.load_record(token, expected_vault_root)
            .map(|record| record.plan)
    }

    pub fn consume(
        &mut self,
        token: &str,
        expected_vault_root: Option<&Path>,
    ) -> Result<ConsumedPlan, PlanTokenError> {
        let record = self.load_record(token, expected_vault_root)?;

        // Atomically claim the token across processes via O_CREAT | O_EXCL before removing the
        // plan file so concurrent `submit_print_batch` calls can never double-print.
        let consumed_path = self.consumed_path(token);
        let mut marker_file = match open_private_new_file(&consumed_path) {
            Ok(file) => file,
            Err(err) if err.kind() == io::ErrorKind::AlreadyExists => {
                return Err(PlanTokenError::AlreadyConsumed);
            }
            Err(err) => {
                return Err(PlanTokenError::Storage(format!(
                    "Failed to lock single-use print plan '{token}': {err}"
                )));
            }
        };

        let marker = ConsumedPlanMarker {
            version: PLAN_RECORD_VERSION,
            consumed_at: Utc::now(),
            expires_at: record.expires_at,
        };
        if let Ok(bytes) = serde_json::to_vec(&marker) {
            let _ = marker_file.write_all(&bytes);
        }
        drop(marker_file);

        let _ = fs::remove_file(self.plan_path(token));

        Ok(ConsumedPlan {
            plan: record.plan,
            week_start_date: record.week_start_date,
            item_asset_ids: record.item_asset_ids,
        })
    }
}
