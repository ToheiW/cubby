use std::collections::HashMap;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use specta::Type;
use tauri::{AppHandle, Manager};
use uuid::Uuid;

pub use crate::quicklook::{QuickLookThumbnailer, ThumbnailError};
use crate::session::VaultSession;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, Type, PartialEq, Eq, Hash)]
#[serde(rename_all = "camelCase")]
pub enum ThumbnailBucket {
    Thumbnail,
    Inspector,
}

impl ThumbnailBucket {
    pub const ALL: [ThumbnailBucket; 2] = [ThumbnailBucket::Thumbnail, ThumbnailBucket::Inspector];

    pub fn max_pixel_size(self) -> u32 {
        match self {
            ThumbnailBucket::Thumbnail => 480,
            ThumbnailBucket::Inspector => 960,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            ThumbnailBucket::Thumbnail => "thumbnail",
            ThumbnailBucket::Inspector => "inspector",
        }
    }
}

enum InFlightState {
    Pending,
    Ready(Result<Option<PathBuf>, String>),
}

struct InFlightSlot {
    state: Mutex<InFlightState>,
    condvar: Condvar,
}

impl InFlightSlot {
    fn new() -> Self {
        Self {
            state: Mutex::new(InFlightState::Pending),
            condvar: Condvar::new(),
        }
    }

    fn wait(&self) -> Result<Option<PathBuf>, ThumbnailError> {
        let mut guard = self
            .state
            .lock()
            .map_err(|_| ThumbnailError::GenerationFailed("Thumbnail slot lock poisoned".into()))?;
        while matches!(*guard, InFlightState::Pending) {
            guard = self.condvar.wait(guard).map_err(|_| {
                ThumbnailError::GenerationFailed("Thumbnail slot lock poisoned".into())
            })?;
        }
        match &*guard {
            InFlightState::Ready(Ok(path)) => Ok(path.clone()),
            InFlightState::Ready(Err(msg)) => Err(ThumbnailError::GenerationFailed(msg.clone())),
            InFlightState::Pending => unreachable!(),
        }
    }

    fn finish(&self, result: Result<Option<PathBuf>, String>) {
        if let Ok(mut guard) = self.state.lock() {
            *guard = InFlightState::Ready(result);
            self.condvar.notify_all();
        }
    }
}

struct InFlightGuard<'a> {
    inner: &'a ThumbnailCacheInner,
    key: String,
    slot: Arc<InFlightSlot>,
    completed: bool,
}

impl<'a> InFlightGuard<'a> {
    fn complete(mut self, result: Result<Option<PathBuf>, String>) {
        self.completed = true;
        if let Ok(mut map) = self.inner.in_flight.lock() {
            map.remove(&self.key);
        }
        self.slot.finish(result);
    }
}

impl Drop for InFlightGuard<'_> {
    fn drop(&mut self) {
        if !self.completed {
            if let Ok(mut map) = self.inner.in_flight.lock() {
                map.remove(&self.key);
            }
            self.slot
                .finish(Err("Thumbnail generation aborted unexpectedly".to_string()));
        }
    }
}

pub const DEFAULT_MAX_CACHE_BYTES: u64 = 256 * 1024 * 1024;
pub const DEFAULT_MAX_CACHE_ENTRIES: usize = 4000;
pub const DEFAULT_MAX_CONCURRENT_GENERATIONS: usize = 1;
pub const DEFAULT_MAX_CONCURRENT_PDF_GENERATIONS: usize = 4;
pub const DEFAULT_MAX_CONCURRENT_IMAGE_GENERATIONS: usize = 6;
const PRUNE_EVERY_N_WRITES: usize = 32;

struct GenerationLimiter {
    active: Mutex<usize>,
    condvar: Condvar,
    max_concurrent: usize,
}

impl GenerationLimiter {
    fn new(max_concurrent: usize) -> Self {
        Self {
            active: Mutex::new(0),
            condvar: Condvar::new(),
            max_concurrent: max_concurrent.max(1),
        }
    }

    fn acquire(&self) -> Result<GenerationPermit<'_>, ThumbnailError> {
        let mut active = self.active.lock().map_err(|_| {
            ThumbnailError::GenerationFailed("Thumbnail concurrency limiter lock poisoned".into())
        })?;
        while *active >= self.max_concurrent {
            active = self.condvar.wait(active).map_err(|_| {
                ThumbnailError::GenerationFailed(
                    "Thumbnail concurrency limiter lock poisoned".into(),
                )
            })?;
        }
        *active += 1;
        Ok(GenerationPermit { limiter: self })
    }
}

struct GenerationPermit<'a> {
    limiter: &'a GenerationLimiter,
}

impl Drop for GenerationPermit<'_> {
    fn drop(&mut self) {
        let mut active = match self.limiter.active.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        };
        *active = active.saturating_sub(1);
        self.limiter.condvar.notify_one();
    }
}

struct ThumbnailCacheInner {
    cache_dir: PathBuf,
    thumbnailer: Arc<dyn QuickLookThumbnailer>,
    in_flight: Mutex<HashMap<String, Arc<InFlightSlot>>>,
    limiter: GenerationLimiter,
    pdf_limiter: GenerationLimiter,
    image_limiter: GenerationLimiter,
    writes_since_prune: AtomicUsize,
    evict_lock: Mutex<()>,
    max_bytes: u64,
    max_entries: usize,
}

struct CacheFileEntry {
    path: PathBuf,
    size_bytes: u64,
    modified: SystemTime,
}

#[derive(Clone)]
pub struct ThumbnailCache {
    inner: Arc<ThumbnailCacheInner>,
}

impl ThumbnailCache {
    pub fn new(cache_dir: PathBuf, thumbnailer: Arc<dyn QuickLookThumbnailer>) -> Self {
        Self::with_limits(
            cache_dir,
            thumbnailer,
            DEFAULT_MAX_CACHE_BYTES,
            DEFAULT_MAX_CACHE_ENTRIES,
        )
    }

    pub fn with_limits(
        cache_dir: PathBuf,
        thumbnailer: Arc<dyn QuickLookThumbnailer>,
        max_bytes: u64,
        max_entries: usize,
    ) -> Self {
        Self {
            inner: Arc::new(ThumbnailCacheInner {
                cache_dir,
                thumbnailer,
                in_flight: Mutex::new(HashMap::new()),
                limiter: GenerationLimiter::new(DEFAULT_MAX_CONCURRENT_GENERATIONS),
                pdf_limiter: GenerationLimiter::new(DEFAULT_MAX_CONCURRENT_PDF_GENERATIONS),
                image_limiter: GenerationLimiter::new(DEFAULT_MAX_CONCURRENT_IMAGE_GENERATIONS),
                writes_since_prune: AtomicUsize::new(0),
                evict_lock: Mutex::new(()),
                max_bytes,
                max_entries,
            }),
        }
    }

    pub fn cache_dir(&self) -> &Path {
        &self.inner.cache_dir
    }

    pub fn get_or_generate(
        &self,
        asset_id: &str,
        source_path: &Path,
        bucket: ThumbnailBucket,
    ) -> Result<Option<PathBuf>, ThumbnailError> {
        self.get_or_generate_inner(asset_id, source_path, bucket, false)
    }

    pub fn get_or_generate_inbox(
        &self,
        source_path: &Path,
        bucket: ThumbnailBucket,
    ) -> Result<Option<PathBuf>, ThumbnailError> {
        self.get_or_generate_inner("inbox", source_path, bucket, true)
    }

    pub fn get_or_generate_pdf(
        &self,
        asset_id: &str,
        source_path: &Path,
        bucket: ThumbnailBucket,
    ) -> Result<Option<PathBuf>, ThumbnailError> {
        let (canonical_path, filename) =
            cache_key_for_file_with_ext(asset_id, source_path, bucket, "jpg")?;
        let target_path = self.inner.cache_dir.join(&filename);

        if is_valid_cached_file(&target_path) {
            touch_cached_file(&target_path);
            return Ok(Some(target_path));
        }

        let leader_slot = {
            let mut map = self.inner.in_flight.lock().map_err(|_| {
                ThumbnailError::GenerationFailed("Thumbnail in-flight lock poisoned".into())
            })?;
            if let Some(existing) = map.get(&filename) {
                let wait_slot = Arc::clone(existing);
                drop(map);
                return wait_slot.wait();
            }
            let fresh = Arc::new(InFlightSlot::new());
            map.insert(filename.clone(), Arc::clone(&fresh));
            fresh
        };
        let guard = InFlightGuard {
            inner: &self.inner,
            key: filename,
            slot: leader_slot,
            completed: false,
        };

        let result = self.generate_and_store_pdf(&canonical_path, &target_path, bucket);
        let shared_outcome = match &result {
            Ok(opt) => Ok(opt.clone()),
            Err(err) => Err(err.to_string()),
        };
        guard.complete(shared_outcome);
        result
    }

