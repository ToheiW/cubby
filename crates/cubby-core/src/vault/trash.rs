use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use thiserror::Error;
use uuid::Uuid;

/// Hidden subdirectory inside a Vault root used by [`SoftDeleteTrashAdapter`].
pub const VAULT_TRASH_DIRNAME: &str = ".trash";

/// Default retention window for soft-deleted items in `<vault>/.trash/` (30 days).
pub const DEFAULT_SOFT_DELETE_RETENTION: Duration = Duration::from_secs(30 * 24 * 60 * 60);

const SOFT_DELETE_INDEX_FILENAME: &str = ".cubby-trash-index.json";

/// Conservative per-call batch budget for OS trash invocations (keeps batches
/// bounded on platforms that invoke external tools while remaining a single
/// call for typical sets of up to ~2,500 paths).
#[cfg(any(feature = "desktop-trash", test))]
const MAX_BATCH_SCRIPT_BYTES: usize = 256 * 1024;
#[cfg(any(feature = "desktop-trash", test))]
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

    /// Whether remotely pruned **Classroom Photos** (`file_pruned = 1`) should be directly
    /// unlinked instead of moved into Trash (`true` for mobile [`SoftDeleteTrashAdapter`] so
    /// pruned photos immediately reclaim iPhone storage rather than lingering in `.trash/`).
    fn direct_unlink_pruned_photos(&self) -> bool {
        false
    }
}

#[cfg(any(feature = "desktop-trash", test))]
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

#[cfg(feature = "desktop-trash")]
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

#[cfg(feature = "desktop-trash")]
#[derive(Debug, Default)]
pub struct SystemTrashAdapter;

#[cfg(feature = "desktop-trash")]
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

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SoftDeleteIndex {
    /// Maps entry filename inside `<vault>/.trash/` to the Unix timestamp (ms) when it was trashed.
    entries: BTreeMap<String, u64>,
}

/// Cross-platform soft-delete [`TrashAdapter`] that moves deleted Vault files and directories
/// into `<vault>/.trash/` with collision-safe filenames and preserved metadata/mtime.
///
/// Tracks deletion timestamps in a hidden `.cubby-trash-index.json` file so 30-day pruning
/// ages items from the moment they were trashed while keeping each file's original `mtime`
/// intact for recovery.
#[derive(Debug)]
pub struct SoftDeleteTrashAdapter {
    trash_dir: PathBuf,
    lock: Mutex<()>,
}

impl SoftDeleteTrashAdapter {
    pub fn new(trash_dir: impl Into<PathBuf>) -> Self {
        Self {
            trash_dir: trash_dir.into(),
            lock: Mutex::new(()),
        }
    }

    pub fn for_vault(vault_root: &Path) -> Self {
        Self::new(vault_root.join(VAULT_TRASH_DIRNAME))
    }

    pub fn trash_dir(&self) -> &Path {
        &self.trash_dir
    }

    /// Prunes soft-deleted entries older than [`DEFAULT_SOFT_DELETE_RETENTION`] (30 days).
    /// Returns the number of entries removed.
    pub fn prune_expired(&self) -> Result<usize, TrashError> {
        self.prune_older_than(DEFAULT_SOFT_DELETE_RETENTION)
    }

    /// Prunes soft-deleted entries older than `max_age` relative to `SystemTime::now()`.
    /// Returns the number of entries removed.
    pub fn prune_older_than(&self, max_age: Duration) -> Result<usize, TrashError> {
        self.prune_older_than_at(SystemTime::now(), max_age)
    }

