use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use crate::vault::assets::split_filename;
use crate::vault::{Vault, VaultError};

use super::{
    build_inbox_item, should_ignore_inbox_entry, AddToInboxInput, InboxIntakeResult, InboxItem,
};

enum PlannedIntakeSource {
    File {
        source_path: PathBuf,
        canonical_source: PathBuf,
        filename: String,
    },
    Directory {
        canonical_source: PathBuf,
        dirname: String,
        /// `(source_file_path, relative_subpath_within_dir, filename)`
        files: Vec<(PathBuf, String, String)>,
    },
}

fn collect_importable_dir_files(
    dir: &Path,
    prefix: &str,
    out: &mut Vec<(PathBuf, String, String)>,
) -> Result<(), VaultError> {
    let entries = fs::read_dir(dir)?;
    for entry_res in entries {
        let entry = entry_res?;
        let file_type = entry.file_type()?;
        if file_type.is_symlink() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        if file_type.is_dir() {
            if should_ignore_inbox_entry(&name, true) {
                continue;
            }
            let next_prefix = if prefix.is_empty() {
                name
            } else {
                format!("{prefix}/{name}")
            };
            collect_importable_dir_files(&entry.path(), &next_prefix, out)?;
        } else if file_type.is_file() {
            if should_ignore_inbox_entry(&name, false) {
                continue;
            }
            let rel_within_dir = if prefix.is_empty() {
                name.clone()
            } else {
                format!("{prefix}/{name}")
            };
            out.push((entry.path(), rel_within_dir, name));
        }
    }
    Ok(())
}

fn resolve_non_colliding_file_name(inbox_dir: &Path, filename: &str) -> String {
    if !inbox_dir.join(filename).exists() {
        return filename.to_string();
    }
    let (stem, ext) = split_filename(filename);
    for n in 2usize.. {
        let candidate = match ext {
            Some(ext) => format!("{stem}-{n}.{ext}"),
            None => format!("{stem}-{n}"),
        };
        if !inbox_dir.join(&candidate).exists() {
            return candidate;
        }
    }
    unreachable!("unbounded collision suffix loop")
}

fn resolve_non_colliding_dir_name(inbox_dir: &Path, dirname: &str) -> String {
    if !inbox_dir.join(dirname).exists() {
        return dirname.to_string();
    }
    for n in 2usize.. {
        let candidate = format!("{dirname}-{n}");
        if !inbox_dir.join(&candidate).exists() {
            return candidate;
        }
    }
    unreachable!("unbounded collision suffix loop")
}

fn copy_and_verify_file(src: &Path, dest: &Path) -> Result<fs::Metadata, std::io::Error> {
    let expected_size = fs::metadata(src)?.len();
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::copy(src, dest)?;
    let dest_meta = fs::metadata(dest)?;
    if !dest_meta.is_file() || dest_meta.len() != expected_size {
        return Err(std::io::Error::new(
            std::io::ErrorKind::Other,
            "Copied file size verification failed",
        ));
    }
    Ok(dest_meta)
}

fn rollback_created_targets(targets: &[PathBuf]) {
    for target in targets.iter().rev() {
        if target.is_dir() {
            let _ = fs::remove_dir_all(target);
        } else {
            let _ = fs::remove_file(target);
        }
    }
}