    fn generate_and_store_pdf(
        &self,
        canonical_path: &Path,
        target_path: &Path,
        bucket: ThumbnailBucket,
    ) -> Result<Option<PathBuf>, ThumbnailError> {
        if is_valid_cached_file(target_path) {
            touch_cached_file(target_path);
            return Ok(Some(target_path.to_path_buf()));
        }

        let _permit = self.inner.pdf_limiter.acquire()?;

        if is_valid_cached_file(target_path) {
            touch_cached_file(target_path);
            return Ok(Some(target_path.to_path_buf()));
        }

        let generated = self
            .inner
            .thumbnailer
            .generate_pdf_jpeg(canonical_path, bucket.max_pixel_size());

        let jpeg_bytes = match generated {
            Ok(bytes) if bytes.is_empty() => return Ok(None),
            Ok(bytes) => bytes,
            Err(ThumbnailError::Unavailable(_)) => return Ok(None),
            Err(err) => return Err(err),
        };

        write_file_atomically(&self.inner.cache_dir, target_path, &jpeg_bytes)?;
        self.maybe_prune_to_limits(target_path);
        Ok(Some(target_path.to_path_buf()))
    }

    pub fn get_or_generate_image(
        &self,
        cache_id: &str,
        source_path: &Path,
        bucket: ThumbnailBucket,
    ) -> Result<Option<PathBuf>, ThumbnailError> {
        let (canonical_path, filename) =
            cache_key_for_file_with_ext(cache_id, source_path, bucket, "jpg")?;
        let target_path = self.inner.cache_dir.join(&filename);

        if is_valid_cached_file(&target_path) {
            touch_cached_file(&target_path);
            return Ok(Some(target_path));
        }

        let leader_slot = {
            let mut map = self.inner.in_flight.lock().map_err(|_| {
                ThumbnailError::GenerationFailed("Thumbnail in-flight lock poisoned".into())
            })?;
            if let Some(existing) = map.get(&filename) {
                let wait_slot = Arc::clone(existing);
                drop(map);
                return wait_slot.wait();
            }
            let fresh = Arc::new(InFlightSlot::new());
            map.insert(filename.clone(), Arc::clone(&fresh));
            fresh
        };
        let guard = InFlightGuard {
            inner: &self.inner,
            key: filename,
            slot: leader_slot,
            completed: false,
        };

        let result = self.generate_and_store_image(&canonical_path, &target_path, bucket);
        let shared_outcome = match &result {
            Ok(opt) => Ok(opt.clone()),
            Err(err) => Err(err.to_string()),
        };
        guard.complete(shared_outcome);
        result
    }

    fn generate_and_store_image(
        &self,
        canonical_path: &Path,
        target_path: &Path,
        bucket: ThumbnailBucket,
    ) -> Result<Option<PathBuf>, ThumbnailError> {
        if is_valid_cached_file(target_path) {
            touch_cached_file(target_path);
            return Ok(Some(target_path.to_path_buf()));
        }

        let _permit = self.inner.image_limiter.acquire()?;

        if is_valid_cached_file(target_path) {
            touch_cached_file(target_path);
            return Ok(Some(target_path.to_path_buf()));
        }

        let Some(jpeg_bytes) = self
            .inner
            .thumbnailer
            .downscale_image_jpeg(canonical_path, bucket.max_pixel_size())
        else {
            return Ok(None);
        };
        if jpeg_bytes.is_empty() {
            return Ok(None);
        }

        write_file_atomically(&self.inner.cache_dir, target_path, &jpeg_bytes)?;
        self.maybe_prune_to_limits(target_path);
        Ok(Some(target_path.to_path_buf()))
    }

    fn get_or_generate_inner(
        &self,
        asset_id: &str,
        source_path: &Path,
        bucket: ThumbnailBucket,
        is_inbox: bool,
    ) -> Result<Option<PathBuf>, ThumbnailError> {
        let (canonical_path, filename) = cache_key_for_file(asset_id, source_path, bucket)?;
        let target_path = self.inner.cache_dir.join(&filename);

        if is_valid_cached_file(&target_path) {
            touch_cached_file(&target_path);
            return Ok(Some(target_path));
        }

        // Deduplicate concurrent in-flight requests for the exact same cache key.
        let leader_slot = {
            let mut map = self.inner.in_flight.lock().map_err(|_| {
                ThumbnailError::GenerationFailed("Thumbnail in-flight lock poisoned".into())
            })?;
            if let Some(existing) = map.get(&filename) {
                let wait_slot = Arc::clone(existing);
                drop(map);
                return wait_slot.wait();
            }
            let fresh = Arc::new(InFlightSlot::new());
            map.insert(filename.clone(), Arc::clone(&fresh));
            fresh
        };
        let guard = InFlightGuard {
            inner: &self.inner,
            key: filename,
            slot: leader_slot,
            completed: false,
        };

        // Cancel any superseded Inbox preview request before waiting for a generation permit
        // so browsing past a large Office file frees Quick Look immediately.
        if is_inbox {
            self.inner.thumbnailer.cancel_inbox_generation();
        }

        let result = self.generate_and_store(&canonical_path, &target_path, bucket, is_inbox);
        let shared_outcome = match &result {
            Ok(opt) => Ok(opt.clone()),
            Err(err) => Err(err.to_string()),
        };
        guard.complete(shared_outcome);
        result
    }

    fn generate_and_store(
        &self,
        canonical_path: &Path,
        target_path: &Path,
        bucket: ThumbnailBucket,
        is_inbox: bool,
    ) -> Result<Option<PathBuf>, ThumbnailError> {
        if is_valid_cached_file(target_path) {
            touch_cached_file(target_path);
            return Ok(Some(target_path.to_path_buf()));
        }

        let _permit = self.inner.limiter.acquire()?;

        if is_valid_cached_file(target_path) {
            touch_cached_file(target_path);
            return Ok(Some(target_path.to_path_buf()));
        }

        let generated = if is_inbox {
            self.inner
                .thumbnailer
                .generate_inbox_png(canonical_path, bucket.max_pixel_size())
        } else {
            self.inner
                .thumbnailer
                .generate_png(canonical_path, bucket.max_pixel_size())
        };

        let png_bytes = match generated {
            Ok(bytes) if bytes.is_empty() => return Ok(None),
            Ok(bytes) => bytes,
            Err(ThumbnailError::Unavailable(_)) => return Ok(None),
            Err(err) => return Err(err),
        };

        write_file_atomically(&self.inner.cache_dir, target_path, &png_bytes)?;
        self.maybe_prune_to_limits(target_path);
        Ok(Some(target_path.to_path_buf()))
    }

    fn maybe_prune_to_limits(&self, protect_path: &Path) {
        let should_prune = self.inner.max_entries < PRUNE_EVERY_N_WRITES
            || self.inner.max_bytes < 1024 * 1024
            || (self.inner.writes_since_prune.fetch_add(1, Ordering::Relaxed) + 1)
                % PRUNE_EVERY_N_WRITES
                == 0;
        if should_prune {
            self.prune_to_limits(protect_path);
        }
    }

    fn prune_to_limits(&self, protect_path: &Path) {
        let _guard = match self.inner.evict_lock.lock() {
            Ok(g) => g,
            Err(poisoned) => poisoned.into_inner(),
        };

        let Ok(entries) = fs::read_dir(&self.inner.cache_dir) else {
            return;
        };

        let mut files: Vec<CacheFileEntry> = Vec::new();
        let mut total_bytes: u64 = 0;

        for entry in entries.flatten() {
            let file_name = entry.file_name();
            let name = file_name.to_string_lossy();
            if !is_cache_image_filename(&name) {
                continue;
            }
            let path = entry.path();
            let Ok(meta) = fs::metadata(&path) else {
                continue;
            };
            if !meta.is_file() {
                continue;
            }
            let size_bytes = meta.len();
            let modified = meta.modified().unwrap_or(UNIX_EPOCH);
            total_bytes = total_bytes.saturating_add(size_bytes);
            files.push(CacheFileEntry {
                path,
                size_bytes,
                modified,
            });
        }

        let mut total_entries = files.len();
        if total_bytes <= self.inner.max_bytes && total_entries <= self.inner.max_entries {
            return;
        }

        files.sort_by(|a, b| a.modified.cmp(&b.modified).then_with(|| a.path.cmp(&b.path)));

        for entry in files {
            if total_bytes <= self.inner.max_bytes && total_entries <= self.inner.max_entries {
                break;
            }
            if entry.path.as_path() == protect_path {
                continue;
            }
            match fs::remove_file(&entry.path) {
                Ok(()) => {
                    total_bytes = total_bytes.saturating_sub(entry.size_bytes);
                    total_entries = total_entries.saturating_sub(1);
                }
                Err(err) if err.kind() == io::ErrorKind::NotFound => {
                    total_bytes = total_bytes.saturating_sub(entry.size_bytes);
                    total_entries = total_entries.saturating_sub(1);
                }
                Err(_) => {}
            }
        }
    }

    pub fn remove_for_asset(&self, asset_id: &str) {
        if asset_id.is_empty() {
            return;
        }
        self.remove_for_assets(&[asset_id.to_string()]);
    }

    pub fn remove_for_assets(&self, asset_ids: &[String]) {
        let prefixes: Vec<String> = asset_ids
            .iter()
            .filter(|id| !id.is_empty())
            .flat_map(|id| {
                ThumbnailBucket::ALL
                    .into_iter()
                    .map(move |bucket| bucket_key_prefix(id, bucket))
            })
            .collect();
        if prefixes.is_empty() {
            return;
        }

        let Ok(entries) = fs::read_dir(&self.inner.cache_dir) else {
            return;
        };

        for entry in entries.flatten() {
            let file_name = entry.file_name();
            let name = file_name.to_string_lossy();
            if !is_cache_image_filename(&name) {
                continue;
            }
            if prefixes.iter().any(|prefix| name.starts_with(prefix)) {
                let _ = fs::remove_file(entry.path());
            }
        }
    }
}