    /// Deterministic pruning helper accepting an explicit `now` timestamp for tests and
    /// scheduled maintenance. Returns the number of entries removed.
    pub fn prune_older_than_at(
        &self,
        now: SystemTime,
        max_age: Duration,
    ) -> Result<usize, TrashError> {
        let _guard = self.lock.lock().map_err(|_| TrashError::Failed {
            path: self.trash_dir.clone(),
            message: "Soft-delete trash lock poisoned".to_string(),
        })?;

        if !self.trash_dir.exists() {
            return Ok(0);
        }

        let mut index = self.load_index();
        let cutoff = now.checked_sub(max_age).unwrap_or(UNIX_EPOCH);
        let cutoff_ms = system_time_to_millis(cutoff);

        let dir_entries = fs::read_dir(&self.trash_dir).map_err(|err| TrashError::Failed {
            path: self.trash_dir.clone(),
            message: err.to_string(),
        })?;

        let mut present_names = std::collections::HashSet::new();
        let mut pruned = 0usize;

        for entry_res in dir_entries {
            let entry = entry_res.map_err(|err| TrashError::Failed {
                path: self.trash_dir.clone(),
                message: err.to_string(),
            })?;
            let path = entry.path();
            let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            if is_internal_trash_file(name) {
                continue;
            }

            let trashed_ms = index.entries.get(name).copied().or_else(|| {
                fs::symlink_metadata(&path)
                    .ok()
                    .and_then(|meta| meta.modified().ok())
                    .map(system_time_to_millis)
            });

            let should_prune = trashed_ms.is_some_and(|ts| ts <= cutoff_ms);
            if should_prune {
                remove_entry(&path).map_err(|err| TrashError::Failed {
                    path: path.clone(),
                    message: err.to_string(),
                })?;
                index.entries.remove(name);
                pruned += 1;
            } else {
                present_names.insert(name.to_string());
            }
        }

        // Drop stale index entries for files that were manually restored or removed.
        index.entries.retain(|name, _| present_names.contains(name));
        self.save_index(&index)?;

        Ok(pruned)
    }

    fn trash_paths_at(&self, paths: &[PathBuf], now: SystemTime) -> Result<(), TrashError> {
        if paths.is_empty() {
            return Ok(());
        }

        let _guard = self.lock.lock().map_err(|_| TrashError::Failed {
            path: self.trash_dir.clone(),
            message: "Soft-delete trash lock poisoned".to_string(),
        })?;

        // Validate every source path upfront so a missing/invalid path aborts before moving anything.
        for path in paths {
            fs::symlink_metadata(path).map_err(|err| TrashError::Failed {
                path: path.clone(),
                message: err.to_string(),
            })?;
        }

        let canonical_trash = resolve_entry_path(&self.trash_dir);
        let mut unique_paths: Vec<PathBuf> = Vec::with_capacity(paths.len());
        let mut seen_resolved = std::collections::HashSet::with_capacity(paths.len());

        for path in paths {
            let resolved_src = resolve_entry_path(path);
            if resolved_src == canonical_trash
                || resolved_src.starts_with(&canonical_trash)
                || canonical_trash.starts_with(&resolved_src)
            {
                return Err(TrashError::Failed {
                    path: path.clone(),
                    message: "Path is inside or is an ancestor of the Vault trash directory"
                        .to_string(),
                });
            }
            if seen_resolved.insert(resolved_src) {
                unique_paths.push(path.clone());
            }
        }

        fs::create_dir_all(&self.trash_dir).map_err(|err| TrashError::Failed {
            path: self.trash_dir.clone(),
            message: err.to_string(),
        })?;

        let mut index = self.load_index();
        let now_ms = system_time_to_millis(now);
        let mut moved_any = false;

        for path in &unique_paths {
            let dest_name = self.allocate_unique_name(path);
            let dest_path = self.trash_dir.join(&dest_name);
            if let Err(err) = move_preserving_metadata(path, &dest_path) {
                if moved_any {
                    let _ = self.save_index(&index);
                }
                return Err(TrashError::Failed {
                    path: path.clone(),
                    message: err.to_string(),
                });
            }
            index.entries.insert(dest_name, now_ms);
            moved_any = true;
        }

        self.save_index(&index)?;
        Ok(())
    }

