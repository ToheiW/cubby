use crate::config::default_app_cache_dir;
use crate::error::PrintError;
use crate::runtime::PrintRuntime;
use crate::types::{
    classify_input_path, InputFileKind, OfficeConvertRequest, OfficeConverterTool,
    OfficeDocumentKind,
};
use sha2::{Digest, Sha256};
use std::fmt::Write as _;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};
use uuid::Uuid;

/// Subdirectory under the shared macOS app cache directory (`~/Library/Caches/com.lessonvault.app`)
/// used to store converted Office PDFs strictly outside any Vault folder.
pub const OFFICE_PDF_CACHE_SUBDIR: &str = "print-pdf-cache";

/// Default maximum total size (256 MiB) of cached converted Office PDFs.
pub const DEFAULT_MAX_OFFICE_CACHE_BYTES: u64 = 256 * 1024 * 1024;

/// Default maximum number of cached converted Office PDFs before LRU pruning.
pub const DEFAULT_MAX_OFFICE_CACHE_ENTRIES: usize = 500;

/// Outcome of resolving an Office document through [`OfficePdfCache`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OfficeConversionResult {
    /// Path to the printable PDF inside the out-of-Vault cache directory.
    pub pdf_path: PathBuf,
    /// True if an existing cached PDF was reused without invoking any converter.
    pub cache_hit: bool,
    /// Converter tool used when `cache_hit` is false.
    pub converter_used: Option<OfficeConverterTool>,
}

/// Out-of-Vault cache and conversion pipeline for Microsoft Office documents
/// (`.docx`, `.doc`, `.pptx`, `.ppt`, `.xlsx`, `.xls`).
///
/// Follows `ADR-0007` caching conventions:
/// - Stored strictly in macOS's OS app cache directory (never inside a Vault).
/// - Keyed deterministically by `(canonical_path, mtime_nanos, size_bytes)`.
/// - Written atomically via temp file + rename.
/// - Pruned cleanly by oldest-modified entry under bounded byte and entry limits.
#[derive(Debug, Clone)]
pub struct OfficePdfCache {
    cache_dir: PathBuf,
    max_bytes: u64,
    max_entries: usize,
}

impl OfficePdfCache {
    /// Creates a cache at the default shared macOS app cache location
    /// (`~/Library/Caches/com.lessonvault.app/print-pdf-cache`).
    pub fn default_location() -> Self {
        Self::new(default_app_cache_dir().join(OFFICE_PDF_CACHE_SUBDIR))
    }

    /// Creates a cache backed by an explicit directory with default size/entry limits.
    pub fn new(cache_dir: impl Into<PathBuf>) -> Self {
        Self::with_limits(
            cache_dir,
            DEFAULT_MAX_OFFICE_CACHE_BYTES,
            DEFAULT_MAX_OFFICE_CACHE_ENTRIES,
        )
    }

    /// Creates a cache backed by an explicit directory and custom bounded limits.
    pub fn with_limits(cache_dir: impl Into<PathBuf>, max_bytes: u64, max_entries: usize) -> Self {
        Self {
            cache_dir: cache_dir.into(),
            max_bytes,
            max_entries,
        }
    }

    /// Returns the directory where converted PDFs are stored.
    pub fn cache_dir(&self) -> &Path {
        &self.cache_dir
    }