fn is_cache_image_filename(name: &str) -> bool {
    !name.starts_with('.') && (name.ends_with(".png") || name.ends_with(".jpg"))
}

fn is_valid_cached_file(path: &Path) -> bool {
    fs::metadata(path)
        .map(|meta| meta.is_file() && meta.len() > 0)
        .unwrap_or(false)
}

fn touch_cached_file(path: &Path) {
    if let Ok(file) = fs::OpenOptions::new().write(true).open(path) {
        let _ = file.set_modified(SystemTime::now());
    }
}

fn sanitize_asset_id(asset_id: &str) -> String {
    let cleaned: String = asset_id
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    if cleaned.is_empty() {
        "asset".to_string()
    } else {
        cleaned
    }
}

fn asset_id_prefix(asset_id: &str) -> String {
    format!("{}__", sanitize_asset_id(asset_id))
}

fn bucket_key_prefix(asset_id: &str, bucket: ThumbnailBucket) -> String {
    format!("{}{}__", asset_id_prefix(asset_id), bucket.as_str())
}

fn cache_key_for_file(
    asset_id: &str,
    source_path: &Path,
    bucket: ThumbnailBucket,
) -> Result<(PathBuf, String), ThumbnailError> {
    cache_key_for_file_with_ext(asset_id, source_path, bucket, "png")
}

fn cache_key_for_file_with_ext(
    asset_id: &str,
    source_path: &Path,
    bucket: ThumbnailBucket,
    ext: &str,
) -> Result<(PathBuf, String), ThumbnailError> {
    let canonical_path = fs::canonicalize(source_path)?;
    let metadata = fs::metadata(&canonical_path)?;
    if !metadata.is_file() {
        return Err(ThumbnailError::Io(io::Error::new(
            io::ErrorKind::NotFound,
            format!("Source path is not a file: {}", canonical_path.display()),
        )));
    }

    let size_bytes = metadata.len();
    let modified = metadata.modified()?;
    let mtime_nanos: i128 = match modified.duration_since(UNIX_EPOCH) {
        Ok(dur) => dur.as_nanos() as i128,
        Err(err) => -(err.duration().as_nanos() as i128),
    };

    let mut hasher = Sha256::new();
    hasher.update(canonical_path.as_os_str().as_encoded_bytes());
    hasher.update([0u8]);
    hasher.update(mtime_nanos.to_le_bytes());
    hasher.update(size_bytes.to_le_bytes());
    hasher.update(bucket.as_str().as_bytes());
    let digest = hasher.finalize();

    let mut hash_hex = String::with_capacity(digest.len() * 2);
    for byte in digest {
        use std::fmt::Write as _;
        let _ = write!(&mut hash_hex, "{byte:02x}");
    }

    let filename = format!("{}{hash_hex}.{ext}", bucket_key_prefix(asset_id, bucket));
    Ok((canonical_path, filename))
}

fn write_file_atomically(
    cache_dir: &Path,
    target_path: &Path,
    bytes: &[u8],
) -> Result<(), ThumbnailError> {
    fs::create_dir_all(cache_dir)?;
    let tmp_path = cache_dir.join(format!(".tmp-{}", Uuid::new_v4()));

    let write_res = (|| -> io::Result<()> {
        let mut file = fs::File::create(&tmp_path)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        Ok(())
    })();

    if let Err(err) = write_res {
        let _ = fs::remove_file(&tmp_path);
        return Err(ThumbnailError::Io(err));
    }

    if let Err(err) = fs::rename(&tmp_path, target_path) {
        let _ = fs::remove_file(&tmp_path);
        return Err(ThumbnailError::Io(err));
    }

    Ok(())
}

pub fn resolve_and_get_office_thumbnail(
    session: &VaultSession,
    cache: &ThumbnailCache,
    asset_id: &str,
    bucket: ThumbnailBucket,
) -> Result<Option<PathBuf>, String> {
    let source_path = session
        .resolve_office_asset_path(asset_id)
        .map_err(|e| e.to_string())?;
    cache
        .get_or_generate(asset_id, &source_path, bucket)
        .map_err(|e| e.to_string())
}

pub fn resolve_and_get_inbox_office_thumbnail(
    session: &VaultSession,
    cache: &ThumbnailCache,
    relative_path: &str,
    bucket: ThumbnailBucket,
) -> Result<Option<PathBuf>, String> {
    let source_path = session
        .resolve_inbox_office_file_path(relative_path)
        .map_err(|e| e.to_string())?;
    cache
        .get_or_generate_inbox(&source_path, bucket)
        .map_err(|e| e.to_string())
}

fn is_supported_raster_thumbnail_path(path: &Path) -> bool {
    let ext = path
        .extension()
        .and_then(|s| s.to_str())
        .map(|s| s.to_ascii_lowercase());
    matches!(
        ext.as_deref(),
        Some("heic" | "heif" | "jpg" | "jpeg" | "png" | "webp" | "bmp" | "tif" | "tiff")
    )
}

pub(crate) fn classroom_photo_cache_id(relative_path: &str) -> String {
    let segments: Vec<&str> = relative_path.trim().split('/').collect();
    if segments.len() >= 3 && segments[0] == "classroom_photos" {
        if segments[1] == "photos" && !segments[2].is_empty() {
            return format!("photo-{}", segments[2]);
        }
        if segments[1] == "covers" && !segments[2].is_empty() {
            return format!("cover-{}", segments[2]);
        }
    }
    "classroom-photo".to_string()
}

fn classroom_avatar_cache_id(relative_path: &str) -> String {
    let segments: Vec<&str> = relative_path.trim().split('/').collect();
    if segments.len() >= 3
        && segments[0] == "classroom_photos"
        && segments[1] == "avatars"
        && !segments[2].is_empty()
    {
        return format!("avatar-{}", segments[2]);
    }
    "avatar".to_string()
}

pub fn resolve_and_get_pdf_thumbnail(
    session: &VaultSession,
    cache: &ThumbnailCache,
    asset_id: &str,
    bucket: ThumbnailBucket,
) -> Result<Option<PathBuf>, String> {
    let source_path = session
        .resolve_pdf_asset_path(asset_id)
        .map_err(|e| e.to_string())?;
    cache
        .get_or_generate_pdf(asset_id, &source_path, bucket)
        .map_err(|e| e.to_string())
}

pub fn resolve_and_get_image_asset_thumbnail(
    session: &VaultSession,
    cache: &ThumbnailCache,
    asset_id: &str,
    bucket: ThumbnailBucket,
) -> Result<Option<PathBuf>, String> {
    let source_path = session
        .resolve_asset_path(asset_id)
        .map_err(|e| e.to_string())?;
    if !is_supported_raster_thumbnail_path(&source_path) {
        return Ok(None);
    }
    cache
        .get_or_generate_image(asset_id, &source_path, bucket)
        .map_err(|e| e.to_string())
}

pub fn resolve_and_get_classroom_photo_thumbnail(
    session: &VaultSession,
    cache: &ThumbnailCache,
    relative_path: &str,
    bucket: ThumbnailBucket,
) -> Result<Option<PathBuf>, String> {
    let Some(source_path) = session
        .resolve_classroom_photo_media_path(relative_path)
        .map_err(|e| e.to_string())?
    else {
        return Ok(None);
    };
    if !is_supported_raster_thumbnail_path(&source_path) {
        return Ok(None);
    }
    let cache_id = classroom_photo_cache_id(relative_path);
    cache
        .get_or_generate_image(&cache_id, &source_path, bucket)
        .map_err(|e| e.to_string())
}

pub fn resolve_and_get_classroom_avatar_thumbnail(
    session: &VaultSession,
    cache: &ThumbnailCache,
    relative_path: &str,
    bucket: ThumbnailBucket,
) -> Result<Option<PathBuf>, String> {
    let Some(source_path) = session
        .resolve_classroom_avatar_path(relative_path)
        .map_err(|e| e.to_string())?
    else {
        return Ok(None);
    };
    if !is_supported_raster_thumbnail_path(&source_path) {
        return Ok(None);
    }
    let cache_id = classroom_avatar_cache_id(relative_path);
    cache
        .get_or_generate_image(&cache_id, &source_path, bucket)
        .map_err(|e| e.to_string())
}

pub fn resolve_and_get_inbox_image_thumbnail(
    session: &VaultSession,
    cache: &ThumbnailCache,
    relative_path: &str,
    bucket: ThumbnailBucket,
) -> Result<Option<PathBuf>, String> {
    let source_path = session
        .resolve_inbox_file_path(relative_path)
        .map_err(|e| e.to_string())?;
    if !is_supported_raster_thumbnail_path(&source_path) {
        return Ok(None);
    }
    cache
        .get_or_generate_image("inbox-img", &source_path, bucket)
        .map_err(|e| e.to_string())
}