    fn allocate_unique_name(&self, source: &Path) -> String {
        let base_name = source
            .file_name()
            .and_then(|n| n.to_str())
            .filter(|n| !n.is_empty() && !is_internal_trash_file(n))
            .unwrap_or("trashed-item");

        let candidate = self.trash_dir.join(base_name);
        if fs::symlink_metadata(&candidate).is_err() {
            return base_name.to_string();
        }

        let (stem, ext) = split_filename_stem_and_ext(base_name);
        let mut suffix = 1u64;
        loop {
            let next_name = match ext {
                Some(ext) => format!("{stem}-{suffix}.{ext}"),
                None => format!("{stem}-{suffix}"),
            };
            if !is_internal_trash_file(&next_name)
                && fs::symlink_metadata(self.trash_dir.join(&next_name)).is_err()
            {
                return next_name;
            }
            suffix = suffix.saturating_add(1);
        }
    }

    fn index_path(&self) -> PathBuf {
        self.trash_dir.join(SOFT_DELETE_INDEX_FILENAME)
    }

    fn load_index(&self) -> SoftDeleteIndex {
        fs::read_to_string(self.index_path())
            .ok()
            .and_then(|raw| serde_json::from_str::<SoftDeleteIndex>(&raw).ok())
            .unwrap_or_default()
    }

    fn save_index(&self, index: &SoftDeleteIndex) -> Result<(), TrashError> {
        let index_path = self.index_path();
        let bytes = serde_json::to_vec_pretty(index).map_err(|err| TrashError::Failed {
            path: index_path.clone(),
            message: format!("Failed to serialize trash index: {err}"),
        })?;
        let tmp_path = self
            .trash_dir
            .join(format!("{SOFT_DELETE_INDEX_FILENAME}.tmp.{}", Uuid::new_v4()));
        fs::write(&tmp_path, bytes).map_err(|err| TrashError::Failed {
            path: tmp_path.clone(),
            message: err.to_string(),
        })?;
        fs::rename(&tmp_path, &index_path).map_err(|err| {
            let _ = fs::remove_file(&tmp_path);
            TrashError::Failed {
                path: index_path,
                message: err.to_string(),
            }
        })
    }
}

impl TrashAdapter for SoftDeleteTrashAdapter {
    fn trash_paths(&self, paths: &[PathBuf]) -> Result<(), TrashError> {
        self.trash_paths_at(paths, SystemTime::now())
    }

    fn direct_unlink_pruned_photos(&self) -> bool {
        true
    }
}

fn is_internal_trash_file(name: &str) -> bool {
    name == SOFT_DELETE_INDEX_FILENAME || name.starts_with(&format!("{SOFT_DELETE_INDEX_FILENAME}.tmp."))
}

fn split_filename_stem_and_ext(filename: &str) -> (&str, Option<&str>) {
    // Keep leading-dot filenames like ".gitignore" intact as stem with no extension,
    // while splitting ".hidden.txt" into (".hidden", Some("txt")).
    if let Some(dot_idx) = filename.rfind('.') {
        if dot_idx > 0 && dot_idx + 1 < filename.len() {
            return (&filename[..dot_idx], Some(&filename[dot_idx + 1..]));
        }
    }
    (filename, None)
}

fn system_time_to_millis(time: SystemTime) -> u64 {
    time.duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis().min(u64::MAX as u128) as u64)
        .unwrap_or(0)
}

fn is_cross_device_error(err: &io::Error) -> bool {
    #[cfg(unix)]
    {
        // EXDEV is 18 on macOS, iOS, and Linux.
        err.raw_os_error() == Some(18)
    }
    #[cfg(windows)]
    {
        // ERROR_NOT_SAME_DEVICE is 17 on Windows.
        err.raw_os_error() == Some(17)
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = err;
        false
    }
}

