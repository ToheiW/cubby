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
mod tests;