#[tauri::command]
#[specta::specta]
pub async fn get_office_thumbnail(
    app: AppHandle,
    asset_id: String,
    bucket: ThumbnailBucket,
) -> Result<Option<String>, String> {
    let path = super::run_vault_blocking(move || {
        let session = app.state::<VaultSession>();
        let cache = app.state::<ThumbnailCache>();
        resolve_and_get_office_thumbnail(&session, &cache, &asset_id, bucket)
    })
    .await?;
    Ok(path.map(|p| p.to_string_lossy().into_owned()))
}

#[tauri::command]
#[specta::specta]
pub async fn get_inbox_office_thumbnail(
    app: AppHandle,
    relative_path: String,
    bucket: ThumbnailBucket,
) -> Result<Option<String>, String> {
    let path = super::run_vault_blocking(move || {
        let session = app.state::<VaultSession>();
        let cache = app.state::<ThumbnailCache>();
        resolve_and_get_inbox_office_thumbnail(&session, &cache, &relative_path, bucket)
    })
    .await?;
    Ok(path.map(|p| p.to_string_lossy().into_owned()))
}

#[tauri::command]
#[specta::specta]
pub async fn get_pdf_thumbnail(
    app: AppHandle,
    asset_id: String,
    bucket: ThumbnailBucket,
) -> Result<Option<String>, String> {
    let path = super::run_vault_blocking(move || {
        let session = app.state::<VaultSession>();
        let cache = app.state::<ThumbnailCache>();
        resolve_and_get_pdf_thumbnail(&session, &cache, &asset_id, bucket)
    })
    .await?;
    Ok(path.map(|p| p.to_string_lossy().into_owned()))
}

#[tauri::command]
#[specta::specta]
pub async fn get_image_asset_thumbnail(
    app: AppHandle,
    asset_id: String,
    bucket: ThumbnailBucket,
) -> Result<Option<String>, String> {
    let path = super::run_vault_blocking(move || {
        let session = app.state::<VaultSession>();
        let cache = app.state::<ThumbnailCache>();
        resolve_and_get_image_asset_thumbnail(&session, &cache, &asset_id, bucket)
    })
    .await?;
    Ok(path.map(|p| p.to_string_lossy().into_owned()))
}

#[tauri::command]
#[specta::specta]
pub async fn get_classroom_photo_thumbnail(
    app: AppHandle,
    relative_path: String,
    bucket: ThumbnailBucket,
) -> Result<Option<String>, String> {
    let path = super::run_vault_blocking(move || {
        let session = app.state::<VaultSession>();
        let cache = app.state::<ThumbnailCache>();
        resolve_and_get_classroom_photo_thumbnail(&session, &cache, &relative_path, bucket)
    })
    .await?;
    Ok(path.map(|p| p.to_string_lossy().into_owned()))
}

#[tauri::command]
#[specta::specta]
pub async fn get_classroom_avatar_thumbnail(
    app: AppHandle,
    relative_path: String,
    bucket: ThumbnailBucket,
) -> Result<Option<String>, String> {
    let path = super::run_vault_blocking(move || {
        let session = app.state::<VaultSession>();
        let cache = app.state::<ThumbnailCache>();
        resolve_and_get_classroom_avatar_thumbnail(&session, &cache, &relative_path, bucket)
    })
    .await?;
    Ok(path.map(|p| p.to_string_lossy().into_owned()))
}