/// Normalizes a path by canonicalizing its deepest existing ancestor without dereferencing a
/// leaf symlink, so broken symlinks, symlinks targeting outside `.trash/`, and not-yet-created
/// `.trash/` directories still resolve to their true canonical location.
fn resolve_entry_path(path: &Path) -> PathBuf {
    let abs = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()
            .map(|cwd| cwd.join(path))
            .unwrap_or_else(|_| path.to_path_buf())
    };

    // If `abs` has a normal leaf filename (could be a regular file, dir, or broken/valid symlink),
    // canonicalize its parent chain rather than the leaf so symlinks are never dereferenced.
    if let Some(leaf) = abs.file_name() {
        let parent = abs.parent().unwrap_or_else(|| Path::new(""));
        return canonicalize_existing_prefix(parent).join(leaf);
    }

    canonicalize_existing_prefix(&abs)
}

fn canonicalize_existing_prefix(path: &Path) -> PathBuf {
    if let Ok(canon) = fs::canonicalize(path) {
        return canon;
    }

    let mut tail = Vec::new();
    let mut cur = path;
    while let Some(name) = cur.file_name() {
        tail.push(name.to_os_string());
        let Some(parent) = cur.parent() else {
            break;
        };
        cur = parent;
        if let Ok(mut canon) = fs::canonicalize(cur) {
            for part in tail.into_iter().rev() {
                canon.push(part);
            }
            return canon;
        }
    }

    path.to_path_buf()
}

fn move_preserving_metadata(src: &Path, dest: &Path) -> io::Result<()> {
    match fs::rename(src, dest) {
        Ok(()) => Ok(()),
        Err(err) if is_cross_device_error(&err) => {
            if let Err(copy_err) = copy_preserving_metadata(src, dest) {
                let _ = remove_entry(dest);
                return Err(copy_err);
            }
            if let Err(remove_err) = remove_entry(src) {
                let _ = remove_entry(dest);
                return Err(remove_err);
            }
            Ok(())
        }
        Err(err) => Err(err),
    }
}

fn copy_preserving_metadata(src: &Path, dest: &Path) -> io::Result<()> {
    let meta = fs::symlink_metadata(src)?;
    if meta.is_dir() {
        fs::create_dir_all(dest)?;
        for entry in fs::read_dir(src)? {
            let entry = entry?;
            copy_preserving_metadata(&entry.path(), &dest.join(entry.file_name()))?;
        }
        let _ = fs::set_permissions(dest, meta.permissions());
        Ok(())
    } else if meta.file_type().is_symlink() {
        #[cfg(unix)]
        {
            let target = fs::read_link(src)?;
            std::os::unix::fs::symlink(target, dest)
        }
        #[cfg(not(unix))]
        {
            fs::copy(src, dest)?;
            Ok(())
        }
    } else {
        fs::copy(src, dest)?;
        let _ = fs::set_permissions(dest, meta.permissions());
        if let Ok(mtime) = meta.modified() {
            if let Ok(file) = File::options().write(true).open(dest) {
                let _ = file.set_modified(mtime);
            }
        }
        Ok(())
    }
}

