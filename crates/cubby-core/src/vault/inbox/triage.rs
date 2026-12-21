use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use chrono::Utc;
use rusqlite::params;
use uuid::Uuid;

use crate::vault::assets::{detect_mime_and_kind, move_file_across_dirs, AssetKind};
use crate::vault::invariants::{ensure_themes_exist, touch_asset_groups, touch_lessons};
use crate::vault::lessons::dedup_ids;
use crate::vault::sync::compute_file_sha256;
use crate::vault::tags::upsert_tag_in_tx;
use crate::vault::{Vault, VaultError, VAULT_ASSETS_DIRNAME};

use super::{suggest_title_from_filename, FileInboxItemsInput, FileInboxItemsResult};

struct RelocatedInboxFile {
    asset_id: String,
    filename: String,
    inbox_path: PathBuf,
    target_dir: PathBuf,
    target_path: PathBuf,
    relative_asset_path: String,
    size_bytes: i64,
    content_sha256: String,
    mime_type: String,
    kind: AssetKind,
    title: String,
}

fn rollback_relocated_files(relocated: &[RelocatedInboxFile]) {
    for item in relocated.iter().rev() {
        if let Some(parent) = item.inbox_path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        if item.target_path.exists() {
            let _ = move_file_across_dirs(&item.target_path, &item.inbox_path);
        }
        let _ = fs::remove_dir(&item.target_dir);
    }
}

pub(in crate::vault) fn prune_empty_inbox_ancestors(inbox_dir: &Path, start_dir: &Path) {
    let Ok(canonical_inbox) = fs::canonicalize(inbox_dir) else {
        return;
    };
    let mut current = match fs::canonicalize(start_dir) {
        Ok(p) => p,
        Err(_) => start_dir.to_path_buf(),
    };
    while current.starts_with(&canonical_inbox) && current != canonical_inbox {
        match fs::read_dir(&current) {
            Ok(mut entries) => {
                if entries.next().is_some() {
                    break;
                }
            }
            Err(_) => break,
        }
        if fs::remove_dir(&current).is_err() {
            break;
        }
        match current.parent() {
            Some(parent) => current = parent.to_path_buf(),
            None => break,
        }
    }
}

fn dedup_tag_names(tag_names: &[String]) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for raw in tag_names {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            continue;
        }
        let key = trimmed.to_lowercase();
        if seen.insert(key) {
            out.push(trimmed.to_string());
        }
    }
    out
}

impl Vault {
    pub fn file_inbox_items(
        &mut self,
        input: FileInboxItemsInput,
    ) -> Result<FileInboxItemsResult, VaultError> {
        if input.relative_paths.is_empty() {
            return Err(VaultError::Validation(
                "Select at least one Inbox item to file.".to_string(),
            ));
        }

        // Deduplicate relative_paths preserving order and validate every path upfront
        let mut unique_rel_paths = Vec::with_capacity(input.relative_paths.len());
        let mut seen_paths = HashSet::with_capacity(input.relative_paths.len());
        let mut resolved_sources: Vec<(String, PathBuf, String)> =
            Vec::with_capacity(input.relative_paths.len());

        for rel in &input.relative_paths {
            let full_path = self.resolve_inbox_file_path(rel)?;
            if seen_paths.insert(full_path.clone()) {
                let filename = full_path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .filter(|n| !n.trim().is_empty())
                    .ok_or_else(|| {
                        VaultError::Validation(format!("Invalid Inbox filename: {rel}"))
                    })?
                    .to_string();
                unique_rel_paths.push(rel.clone());
                resolved_sources.push((rel.clone(), full_path, filename));
            }
        }

        let group_id = input
            .group_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);

        let create_group_title = match input.create_group_title.as_deref() {
            Some(raw) => {
                let trimmed = raw.trim();
                if trimmed.is_empty() {
                    return Err(VaultError::Validation(
                        "Asset Group title cannot be empty.".to_string(),
                    ));
                }
                Some(trimmed.to_string())
            }
            None => None,
        };

        if group_id.is_some() && create_group_title.is_some() {
            return Err(VaultError::Validation(
                "Cannot specify both an existing Asset Group and a new Asset Group title."
                    .to_string(),
            ));
        }

