use std::fs;
use std::path::{Component, Path, PathBuf};

use crate::vault::assets::{detect_mime_and_kind, AssetKind};
use crate::vault::{Vault, VaultError};

use super::{
    format_modified_at, should_ignore_inbox_entry, suggest_title_from_filename, InboxItem,
};

fn scan_dir_recursive(
    dir: &Path,
    prefix: &str,
    out: &mut Vec<InboxItem>,
) -> Result<(), VaultError> {
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(err) => return Err(VaultError::Io(err)),
    };

    for entry_res in entries {
        let entry = match entry_res {
            Ok(e) => e,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => continue,
            Err(err) => return Err(VaultError::Io(err)),
        };

        let file_type = match entry.file_type() {
            Ok(ft) => ft,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => continue,
            Err(err) => return Err(VaultError::Io(err)),
        };

        // Never follow symlinks (prevents directory cycles and out-of-Vault escapes).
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
            scan_dir_recursive(&entry.path(), &next_prefix, out)?;
        } else if file_type.is_file() {
            if should_ignore_inbox_entry(&name, false) {
                continue;
            }
            let meta = match fs::symlink_metadata(entry.path()) {
                Ok(m) if m.is_file() && !m.file_type().is_symlink() => m,
                Ok(_) => continue,
                Err(err) if err.kind() == std::io::ErrorKind::NotFound => continue,
                Err(err) => return Err(VaultError::Io(err)),
            };

            let relative_path = if prefix.is_empty() {
                name.clone()
            } else {
                format!("{prefix}/{name}")
            };
            let subfolder = if prefix.is_empty() {
                None
            } else {
                Some(prefix.to_string())
            };
            let (mime_type, kind) = detect_mime_and_kind(&name);

            out.push(InboxItem {
                relative_path,
                title_suggestion: suggest_title_from_filename(&name),
                filename: name,
                subfolder,
                mime_type: mime_type.to_string(),
                kind,
                size_bytes: meta.len() as i64,
                modified_at: format_modified_at(&meta),
            });
        }
    }

    Ok(())
}

fn validate_relative_inbox_path(relative_path: &str) -> Result<PathBuf, VaultError> {
    if relative_path.is_empty()
        || relative_path.trim().is_empty()
        || relative_path.starts_with('/')
        || relative_path.ends_with('/')
        || relative_path.contains('\\')
        || relative_path.contains('\0')
    {
        return Err(VaultError::Validation(format!(
            "Invalid Inbox file path: {relative_path}"
        )));
    }

    let mut clean = PathBuf::new();
    let mut component_count = 0usize;
    for comp in Path::new(relative_path).components() {
        match comp {
            Component::Normal(part) => {
                clean.push(part);
                component_count += 1;
            }
            _ => {
                return Err(VaultError::Validation(format!(
                    "Inbox file path must stay inside vault/inbox/: {relative_path}"
                )));
            }
        }
    }

    if component_count == 0 {
        return Err(VaultError::Validation(format!(
            "Invalid Inbox file path: {relative_path}"
        )));
    }

    Ok(clean)
}

impl Vault {
    pub fn scan_inbox(&self) -> Result<Vec<InboxItem>, VaultError> {
        let inbox_dir = self.inbox_dir();
        if !inbox_dir.exists() {
            return Ok(Vec::new());
        }

        let mut items = Vec::new();
        scan_dir_recursive(&inbox_dir, "", &mut items)?;
        items.sort_by(|a, b| {
            let a_sub = a.subfolder.as_deref().map(str::to_lowercase);
            let b_sub = b.subfolder.as_deref().map(str::to_lowercase);
            a_sub
                .cmp(&b_sub)
                .then_with(|| a.filename.to_lowercase().cmp(&b.filename.to_lowercase()))
                .then_with(|| a.relative_path.cmp(&b.relative_path))
        });
        Ok(items)
    }

    pub fn resolve_inbox_dir_path(&self) -> Result<PathBuf, VaultError> {
        let dir = self.inbox_dir();
        fs::create_dir_all(&dir)?;
        Ok(fs::canonicalize(&dir).unwrap_or(dir))
    }

    pub fn resolve_inbox_file_path(&self, relative_path: &str) -> Result<PathBuf, VaultError> {
        let rel = validate_relative_inbox_path(relative_path)?;
        let inbox_dir = self.inbox_dir();
        if !inbox_dir.is_dir() {
            return Err(VaultError::NotFound(format!(
                "Inbox file not found: {relative_path}"
            )));
        }

        let candidate = inbox_dir.join(&rel);
        let symlink_meta = match fs::symlink_metadata(&candidate) {
            Ok(meta) => meta,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                return Err(VaultError::NotFound(format!(
                    "Inbox file not found: {relative_path}"
                )));
            }
            Err(err) => return Err(VaultError::Io(err)),
        };

        if symlink_meta.file_type().is_symlink() || !symlink_meta.is_file() {
            return Err(VaultError::Validation(format!(
                "Inbox path must point to a regular file inside vault/inbox/: {relative_path}"
            )));
        }

        let canonical_inbox = fs::canonicalize(&inbox_dir)?;
        let canonical_candidate = fs::canonicalize(&candidate)?;
        if !canonical_candidate.starts_with(&canonical_inbox)
            || canonical_candidate == canonical_inbox
        {
            return Err(VaultError::Validation(format!(
                "Inbox path escapes vault/inbox/: {relative_path}"
            )));
        }

        Ok(canonical_candidate)
    }

    pub fn resolve_inbox_office_file_path(
        &self,
        relative_path: &str,
    ) -> Result<PathBuf, VaultError> {
        let path = self.resolve_inbox_file_path(relative_path)?;
        let filename = path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or(relative_path);
        let (_, kind) = detect_mime_and_kind(filename);
        if kind != AssetKind::Office {
            return Err(VaultError::Validation(format!(
                "Inbox file is not an Office document: {relative_path}"
            )));
        }
        Ok(path)
    }
}