impl Vault {
    pub fn add_to_inbox(&self, input: AddToInboxInput) -> Result<InboxIntakeResult, VaultError> {
        if input.source_paths.is_empty() {
            return Ok(InboxIntakeResult {
                items: Vec::new(),
                added_count: 0,
                skipped_count: 0,
                verified_original_paths: Vec::new(),
            });
        }

        let inbox_dir = self.inbox_dir();
        fs::create_dir_all(&inbox_dir)?;
        let canonical_inbox = fs::canonicalize(&inbox_dir).unwrap_or_else(|_| inbox_dir.clone());

        // Validate and plan every source path upfront before writing to disk.
        let mut planned: Vec<PlannedIntakeSource> = Vec::with_capacity(input.source_paths.len());
        let mut skipped_count = 0usize;

        for raw_path in &input.source_paths {
            let source_path = PathBuf::from(raw_path);
            let symlink_meta = fs::symlink_metadata(&source_path)
                .map_err(|_| VaultError::InvalidSourceFile(source_path.clone()))?;
            if symlink_meta.file_type().is_symlink()
                || (!symlink_meta.is_file() && !symlink_meta.is_dir())
            {
                return Err(VaultError::InvalidSourceFile(source_path));
            }

            let name = source_path
                .file_name()
                .and_then(|n| n.to_str())
                .filter(|n| !n.trim().is_empty())
                .ok_or_else(|| VaultError::InvalidSourceFile(source_path.clone()))?
                .to_string();

            let canonical_source =
                fs::canonicalize(&source_path).unwrap_or_else(|_| source_path.clone());
            if canonical_source == canonical_inbox || canonical_source.starts_with(&canonical_inbox)
            {
                skipped_count += 1;
                continue;
            }

            if symlink_meta.is_file() {
                if should_ignore_inbox_entry(&name, false) {
                    skipped_count += 1;
                    continue;
                }
                planned.push(PlannedIntakeSource::File {
                    source_path,
                    canonical_source,
                    filename: name,
                });
            } else {
                if should_ignore_inbox_entry(&name, true) {
                    skipped_count += 1;
                    continue;
                }
                let mut files = Vec::new();
                collect_importable_dir_files(&source_path, "", &mut files)?;
                files.sort_by(|a, b| {
                    let a_depth = a.1.matches('/').count();
                    let b_depth = b.1.matches('/').count();
                    a_depth
                        .cmp(&b_depth)
                        .then_with(|| a.1.to_lowercase().cmp(&b.1.to_lowercase()))
                        .then_with(|| a.1.cmp(&b.1))
                });
                if files.is_empty() {
                    return Err(VaultError::Validation(format!(
                        "Folder contains no importable files: {}",
                        source_path.display()
                    )));
                }
                planned.push(PlannedIntakeSource::Directory {
                    canonical_source,
                    dirname: name,
                    files,
                });
            }
        }

        let mut created_items: Vec<InboxItem> = Vec::new();
        let mut created_top_level: Vec<PathBuf> = Vec::new();
        let mut external_originals: Vec<PathBuf> = Vec::new();
        let mut seen_external_originals: HashSet<PathBuf> = HashSet::new();

        for source in planned {
            match source {
                PlannedIntakeSource::File {
                    source_path,
                    canonical_source,
                    filename,
                } => {
                    let final_name = resolve_non_colliding_file_name(&inbox_dir, &filename);
                    let dest_path = inbox_dir.join(&final_name);
                    created_top_level.push(dest_path.clone());

                    let dest_meta = match copy_and_verify_file(&source_path, &dest_path) {
                        Ok(meta) => meta,
                        Err(err) => {
                            rollback_created_targets(&created_top_level);
                            return Err(VaultError::Io(err));
                        }
                    };

                    created_items.push(build_inbox_item(
                        final_name.clone(),
                        final_name,
                        &dest_meta,
                    ));

                    if !canonical_source.starts_with(&self.root)
                        && seen_external_originals.insert(canonical_source.clone())
                    {
                        external_originals.push(canonical_source);
                    }
                }
                PlannedIntakeSource::Directory {
                    canonical_source,
                    dirname,
                    files,
                } => {
                    let final_dirname = resolve_non_colliding_dir_name(&inbox_dir, &dirname);
                    let dest_root = inbox_dir.join(&final_dirname);
                    if let Err(err) = fs::create_dir_all(&dest_root) {
                        rollback_created_targets(&created_top_level);
                        return Err(VaultError::Io(err));
                    }
                    created_top_level.push(dest_root.clone());

                    for (src_file, rel_within_dir, filename) in files {
                        let dest_file = dest_root.join(&rel_within_dir);
                        let dest_meta = match copy_and_verify_file(&src_file, &dest_file) {
                            Ok(meta) => meta,
                            Err(err) => {
                                rollback_created_targets(&created_top_level);
                                return Err(VaultError::Io(err));
                            }
                        };
                        let relative_path = format!("{final_dirname}/{rel_within_dir}");
                        created_items.push(build_inbox_item(relative_path, filename, &dest_meta));
                    }

                    if !canonical_source.starts_with(&self.root)
                        && seen_external_originals.insert(canonical_source.clone())
                    {
                        external_originals.push(canonical_source);
                    }
                }
            }
        }

        let mut verified_original_paths = Vec::with_capacity(external_originals.len());
        for orig_path in external_originals {
            if let Ok(mut guard) = self.verified_import_originals.lock() {
                guard.insert(orig_path.clone());
            }
            verified_original_paths.push(orig_path.to_string_lossy().into_owned());
        }

        Ok(InboxIntakeResult {
            added_count: created_items.len(),
            items: created_items,
            skipped_count,
            verified_original_paths,
        })
    }
}