    /// Returns the deterministic cache filename (`<sha256>.pdf`) for `source_path`,
    /// keyed by canonical file path, modification timestamp, and byte size.
    pub fn cache_key_for_file(source_path: &Path) -> Result<(PathBuf, String), PrintError> {
        let canonical_path = fs::canonicalize(source_path)?;
        let metadata = fs::metadata(&canonical_path)?;
        if !metadata.is_file() {
            return Err(PrintError::FileNotFound(canonical_path));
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
        let digest = hasher.finalize();

        let mut hash_hex = String::with_capacity(digest.len() * 2);
        for byte in digest {
            let _ = write!(&mut hash_hex, "{byte:02x}");
        }

        Ok((canonical_path, format!("{hash_hex}.pdf")))
    }

    /// Resolves an Office document to a cached PDF, reusing an existing cache entry when
    /// the source file is unchanged, or converting via LibreOffice first and Apple iWork
    /// (`Pages`/`Keynote`/`Numbers`) as fallback.
    pub fn get_or_convert(
        &self,
        runtime: &dyn PrintRuntime,
        source_path: &Path,
    ) -> Result<OfficeConversionResult, PrintError> {
        let doc_kind = match classify_input_path(source_path) {
            InputFileKind::Office(kind) => kind,
            _ => {
                return Err(PrintError::OfficeConversion(format!(
                    "not a supported Microsoft Office document: {}",
                    source_path.display()
                )));
            }
        };

        let (canonical_path, filename) = Self::cache_key_for_file(source_path)?;
        let target_path = self.cache_dir.join(&filename);

        if is_valid_cached_pdf(&target_path) {
            touch_cached_file(&target_path);
            return Ok(OfficeConversionResult {
                pdf_path: target_path,
                cache_hit: true,
                converter_used: None,
            });
        }

        fs::create_dir_all(&self.cache_dir)?;

        let converter_used = self.convert_atomically(runtime, &canonical_path, doc_kind, &target_path)?;
        self.prune_to_limits(&target_path);

        Ok(OfficeConversionResult {
            pdf_path: target_path,
            cache_hit: false,
            converter_used: Some(converter_used),
        })
    }

    fn convert_atomically(
        &self,
        runtime: &dyn PrintRuntime,
        canonical_input: &Path,
        doc_kind: OfficeDocumentKind,
        target_path: &Path,
    ) -> Result<OfficeConverterTool, PrintError> {
        let fallback_tool = doc_kind.fallback_iwork_tool();
        let fallback_label = tool_display_name(fallback_tool);

        let mut lo_error: Option<String> = None;
        if let Some(lo_path) = runtime.probe_office_converter(OfficeConverterTool::LibreOffice) {
            match self.run_and_commit(
                runtime,
                OfficeConverterTool::LibreOffice,
                Some(lo_path),
                canonical_input,
                target_path,
            ) {
                Ok(()) => return Ok(OfficeConverterTool::LibreOffice),
                Err(err) => lo_error = Some(err.to_string()),
            }
        }

        let mut iwork_error: Option<String> = None;
        if let Some(iwork_path) = runtime.probe_office_converter(fallback_tool) {
            match self.run_and_commit(
                runtime,
                fallback_tool,
                Some(iwork_path),
                canonical_input,
                target_path,
            ) {
                Ok(()) => return Ok(fallback_tool),
                Err(err) => iwork_error = Some(err.to_string()),
            }
        }

        let reason = match (lo_error, iwork_error) {
            (None, None) => format!(
                "no Office-to-PDF converter available (neither LibreOffice nor {fallback_label} was found)"
            ),
            (Some(lo), None) => format!(
                "LibreOffice conversion failed ({lo}); {fallback_label} is not installed"
            ),
            (None, Some(iw)) => format!(
                "LibreOffice is not installed; {fallback_label} conversion failed ({iw})"
            ),
            (Some(lo), Some(iw)) => format!(
                "LibreOffice conversion failed ({lo}); {fallback_label} fallback failed ({iw})"
            ),
        };

        Err(PrintError::OfficeConversion(reason))
    }

    fn run_and_commit(
        &self,
        runtime: &dyn PrintRuntime,
        tool: OfficeConverterTool,
        tool_path: Option<PathBuf>,
        canonical_input: &Path,
        target_path: &Path,
    ) -> Result<(), PrintError> {
        let tmp_path = self.cache_dir.join(format!(".tmp-{}.pdf", Uuid::new_v4()));
        let request = OfficeConvertRequest {
            tool,
            tool_path,
            input_path: canonical_input.to_path_buf(),
            output_pdf_path: tmp_path.clone(),
        };

        let result = runtime.run_office_converter(&request);
        if let Err(err) = result {
            let _ = fs::remove_file(&tmp_path);
            return Err(err);
        }

        if !is_valid_cached_pdf(&tmp_path) {
            let _ = fs::remove_file(&tmp_path);
            return Err(PrintError::OfficeConversion(format!(
                "{} did not produce a non-empty PDF",
                tool_display_name(tool)
            )));
        }

        if let Err(err) = fs::rename(&tmp_path, target_path) {
            let _ = fs::remove_file(&tmp_path);
            return Err(PrintError::Io(err));
        }

        Ok(())
    }

    /// Prunes oldest cached `.pdf` entries so the cache stays within `max_bytes` and `max_entries`,
    /// never removing `protect_path` and ignoring hidden `.tmp-*` staging files.
    pub fn prune_to_limits(&self, protect_path: &Path) {
        let Ok(entries) = fs::read_dir(&self.cache_dir) else {
            return;
        };

        struct CacheEntry {
            path: PathBuf,
            size_bytes: u64,
            modified: SystemTime,
        }

        let mut files = Vec::new();
        let mut total_bytes: u64 = 0;

        for entry in entries.flatten() {
            let file_name = entry.file_name();
            let name = file_name.to_string_lossy();
            if !is_cache_pdf_filename(&name) {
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
            files.push(CacheEntry {
                path,
                size_bytes,
                modified,
            });
        }

        let mut total_entries = files.len();
        if total_bytes <= self.max_bytes && total_entries <= self.max_entries {
            return;
        }

        files.sort_by(|a, b| a.modified.cmp(&b.modified).then_with(|| a.path.cmp(&b.path)));

        for entry in files {
            if total_bytes <= self.max_bytes && total_entries <= self.max_entries {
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
}

fn is_cache_pdf_filename(name: &str) -> bool {
    !name.starts_with('.') && name.ends_with(".pdf")
}

fn is_valid_cached_pdf(path: &Path) -> bool {
    fs::metadata(path)
        .map(|meta| meta.is_file() && meta.len() > 0)
        .unwrap_or(false)
}

fn touch_cached_file(path: &Path) {
    if let Ok(file) = fs::OpenOptions::new().write(true).open(path) {
        let _ = file.set_modified(SystemTime::now());
    }
}

fn tool_display_name(tool: OfficeConverterTool) -> &'static str {
    match tool {
        OfficeConverterTool::LibreOffice => "LibreOffice",
        OfficeConverterTool::ApplePages => "Apple Pages",
        OfficeConverterTool::AppleKeynote => "Apple Keynote",
        OfficeConverterTool::AppleNumbers => "Apple Numbers",
    }
}