fn remove_entry(path: &Path) -> io::Result<()> {
    let meta = fs::symlink_metadata(path)?;
    if meta.is_dir() {
        fs::remove_dir_all(path)
    } else {
        fs::remove_file(path)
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

    #[cfg(all(feature = "desktop-trash", target_os = "macos"))]
    #[test]
    fn system_trash_context_uses_ns_file_manager_on_macos() {
        use trash::macos::{DeleteMethod, TrashContextExtMacos};

        let ctx = build_system_trash_context();
        assert!(matches!(ctx.delete_method(), DeleteMethod::NsFileManager));
    }

    #[test]
    fn soft_delete_moves_files_with_collision_safety_and_preserves_original_mtime() {
        let dir = TempDir::new().expect("tempdir");
        let vault_root = dir.path().join("Vault");
        let src_dir_a = vault_root.join("assets").join("a1");
        let src_dir_b = vault_root.join("assets").join("a2");
        let src_dir_c = vault_root.join("assets").join("a3");
        fs::create_dir_all(&src_dir_a).expect("mkdir a");
        fs::create_dir_all(&src_dir_b).expect("mkdir b");
        fs::create_dir_all(&src_dir_c).expect("mkdir c");

        let first = src_dir_a.join("worksheet.pdf");
        let second = src_dir_b.join("worksheet.pdf");
        let dotfile = src_dir_c.join(".notes");
        let dotfile_dup = src_dir_a.join(".notes");
        fs::write(&first, b"first-pdf").expect("write first");
        fs::write(&second, b"second-pdf").expect("write second");
        fs::write(&dotfile, b"dot-1").expect("write dotfile");
        fs::write(&dotfile_dup, b"dot-2").expect("write dotfile dup");

        // Give `first` a distinctive historical mtime (60 days ago).
        let old_mtime = SystemTime::now() - Duration::from_secs(60 * 24 * 60 * 60);
        File::options()
            .write(true)
            .open(&first)
            .expect("open first")
            .set_modified(old_mtime)
            .expect("set mtime");
        let expected_mtime = fs::metadata(&first).expect("stat first").modified().expect("mtime");

        let adapter = SoftDeleteTrashAdapter::for_vault(&vault_root);
        let trash_time = SystemTime::now();
        adapter
            .trash_paths_at(&[first.clone(), second.clone()], trash_time)
            .expect("soft-delete colliding PDFs");
        adapter
            .trash_paths_at(&[dotfile.clone(), dotfile_dup.clone()], trash_time)
            .expect("soft-delete colliding dotfiles");

        assert!(!first.exists() && !second.exists());
        assert!(!dotfile.exists() && !dotfile_dup.exists());

        let trashed_1 = adapter.trash_dir().join("worksheet.pdf");
        let trashed_2 = adapter.trash_dir().join("worksheet-1.pdf");
        let trashed_dot_1 = adapter.trash_dir().join(".notes");
        let trashed_dot_2 = adapter.trash_dir().join(".notes-1");

        assert_eq!(fs::read(&trashed_1).expect("read 1"), b"first-pdf");
        assert_eq!(fs::read(&trashed_2).expect("read 2"), b"second-pdf");
        assert_eq!(fs::read(&trashed_dot_1).expect("read dot 1"), b"dot-1");
        assert_eq!(fs::read(&trashed_dot_2).expect("read dot 2"), b"dot-2");

        // Original mtime on `first` must be preserved intact.
        let actual_mtime = fs::metadata(&trashed_1)
            .expect("stat trashed 1")
            .modified()
            .expect("trashed mtime");
        assert_eq!(actual_mtime, expected_mtime);

        // Even though `first`'s original mtime is 60 days old, it was trashed *today*, so
        // 30-day pruning at `trash_time + 10 days` must NOT delete it prematurely.
        let pruned_early = adapter
            .prune_older_than_at(
                trash_time + Duration::from_secs(10 * 24 * 60 * 60),
                DEFAULT_SOFT_DELETE_RETENTION,
            )
            .expect("prune at 10 days");
        assert_eq!(pruned_early, 0);
        assert!(trashed_1.exists());
    }

    #[test]
    fn soft_delete_prunes_entries_older_than_30_days_including_directories_and_unindexed_files() {
        let dir = TempDir::new().expect("tempdir");
        let vault_root = dir.path().join("Vault");
        let adapter = SoftDeleteTrashAdapter::for_vault(&vault_root);

        // Pruning before `.trash/` exists is a clean no-op and does not create `.trash/`.
        assert_eq!(adapter.prune_expired().expect("prune empty"), 0);
        assert!(!adapter.trash_dir().exists());

        let t0 = UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        let t_recent = t0 + Duration::from_secs(20 * 24 * 60 * 60);
        let t_now = t0 + Duration::from_secs(31 * 24 * 60 * 60);

        let old_file = vault_root.join("old.pdf");
        let old_dir = vault_root.join("old-folder");
        let recent_file = vault_root.join("recent.pdf");
        fs::create_dir_all(&old_dir).expect("mkdir old_dir");
        fs::write(&old_file, b"old").expect("write old");
        fs::write(old_dir.join("nested.txt"), b"nested").expect("write nested");
        fs::write(&recent_file, b"recent").expect("write recent");

        adapter
            .trash_paths_at(&[old_file, old_dir], t0)
            .expect("trash old items");
        adapter
            .trash_paths_at(&[recent_file], t_recent)
            .expect("trash recent item");

        // Also plant an unindexed legacy/orphan file directly in `.trash/` with an old mtime.
        let orphan = adapter.trash_dir().join("orphan.txt");
        fs::write(&orphan, b"orphan").expect("write orphan");
        File::options()
            .write(true)
            .open(&orphan)
            .expect("open orphan")
            .set_modified(t0)
            .expect("set orphan mtime");

        let pruned = adapter
            .prune_older_than_at(t_now, DEFAULT_SOFT_DELETE_RETENTION)
            .expect("prune at 31 days");
        assert_eq!(pruned, 3, "expected old.pdf, old-folder, and orphan.txt pruned");
        assert!(!adapter.trash_dir().join("old.pdf").exists());
        assert!(!adapter.trash_dir().join("old-folder").exists());
        assert!(!orphan.exists());
        assert!(adapter.trash_dir().join("recent.pdf").exists());
    }

    #[test]
    fn soft_delete_rejects_missing_paths_without_partial_moves_and_rejects_self_trash() {
        let dir = TempDir::new().expect("tempdir");
        let vault_root = dir.path().join("Vault");
        fs::create_dir_all(&vault_root).expect("mkdir vault");
        let present = vault_root.join("keep.pdf");
        let missing = vault_root.join("missing.pdf");
        fs::write(&present, b"keep").expect("write keep");

        let adapter = SoftDeleteTrashAdapter::for_vault(&vault_root);
        let err = adapter
            .trash_paths(&[present.clone(), missing])
            .expect_err("missing path must fail batch");
        assert!(matches!(err, TrashError::Failed { .. }));
        assert!(present.exists(), "present file must remain untouched on failed batch");

        // Trashing an already-trashed file inside `.trash/` is refused.
        adapter.trash_path(&present).expect("trash keep");
        let inside_trash = adapter.trash_dir().join("keep.pdf");
        adapter
            .trash_path(&inside_trash)
            .expect_err("refuse trashing path already in .trash");
        assert!(inside_trash.exists());

        // Trashing `.trash` itself or an ancestor directory (such as `vault_root`) is refused.
        adapter
            .trash_path(adapter.trash_dir())
            .expect_err("refuse trashing .trash itself");
        adapter
            .trash_path(&vault_root)
            .expect_err("refuse trashing ancestor vault_root");
        assert!(vault_root.is_dir());
    }

    #[test]
    fn soft_delete_deduplicates_batch_paths_and_preserves_index_on_mid_batch_failure() {
        let dir = TempDir::new().expect("tempdir");
        let vault_root = dir.path().join("Vault");
        fs::create_dir_all(&vault_root).expect("mkdir vault");

        let old_mtime = SystemTime::now() - Duration::from_secs(60 * 24 * 60 * 60);
        let trash_time = SystemTime::now();

        // 1. Duplicate paths in one batch move once and retain their deletion timestamp for 30d.
        let dup_file = vault_root.join("historic.pdf");
        fs::write(&dup_file, b"old-content").expect("write historic");
        File::options()
            .write(true)
            .open(&dup_file)
            .expect("open historic")
            .set_modified(old_mtime)
            .expect("set old mtime");

        let adapter = SoftDeleteTrashAdapter::for_vault(&vault_root);
        adapter
            .trash_paths_at(&[dup_file.clone(), dup_file.clone()], trash_time)
            .expect("duplicate path in batch must deduplicate cleanly");
        assert!(!dup_file.exists());
        assert!(adapter.trash_dir().join("historic.pdf").exists());
        assert!(!adapter.trash_dir().join("historic-1.pdf").exists());

        let pruned_early = adapter
            .prune_older_than_at(
                trash_time + Duration::from_secs(10 * 24 * 60 * 60),
                DEFAULT_SOFT_DELETE_RETENTION,
            )
            .expect("prune at 10 days");
        assert_eq!(pruned_early, 0, "indexed historic file must not prune early");
        assert!(adapter.trash_dir().join("historic.pdf").exists());

        // 2. If a mid-batch move fails after an earlier file already moved, the earlier file's
        // deletion timestamp is still persisted so its >30d original mtime does not cause early pruning.
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;

            let ok_file = vault_root.join("first-ok.pdf");
            fs::write(&ok_file, b"ok-content").expect("write ok_file");
            File::options()
                .write(true)
                .open(&ok_file)
                .expect("open ok_file")
                .set_modified(old_mtime)
                .expect("set old mtime");

            let locked_dir = vault_root.join("locked");
            fs::create_dir_all(&locked_dir).expect("mkdir locked");
            let stuck_file = locked_dir.join("stuck.pdf");
            fs::write(&stuck_file, b"stuck").expect("write stuck");
            // Read+execute only on parent dir allows symlink_metadata but forbids rename/unlink.
            fs::set_permissions(&locked_dir, fs::Permissions::from_mode(0o555))
                .expect("chmod locked_dir");

            let batch_result =
                adapter.trash_paths_at(&[ok_file.clone(), stuck_file.clone()], trash_time);

            // Always restore permissions before asserting so TempDir cleans up cleanly.
            let _ = fs::set_permissions(&locked_dir, fs::Permissions::from_mode(0o755));

            assert!(
                batch_result.is_err(),
                "expected mid-batch move error on read-only parent directory"
            );
            assert!(adapter.trash_dir().join("first-ok.pdf").exists());

            let pruned_after_err = adapter
                .prune_older_than_at(
                    trash_time + Duration::from_secs(10 * 24 * 60 * 60),
                    DEFAULT_SOFT_DELETE_RETENTION,
                )
                .expect("prune after mid-batch error");
            assert_eq!(
                pruned_after_err, 0,
                "first-ok.pdf must remain indexed after mid-batch failure"
            );
            assert!(adapter.trash_dir().join("first-ok.pdf").exists());
        }
    }

    #[cfg(unix)]
    #[test]
    fn soft_delete_rejects_broken_symlink_inside_trash_even_via_non_canonical_parent() {
        use std::os::unix::fs::symlink;

        let dir = TempDir::new().expect("tempdir");
        let vault_root = dir.path().join("Vault");
        let adapter = SoftDeleteTrashAdapter::for_vault(&vault_root);
        fs::create_dir_all(adapter.trash_dir()).expect("mkdir .trash");

        // Create a symlink alias to `vault_root` to simulate a non-canonical parent path
        // (such as macOS `/var/...` -> `/private/var/...`).
        let vault_alias = dir.path().join("VaultAlias");
        symlink(&vault_root, &vault_alias).expect("symlink vault alias");

        // Plant a broken symlink inside `.trash/` and try to trash it through the alias path.
        let broken_inside = adapter.trash_dir().join("dangling.pdf");
        symlink(dir.path().join("does-not-exist.pdf"), &broken_inside)
            .expect("create broken symlink");
        let broken_via_alias = vault_alias.join(VAULT_TRASH_DIRNAME).join("dangling.pdf");

        adapter
            .trash_path(&broken_via_alias)
            .expect_err("broken symlink inside .trash must be rejected");
        assert!(fs::symlink_metadata(&broken_inside).is_ok());

        // Also verify rejecting an ancestor dir before `.trash/` exists does not create `.trash/`.
        let fresh_vault = dir.path().join("FreshVault");
        fs::create_dir_all(&fresh_vault).expect("mkdir fresh vault");
        let fresh_adapter = SoftDeleteTrashAdapter::for_vault(&fresh_vault);
        fresh_adapter
            .trash_path(&fresh_vault)
            .expect_err("refuse trashing fresh vault root");
        assert!(
            !fresh_adapter.trash_dir().exists(),
            "rejected self-trash must not create .trash/"
        );
    }
}