        let lesson_id = input
            .lesson_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);

        let unique_theme_ids = dedup_ids(&input.theme_ids);
        let unique_tag_names = dedup_tag_names(&input.tag_names);

        let has_classification = !unique_theme_ids.is_empty()
            || !unique_tag_names.is_empty()
            || lesson_id.is_some()
            || group_id.is_some()
            || create_group_title.is_some();

        if !input.allow_unassigned && !has_classification {
            return Err(VaultError::Validation(
                "Choose at least one Theme, Tag, Lesson, or Asset Group, or use Move to Unassigned."
                    .to_string(),
            ));
        }

        // Validate referenced entities exist before touching disk
        if let Some(ref lid) = lesson_id {
            let _ = self.get_lesson(lid)?;
        }
        ensure_themes_exist(&self.conn, &unique_theme_ids)?;
        if let Some(ref gid) = group_id {
            let _ = self.get_asset_group(gid)?;
        }

        let is_single = resolved_sources.len() == 1;
        let custom_single_title = if is_single {
            input
                .title
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
        } else {
            None
        };
        let notes_markdown = if is_single {
            input.notes_markdown.unwrap_or_default()
        } else {
            String::new()
        };

        // Relocate files from vault/inbox/ into assets/<asset_id>/<filename>
        let mut relocated: Vec<RelocatedInboxFile> = Vec::with_capacity(resolved_sources.len());
        for (_rel, inbox_path, filename) in resolved_sources {
            let size_bytes = match fs::metadata(&inbox_path) {
                Ok(meta) => meta.len() as i64,
                Err(err) => {
                    rollback_relocated_files(&relocated);
                    return Err(VaultError::Io(err));
                }
            };

            let asset_id = Uuid::new_v4().to_string();
            let target_dir = self.asset_dir(&asset_id);
            if let Err(err) = fs::create_dir_all(&target_dir) {
                rollback_relocated_files(&relocated);
                return Err(VaultError::Io(err));
            }
            let target_path = target_dir.join(&filename);
            if let Err(err) = move_file_across_dirs(&inbox_path, &target_path) {
                let _ = fs::remove_dir(&target_dir);
                rollback_relocated_files(&relocated);
                return Err(VaultError::Io(err));
            }

            let content_sha256 = match compute_file_sha256(&target_path) {
                Ok(digest) => digest,
                Err(err) => {
                    let _ = move_file_across_dirs(&target_path, &inbox_path);
                    let _ = fs::remove_dir(&target_dir);
                    rollback_relocated_files(&relocated);
                    return Err(VaultError::Io(err));
                }
            };

            let (mime_type, kind) = detect_mime_and_kind(&filename);
            let title = custom_single_title
                .clone()
                .unwrap_or_else(|| suggest_title_from_filename(&filename));
            let relative_asset_path = format!("{VAULT_ASSETS_DIRNAME}/{asset_id}/{filename}");

            relocated.push(RelocatedInboxFile {
                asset_id,
                filename,
                inbox_path,
                target_dir,
                target_path,
                relative_asset_path,
                size_bytes,
                content_sha256,
                mime_type: mime_type.to_string(),
                kind,
                title,
            });
        }

        // Commit all DB rows in a single SQLite transaction; roll back relocated files on failure
        let now = Utc::now().to_rfc3339();
        let created_group_id = create_group_title.as_ref().map(|_| Uuid::new_v4().to_string());
        let effective_group_id = group_id.clone().or_else(|| created_group_id.clone());

        let db_result: Result<(), VaultError> = (|| {
            let tx = self.conn.transaction()?;

            if let (Some(ref new_gid), Some(ref group_title)) =
                (&created_group_id, &create_group_title)
            {
                tx.execute(
                    "INSERT INTO asset_groups (id, title, notes_markdown, cover_asset_id, created_at, updated_at)
                     VALUES (?1, ?2, '', NULL, ?3, ?4)",
                    params![new_gid, group_title, now, now],
                )?;

                for theme_id in &unique_theme_ids {
                    tx.execute(
                        "INSERT OR IGNORE INTO asset_group_themes (group_id, theme_id) VALUES (?1, ?2)",
                        params![new_gid, theme_id],
                    )?;
                }
                for tag_name in &unique_tag_names {
                    let tag_id = upsert_tag_in_tx(&tx, tag_name, &now)?;
                    tx.execute(
                        "INSERT OR IGNORE INTO asset_group_tags (group_id, tag_id) VALUES (?1, ?2)",
                        params![new_gid, tag_id],
                    )?;
                }
            }

            let mut next_group_sort_order: i64 = if let Some(ref gid) = effective_group_id {
                tx.query_row(
                    "SELECT COALESCE(MAX(group_sort_order) + 1, 0) FROM assets WHERE group_id = ?1",
                    params![gid],
                    |row| row.get(0),
                )?
            } else {
                0
            };

            let mut next_lesson_asset_sort: i64 = if effective_group_id.is_none() {
                if let Some(ref lid) = lesson_id {
                    tx.query_row(
                        "SELECT COALESCE(MAX(sort_order) + 1, 0) FROM lesson_assets WHERE lesson_id = ?1",
                        params![lid],
                        |row| row.get(0),
                    )?
                } else {
                    0
                }
            } else {
                0
            };

            for item in &relocated {
                let sort_order = if effective_group_id.is_some() {
                    let current = next_group_sort_order;
                    next_group_sort_order += 1;
                    current
                } else {
                    0
                };

                tx.execute(
                    "INSERT INTO assets (
                        id, group_id, group_sort_order, title, notes_markdown, filename, relative_path,
                        mime_type, kind, size_bytes, content_sha256, created_at, updated_at
                     )
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
                    params![
                        item.asset_id,
                        effective_group_id,
                        sort_order,
                        item.title,
                        notes_markdown,
                        item.filename,
                        item.relative_asset_path,
                        item.mime_type,
                        item.kind,
                        item.size_bytes,
                        item.content_sha256,
                        now,
                        now
                    ],
                )?;

                // ADR-0006: only standalone (ungrouped) Assets carry member-level Themes/Tags
                if effective_group_id.is_none() {
                    for theme_id in &unique_theme_ids {
                        tx.execute(
                            "INSERT OR IGNORE INTO asset_themes (asset_id, theme_id) VALUES (?1, ?2)",
                            params![item.asset_id, theme_id],
                        )?;
                    }
                    for tag_name in &unique_tag_names {
                        let tag_id = upsert_tag_in_tx(&tx, tag_name, &now)?;
                        tx.execute(
                            "INSERT OR IGNORE INTO asset_tags (asset_id, tag_id) VALUES (?1, ?2)",
                            params![item.asset_id, tag_id],
                        )?;
                    }
                    if let Some(ref lid) = lesson_id {
                        tx.execute(
                            "INSERT OR IGNORE INTO lesson_assets (lesson_id, asset_id, sort_order, created_at)
                             VALUES (?1, ?2, ?3, ?4)",
                            params![lid, item.asset_id, next_lesson_asset_sort, now],
                        )?;
                        next_lesson_asset_sort += 1;
                    }
                }
            }

            if let Some(ref gid) = effective_group_id {
                touch_asset_groups(&tx, &[gid], &now)?;
                if let Some(ref lid) = lesson_id {
                    let next_group_lesson_sort: i64 = tx.query_row(
                        "SELECT COALESCE(MAX(sort_order) + 1, 0) FROM lesson_asset_groups WHERE lesson_id = ?1",
                        params![lid],
                        |row| row.get(0),
                    )?;
                    tx.execute(
                        "INSERT OR IGNORE INTO lesson_asset_groups (lesson_id, group_id, sort_order, created_at)
                         VALUES (?1, ?2, ?3, ?4)",
                        params![lid, gid, next_group_lesson_sort, now],
                    )?;
                }
            }

            if let Some(ref lid) = lesson_id {
                touch_lessons(&tx, &[lid], &now)?;
            }

            tx.commit()?;
            Ok(())
        })();

        if let Err(err) = db_result {
            rollback_relocated_files(&relocated);
            return Err(err);
        }

        // Prune now-empty ancestor subfolders inside vault/inbox/
        let inbox_dir = self.inbox_dir();
        for item in &relocated {
            if let Some(parent) = item.inbox_path.parent() {
                prune_empty_inbox_ancestors(&inbox_dir, parent);
            }
        }

        let mut assets = Vec::with_capacity(relocated.len());
        for item in &relocated {
            assets.push(self.get_asset(&item.asset_id)?);
        }
        let created_group = match created_group_id {
            Some(ref gid) => Some(self.get_asset_group(gid)?),
            None => None,
        };

        Ok(FileInboxItemsResult {
            assets,
            created_group,
        })
    }

    pub fn trash_inbox_items(&self, relative_paths: &[String]) -> Result<usize, VaultError> {
        if relative_paths.is_empty() {
            return Ok(0);
        }

        // Validate every path upfront before trashing anything
        let mut resolved_paths = Vec::with_capacity(relative_paths.len());
        let mut seen = HashSet::with_capacity(relative_paths.len());
        for rel in relative_paths {
            let full_path = self.resolve_inbox_file_path(rel)?;
            if seen.insert(full_path.clone()) {
                resolved_paths.push(full_path);
            }
        }

        let inbox_dir = self.inbox_dir();
        let trashed_count = resolved_paths.len();
        self.trash.trash_paths(&resolved_paths)?;
        for full_path in &resolved_paths {
            if let Some(parent) = full_path.parent() {
                prune_empty_inbox_ancestors(&inbox_dir, parent);
            }
        }

        Ok(trashed_count)
    }
}