#[tauri::command]
#[specta::specta]
pub async fn get_inbox_image_thumbnail(
    app: AppHandle,
    relative_path: String,
    bucket: ThumbnailBucket,
) -> Result<Option<String>, String> {
    let path = super::run_vault_blocking(move || {
        let session = app.state::<VaultSession>();
        let cache = app.state::<ThumbnailCache>();
        resolve_and_get_inbox_image_thumbnail(&session, &cache, &relative_path, bucket)
    })
    .await?;
    Ok(path.map(|p| p.to_string_lossy().into_owned()))
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;
    use std::fs;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, Barrier, Mutex};
    use std::thread;
    use std::time::{Duration, SystemTime};

    use tempfile::TempDir;

    use super::*;
    use crate::session::{
        VaultMutation, VaultMutationReply, VaultReply, VaultRequest, VaultSessionCmd,
    };
    use crate::vault::trash::FakeTrashAdapter;
    use crate::vault::ImportFileAssetsInput;

    const FAKE_PNG_HEADER: &[u8] = b"\x89PNG\r\n\x1a\nfake-thumbnail";

    struct FakeQuickLookThumbnailer {
        calls: Mutex<Vec<(PathBuf, u32)>>,
        outcomes: Mutex<VecDeque<Result<Vec<u8>, ThumbnailError>>>,
        default_bytes: Vec<u8>,
        in_flight_active: AtomicUsize,
        max_concurrent: AtomicUsize,
        delay: Option<Duration>,
    }

    impl FakeQuickLookThumbnailer {
        fn returning_png() -> Self {
            Self {
                calls: Mutex::new(Vec::new()),
                outcomes: Mutex::new(VecDeque::new()),
                default_bytes: FAKE_PNG_HEADER.to_vec(),
                in_flight_active: AtomicUsize::new(0),
                max_concurrent: AtomicUsize::new(0),
                delay: None,
            }
        }

        fn with_outcomes(outcomes: Vec<Result<Vec<u8>, ThumbnailError>>) -> Self {
            Self {
                outcomes: Mutex::new(outcomes.into()),
                ..Self::returning_png()
            }
        }

        fn with_delay(mut self, delay: Duration) -> Self {
            self.delay = Some(delay);
            self
        }

        fn calls(&self) -> Vec<(PathBuf, u32)> {
            self.calls.lock().expect("calls lock").clone()
        }

        fn max_concurrent(&self) -> usize {
            self.max_concurrent.load(Ordering::SeqCst)
        }
    }

    impl QuickLookThumbnailer for FakeQuickLookThumbnailer {
        fn generate_png(&self, path: &Path, max_pixel_size: u32) -> Result<Vec<u8>, ThumbnailError> {
            let active = self.in_flight_active.fetch_add(1, Ordering::SeqCst) + 1;
            self.max_concurrent.fetch_max(active, Ordering::SeqCst);

            self.calls
                .lock()
                .expect("calls lock")
                .push((path.to_path_buf(), max_pixel_size));

            if let Some(delay) = self.delay {
                thread::sleep(delay);
            }

            let outcome = self
                .outcomes
                .lock()
                .expect("outcomes lock")
                .pop_front()
                .unwrap_or_else(|| {
                    let mut bytes = self.default_bytes.clone();
                    bytes.extend_from_slice(format!(":{max_pixel_size}").as_bytes());
                    Ok(bytes)
                });

            self.in_flight_active.fetch_sub(1, Ordering::SeqCst);
            outcome
        }

        fn generate_pdf_jpeg(
            &self,
            path: &Path,
            max_pixel_size: u32,
        ) -> Result<Vec<u8>, ThumbnailError> {
            self.generate_png(path, max_pixel_size)
        }

        fn downscale_image_jpeg(&self, path: &Path, max_pixel_size: u32) -> Option<Vec<u8>> {
            self.generate_png(path, max_pixel_size).ok()
        }
    }

    #[test]
    fn cold_miss_generates_atomically_outside_vault_and_warm_hit_skips_generator() {
        let dir = TempDir::new().expect("temp dir");
        let vault_dir = dir.path().join("Vault");
        let cache_dir = dir.path().join("AppCache").join("thumbnails");
        fs::create_dir_all(&vault_dir).expect("create vault dir");

        let source = vault_dir.join("lesson.docx");
        fs::write(&source, b"docx-content").expect("write source");

        let fake = Arc::new(FakeQuickLookThumbnailer::returning_png());
        let cache = ThumbnailCache::new(cache_dir.clone(), fake.clone());

        // Cold miss -> invokes generator at 480px and writes PNG inside cache_dir (never inside Vault)
        let first = cache
            .get_or_generate("asset-123", &source, ThumbnailBucket::Thumbnail)
            .expect("cold miss result")
            .expect("thumbnail path");

        assert!(first.is_file());
        assert!(first.starts_with(&cache_dir));
        assert!(!first.starts_with(&vault_dir));
        let filename = first.file_name().unwrap().to_string_lossy();
        assert!(
            filename.starts_with("asset-123__thumbnail__") && filename.ends_with(".png"),
            "unexpected cache filename: {filename}"
        );
        assert_eq!(fake.calls().len(), 1);
        assert_eq!(fake.calls()[0].1, 480);

        // No leftover temp files in cache_dir
        let entries: Vec<String> = fs::read_dir(&cache_dir)
            .expect("read cache dir")
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(entries.len(), 1);
        assert!(!entries[0].starts_with(".tmp-"));

        // Warm hit -> returns same path without calling generator again
        let second = cache
            .get_or_generate("asset-123", &source, ThumbnailBucket::Thumbnail)
            .expect("warm hit result")
            .expect("cached path");
        assert_eq!(second, first);
        assert_eq!(fake.calls().len(), 1);
    }

    #[test]
    fn two_size_buckets_generate_distinct_480px_and_960px_entries() {
        let dir = TempDir::new().expect("temp dir");
        let cache_dir = dir.path().join("cache");
        let source = dir.path().join("slides.pptx");
        fs::write(&source, b"pptx-content").expect("write source");

        let fake = Arc::new(FakeQuickLookThumbnailer::returning_png());
        let cache = ThumbnailCache::new(cache_dir, fake.clone());

        let thumb_path = cache
            .get_or_generate("asset-1", &source, ThumbnailBucket::Thumbnail)
            .expect("thumbnail bucket")
            .expect("thumb path");
        let inspector_path = cache
            .get_or_generate("asset-1", &source, ThumbnailBucket::Inspector)
            .expect("inspector bucket")
            .expect("inspector path");

        assert_ne!(thumb_path, inspector_path);
        assert_eq!(
            fake.calls().iter().map(|(_, px)| *px).collect::<Vec<_>>(),
            vec![480, 960]
        );
        assert!(fs::read(&thumb_path).unwrap().ends_with(b":480"));
        assert!(fs::read(&inspector_path).unwrap().ends_with(b":960"));
    }

    #[test]
    fn modifying_source_size_or_mtime_invalidates_cache_key_and_regenerates() {
        let dir = TempDir::new().expect("temp dir");
        let cache_dir = dir.path().join("cache");
        let source = dir.path().join("tracker.xlsx");
        fs::write(&source, b"v1-sheet").expect("write v1");

        let fake = Arc::new(FakeQuickLookThumbnailer::returning_png());
        let cache = ThumbnailCache::new(cache_dir, fake.clone());

        let p1 = cache
            .get_or_generate("asset-x", &source, ThumbnailBucket::Thumbnail)
            .expect("v1")
            .expect("p1");
        assert_eq!(fake.calls().len(), 1);

        // External edit changing byte size -> new cache key & regeneration
        fs::write(&source, b"v2-sheet-longer-content").expect("write v2");
        let p2 = cache
            .get_or_generate("asset-x", &source, ThumbnailBucket::Thumbnail)
            .expect("v2")
            .expect("p2");
        assert_ne!(p2, p1);
        assert_eq!(fake.calls().len(), 2);

        // External edit keeping exact same byte length but advancing mtime -> new cache key & regeneration
        let same_len_bytes = b"v3-sheet-longer-content";
        assert_eq!(same_len_bytes.len(), b"v2-sheet-longer-content".len());
        let file = fs::OpenOptions::new()
            .write(true)
            .truncate(true)
            .open(&source)
            .expect("open source");
        fs::write(&source, same_len_bytes).expect("write v3");
        let future_time = SystemTime::now() + Duration::from_secs(120);
        file.set_modified(future_time).expect("advance mtime");

        let p3 = cache
            .get_or_generate("asset-x", &source, ThumbnailBucket::Thumbnail)
            .expect("v3")
            .expect("p3");
        assert_ne!(p3, p2);
        assert_eq!(fake.calls().len(), 3);
    }

    #[test]
    fn unavailable_or_failing_generation_never_poisons_cache_and_allows_recovery() {
        let dir = TempDir::new().expect("temp dir");
        let cache_dir = dir.path().join("cache");
        let source = dir.path().join("locked.docx");
        fs::write(&source, b"encrypted-or-corrupt").expect("write locked");

        let fake = Arc::new(FakeQuickLookThumbnailer::with_outcomes(vec![
            Err(ThumbnailError::Unavailable("password-protected".to_string())),
            Err(ThumbnailError::GenerationFailed("transient error".to_string())),
            Ok(Vec::new()),
            Ok(FAKE_PNG_HEADER.to_vec()),
        ]));
        let cache = ThumbnailCache::new(cache_dir.clone(), fake.clone());

        // 1. Unavailable content -> returns Ok(None) and writes nothing
        assert_eq!(
            cache
                .get_or_generate("asset-lock", &source, ThumbnailBucket::Thumbnail)
                .expect("unavailable should be Ok(None)"),
            None
        );

        // 2. Hard generation failure -> returns Err and writes nothing
        assert!(cache
            .get_or_generate("asset-lock", &source, ThumbnailBucket::Thumbnail)
            .is_err());

        // 3. Empty bytes -> treated as unavailable Ok(None) and writes nothing
        assert_eq!(
            cache
                .get_or_generate("asset-lock", &source, ThumbnailBucket::Thumbnail)
                .expect("empty bytes should be Ok(None)"),
            None
        );

        // Verify cache directory has zero PNGs written
        if cache_dir.exists() {
            assert_eq!(fs::read_dir(&cache_dir).unwrap().count(), 0);
        }

        // 4. Subsequent valid generation succeeds (cache was not poisoned)
        let recovered = cache
            .get_or_generate("asset-lock", &source, ThumbnailBucket::Thumbnail)
            .expect("recovered")
            .expect("recovered path");
        assert!(recovered.is_file());
        assert_eq!(fake.calls().len(), 4);
    }

    #[test]
    fn concurrent_requests_for_same_key_deduplicate_into_single_generation() {
        let dir = TempDir::new().expect("temp dir");
        let cache_dir = dir.path().join("cache");
        let source = dir.path().join("shared.pptx");
        fs::write(&source, b"pptx-shared").expect("write source");

        let fake = Arc::new(
            FakeQuickLookThumbnailer::returning_png().with_delay(Duration::from_millis(60)),
        );
        let cache = ThumbnailCache::new(cache_dir, fake.clone());

        let start_barrier = Arc::new(Barrier::new(6));
        let mut handles = Vec::new();
        for _ in 0..6 {
            let cache = cache.clone();
            let source = source.clone();
            let barrier = start_barrier.clone();
            handles.push(thread::spawn(move || {
                barrier.wait();
                cache
                    .get_or_generate("asset-shared", &source, ThumbnailBucket::Thumbnail)
                    .expect("concurrent get_or_generate")
                    .expect("concurrent path")
            }));
        }

        let paths: Vec<PathBuf> = handles.into_iter().map(|h| h.join().unwrap()).collect();
        for path in &paths {
            assert_eq!(path, &paths[0]);
            assert!(path.is_file());
        }
        assert_eq!(
            fake.calls().len(),
            1,
            "expected all 6 concurrent requests to share 1 generation"
        );
        assert_eq!(fake.max_concurrent(), 1);
    }

    #[test]
    fn resolve_and_get_office_thumbnail_enforces_office_kind_and_presence_via_session() {
        let dir = TempDir::new().expect("temp dir");
        let session = VaultSession::new(
            dir.path().join("config"),
            dir.path().join("exports"),
            Arc::new(FakeTrashAdapter::new()),
        );
        let vault_path = dir.path().join("ThumbVault");
        session
            .execute(VaultRequest::Session(VaultSessionCmd::CreateVault {
                path: vault_path.to_string_lossy().into_owned(),
            }))
            .expect("create vault");

        let src_docx = dir.path().join("reading.docx");
        let src_pdf = dir.path().join("sheet.pdf");
        fs::write(&src_docx, b"docx-bytes").expect("write docx");
        fs::write(&src_pdf, b"%PDF-1.4").expect("write pdf");

        let imported = match session
            .execute(VaultRequest::Mutate(VaultMutation::ImportFileAssets {
                input: ImportFileAssetsInput {
                    source_paths: vec![
                        src_docx.to_string_lossy().into_owned(),
                        src_pdf.to_string_lossy().into_owned(),
                    ],
                    ..Default::default()
                },
            }))
            .expect("import")
        {
            VaultReply::Mutate(VaultMutationReply::ImportFileAssets { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };
        let office = &imported.assets[0];
        let pdf = &imported.assets[1];

        let cache_dir = dir.path().join("OSCache").join("thumbnails");
        let fake = Arc::new(FakeQuickLookThumbnailer::with_outcomes(vec![
            Ok(FAKE_PNG_HEADER.to_vec()),
            Err(ThumbnailError::Unavailable("cannot render".to_string())),
        ]));
        let cache = ThumbnailCache::new(cache_dir.clone(), fake);

        // Present Office asset -> returns cached PNG path outside Vault
        let thumb = resolve_and_get_office_thumbnail(
            &session,
            &cache,
            &office.id,
            ThumbnailBucket::Thumbnail,
        )
        .expect("office thumb")
        .expect("path");
        assert!(thumb.starts_with(&cache_dir));
        assert!(!thumb.starts_with(&vault_path));

        // Unavailable content on Inspector bucket -> returns Ok(None)
        let unavailable = resolve_and_get_office_thumbnail(
            &session,
            &cache,
            &office.id,
            ThumbnailBucket::Inspector,
        )
        .expect("unavailable returns Ok(None)");
        assert_eq!(unavailable, None);

        // Non-Office PDF asset -> returns Err
        assert!(resolve_and_get_office_thumbnail(
            &session,
            &cache,
            &pdf.id,
            ThumbnailBucket::Thumbnail,
        )
        .is_err());

        // Missing Office asset -> returns Err
        let office_disk_path = session
            .resolve_office_asset_path(&office.id)
            .expect("resolve office path");
        fs::remove_file(&office_disk_path).expect("unlink office file");
        assert!(resolve_and_get_office_thumbnail(
            &session,
            &cache,
            &office.id,
            ThumbnailBucket::Thumbnail,
        )
        .is_err());
    }

    #[test]
    fn remove_for_assets_prunes_all_buckets_and_versions_for_deleted_ids_only() {
        let dir = TempDir::new().expect("temp dir");
        let cache_dir = dir.path().join("cache");
        let src_target = dir.path().join("target.docx");
        let src_prefix_sibling = dir.path().join("sibling.pptx");
        let src_nested_prefix = dir.path().join("nested.xlsx");
        fs::write(&src_target, b"v1").expect("write target v1");
        fs::write(&src_prefix_sibling, b"sibling").expect("write sibling");
        fs::write(&src_nested_prefix, b"nested").expect("write nested");

        let fake = Arc::new(FakeQuickLookThumbnailer::returning_png());
        let cache = ThumbnailCache::new(cache_dir.clone(), fake);

        // Generate thumbnail + inspector + a second version after edit for "asset-1"
        let t1_v1 = cache
            .get_or_generate("asset-1", &src_target, ThumbnailBucket::Thumbnail)
            .expect("t1 v1")
            .expect("path");
        let i1_v1 = cache
            .get_or_generate("asset-1", &src_target, ThumbnailBucket::Inspector)
            .expect("i1 v1")
            .expect("path");
        fs::write(&src_target, b"v2-edited-longer").expect("write target v2");
        let t1_v2 = cache
            .get_or_generate("asset-1", &src_target, ThumbnailBucket::Thumbnail)
            .expect("t1 v2")
            .expect("path");

        // Generate entries for sibling IDs that share prefix with "asset-1"
        let sibling_path = cache
            .get_or_generate("asset-10", &src_prefix_sibling, ThumbnailBucket::Thumbnail)
            .expect("sibling")
            .expect("path");
        let nested_path = cache
            .get_or_generate(
                "asset-1__extra",
                &src_nested_prefix,
                ThumbnailBucket::Thumbnail,
            )
            .expect("nested")
            .expect("path");

        cache.remove_for_asset("asset-1");

        assert!(!t1_v1.exists(), "v1 thumbnail for asset-1 should be pruned");
        assert!(!i1_v1.exists(), "v1 inspector for asset-1 should be pruned");
        assert!(!t1_v2.exists(), "v2 thumbnail for asset-1 should be pruned");
        assert!(sibling_path.exists(), "asset-10 must not be pruned");
        assert!(nested_path.exists(), "asset-1__extra must not be pruned");

        // Batch remove both remaining siblings + nonexistent ID -> best-effort & clean
        cache.remove_for_assets(&[
            "asset-10".to_string(),
            "asset-1__extra".to_string(),
            "nonexistent-id".to_string(),
        ]);
        assert!(!sibling_path.exists());
        assert!(!nested_path.exists());

        // Removing when cache directory does not exist at all must be a safe no-op
        let missing_cache = ThumbnailCache::new(
            dir.path().join("missing-cache-dir"),
            Arc::new(FakeQuickLookThumbnailer::returning_png()),
        );
        missing_cache.remove_for_asset("asset-1");
        missing_cache.remove_for_assets(&["asset-2".to_string()]);
    }

    #[test]
    fn bounded_entry_cap_evicts_least_recently_used_entries_and_preserves_warm_hits() {
        let dir = TempDir::new().expect("temp dir");
        let cache_dir = dir.path().join("cache");
        let s1 = dir.path().join("doc1.docx");
        let s2 = dir.path().join("doc2.docx");
        let s3 = dir.path().join("doc3.docx");
        fs::write(&s1, b"doc1").expect("write s1");
        fs::write(&s2, b"doc2").expect("write s2");
        fs::write(&s3, b"doc3").expect("write s3");

        let fake = Arc::new(FakeQuickLookThumbnailer::returning_png());
        // Cap at 2 entries, generous byte limit
        let cache = ThumbnailCache::with_limits(cache_dir.clone(), fake.clone(), 1024 * 1024, 2);

        let p1 = cache
            .get_or_generate("asset-1", &s1, ThumbnailBucket::Thumbnail)
            .expect("p1")
            .expect("p1 path");
        let p2 = cache
            .get_or_generate("asset-2", &s2, ThumbnailBucket::Thumbnail)
            .expect("p2")
            .expect("p2 path");

        // Set explicit older timestamps on p1 and p2 so ordering is deterministic
        let now = SystemTime::now();
        fs::OpenOptions::new()
            .write(true)
            .open(&p1)
            .unwrap()
            .set_modified(now - Duration::from_secs(120))
            .unwrap();
        fs::OpenOptions::new()
            .write(true)
            .open(&p2)
            .unwrap()
            .set_modified(now - Duration::from_secs(60))
            .unwrap();

        // Warm hit on asset-1 refreshes its recency (LRU), making asset-2 the oldest entry
        let p1_hit = cache
            .get_or_generate("asset-1", &s1, ThumbnailBucket::Thumbnail)
            .expect("p1 hit")
            .expect("p1 hit path");
        assert_eq!(p1_hit, p1);
        assert_eq!(fake.calls().len(), 2);

        // Writing asset-3 exceeds the 2-entry cap -> asset-2 (least recently used) is evicted,
        // while asset-1 (recently hit) and asset-3 (freshly written) remain!
        let p3 = cache
            .get_or_generate("asset-3", &s3, ThumbnailBucket::Thumbnail)
            .expect("p3")
            .expect("p3 path");

        assert!(p1.exists(), "recently accessed asset-1 should survive LRU eviction");
        assert!(!p2.exists(), "least-recently-used asset-2 should be evicted");
        assert!(p3.exists(), "newly written asset-3 should be kept");
    }

    #[test]
    fn bounded_byte_cap_evicts_oldest_entries_and_retains_freshly_written_entry() {
        let dir = TempDir::new().expect("temp dir");
        let cache_dir = dir.path().join("cache");
        let s1 = dir.path().join("a.pptx");
        let s2 = dir.path().join("b.pptx");
        let s3 = dir.path().join("c.pptx");
        fs::write(&s1, b"a").expect("write s1");
        fs::write(&s2, b"b").expect("write s2");
        fs::write(&s3, b"c").expect("write s3");

        // Each generated PNG is 100 bytes; 3rd is 180 bytes (exceeding 150-byte cap alone)
        let fake = Arc::new(FakeQuickLookThumbnailer::with_outcomes(vec![
            Ok(vec![1u8; 100]),
            Ok(vec![2u8; 100]),
            Ok(vec![3u8; 180]),
        ]));
        let cache = ThumbnailCache::with_limits(cache_dir.clone(), fake, 150, 100);

        let p1 = cache
            .get_or_generate("asset-a", &s1, ThumbnailBucket::Thumbnail)
            .expect("p1")
            .expect("p1 path");
        let now = SystemTime::now();
        fs::OpenOptions::new()
            .write(true)
            .open(&p1)
            .unwrap()
            .set_modified(now - Duration::from_secs(120))
            .unwrap();

        // Writing p2 (100 bytes) brings total to 200 > 150 -> evicts older p1
        let p2 = cache
            .get_or_generate("asset-b", &s2, ThumbnailBucket::Thumbnail)
            .expect("p2")
            .expect("p2 path");
        assert!(!p1.exists(), "older p1 should be evicted to stay within 150-byte cap");
        assert!(p2.exists(), "p2 should remain");

        fs::OpenOptions::new()
            .write(true)
            .open(&p2)
            .unwrap()
            .set_modified(now - Duration::from_secs(60))
            .unwrap();

        // Writing p3 (180 bytes > 150-byte cap alone) evicts p2 but NEVER evicts freshly written p3
        let p3 = cache
            .get_or_generate("asset-c", &s3, ThumbnailBucket::Thumbnail)
            .expect("p3")
            .expect("p3 path");
        assert!(!p2.exists(), "p2 should be evicted when p3 exceeds byte cap");
        assert!(p3.exists(), "freshly written p3 must be preserved");
    }

    #[test]
    fn inbox_office_thumbnail_generates_in_out_of_vault_cache_refreshes_on_edit_and_rejects_invalid_paths() {
        let dir = TempDir::new().expect("temp dir");
        let trash = Arc::new(FakeTrashAdapter::new());
        let session = VaultSession::new(
            dir.path().join("config"),
            dir.path().join("exports"),
            trash,
        );
        let vault_path = dir.path().join("InboxThumbVault");
        session
            .execute(VaultRequest::Session(VaultSessionCmd::CreateVault {
                path: vault_path.to_string_lossy().into_owned(),
            }))
            .expect("create vault");

        let inbox_dir = vault_path.join("inbox");
        let nested_dir = inbox_dir.join("Teachers/Winter");
        fs::create_dir_all(&nested_dir).expect("create nested inbox dir");
        let docx_path = nested_dir.join("lesson.docx");
        fs::write(&docx_path, b"v1-docx-bytes").expect("write docx");
        fs::write(inbox_dir.join("cards.pdf"), b"%PDF-1.4").expect("write pdf");

        let cache_dir = dir.path().join("AppCache").join("thumbnails");
        let fake = Arc::new(FakeQuickLookThumbnailer::returning_png());
        let cache = ThumbnailCache::new(cache_dir.clone(), fake.clone());

        // Cold miss generates 960px inspector thumbnail outside the Vault
        let first = resolve_and_get_inbox_office_thumbnail(
            &session,
            &cache,
            "Teachers/Winter/lesson.docx",
            ThumbnailBucket::Inspector,
        )
        .expect("cold miss result")
        .expect("thumbnail path");
        assert!(first.is_file());
        assert!(first.starts_with(&cache_dir));
        assert!(!first.starts_with(&vault_path));
        assert_eq!(fake.calls().len(), 1);
        assert_eq!(fake.calls()[0].1, 960);

        // Warm hit serves cached file without invoking thumbnailer again
        let second = resolve_and_get_inbox_office_thumbnail(
            &session,
            &cache,
            "Teachers/Winter/lesson.docx",
            ThumbnailBucket::Inspector,
        )
        .expect("warm hit result")
        .expect("cached path");
        assert_eq!(second, first);
        assert_eq!(fake.calls().len(), 1);

        // External edit changing file size invalidates cache key and regenerates
        fs::write(&docx_path, b"v2-docx-bytes-edited-externally").expect("edit docx");
        let refreshed = resolve_and_get_inbox_office_thumbnail(
            &session,
            &cache,
            "Teachers/Winter/lesson.docx",
            ThumbnailBucket::Inspector,
        )
        .expect("refreshed result")
        .expect("refreshed path");
        assert_ne!(refreshed, first);
        assert_eq!(fake.calls().len(), 2);

        // Rejects non-Office, path traversal, and missing files without calling thumbnailer
        assert!(resolve_and_get_inbox_office_thumbnail(
            &session,
            &cache,
            "cards.pdf",
            ThumbnailBucket::Inspector,
        )
        .is_err());
        assert!(resolve_and_get_inbox_office_thumbnail(
            &session,
            &cache,
            "../vault.db",
            ThumbnailBucket::Inspector,
        )
        .is_err());
        assert!(resolve_and_get_inbox_office_thumbnail(
            &session,
            &cache,
            "missing.pptx",
            ThumbnailBucket::Inspector,
        )
        .is_err());
        assert_eq!(fake.calls().len(), 2);
    }

    #[test]
    fn concurrency_limiter_caps_parallel_generations_across_distinct_files() {
        let dir = TempDir::new().expect("temp dir");
        let vault_dir = dir.path().join("Vault");
        let cache_dir = dir.path().join("AppCache").join("thumbnails");
        fs::create_dir_all(&vault_dir).expect("create vault dir");

        let files: Vec<PathBuf> = (0..6)
            .map(|idx| {
                let path = vault_dir.join(format!("doc-{idx}.docx"));
                fs::write(&path, format!("docx-content-{idx}")).expect("write docx");
                path
            })
            .collect();

        let fake =
            Arc::new(FakeQuickLookThumbnailer::returning_png().with_delay(Duration::from_millis(40)));
        let cache = ThumbnailCache::new(cache_dir, fake.clone());
        let barrier = Arc::new(Barrier::new(files.len()));

        let handles: Vec<_> = files
            .into_iter()
            .enumerate()
            .map(|(idx, path)| {
                let cache = cache.clone();
                let barrier = barrier.clone();
                thread::spawn(move || {
                    barrier.wait();
                    cache
                        .get_or_generate(&format!("asset-{idx}"), &path, ThumbnailBucket::Thumbnail)
                        .expect("thumbnail result")
                        .expect("thumbnail path")
                })
            })
            .collect();

        for handle in handles {
            assert!(handle.join().expect("join thread").exists());
        }

        assert!(
            fake.max_concurrent() <= DEFAULT_MAX_CONCURRENT_GENERATIONS,
            "expected max concurrent <= {}, got {}",
            DEFAULT_MAX_CONCURRENT_GENERATIONS,
            fake.max_concurrent()
        );
        assert_eq!(fake.calls().len(), 6);
    }

    #[test]
    fn pdf_thumbnail_caches_jpeg_outside_vault_skips_generator_on_warm_hit_and_prunes_on_delete() {
        let dir = TempDir::new().expect("temp dir");
        let config_dir = dir.path().join("config");
        let export_dir = dir.path().join("downloads");
        let vault_path = dir.path().join("PdfThumbVault");
        let session = VaultSession::new(config_dir, export_dir, Arc::new(FakeTrashAdapter::new()));
        session
            .execute(VaultRequest::Session(VaultSessionCmd::CreateVault {
                path: vault_path.to_string_lossy().into_owned(),
            }))
            .expect("create vault");

        let pdf_src = dir.path().join("worksheet.pdf");
        let docx_src = dir.path().join("notes.docx");
        fs::write(&pdf_src, b"%PDF-1.4 sample").expect("write pdf");
        fs::write(&docx_src, b"docx-sample").expect("write docx");

        let imported = match session
            .execute(VaultRequest::Mutate(VaultMutation::ImportFileAssets {
                input: ImportFileAssetsInput {
                    source_paths: vec![
                        pdf_src.to_string_lossy().into_owned(),
                        docx_src.to_string_lossy().into_owned(),
                    ],
                    lesson_id: None,
                    group_id: None,
                    theme_ids: vec![],
                    tag_names: vec![],
                    move_originals: false,
                },
            }))
            .expect("import assets")
        {
            VaultReply::Mutate(VaultMutationReply::ImportFileAssets { data }) => data,
            other => panic!("unexpected reply: {other:?}"),
        };

        let pdf_asset = imported
            .assets
            .iter()
            .find(|a| a.filename.as_deref() == Some("worksheet.pdf"))
            .expect("pdf asset");
        let docx_asset = imported
            .assets
            .iter()
            .find(|a| a.filename.as_deref() == Some("notes.docx"))
            .expect("docx asset");

        let cache_dir = dir.path().join("AppCache").join("thumbnails");
        let fake = Arc::new(FakeQuickLookThumbnailer::returning_png());
        let cache = ThumbnailCache::new(cache_dir.clone(), fake.clone());

        let first = resolve_and_get_pdf_thumbnail(
            &session,
            &cache,
            &pdf_asset.id,
            ThumbnailBucket::Thumbnail,
        )
        .expect("cold miss")
        .expect("cached path");
        assert!(first.is_file());
        assert!(first.starts_with(&cache_dir));
        assert!(!first.starts_with(&vault_path));
        assert_eq!(first.extension().and_then(|e| e.to_str()), Some("jpg"));
        assert_eq!(fake.calls().len(), 1);

        // Warm hit returns same file without re-invoking generator
        let second = resolve_and_get_pdf_thumbnail(
            &session,
            &cache,
            &pdf_asset.id,
            ThumbnailBucket::Thumbnail,
        )
        .expect("warm hit")
        .expect("cached path");
        assert_eq!(second, first);
        assert_eq!(fake.calls().len(), 1);

        // Non-PDF asset is rejected without invoking generator
        assert!(resolve_and_get_pdf_thumbnail(
            &session,
            &cache,
            &docx_asset.id,
            ThumbnailBucket::Thumbnail,
        )
        .is_err());
        assert_eq!(fake.calls().len(), 1);

        // Removing cached entries for the asset deletes .jpg files too
        cache.remove_for_asset(&pdf_asset.id);
        assert!(!first.exists());
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn macos_coregraphics_renders_real_pdf_to_valid_jpeg_thumbnail() {
        use crate::quicklook::MacOsQuickLookThumbnailer;

        let dir = TempDir::new().expect("temp dir");
        let pdf_path = dir.path().join("real.pdf");
        let stream = "0.2 0.4 0.8 rg 36 36 200 100 re f";
        let obj1 = "1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n";
        let obj2 = "2 0 obj\n<< /Type /Pages /Kids [3 0 R] /Count 1 >>\nendobj\n";
        let obj3 = "3 0 obj\n<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Contents 4 0 R >>\nendobj\n";
        let obj4 = format!(
            "4 0 obj\n<< /Length {} >>\nstream\n{stream}\nendstream\nendobj\n",
            stream.len()
        );
        let mut pdf = String::from("%PDF-1.4\n");
        let mut offsets = vec![0usize];
        for obj in [obj1, obj2, obj3, obj4.as_str()] {
            offsets.push(pdf.len());
            pdf.push_str(obj);
        }
        let xref = pdf.len();
        pdf.push_str("xref\n0 5\n0000000000 65535 f \n");
        for off in &offsets[1..] {
            pdf.push_str(&format!("{off:010} 00000 n \n"));
        }
        pdf.push_str(&format!(
            "trailer\n<< /Size 5 /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n"
        ));
        fs::write(&pdf_path, pdf.as_bytes()).expect("write valid pdf");

        let cache_dir = dir.path().join("cache");
        let cache = ThumbnailCache::new(cache_dir, Arc::new(MacOsQuickLookThumbnailer));

        let cached_path = cache
            .get_or_generate_pdf("pdf-real", &pdf_path, ThumbnailBucket::Thumbnail)
            .expect("native pdf render")
            .expect("cached jpeg path");
        let bytes = fs::read(&cached_path).expect("read cached jpeg");
        assert!(
            bytes.len() > 100 && bytes.starts_with(&[0xFF, 0xD8, 0xFF]),
            "expected valid JPEG header and non-empty body, got {} bytes",
            bytes.len()
        );
    }

    #[test]
    fn resolve_image_and_classroom_photo_thumbnails_cache_and_enforce_boundaries() {
        use crate::vault::{CreateClassInput, CreatePhotoActivityInput, CreateSemesterInput};

        let dir = TempDir::new().expect("temp dir");
        let session = VaultSession::new(
            dir.path().join("config"),
            dir.path().join("exports"),
            Arc::new(FakeTrashAdapter::new()),
        );
        let vault_path = dir.path().join("ImageThumbVault");
        session
            .execute(VaultRequest::Session(VaultSessionCmd::CreateVault {
                path: vault_path.to_string_lossy().into_owned(),
            }))
            .expect("create vault");

        // 1. Image Asset (.heic) caches JPEG outside Vault; SVG returns None cleanly
        let heic_src = dir.path().join("leaf.heic");
        let svg_src = dir.path().join("diagram.svg");
        fs::write(&heic_src, b"fake-heic-bytes").expect("write heic");
        fs::write(&svg_src, b"<svg/>").expect("write svg");

        let imported_assets = match session
            .execute(VaultRequest::Mutate(VaultMutation::ImportFileAssets {
                input: ImportFileAssetsInput {
                    source_paths: vec![
                        heic_src.to_string_lossy().into_owned(),
                        svg_src.to_string_lossy().into_owned(),
                    ],
                    lesson_id: None,
                    group_id: None,
                    theme_ids: vec![],
                    tag_names: vec![],
                    move_originals: false,
                },
            }))
            .expect("import assets")
        {
            VaultReply::Mutate(VaultMutationReply::ImportFileAssets { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };
        let heic_asset = imported_assets
            .assets
            .iter()
            .find(|a| a.filename.as_deref() == Some("leaf.heic"))
            .expect("heic asset");
        let svg_asset = imported_assets
            .assets
            .iter()
            .find(|a| a.filename.as_deref() == Some("diagram.svg"))
            .expect("svg asset");

        let cache_dir = dir.path().join("AppCache").join("thumbnails");
        let fake = Arc::new(FakeQuickLookThumbnailer::returning_png());
        let cache = ThumbnailCache::new(cache_dir.clone(), fake.clone());

        let first = resolve_and_get_image_asset_thumbnail(
            &session,
            &cache,
            &heic_asset.id,
            ThumbnailBucket::Thumbnail,
        )
        .expect("cold miss")
        .expect("cached path");
        assert!(first.is_file());
        assert!(first.starts_with(&cache_dir));
        assert!(!first.starts_with(&vault_path));
        assert_eq!(first.extension().and_then(|e| e.to_str()), Some("jpg"));
        assert_eq!(fake.calls().len(), 1);

        // Warm hit does not re-invoke downscaler
        let second = resolve_and_get_image_asset_thumbnail(
            &session,
            &cache,
            &heic_asset.id,
            ThumbnailBucket::Thumbnail,
        )
        .expect("warm hit")
        .expect("cached path");
        assert_eq!(second, first);
        assert_eq!(fake.calls().len(), 1);

        // SVG returns None cleanly without calling downscaler
        assert_eq!(
            resolve_and_get_image_asset_thumbnail(
                &session,
                &cache,
                &svg_asset.id,
                ThumbnailBucket::Thumbnail,
            )
            .expect("svg ok"),
            None
        );
        assert_eq!(fake.calls().len(), 1);

        // 2. Classroom Photo (.heic) caches under photo-{id} and rejects enrolments/traversal
        let class = match session
            .execute(VaultRequest::Mutate(VaultMutation::CreateClass {
                input: CreateClassInput {
                    name: "K2 Bears".to_string(),
                    ..Default::default()
                },
            }))
            .expect("class")
        {
            VaultReply::Mutate(VaultMutationReply::CreateClass { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };
        let sem = match session
            .execute(VaultRequest::Mutate(VaultMutation::CreateSemester {
                input: CreateSemesterInput {
                    name: "2026-27 Fall".to_string(),
                    ..Default::default()
                },
            }))
            .expect("sem")
        {
            VaultReply::Mutate(VaultMutationReply::CreateSemester { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };
        let act = match session
            .execute(VaultRequest::Mutate(VaultMutation::CreatePhotoActivity {
                input: CreatePhotoActivityInput {
                    class_id: class.id,
                    semester_id: sem.id,
                    name: "Garden Walk".to_string(),
                    activity_date: "2026-10-12".to_string(),
                    ..Default::default()
                },
            }))
            .expect("act")
        {
            VaultReply::Mutate(VaultMutationReply::CreatePhotoActivity { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };
        let imported_photos = match session
            .execute(VaultRequest::Mutate(VaultMutation::ImportClassroomPhotos {
                source_paths: vec![heic_src.to_string_lossy().into_owned()],
                activity_id: Some(act.id.clone()),
            }))
            .expect("import photo")
        {
            VaultReply::Mutate(VaultMutationReply::ImportClassroomPhotos { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };
        let photo = &imported_photos.imported[0];

        let photo_thumb = resolve_and_get_classroom_photo_thumbnail(
            &session,
            &cache,
            &photo.relative_path,
            ThumbnailBucket::Thumbnail,
        )
        .expect("photo thumb")
        .expect("cached photo thumb");
        assert!(photo_thumb.is_file());
        assert_eq!(photo_thumb.extension().and_then(|e| e.to_str()), Some("jpg"));
        assert_eq!(fake.calls().len(), 2);

        // Removing by photo cache id deletes the cached thumbnail
        cache.remove_for_asset(&classroom_photo_cache_id(&photo.relative_path));
        assert!(!photo_thumb.exists());

        // Enrolments and traversal paths are strictly rejected (ADR-0019)
        let enrol_dir = vault_path.join("classroom_photos/enrolments/fr-1");
        fs::create_dir_all(&enrol_dir).expect("mkdir enrol");
        fs::write(enrol_dir.join("face.heic"), b"biometric").expect("write enrol");
        assert!(resolve_and_get_classroom_photo_thumbnail(
            &session,
            &cache,
            "classroom_photos/enrolments/fr-1/face.heic",
            ThumbnailBucket::Thumbnail,
        )
        .is_err());
        assert!(resolve_and_get_classroom_avatar_thumbnail(
            &session,
            &cache,
            "classroom_photos/enrolments/fr-1/face.heic",
            ThumbnailBucket::Thumbnail,
        )
        .is_err());
        assert!(resolve_and_get_classroom_photo_thumbnail(
            &session,
            &cache,
            "classroom_photos/photos/../enrolments/fr-1/face.heic",
            ThumbnailBucket::Thumbnail,
        )
        .is_err());
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn macos_imageio_downscales_real_opaque_and_transparent_images_to_jpeg() {
        use crate::quicklook::MacOsQuickLookThumbnailer;

        let dir = TempDir::new().expect("temp dir");

        // 1. Valid 24-bit 4x4 BMP (opaque)
        let mut bmp = Vec::with_capacity(102);
        bmp.extend_from_slice(b"BM");
        bmp.extend_from_slice(&102u32.to_le_bytes()); // file size
        bmp.extend_from_slice(&0u32.to_le_bytes()); // reserved
        bmp.extend_from_slice(&54u32.to_le_bytes()); // pixel offset
        bmp.extend_from_slice(&40u32.to_le_bytes()); // DIB header size
        bmp.extend_from_slice(&4i32.to_le_bytes()); // width
        bmp.extend_from_slice(&4i32.to_le_bytes()); // height
        bmp.extend_from_slice(&1u16.to_le_bytes()); // planes
        bmp.extend_from_slice(&24u16.to_le_bytes()); // bpp
        bmp.extend_from_slice(&0u32.to_le_bytes()); // compression
        bmp.extend_from_slice(&48u32.to_le_bytes()); // image size
        bmp.extend_from_slice(&2835i32.to_le_bytes()); // x ppm
        bmp.extend_from_slice(&2835i32.to_le_bytes()); // y ppm
        bmp.extend_from_slice(&0u32.to_le_bytes()); // colors
        bmp.extend_from_slice(&0u32.to_le_bytes()); // important
        bmp.extend_from_slice(&[0x40u8, 0x90u8, 0xE0u8].repeat(16));

        let bmp_path = dir.path().join("sample.bmp");
        fs::write(&bmp_path, &bmp).expect("write bmp");

        // 2. Valid 1x1 transparent RGBA PNG (tests alpha-flattening onto white for JPEG)
        let png_bytes: &[u8] = &[
            0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, // PNG sig
            0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44, 0x52, // IHDR
            0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1F,
            0x15, 0xC4, 0x89, // 1x1 RGBA
            0x00, 0x00, 0x00, 0x0B, 0x49, 0x44, 0x41, 0x54, // IDAT
            0x78, 0x9C, 0x63, 0x60, 0x00, 0x02, 0x00, 0x00, 0x05, 0x00, 0x01, 0x0D, 0x0A, 0x2D,
            0xB4, // zlib
            0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82, // IEND
        ];
        let png_path = dir.path().join("transparent.png");
        fs::write(&png_path, png_bytes).expect("write png");

        let cache_dir = dir.path().join("cache");
        let cache = ThumbnailCache::new(cache_dir, Arc::new(MacOsQuickLookThumbnailer));

        for (id, path) in [("photo-bmp-real", &bmp_path), ("photo-png-real", &png_path)] {
            let cached_path = cache
                .get_or_generate_image(id, path, ThumbnailBucket::Thumbnail)
                .expect("native image downscale")
                .expect("cached jpeg path");
            let bytes = fs::read(&cached_path).expect("read cached jpeg");
            assert!(
                bytes.len() > 100 && bytes.starts_with(&[0xFF, 0xD8, 0xFF]),
                "expected valid JPEG header and non-empty body for {id}, got {} bytes",
                bytes.len()
            );
        }
    }
}
