use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

use crate::vault::assets::split_filename;
use crate::vault::{Asset, AssetGroup, AssetKind, LessonDetail, Vault, VaultError};

pub(super) const NOMINAL_TEXT_OVERHEAD_PER_LESSON_BYTES: u64 = 1024;
pub(super) const NOMINAL_TEXT_ASSET_OVERHEAD_BYTES: u64 = 256;
pub(super) const NOMINAL_GROUP_NOTES_OVERHEAD_BYTES: u64 = 256;
pub(super) const NOMINAL_CHECKLIST_OVERHEAD_BYTES: u64 = 512;
pub(super) const WEEKLY_CHECKLIST_FILENAME: &str = "00_Weekly_Prop_Checklist.txt";
pub(super) const LESSON_NOTES_FILENAME: &str = "00_Lesson_Notes.txt";
pub(super) const GROUP_NOTES_FILENAME: &str = "00_Group_Notes.txt";

const WINDOWS_RESERVED_NAMES: &[&str] = &[
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
    "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];

fn is_windows_forbidden_char(c: char) -> bool {
    matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*')
        || (c as u32) <= 0x1F
        || (c as u32) == 0x7F
}

fn is_windows_reserved_name(name: &str) -> bool {
    let base = name.split('.').next().unwrap_or(name);
    WINDOWS_RESERVED_NAMES
        .iter()
        .any(|reserved| base.eq_ignore_ascii_case(reserved))
}

pub(super) fn sanitize_folder_title_with_fallback(raw: &str, fallback: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut prev_underscore = false;

    for c in raw.chars() {
        if is_windows_forbidden_char(c) || c.is_whitespace() {
            if !prev_underscore {
                out.push('_');
                prev_underscore = true;
            }
        } else {
            out.push(c);
            prev_underscore = false;
        }
    }

    let trimmed = out.trim_matches(|c| c == '_' || c == '.' || c == ' ');
    let mut sanitized = if trimmed.is_empty() {
        fallback.to_string()
    } else {
        trimmed.chars().take(80).collect::<String>()
    };

    sanitized = sanitized
        .trim_end_matches(|c| c == '.' || c == ' ' || c == '_')
        .to_string();
    if sanitized.is_empty() {
        sanitized = fallback.to_string();
    }
    if is_windows_reserved_name(&sanitized) {
        sanitized = format!("_{sanitized}");
    }
    sanitized
}

pub(super) fn sanitize_folder_title(raw: &str) -> String {
    sanitize_folder_title_with_fallback(raw, "Lesson")
}

pub(super) fn resolve_unique_subfolder_name(
    raw_title: &str,
    used_lower: &mut HashSet<String>,
) -> String {
    let base = sanitize_folder_title_with_fallback(raw_title, "Asset_Group");
    let mut candidate = base.clone();
    let mut suffix: usize = 2;
    while !used_lower.insert(candidate.to_lowercase()) {
        candidate = format!("{base}_{suffix}");
        suffix += 1;
    }
    candidate
}

fn sanitize_filename_component(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for c in raw.chars() {
        if is_windows_forbidden_char(c) {
            out.push('_');
        } else {
            out.push(c);
        }
    }
    out.trim_matches(' ')
        .trim_end_matches(|c| c == '.' || c == ' ')
        .to_string()
}

fn sanitize_asset_filename(raw: &str) -> (String, Option<String>) {
    let (raw_stem, raw_ext) = split_filename(raw);
    let mut stem = sanitize_filename_component(raw_stem);
    if stem.is_empty() {
        stem = "Asset".to_string();
    }
    if is_windows_reserved_name(&stem) {
        stem = format!("_{stem}");
    }

    let ext = raw_ext
        .map(sanitize_filename_component)
        .filter(|e| !e.is_empty());

    (stem, ext)
}

pub(super) fn resolve_unique_asset_name(
    raw_filename: &str,
    used_lower: &mut HashSet<String>,
) -> String {
    let (stem, ext) = sanitize_asset_filename(raw_filename);
    let mut attempt: usize = 1;
    loop {
        let candidate = if attempt == 1 {
            match &ext {
                Some(e) => format!("{stem}.{e}"),
                None => stem.clone(),
            }
        } else {
            match &ext {
                Some(e) => format!("{stem} ({attempt}).{e}"),
                None => format!("{stem} ({attempt})"),
            }
        };
        let lower = candidate.to_lowercase();
        if used_lower.insert(lower) {
            return candidate;
        }
        attempt += 1;
    }
}

pub(super) fn resolve_unique_zip_path(output_dir: &Path, date_str: &str) -> (PathBuf, String) {
    let safe_date: String = date_str
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .collect();
    let date_part = if safe_date.is_empty() {
        "Export".to_string()
    } else {
        safe_date
    };

    let mut attempt: usize = 1;
    loop {
        let filename = if attempt == 1 {
            format!("Week_Prep_{date_part}.zip")
        } else {
            format!("Week_Prep_{date_part}-{attempt}.zip")
        };
        let candidate = output_dir.join(&filename);
        if !candidate.exists() {
            return (candidate, filename);
        }
        attempt += 1;
    }
}

pub(super) fn to_crlf(input: &str) -> String {
    input
        .replace("\r\n", "\n")
        .replace('\r', "\n")
        .replace('\n', "\r\n")
}

fn build_weekly_prop_checklist(lessons: &[LessonDetail], date_str: &str) -> String {
    let mut lines = Vec::new();
    lines.push(format!("Weekly Prop Checklist ({date_str})"));
    lines.push("========================================".to_string());
    lines.push(String::new());

    for (idx, lesson) in lessons.iter().enumerate() {
        lines.push(format!("{:02}. {}", idx + 1, lesson.summary.title));
        if lesson.props.is_empty() {
            lines.push("    (No physical Props required)".to_string());
        } else {
            for prop in &lesson.props {
                lines.push(format!("    [ ] {}", prop.label));
            }
        }
        lines.push(String::new());
    }

    to_crlf(&lines.join("\n"))
}

pub(super) fn is_notable_asset(asset: &Asset) -> bool {
    asset.kind == AssetKind::Text || !asset.notes_markdown.trim().is_empty()
}

pub(super) fn append_notable_asset_lines(lines: &mut Vec<String>, asset: &Asset) {
    let heading = match asset.filename.as_deref() {
        Some(filename) if asset.kind != AssetKind::Text && asset.title != filename => {
            format!("### {} ({filename})", asset.title)
        }
        _ => format!("### {}", asset.title),
    };
    lines.push(heading);
    let trimmed = asset.notes_markdown.trim();
    if trimmed.is_empty() {
        lines.push("(No notes)".to_string());
    } else {
        lines.push(
            asset
                .notes_markdown
                .trim_end_matches(&['\r', '\n'][..])
                .to_string(),
        );
    }
    lines.push(String::new());
}

pub(super) fn build_group_notes(group: &AssetGroup) -> String {
    let mut lines = Vec::new();
    lines.push(format!("Asset Group: {}", group.title));
    lines.push("----------------------------------------".to_string());
    lines.push(String::new());
    lines.push(
        group
            .notes_markdown
            .trim_end_matches(&['\r', '\n'][..])
            .to_string(),
    );
    lines.push(String::new());
    to_crlf(&lines.join("\n"))
}

pub(super) fn build_lesson_notes(
    lesson: &LessonDetail,
    theme_names: &HashMap<String, String>,
) -> String {
    let themes_str = if lesson.summary.theme_ids.is_empty() {
        "Unassigned".to_string()
    } else {
        let names: Vec<String> = lesson
            .summary
            .theme_ids
            .iter()
            .filter_map(|id| theme_names.get(id).cloned())
            .collect();
        if names.is_empty() {
            "Unassigned".to_string()
        } else {
            names.join(", ")
        }
    };

    let tags_str = if lesson.summary.tags.is_empty() {
        "None".to_string()
    } else {
        lesson
            .summary
            .tags
            .iter()
            .map(|t| t.name.as_str())
            .collect::<Vec<_>>()
            .join(", ")
    };

    let mut lines = Vec::new();
    lines.push(format!("Lesson: {}", lesson.summary.title));
    lines.push(format!("Themes: {themes_str}"));
    lines.push(format!("Tags: {tags_str}"));
    lines.push("----------------------------------------".to_string());
    lines.push(String::new());
    lines.push("Learning Aims & Notes".to_string());
    lines.push("---------------------".to_string());

    let trimmed_notes = lesson.summary.aims_markdown.trim();
    if trimmed_notes.is_empty() {
        lines.push("(No notes)".to_string());
    } else {
        lines.push(lesson.summary.aims_markdown.clone());
    }

    lines.push(String::new());
    lines.push("Physical Props".to_string());
    lines.push("--------------".to_string());
    if lesson.props.is_empty() {
        lines.push("(No physical Props required)".to_string());
    } else {
        for prop in &lesson.props {
            lines.push(format!("[ ] {}", prop.label));
        }
    }
    lines.push(String::new());

    let grouped_asset_ids: HashSet<&str> = lesson
        .asset_groups
        .iter()
        .flat_map(|group| group.assets.iter().map(|asset| asset.id.as_str()))
        .collect();

    let notable_assets: Vec<&Asset> = lesson
        .assets
        .iter()
        .filter(|asset| !grouped_asset_ids.contains(asset.id.as_str()) && is_notable_asset(asset))
        .collect();

    let notable_groups: Vec<(&AssetGroup, Vec<&Asset>)> = lesson
        .asset_groups
        .iter()
        .filter_map(|group| {
            let has_group_notes = !group.notes_markdown.trim().is_empty();
            let notable_members: Vec<&Asset> = group
                .assets
                .iter()
                .filter(|asset| is_notable_asset(asset))
                .collect();
            if has_group_notes || !notable_members.is_empty() {
                Some((group, notable_members))
            } else {
                None
            }
        })
        .collect();

    if !notable_assets.is_empty() || !notable_groups.is_empty() {
        lines.push("Assets & Activity Notes".to_string());
        lines.push("-----------------------".to_string());
        for asset in notable_assets {
            append_notable_asset_lines(&mut lines, asset);
        }
        for (group, notable_members) in notable_groups {
            lines.push(format!("## Asset Group: {}", group.title));
            if !group.notes_markdown.trim().is_empty() {
                lines.push(
                    group
                        .notes_markdown
                        .trim_end_matches(&['\r', '\n'][..])
                        .to_string(),
                );
                lines.push(String::new());
            }
            for member in notable_members {
                append_notable_asset_lines(&mut lines, member);
            }
        }
    }

    to_crlf(&lines.join("\n"))
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct MissingAssetWarning {
    pub lesson_id: String,
    pub lesson_title: String,
    #[serde(default)]
    pub asset_group_id: Option<String>,
    #[serde(default)]
    pub asset_group_title: Option<String>,
    pub asset_id: String,
    pub filename: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct BundleSizeEstimate {
    pub total_bytes: u64,
    pub asset_count: usize,
    pub missing_assets: Vec<MissingAssetWarning>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct BundleExportResult {
    pub zip_path: String,
    pub zip_filename: String,
    pub total_bytes: u64,
    pub lesson_count: usize,
    pub asset_count: usize,
    pub missing_assets: Vec<MissingAssetWarning>,
}

pub(super) fn account_asset_for_estimate_with_context(
    owner_id: &str,
    owner_title: &str,
    asset: &Asset,
    group_context: Option<(&str, &str)>,
    total_bytes: &mut u64,
    asset_count: &mut usize,
    missing_assets: &mut Vec<MissingAssetWarning>,
) {
    if asset.kind == AssetKind::Text {
        let content_bytes = (asset.title.len() + asset.notes_markdown.len()) as u64;
        *total_bytes += content_bytes.max(NOMINAL_TEXT_ASSET_OVERHEAD_BYTES);
        return;
    }
    if !asset.notes_markdown.trim().is_empty() {
        *total_bytes += asset.notes_markdown.len() as u64;
    }
    if asset.is_missing {
        missing_assets.push(MissingAssetWarning {
            lesson_id: owner_id.to_string(),
            lesson_title: owner_title.to_string(),
            asset_group_id: group_context.map(|(id, _)| id.to_string()),
            asset_group_title: group_context.map(|(_, title)| title.to_string()),
            asset_id: asset.id.clone(),
            filename: asset
                .filename
                .clone()
                .unwrap_or_else(|| asset.title.clone()),
        });
    } else {
        *total_bytes += asset.size_bytes.max(0) as u64;
        *asset_count += 1;
    }
}

pub(super) fn account_lesson_for_estimate(
    detail: &LessonDetail,
    total_bytes: &mut u64,
    asset_count: &mut usize,
    missing_assets: &mut Vec<MissingAssetWarning>,
) {
    *total_bytes += NOMINAL_TEXT_OVERHEAD_PER_LESSON_BYTES;
    let mut seen_lesson_asset_ids: HashSet<&str> = HashSet::new();

    for group in &detail.asset_groups {
        if !group.notes_markdown.trim().is_empty() {
            let notes_bytes = (group.title.len() + group.notes_markdown.len()) as u64;
            *total_bytes += notes_bytes.max(NOMINAL_GROUP_NOTES_OVERHEAD_BYTES);
        }
        for asset in &group.assets {
            if !seen_lesson_asset_ids.insert(asset.id.as_str()) {
                continue;
            }
            account_asset_for_estimate_with_context(
                &detail.summary.id,
                &detail.summary.title,
                asset,
                Some((group.id.as_str(), group.title.as_str())),
                total_bytes,
                asset_count,
                missing_assets,
            );
        }
    }

    for asset in &detail.assets {
        if !seen_lesson_asset_ids.insert(asset.id.as_str()) {
            continue;
        }
        account_asset_for_estimate_with_context(
            &detail.summary.id,
            &detail.summary.title,
            asset,
            None,
            total_bytes,
            asset_count,
            missing_assets,
        );
    }
}

pub(super) fn estimate_bundle_size_for_lessons(lessons: &[LessonDetail]) -> BundleSizeEstimate {
    let mut total_bytes: u64 = 0;
    let mut asset_count: usize = 0;
    let mut missing_assets = Vec::new();

    for detail in lessons {
        account_lesson_for_estimate(
            detail,
            &mut total_bytes,
            &mut asset_count,
            &mut missing_assets,
        );
    }

    if !lessons.is_empty() {
        total_bytes += NOMINAL_CHECKLIST_OVERHEAD_BYTES;
    }

    BundleSizeEstimate {
        total_bytes,
        asset_count,
        missing_assets,
    }
}

pub(super) fn write_lesson_folder_to_zip(
    vault_root: &Path,
    zip: &mut ZipWriter<File>,
    options: SimpleFileOptions,
    folder_path: &str,
    lesson: &LessonDetail,
    theme_names: &HashMap<String, String>,
    exported_asset_count: &mut usize,
    missing_assets: &mut Vec<MissingAssetWarning>,
) -> Result<(), VaultError> {
    // 00_Lesson_Notes.txt
    let notes_text = build_lesson_notes(lesson, theme_names);
    zip.start_file(format!("{folder_path}/{LESSON_NOTES_FILENAME}"), options)?;
    zip.write_all(notes_text.as_bytes())?;

    // Reserve 00_Lesson_Notes.txt so no Asset or Group subfolder overwrites it
    let mut used_entry_names = HashSet::new();
    used_entry_names.insert(LESSON_NOTES_FILENAME.to_lowercase());

    let grouped_asset_ids: HashSet<&str> = lesson
        .asset_groups
        .iter()
        .flat_map(|group| group.assets.iter().map(|asset| asset.id.as_str()))
        .collect();

    for asset in &lesson.assets {
        if grouped_asset_ids.contains(asset.id.as_str()) {
            continue;
        }
        if asset.kind == AssetKind::Text {
            continue;
        }
        let Some(ref relative_path) = asset.relative_path else {
            continue;
        };
        let filename = asset
            .filename
            .as_deref()
            .unwrap_or(asset.title.as_str());
        let disk_path = vault_root.join(relative_path);
        if asset.is_missing || !disk_path.is_file() {
            missing_assets.push(MissingAssetWarning {
                lesson_id: lesson.summary.id.clone(),
                lesson_title: lesson.summary.title.clone(),
                asset_group_id: None,
                asset_group_title: None,
                asset_id: asset.id.clone(),
                filename: filename.to_string(),
            });
            continue;
        }

        let safe_name = resolve_unique_asset_name(filename, &mut used_entry_names);
        let entry_path = format!("{folder_path}/{safe_name}");
        zip.start_file(entry_path, options)?;
        let mut asset_file = File::open(&disk_path)?;
        io::copy(&mut asset_file, zip)?;
        *exported_asset_count += 1;
    }

    for group in &lesson.asset_groups {
        let group_folder = resolve_unique_subfolder_name(&group.title, &mut used_entry_names);
        let mut used_group_entry_names = HashSet::new();
        let mut wrote_group_entry = false;

        if !group.notes_markdown.trim().is_empty() {
            used_group_entry_names.insert(GROUP_NOTES_FILENAME.to_lowercase());
            let group_notes_text = build_group_notes(group);
            zip.start_file(
                format!("{folder_path}/{group_folder}/{GROUP_NOTES_FILENAME}"),
                options,
            )?;
            zip.write_all(group_notes_text.as_bytes())?;
            wrote_group_entry = true;
        }

        for asset in &group.assets {
            if asset.kind == AssetKind::Text {
                continue;
            }
            let Some(ref relative_path) = asset.relative_path else {
                continue;
            };
            let filename = asset
                .filename
                .as_deref()
                .unwrap_or(asset.title.as_str());
            let disk_path = vault_root.join(relative_path);
            if asset.is_missing || !disk_path.is_file() {
                missing_assets.push(MissingAssetWarning {
                    lesson_id: lesson.summary.id.clone(),
                    lesson_title: lesson.summary.title.clone(),
                    asset_group_id: Some(group.id.clone()),
                    asset_group_title: Some(group.title.clone()),
                    asset_id: asset.id.clone(),
                    filename: filename.to_string(),
                });
                continue;
            }

            let safe_name = resolve_unique_asset_name(filename, &mut used_group_entry_names);
            let entry_path = format!("{folder_path}/{group_folder}/{safe_name}");
            zip.start_file(entry_path, options)?;
            let mut asset_file = File::open(&disk_path)?;
            io::copy(&mut asset_file, zip)?;
            *exported_asset_count += 1;
            wrote_group_entry = true;
        }

        if !wrote_group_entry {
            zip.add_directory(format!("{folder_path}/{group_folder}/"), options)?;
        }
    }

    Ok(())
}

impl Vault {
    pub fn estimate_bundle_size(
        &self,
        lesson_ids: &[String],
    ) -> Result<BundleSizeEstimate, VaultError> {
        let lessons = self.get_lessons_batch(lesson_ids, false)?;
        Ok(estimate_bundle_size_for_lessons(&lessons))
    }

    pub fn export_bundle_to_dir(
        &self,
        lesson_ids: &[String],
        output_dir: &Path,
        date_str: &str,
    ) -> Result<BundleExportResult, VaultError> {
        let lessons = self.get_lessons_batch(lesson_ids, false)?;

        if lessons.is_empty() {
            return Err(VaultError::EmptyBundle);
        }

        let theme_names: HashMap<String, String> = self
            .list_themes()?
            .into_iter()
            .map(|t| (t.id, t.name))
            .collect();

        fs::create_dir_all(output_dir)?;
        let (zip_path, zip_filename) = resolve_unique_zip_path(output_dir, date_str);

        let write_result: Result<(usize, Vec<MissingAssetWarning>), VaultError> = (|| {
            let file = File::create(&zip_path)?;
            let mut zip = ZipWriter::new(file);
            let options = SimpleFileOptions::default()
                .compression_method(CompressionMethod::Deflated)
                .unix_permissions(0o644);

            // 1. Root weekly Prop checklist
            let checklist_text = build_weekly_prop_checklist(&lessons, date_str);
            zip.start_file(WEEKLY_CHECKLIST_FILENAME, options)?;
            zip.write_all(checklist_text.as_bytes())?;

            let mut used_folder_titles = HashSet::new();
            let mut exported_asset_count: usize = 0;
            let mut missing_assets = Vec::new();

            // 2. Numbered per-Lesson folders
            for (idx, lesson) in lessons.iter().enumerate() {
                let base_title = sanitize_folder_title(&lesson.summary.title);
                let mut unique_title = base_title.clone();
                let mut suffix: usize = 2;
                while !used_folder_titles.insert(unique_title.to_lowercase()) {
                    unique_title = format!("{base_title}_{suffix}");
                    suffix += 1;
                }
                let folder_name = format!("{:02}_{unique_title}", idx + 1);
                write_lesson_folder_to_zip(
                    &self.root,
                    &mut zip,
                    options,
                    &folder_name,
                    lesson,
                    &theme_names,
                    &mut exported_asset_count,
                    &mut missing_assets,
                )?;
            }

            zip.finish()?;
            Ok((exported_asset_count, missing_assets))
        })();

        match write_result {
            Ok((asset_count, missing_assets)) => {
                let total_bytes = fs::metadata(&zip_path)?.len();
                Ok(BundleExportResult {
                    zip_path: zip_path.to_string_lossy().into_owned(),
                    zip_filename,
                    total_bytes,
                    lesson_count: lessons.len(),
                    asset_count,
                    missing_assets,
                })
            }
            Err(err) => {
                let _ = fs::remove_file(&zip_path);
                Err(err)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vault::{
        CreateAssetGroupInput, CreateLessonInput, CreateTextAssetInput, CreateThemeInput,
        ImportFileAssetsInput, UpdateAssetGroupInput, UpdateLessonInput,
    };
    use crate::vault::assets::import_lesson_files;
    use std::io::Read;
    use tempfile::TempDir;
    use zip::ZipArchive;

    fn read_zip_entries(zip_path: &Path) -> std::collections::BTreeMap<String, Vec<u8>> {
        let file = std::fs::File::open(zip_path).expect("open zip");
        let mut archive = ZipArchive::new(file).expect("parse zip");
        let mut entries = std::collections::BTreeMap::new();
        for i in 0..archive.len() {
            let mut entry = archive.by_index(i).expect("zip entry");
            if entry.is_dir() {
                continue;
            }
            let mut buf = Vec::new();
            entry.read_to_end(&mut buf).expect("read entry bytes");
            entries.insert(entry.name().to_string(), buf);
        }
        entries
    }

    fn read_zip_entry_names_in_order(zip_path: &Path) -> Vec<String> {
        let file = std::fs::File::open(zip_path).expect("open zip");
        let mut archive = ZipArchive::new(file).expect("parse zip");
        let mut names = Vec::new();
        for i in 0..archive.len() {
            let entry = archive.by_index(i).expect("zip entry");
            if entry.is_dir() {
                continue;
            }
            names.push(entry.name().to_string());
        }
        names
    }

    fn assert_strict_crlf(text: &str) {
        let without_crlf = text.replace("\r\n", "");
        assert!(
            !without_crlf.contains('\n'),
            "found bare LF in text:\n{text:?}"
        );
        assert!(
            !without_crlf.contains('\r'),
            "found bare CR in text:\n{text:?}"
        );
        assert!(
            text.contains("\r\n"),
            "expected CRLF line endings in text:\n{text:?}"
        );
    }

    #[test]
    fn estimate_bundle_size_sums_on_disk_assets_and_reports_missing_files() {
        let dir = TempDir::new().expect("temp dir");
        let vault_root = dir.path().join("EstimateVault");
        let mut vault = Vault::create(&vault_root).expect("create vault");

        let lesson_a = vault
            .create_lesson(CreateLessonInput {
                title: "Rainy Day".to_string(),
                theme_ids: vec![],
            })
            .expect("create lesson a");
        let lesson_b = vault
            .create_lesson(CreateLessonInput {
                title: "Sunny Day".to_string(),
                theme_ids: vec![],
            })
            .expect("create lesson b");

        let src_dir = dir.path().join("src");
        std::fs::create_dir_all(&src_dir).expect("create src dir");
        let file1 = src_dir.join("sheet.pdf");
        let file2 = src_dir.join("song.mp3");
        let file3 = src_dir.join("missing.png");
        std::fs::write(&file1, vec![b'a'; 1_500]).expect("write file1");
        std::fs::write(&file2, vec![b'b'; 2_500]).expect("write file2");
        std::fs::write(&file3, vec![b'c'; 800]).expect("write file3");

        import_lesson_files(&mut vault, &lesson_a.summary.id, &[file1, file2]).expect("import a");
        let imported_b =
            import_lesson_files(&mut vault, &lesson_b.summary.id, &[file3]).expect("import b");

        // Externally delete lesson_b's asset from disk
        let missing_disk_path = vault
            .root()
            .join(imported_b.assets[0].relative_path.as_deref().unwrap());
        std::fs::remove_file(&missing_disk_path).expect("remove missing asset");

        // Empty queue -> 0 bytes
        let empty = vault.estimate_bundle_size(&[]).expect("estimate empty");
        assert_eq!(empty.total_bytes, 0);
        assert_eq!(empty.asset_count, 0);
        assert!(empty.missing_assets.is_empty());

        let estimate = vault
            .estimate_bundle_size(&[lesson_a.summary.id.clone(), lesson_b.summary.id.clone()])
            .expect("estimate bundle");

        assert_eq!(estimate.asset_count, 2);
        // Must include the 4,000 bytes of present assets plus nominal text file overhead
        assert!(estimate.total_bytes >= 4_000);
        assert_eq!(estimate.missing_assets.len(), 1);
        assert_eq!(estimate.missing_assets[0].lesson_id, lesson_b.summary.id);
        assert_eq!(estimate.missing_assets[0].lesson_title, "Sunny Day");
        assert_eq!(estimate.missing_assets[0].filename, "missing.png");
    }

    #[test]
    fn export_bundle_generates_clean_crlf_zip_preserving_queue_order_with_no_clutter() {
        let dir = TempDir::new().expect("temp dir");
        let vault_root = dir.path().join("ExportVault");
        let out_dir = dir.path().join("Downloads");
        let mut vault = Vault::create(&vault_root).expect("create vault");

        let senses = vault
            .create_theme(CreateThemeInput {
                name: "The Senses".to_string(),
                icon: "ear".to_string(),
                color: "amber".to_string(),
            })
            .expect("create senses");
        let music = vault
            .create_theme(CreateThemeInput {
                name: "Music".to_string(),
                icon: "music".to_string(),
                color: "violet".to_string(),
            })
            .expect("create music");

        let lesson1 = vault
            .create_lesson(CreateLessonInput {
                title: "Sound Matching".to_string(),
                theme_ids: vec![senses.id.clone(), music.id.clone()],
            })
            .expect("create lesson 1");
        vault
            .update_lesson(UpdateLessonInput {
                id: lesson1.summary.id.clone(),
                title: None,
                aims_markdown: Some("# Aims\n\n- Listen closely\n- Match **sounds**".to_string()),
            })
            .expect("update lesson 1");
        vault
            .attach_tag_to_lesson(&lesson1.summary.id, "Songs/Tambourins")
            .expect("attach tag 1");
        vault
            .add_prop(&lesson1.summary.id, "Tambourine")
            .expect("add prop 1");
        vault
            .add_prop(&lesson1.summary.id, "Blindfolds")
            .expect("add prop 2");

        let lesson2 = vault
            .create_lesson(CreateLessonInput {
                title: "Story Circle".to_string(),
                theme_ids: vec![],
            })
            .expect("create lesson 2");
        vault
            .update_lesson(UpdateLessonInput {
                id: lesson2.summary.id.clone(),
                title: None,
                aims_markdown: Some("Read aloud together.".to_string()),
            })
            .expect("update lesson 2");

        let src_dir = dir.path().join("src");
        std::fs::create_dir_all(&src_dir).expect("create src dir");
        let pdf = src_dir.join("worksheet.pdf");
        let mp3 = src_dir.join("chimes.mp3");
        std::fs::write(&pdf, b"%PDF-1.4 sample worksheet").expect("write pdf");
        std::fs::write(&mp3, b"ID3 audio bytes").expect("write mp3");
        import_lesson_files(&mut vault, &lesson1.summary.id, &[pdf, mp3]).expect("import assets");

        // Export with lesson2 FIRST, then lesson1 to verify queue order is preserved
        let result = vault
            .export_bundle_to_dir(
                &[lesson2.summary.id.clone(), lesson1.summary.id.clone()],
                &out_dir,
                "2026-11-30",
            )
            .expect("export bundle");

        assert_eq!(result.zip_filename, "Week_Prep_2026-11-30.zip");
        assert_eq!(result.lesson_count, 2);
        assert_eq!(result.asset_count, 2);
        assert!(result.missing_assets.is_empty());
        assert!(result.total_bytes > 0);
        let zip_path = PathBuf::from(&result.zip_path);
        assert!(zip_path.is_file());

        let entries = read_zip_entries(&zip_path);
        let names: Vec<&String> = entries.keys().collect();

        // Zero HTML files, zero macOS metadata
        for name in &names {
            let lower = name.to_lowercase();
            assert!(!lower.ends_with(".html") && !lower.ends_with(".htm"));
            assert!(!lower.contains("__macosx"));
            assert!(!lower.contains(".ds_store"));
        }

        // Exact expected structure in queue order
        assert!(entries.contains_key("00_Weekly_Prop_Checklist.txt"));
        assert!(entries.contains_key("01_Story_Circle/00_Lesson_Notes.txt"));
        assert!(entries.contains_key("02_Sound_Matching/00_Lesson_Notes.txt"));
        assert_eq!(
            entries.get("02_Sound_Matching/worksheet.pdf").map(Vec::as_slice),
            Some(b"%PDF-1.4 sample worksheet".as_slice())
        );
        assert_eq!(
            entries.get("02_Sound_Matching/chimes.mp3").map(Vec::as_slice),
            Some(b"ID3 audio bytes".as_slice())
        );

        // Checklist is UTF-8 CRLF and lists queue order with checkboxes & no-prop note
        let checklist =
            String::from_utf8(entries["00_Weekly_Prop_Checklist.txt"].clone()).expect("utf8");
        assert_strict_crlf(&checklist);
        let idx_story = checklist.find("01. Story Circle").expect("01 Story Circle");
        let idx_sound = checklist
            .find("02. Sound Matching")
            .expect("02 Sound Matching");
        assert!(idx_story < idx_sound);
        assert!(checklist.contains("No physical Props"));
        assert!(checklist.contains("[ ] Tambourine"));
        assert!(checklist.contains("[ ] Blindfolds"));

        // Lesson notes are UTF-8 CRLF with title, Themes, Tags, Markdown aims/notes, Props
        let notes = String::from_utf8(entries["02_Sound_Matching/00_Lesson_Notes.txt"].clone())
            .expect("utf8 notes");
        assert_strict_crlf(&notes);
        assert!(notes.contains("Sound Matching"));
        assert!(notes.contains("The Senses"));
        assert!(notes.contains("Music"));
        assert!(notes.contains("Songs/Tambourins"));
        assert!(notes.contains("# Aims\r\n\r\n- Listen closely\r\n- Match **sounds**"));
        assert!(notes.contains("Tambourine"));
        assert!(notes.contains("Blindfolds"));
    }

    #[test]
    fn export_bundle_sanitizes_hostile_windows_names_and_deduplicates_collisions() {
        let dir = TempDir::new().expect("temp dir");
        let vault_root = dir.path().join("SanitizeVault");
        let out_dir = dir.path().join("Downloads");
        let mut vault = Vault::create(&vault_root).expect("create vault");

        // Hostile titles: forbidden chars, control chars, trailing dots/spaces, Windows reserved device name, and duplicates
        let l1 = vault
            .create_lesson(CreateLessonInput {
                title: "CON".to_string(),
                theme_ids: vec![],
            })
            .expect("create l1");
        let l2 = vault
            .create_lesson(CreateLessonInput {
                title: "A<B>C:D\"E/F\\G|H?I*\x01...  ".to_string(),
                theme_ids: vec![],
            })
            .expect("create l2");
        let l3 = vault
            .create_lesson(CreateLessonInput {
                title: "Craft: Day?".to_string(),
                theme_ids: vec![],
            })
            .expect("create l3");
        let l4 = vault
            .create_lesson(CreateLessonInput {
                title: "Craft/Day*".to_string(),
                theme_ids: vec![],
            })
            .expect("create l4");

        // Create assets with Windows-hostile names (aux.txt, a:b.pdf, a?b.pdf, 00_Lesson_Notes.txt)
        let src_dir = dir.path().join("src");
        std::fs::create_dir_all(&src_dir).expect("create src dir");
        let f_reserved = src_dir.join("aux.txt");
        let f_collide1 = src_dir.join("a:b.pdf");
        let f_collide2 = src_dir.join("a?b.pdf");
        let f_notes_collision = src_dir.join("00_Lesson_Notes.txt");
        std::fs::write(&f_reserved, b"reserved").expect("write reserved");
        std::fs::write(&f_collide1, b"pdf1").expect("write pdf1");
        std::fs::write(&f_collide2, b"pdf2").expect("write pdf2");
        std::fs::write(&f_notes_collision, b"user notes file").expect("write user notes");

        import_lesson_files(
            &mut vault,
            &l1.summary.id,
            &[f_reserved, f_collide1, f_collide2, f_notes_collision],
        )
        .expect("import hostile assets");

        let result = vault
            .export_bundle_to_dir(
                &[
                    l1.summary.id.clone(),
                    l2.summary.id.clone(),
                    l3.summary.id.clone(),
                    l4.summary.id.clone(),
                ],
                &out_dir,
                "2026-11-30",
            )
            .expect("export hostile bundle");

        let entries = read_zip_entries(Path::new(&result.zip_path));

        // Verify every single zip entry segment is Windows-safe
        let forbidden = ['<', '>', ':', '"', '\\', '|', '?', '*'];
        let reserved = [
            "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7",
            "COM8", "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
        ];
        for path in entries.keys() {
            for segment in path.split('/') {
                assert!(!segment.is_empty(), "empty segment in {path}");
                assert!(
                    !segment.ends_with('.') && !segment.ends_with(' '),
                    "trailing dot/space in {path}"
                );
                assert!(
                    !segment.chars().any(|c| forbidden.contains(&c) || (c as u32) < 0x20),
                    "forbidden or control char in {path}"
                );
                let stem = segment.split('.').next().unwrap_or(segment).to_uppercase();
                assert!(
                    !reserved.contains(&stem.as_str()),
                    "Windows reserved device name in {path}"
                );
            }
        }

        // Verify all 4 assets + 00_Lesson_Notes.txt exist under l1's folder without overwriting each other
        let l1_entries: Vec<&String> = entries
            .keys()
            .filter(|k| k.starts_with("01_"))
            .collect();
        assert_eq!(l1_entries.len(), 5, "expected notes + 4 assets, got {l1_entries:?}");

        // Verify l3 and l4 got deduplicated folder title suffixes
        let l3_folder = entries
            .keys()
            .find(|k| k.starts_with("03_"))
            .expect("03 folder")
            .split('/')
            .next()
            .unwrap();
        let l4_folder = entries
            .keys()
            .find(|k| k.starts_with("04_"))
            .expect("04 folder")
            .split('/')
            .next()
            .unwrap();
        assert_ne!(&l3_folder[3..], &l4_folder[3..]);
    }

    #[test]
    fn export_bundle_auto_increments_duplicate_same_day_filenames_and_warns_on_missing_assets() {
        let dir = TempDir::new().expect("temp dir");
        let vault_root = dir.path().join("DupVault");
        let out_dir = dir.path().join("Downloads");
        let mut vault = Vault::create(&vault_root).expect("create vault");

        let lesson = vault
            .create_lesson(CreateLessonInput {
                title: "Weather Song".to_string(),
                theme_ids: vec![],
            })
            .expect("create lesson");

        let src_dir = dir.path().join("src");
        std::fs::create_dir_all(&src_dir).expect("create src dir");
        let present = src_dir.join("present.pdf");
        let missing = src_dir.join("gone.png");
        std::fs::write(&present, b"still here").expect("write present");
        std::fs::write(&missing, b"will be deleted").expect("write missing");

        let imported =
            import_lesson_files(&mut vault, &lesson.summary.id, &[present, missing])
                .expect("import");
        // Delete second asset from disk externally
        let missing_disk_path = vault
            .root()
            .join(imported.assets[1].relative_path.as_deref().unwrap());
        std::fs::remove_file(&missing_disk_path).expect("remove missing asset");

        // Empty bundle rejected
        let empty_err = vault
            .export_bundle_to_dir(&[], &out_dir, "2026-11-30")
            .err()
            .expect("expected empty bundle error");
        assert!(matches!(empty_err, VaultError::EmptyBundle));

        let r1 = vault
            .export_bundle_to_dir(&[lesson.summary.id.clone()], &out_dir, "2026-11-30")
            .expect("export 1");
        let r2 = vault
            .export_bundle_to_dir(&[lesson.summary.id.clone()], &out_dir, "2026-11-30")
            .expect("export 2");
        let r3 = vault
            .export_bundle_to_dir(&[lesson.summary.id.clone()], &out_dir, "2026-11-30")
            .expect("export 3");

        assert_eq!(r1.zip_filename, "Week_Prep_2026-11-30.zip");
        assert_eq!(r2.zip_filename, "Week_Prep_2026-11-30-2.zip");
        assert_eq!(r3.zip_filename, "Week_Prep_2026-11-30-3.zip");

        assert_eq!(r1.asset_count, 1);
        assert_eq!(r1.missing_assets.len(), 1);
        assert_eq!(r1.missing_assets[0].filename, "gone.png");
        assert_eq!(r1.missing_assets[0].lesson_title, "Weather Song");

        let entries = read_zip_entries(Path::new(&r1.zip_path));
        assert!(entries.contains_key("01_Weather_Song/present.pdf"));
        assert!(!entries.contains_key("01_Weather_Song/gone.png"));
    }

    #[test]
    fn estimate_bundle_size_accounts_for_text_asset_overhead_without_missing_file_warnings() {
        let dir = TempDir::new().expect("temp dir");
        let vault_root = dir.path().join("TextEstimateVault");
        let mut vault = Vault::create(&vault_root).expect("create vault");

        let lesson = vault
            .create_lesson(CreateLessonInput {
                title: "Christmas Party".to_string(),
                theme_ids: vec![],
            })
            .expect("create lesson");

        let baseline = vault
            .estimate_bundle_size(&[lesson.summary.id.clone()])
            .expect("baseline estimate");
        assert_eq!(baseline.asset_count, 0);
        assert!(baseline.missing_assets.is_empty());

        // Link a short text-only Asset -> adds nominal text overhead, never flagged missing
        vault
            .create_text_asset(CreateTextAssetInput {
                title: "Freeze Dance".to_string(),
                notes_markdown: "Play music and freeze.".to_string(),
                theme_ids: Some(vec![]),
                tag_names: vec![],
                lesson_id: Some(lesson.summary.id.clone()),
                group_id: None,
            })
            .expect("insert short text asset");

        let after_short_text = vault
            .estimate_bundle_size(&[lesson.summary.id.clone()])
            .expect("estimate after short text");
        assert_eq!(after_short_text.asset_count, 0);
        assert!(after_short_text.missing_assets.is_empty());
        assert!(
            after_short_text.total_bytes > baseline.total_bytes,
            "expected text asset to add nominal overhead (baseline={}, after={})",
            baseline.total_bytes,
            after_short_text.total_bytes
        );

        // Link a long text-only Asset (2,000 bytes) -> scales with content length
        let long_notes = "Step ".repeat(400);
        vault
            .create_text_asset(CreateTextAssetInput {
                title: "Detailed Game Rules".to_string(),
                notes_markdown: long_notes.clone(),
                theme_ids: Some(vec![]),
                tag_names: vec![],
                lesson_id: Some(lesson.summary.id.clone()),
                group_id: None,
            })
            .expect("insert long text asset");

        let after_long_text = vault
            .estimate_bundle_size(&[lesson.summary.id.clone()])
            .expect("estimate after long text");
        assert_eq!(after_long_text.asset_count, 0);
        assert!(after_long_text.missing_assets.is_empty());
        assert!(
            after_long_text.total_bytes >= after_short_text.total_bytes + long_notes.len() as u64,
            "expected long text asset bytes to be reflected in estimate"
        );

        // Add one present file Asset and one missing file Asset alongside the text Assets
        let src_dir = dir.path().join("src");
        std::fs::create_dir_all(&src_dir).expect("create src dir");
        let present = src_dir.join("cards.pdf");
        let missing = src_dir.join("missing_audio.mp3");
        std::fs::write(&present, vec![b'x'; 3_000]).expect("write present");
        std::fs::write(&missing, vec![b'y'; 1_200]).expect("write missing");

        let imported =
            import_lesson_files(&mut vault, &lesson.summary.id, &[present, missing])
                .expect("import files");
        std::fs::remove_file(
            vault
                .root()
                .join(imported.assets[1].relative_path.as_deref().unwrap()),
        )
        .expect("remove missing file");

        let final_est = vault
            .estimate_bundle_size(&[lesson.summary.id.clone()])
            .expect("final estimate");
        assert_eq!(final_est.asset_count, 1);
        assert_eq!(final_est.total_bytes, after_long_text.total_bytes + 3_000);
        assert_eq!(final_est.missing_assets.len(), 1);
        assert_eq!(final_est.missing_assets[0].filename, "missing_audio.mp3");
    }

    #[test]
    fn export_bundle_renders_text_assets_and_file_asset_notes_in_crlf_notes_sheet() {
        let dir = TempDir::new().expect("temp dir");
        let vault_root = dir.path().join("AssetNotesVault");
        let out_dir = dir.path().join("Downloads");
        let mut vault = Vault::create(&vault_root).expect("create vault");

        let lesson = vault
            .create_lesson(CreateLessonInput {
                title: "Christmas Workshop".to_string(),
                theme_ids: vec![],
            })
            .expect("create lesson");

        // 1. Linked text-only Asset with multi-line Markdown notes
        vault
            .create_text_asset(CreateTextAssetInput {
                title: "Christmas Freeze Dance".to_string(),
                notes_markdown: "1. Play holiday music.\n2. Freeze like snowmen when paused."
                    .to_string(),
                theme_ids: Some(vec![]),
                tag_names: vec![],
                lesson_id: Some(lesson.summary.id.clone()),
                group_id: None,
            })
            .expect("insert text asset");

        // 2. Linked text-only Asset with empty notes
        vault
            .create_text_asset(CreateTextAssetInput {
                title: "Quick Circle Check-in".to_string(),
                notes_markdown: String::new(),
                theme_ids: Some(vec![]),
                tag_names: vec![],
                lesson_id: Some(lesson.summary.id.clone()),
                group_id: None,
            })
            .expect("insert empty text asset");

        // 3. Linked file Asset with custom title + Markdown notes, and another unannotated file Asset
        let src_dir = dir.path().join("src");
        std::fs::create_dir_all(&src_dir).expect("create src dir");
        let craft_pdf = src_dir.join("scan_04_final_v2.pdf");
        let plain_mp3 = src_dir.join("plain_song.mp3");
        std::fs::write(&craft_pdf, b"%PDF-1.4 craft template").expect("write craft pdf");
        std::fs::write(&plain_mp3, b"ID3 jingle bells").expect("write plain mp3");

        let imported =
            import_lesson_files(&mut vault, &lesson.summary.id, &[craft_pdf, plain_mp3])
                .expect("import file assets");
        let craft_id = &imported.assets[0].id;
        let plain_id = &imported.assets[1].id;

        vault
            .conn()
            .execute(
                "UPDATE assets SET title = ?1, notes_markdown = ?2 WHERE id = ?3",
                rusqlite::params![
                    "Paper Tree Craft Template",
                    "- Print on A4 green cardstock\n- Pre-cut trunks for ages 3-4",
                    craft_id
                ],
            )
            .expect("annotate craft asset");
        vault
            .conn()
            .execute(
                "UPDATE assets SET notes_markdown = ?1 WHERE id = ?2",
                rusqlite::params!["   \n  ", plain_id],
            )
            .expect("set whitespace notes on plain asset");

        let result = vault
            .export_bundle_to_dir(&[lesson.summary.id.clone()], &out_dir, "2026-11-30")
            .expect("export bundle");

        assert_eq!(result.lesson_count, 1);
        assert_eq!(result.asset_count, 2);
        assert!(result.missing_assets.is_empty());

        let entries = read_zip_entries(Path::new(&result.zip_path));
        // Only root checklist, 00_Lesson_Notes.txt, and the 2 file Assets (no files for text Assets)
        assert_eq!(entries.len(), 4, "unexpected entries: {:?}", entries.keys().collect::<Vec<_>>());
        assert_eq!(
            entries
                .get("01_Christmas_Workshop/scan_04_final_v2.pdf")
                .map(Vec::as_slice),
            Some(b"%PDF-1.4 craft template".as_slice())
        );
        assert_eq!(
            entries
                .get("01_Christmas_Workshop/plain_song.mp3")
                .map(Vec::as_slice),
            Some(b"ID3 jingle bells".as_slice())
        );

        let notes = String::from_utf8(
            entries["01_Christmas_Workshop/00_Lesson_Notes.txt"].clone(),
        )
        .expect("utf8 notes");
        assert_strict_crlf(&notes);
        assert!(notes.contains("Assets & Activity Notes\r\n-----------------------\r\n"));
        assert!(notes.contains("Christmas Freeze Dance"));
        assert!(notes.contains("1. Play holiday music.\r\n2. Freeze like snowmen when paused."));
        assert!(notes.contains("Quick Circle Check-in\r\n(No notes)"));
        assert!(notes.contains("Paper Tree Craft Template (scan_04_final_v2.pdf)"));
        assert!(notes.contains("- Print on A4 green cardstock\r\n- Pre-cut trunks for ages 3-4"));
        assert!(
            !notes.contains("plain_song.mp3"),
            "unannotated file asset should not appear in Assets & Activity Notes:\n{notes}"
        );
    }

    #[test]
    fn export_bundle_omits_assets_and_activity_notes_when_no_text_or_annotated_assets() {
        let dir = TempDir::new().expect("temp dir");
        let vault_root = dir.path().join("CleanNotesVault");
        let out_dir = dir.path().join("Downloads");
        let mut vault = Vault::create(&vault_root).expect("create vault");

        let lesson_no_assets = vault
            .create_lesson(CreateLessonInput {
                title: "Simple Circle Time".to_string(),
                theme_ids: vec![],
            })
            .expect("create lesson 1");
        let lesson_plain_file = vault
            .create_lesson(CreateLessonInput {
                title: "Worksheet Practice".to_string(),
                theme_ids: vec![],
            })
            .expect("create lesson 2");

        let src_dir = dir.path().join("src");
        std::fs::create_dir_all(&src_dir).expect("create src dir");
        let pdf = src_dir.join("sheet.pdf");
        std::fs::write(&pdf, b"%PDF-1.4 plain").expect("write pdf");
        let imported = import_lesson_files(&mut vault, &lesson_plain_file.summary.id, &[pdf])
            .expect("import plain pdf");
        // Whitespace-only notes should still count as unannotated
        vault
            .conn()
            .execute(
                "UPDATE assets SET notes_markdown = '   \t\n  ' WHERE id = ?1",
                rusqlite::params![imported.assets[0].id],
            )
            .expect("set whitespace notes");

        let result = vault
            .export_bundle_to_dir(
                &[
                    lesson_no_assets.summary.id.clone(),
                    lesson_plain_file.summary.id.clone(),
                ],
                &out_dir,
                "2026-11-30",
            )
            .expect("export bundle");

        assert_eq!(result.lesson_count, 2);
        assert_eq!(result.asset_count, 1);
        assert!(result.missing_assets.is_empty());

        let entries = read_zip_entries(Path::new(&result.zip_path));
        let notes_1 = String::from_utf8(
            entries["01_Simple_Circle_Time/00_Lesson_Notes.txt"].clone(),
        )
        .expect("utf8 notes 1");
        let notes_2 = String::from_utf8(
            entries["02_Worksheet_Practice/00_Lesson_Notes.txt"].clone(),
        )
        .expect("utf8 notes 2");

        assert_strict_crlf(&notes_1);
        assert_strict_crlf(&notes_2);
        assert!(!notes_1.contains("Assets & Activity Notes"));
        assert!(!notes_2.contains("Assets & Activity Notes"));
        assert_eq!(
            entries
                .get("02_Worksheet_Practice/sheet.pdf")
                .map(Vec::as_slice),
            Some(b"%PDF-1.4 plain".as_slice())
        );
    }

    #[test]
    fn export_bundle_exports_shared_file_and_text_assets_into_each_lesson_folder_without_conflict()
    {
        let dir = TempDir::new().expect("temp dir");
        let vault_root = dir.path().join("SharedAssetsBundleVault");
        let out_dir = dir.path().join("Downloads");
        let mut vault = Vault::create(&vault_root).expect("create vault");

        let morning = vault
            .create_lesson(CreateLessonInput {
                title: "Morning Group".to_string(),
                theme_ids: vec![],
            })
            .expect("create morning lesson");
        let afternoon = vault
            .create_lesson(CreateLessonInput {
                title: "Afternoon Group".to_string(),
                theme_ids: vec![],
            })
            .expect("create afternoon lesson");

        // Import a file Asset into Morning Group and annotate it
        let src_dir = dir.path().join("src");
        std::fs::create_dir_all(&src_dir).expect("create src dir");
        let bingo_pdf = src_dir.join("bingo.pdf");
        std::fs::write(&bingo_pdf, b"%PDF-1.4 shared bingo board").expect("write bingo");
        let imported = import_lesson_files(&mut vault, &morning.summary.id, &[bingo_pdf])
            .expect("import bingo");
        let shared_file_id = imported.assets[0].id.clone();

        vault
            .conn()
            .execute(
                "UPDATE assets SET title = ?1, notes_markdown = ?2 WHERE id = ?3",
                rusqlite::params![
                    "Holiday Bingo",
                    "Call out vocabulary slowly for younger learners.",
                    shared_file_id
                ],
            )
            .expect("annotate shared file asset");

        // Create a text Asset linked to Morning Group
        let shared_text = vault
            .create_text_asset(CreateTextAssetInput {
                title: "Snowman Freeze Dance".to_string(),
                notes_markdown: "Pause the song every 15 seconds.".to_string(),
                theme_ids: Some(vec![]),
                tag_names: vec![],
                lesson_id: Some(morning.summary.id.clone()),
                group_id: None,
            })
            .expect("insert shared text asset");

        // Link BOTH shared Assets to Afternoon Group as well
        vault
            .link_assets_to_lesson(
                &afternoon.summary.id,
                &[shared_file_id.to_string(), shared_text.id.clone()],
            )
            .expect("link shared assets to afternoon lesson");

        // Estimate accounts for both Lessons cleanly with zero missing files
        let estimate = vault
            .estimate_bundle_size(&[morning.summary.id.clone(), afternoon.summary.id.clone()])
            .expect("estimate shared bundle");
        assert_eq!(estimate.asset_count, 2);
        assert!(estimate.missing_assets.is_empty());

        // Export ZIP: each Lesson's numbered folder gets its own copy of bingo.pdf and both notes
        let result = vault
            .export_bundle_to_dir(
                &[morning.summary.id.clone(), afternoon.summary.id.clone()],
                &out_dir,
                "2026-11-30",
            )
            .expect("export shared bundle");

        assert_eq!(result.lesson_count, 2);
        assert_eq!(result.asset_count, 2);
        assert!(result.missing_assets.is_empty());

        let entries = read_zip_entries(Path::new(&result.zip_path));
        assert_eq!(
            entries.get("01_Morning_Group/bingo.pdf").map(Vec::as_slice),
            Some(b"%PDF-1.4 shared bingo board".as_slice())
        );
        assert_eq!(
            entries
                .get("02_Afternoon_Group/bingo.pdf")
                .map(Vec::as_slice),
            Some(b"%PDF-1.4 shared bingo board".as_slice())
        );

        for folder in ["01_Morning_Group", "02_Afternoon_Group"] {
            let notes = String::from_utf8(
                entries[&format!("{folder}/00_Lesson_Notes.txt")].clone(),
            )
            .expect("utf8 notes");
            assert_strict_crlf(&notes);
            assert!(notes.contains("Assets & Activity Notes\r\n-----------------------\r\n"));
            assert!(notes.contains("Holiday Bingo (bingo.pdf)"));
            assert!(notes.contains("Call out vocabulary slowly for younger learners."));
            assert!(notes.contains("Snowman Freeze Dance"));
            assert!(notes.contains("Pause the song every 15 seconds."));
        }
    }

    #[test]
    fn estimate_bundle_size_includes_linked_asset_groups_deduplicates_sparse_files_and_reports_group_missing_context()
    {
        let dir = TempDir::new().expect("temp dir");
        let vault_root = dir.path().join("GroupEstimateVault");
        let mut vault = Vault::create(&vault_root).expect("create vault");

        let lesson = vault
            .create_lesson(CreateLessonInput {
                title: "Winter Craft".to_string(),
                theme_ids: vec![],
            })
            .expect("create lesson");

        // Create files: one direct, two in group (one sparse 110 MB, one missing), plus a text member
        let src_dir = dir.path().join("src");
        std::fs::create_dir_all(&src_dir).expect("create src dir");
        let direct_pdf = src_dir.join("direct.pdf");
        let hat_pdf = src_dir.join("hat.pdf");
        let missing_png = src_dir.join("missing_scarf.png");
        let large_mp4 = src_dir.join("craft_video.mp4");
        std::fs::write(&direct_pdf, vec![b'd'; 2_000]).expect("write direct");
        std::fs::write(&hat_pdf, vec![b'h'; 3_500]).expect("write hat");
        std::fs::write(&missing_png, vec![b'm'; 900]).expect("write missing");

        // Sparse 110 MB file inside the group to verify WeChat amber tier sizing
        let sparse_size: u64 = 110 * 1024 * 1024;
        let sparse_file = std::fs::File::create(&large_mp4).expect("create sparse");
        sparse_file.set_len(sparse_size).expect("set sparse len");

        // Import direct asset into lesson
        import_lesson_files(&mut vault, &lesson.summary.id, &[direct_pdf]).expect("import direct");

        // Import standalone assets to group
        let imported_members = vault
            .import_file_assets(ImportFileAssetsInput {
                source_paths: vec![
                    hat_pdf.to_string_lossy().into_owned(),
                    missing_png.to_string_lossy().into_owned(),
                    large_mp4.to_string_lossy().into_owned(),
                ],
                theme_ids: vec![],
                tag_names: vec![],
                lesson_id: None,
                group_id: None,
                move_originals: false,
            })
            .expect("import group members");

        let text_member = vault
            .create_text_asset(CreateTextAssetInput {
                title: "Glue Tips".to_string(),
                notes_markdown: "Use glue sticks for toddlers.".to_string(),
                theme_ids: Some(vec![]),
                tag_names: vec![],
                lesson_id: None,
                group_id: None,
            })
            .expect("create text member");

        let group = vault
            .create_asset_group(CreateAssetGroupInput {
                title: Some("Snowman Craft".to_string()),
                asset_ids: vec![
                    imported_members.assets[0].id.clone(),
                    imported_members.assets[1].id.clone(),
                    imported_members.assets[2].id.clone(),
                    text_member.id.clone(),
                ],
                theme_ids: vec![],
                tag_names: vec![],
            })
            .expect("create group");

        // Delete missing_scarf.png from disk externally
        let missing_disk_path = vault
            .root()
            .join(imported_members.assets[1].relative_path.as_deref().unwrap());
        std::fs::remove_file(&missing_disk_path).expect("remove missing member");

        // Link group to lesson
        vault
            .link_asset_groups_to_lesson(&lesson.summary.id, &[group.id.clone()])
            .expect("link group to lesson");

        // Also simulate defensive edge case: insert a duplicate direct lesson_assets row for hat_pdf
        vault
            .conn()
            .execute(
                "INSERT OR IGNORE INTO lesson_assets (lesson_id, asset_id, sort_order, created_at) VALUES (?1, ?2, 99, '2026-01-01T00:00:00Z')",
                rusqlite::params![lesson.summary.id, imported_members.assets[0].id],
            )
            .expect("insert redundant direct link");

        let est_before_notes = vault
            .estimate_bundle_size(&[lesson.summary.id.clone()])
            .expect("estimate before group notes");

        // Count: direct.pdf (1) + hat.pdf (1, NOT double-counted) + craft_video.mp4 (1) = 3 present files
        // missing_scarf.png is missing; Glue Tips is text (never flagged missing)
        assert_eq!(est_before_notes.asset_count, 3);
        assert!(
            est_before_notes.total_bytes >= 2_000 + 3_500 + sparse_size,
            "expected >= {} bytes, got {}",
            2_000 + 3_500 + sparse_size,
            est_before_notes.total_bytes
        );
        // Should not have double-counted hat.pdf (3_500 bytes)
        assert!(
            est_before_notes.total_bytes < 2_000 + 3_500 + sparse_size + 5_000,
            "hat.pdf appears to have been double-counted: {}",
            est_before_notes.total_bytes
        );
        assert_eq!(est_before_notes.missing_assets.len(), 1);
        assert_eq!(
            est_before_notes.missing_assets[0],
            MissingAssetWarning {
                lesson_id: lesson.summary.id.clone(),
                lesson_title: "Winter Craft".to_string(),
                asset_group_id: Some(group.id.clone()),
                asset_group_title: Some("Snowman Craft".to_string()),
                asset_id: imported_members.assets[1].id.clone(),
                filename: "missing_scarf.png".to_string(),
            }
        );

        // Adding non-empty group Markdown notes increases estimated bytes by nominal/content overhead
        let long_group_notes = "Pre-cut white circles before class. ".repeat(40);
        vault
            .update_asset_group(UpdateAssetGroupInput {
                id: group.id.clone(),
                title: None,
                notes_markdown: Some(long_group_notes.clone()),
            })
            .expect("update group notes");

        let est_after_notes = vault
            .estimate_bundle_size(&[lesson.summary.id.clone()])
            .expect("estimate after group notes");
        assert!(
            est_after_notes.total_bytes >= est_before_notes.total_bytes + long_group_notes.len() as u64,
            "expected group notes bytes to increase estimate (before={}, after={})",
            est_before_notes.total_bytes,
            est_after_notes.total_bytes
        );
    }

    #[test]
    fn export_bundle_writes_asset_group_subfolders_in_member_order_with_group_and_lesson_notes() {
        let dir = TempDir::new().expect("temp dir");
        let vault_root = dir.path().join("GroupExportVault");
        let out_dir = dir.path().join("Downloads");
        let mut vault = Vault::create(&vault_root).expect("create vault");

        let lesson = vault
            .create_lesson(CreateLessonInput {
                title: "Winter Craft".to_string(),
                theme_ids: vec![],
            })
            .expect("create lesson");

        let src_dir = dir.path().join("src");
        std::fs::create_dir_all(&src_dir).expect("create src dir");
        let body_pdf = src_dir.join("body_template.pdf");
        let example_png = src_dir.join("example.png");
        let missing_hat = src_dir.join("missing_hat.pdf");
        let song_mp3 = src_dir.join("song.mp3");
        std::fs::write(&body_pdf, b"%PDF-1.4 snowman body").expect("write body");
        std::fs::write(&example_png, b"PNG snowman photo").expect("write example");
        std::fs::write(&missing_hat, b"%PDF-1.4 missing hat").expect("write missing hat");
        std::fs::write(&song_mp3, b"ID3 winter song").expect("write song");

        let imported_a = vault
            .import_file_assets(ImportFileAssetsInput {
                source_paths: vec![
                    body_pdf.to_string_lossy().into_owned(),
                    example_png.to_string_lossy().into_owned(),
                    missing_hat.to_string_lossy().into_owned(),
                ],
                theme_ids: vec![],
                tag_names: vec![],
                lesson_id: None,
                group_id: None,
                move_originals: false,
            })
            .expect("import group A files");

        // Annotate body_template.pdf with custom title and notes
        vault
            .conn()
            .execute(
                "UPDATE assets SET title = ?1, notes_markdown = ?2 WHERE id = ?3",
                rusqlite::params![
                    "Body Template",
                    "Print 2 copies on white cardstock.",
                    imported_a.assets[0].id
                ],
            )
            .expect("annotate body_template");

        let tips_text = vault
            .create_text_asset(CreateTextAssetInput {
                title: "Assembly Tips".to_string(),
                notes_markdown: "1. Glue large circle first.\n2. Add scarf last.".to_string(),
                theme_ids: Some(vec![]),
                tag_names: vec![],
                lesson_id: None,
                group_id: None,
            })
            .expect("create tips text");

        let group_a = vault
            .create_asset_group(CreateAssetGroupInput {
                title: Some("Snowman Craft".to_string()),
                asset_ids: vec![
                    imported_a.assets[0].id.clone(),
                    imported_a.assets[1].id.clone(),
                    imported_a.assets[2].id.clone(),
                    tips_text.id.clone(),
                ],
                theme_ids: vec![],
                tag_names: vec![],
            })
            .expect("create group A");

        // Reorder so example.png comes BEFORE body_template.pdf
        vault
            .reorder_asset_group_members(
                &group_a.id,
                &[
                    imported_a.assets[1].id.clone(),
                    imported_a.assets[0].id.clone(),
                    imported_a.assets[2].id.clone(),
                    tips_text.id.clone(),
                ],
            )
            .expect("reorder group A");

        vault
            .update_asset_group(UpdateAssetGroupInput {
                id: group_a.id.clone(),
                title: None,
                notes_markdown: Some("Pre-cut templates.\nSet out glue sticks.".to_string()),
            })
            .expect("set group A notes");

        // Externally remove missing_hat.pdf from disk
        std::fs::remove_file(
            vault
                .root()
                .join(imported_a.assets[2].relative_path.as_deref().unwrap()),
        )
        .expect("remove missing hat");

        // Group B: whitespace-only group notes (so no 00_Group_Notes.txt), 1 unannotated file, 1 text member
        let imported_b = vault
            .import_file_assets(ImportFileAssetsInput {
                source_paths: vec![song_mp3.to_string_lossy().into_owned()],
                theme_ids: vec![],
                tag_names: vec![],
                lesson_id: None,
                group_id: None,
                move_originals: false,
            })
            .expect("import group B files");
        let lyrics_text = vault
            .create_text_asset(CreateTextAssetInput {
                title: "Lyrics".to_string(),
                notes_markdown: "Frosty the Snowman...".to_string(),
                theme_ids: Some(vec![]),
                tag_names: vec![],
                lesson_id: None,
                group_id: None,
            })
            .expect("create lyrics text");
        let group_b = vault
            .create_asset_group(CreateAssetGroupInput {
                title: Some("Quick Song Pack".to_string()),
                asset_ids: vec![imported_b.assets[0].id.clone(), lyrics_text.id.clone()],
                theme_ids: vec![],
                tag_names: vec![],
            })
            .expect("create group B");
        vault
            .update_asset_group(UpdateAssetGroupInput {
                id: group_b.id.clone(),
                title: None,
                notes_markdown: Some("   \n  ".to_string()),
            })
            .expect("set whitespace notes on group B");

        vault
            .link_asset_groups_to_lesson(&lesson.summary.id, &[group_a.id.clone(), group_b.id.clone()])
            .expect("link groups to lesson");

        let result = vault
            .export_bundle_to_dir(&[lesson.summary.id.clone()], &out_dir, "2026-11-30")
            .expect("export bundle");

        assert_eq!(result.lesson_count, 1);
        assert_eq!(result.asset_count, 3);
        assert_eq!(result.missing_assets.len(), 1);
        assert_eq!(
            result.missing_assets[0],
            MissingAssetWarning {
                lesson_id: lesson.summary.id.clone(),
                lesson_title: "Winter Craft".to_string(),
                asset_group_id: Some(group_a.id.clone()),
                asset_group_title: Some("Snowman Craft".to_string()),
                asset_id: imported_a.assets[2].id.clone(),
                filename: "missing_hat.pdf".to_string(),
            }
        );

        let zip_path = Path::new(&result.zip_path);
        let ordered_names = read_zip_entry_names_in_order(zip_path);
        let entries = read_zip_entries(zip_path);

        // Verify subfolder file paths and member order
        let idx_example = ordered_names
            .iter()
            .position(|n| n == "01_Winter_Craft/Snowman_Craft/example.png")
            .expect("example.png in Snowman_Craft subfolder");
        let idx_body = ordered_names
            .iter()
            .position(|n| n == "01_Winter_Craft/Snowman_Craft/body_template.pdf")
            .expect("body_template.pdf in Snowman_Craft subfolder");
        assert!(
            idx_example < idx_body,
            "expected example.png before body_template.pdf in member order, got {ordered_names:?}"
        );

        assert_eq!(
            entries
                .get("01_Winter_Craft/Snowman_Craft/example.png")
                .map(Vec::as_slice),
            Some(b"PNG snowman photo".as_slice())
        );
        assert_eq!(
            entries
                .get("01_Winter_Craft/Snowman_Craft/body_template.pdf")
                .map(Vec::as_slice),
            Some(b"%PDF-1.4 snowman body".as_slice())
        );
        assert_eq!(
            entries
                .get("01_Winter_Craft/Quick_Song_Pack/song.mp3")
                .map(Vec::as_slice),
            Some(b"ID3 winter song".as_slice())
        );
        assert!(
            !entries.contains_key("01_Winter_Craft/Snowman_Craft/missing_hat.pdf"),
            "missing file should not be written"
        );
        assert!(
            !entries.contains_key("01_Winter_Craft/Quick_Song_Pack/00_Group_Notes.txt"),
            "group with whitespace-only notes should not write 00_Group_Notes.txt"
        );

        // Verify 00_Group_Notes.txt (CRLF)
        let group_notes = String::from_utf8(
            entries["01_Winter_Craft/Snowman_Craft/00_Group_Notes.txt"].clone(),
        )
        .expect("utf8 group notes");
        assert_strict_crlf(&group_notes);
        assert!(group_notes.contains("Asset Group: Snowman Craft"));
        assert!(group_notes.contains("Pre-cut templates.\r\nSet out glue sticks."));

        // Verify 00_Lesson_Notes.txt (CRLF) includes group headings, group notes, text & annotated members
        let lesson_notes = String::from_utf8(
            entries["01_Winter_Craft/00_Lesson_Notes.txt"].clone(),
        )
        .expect("utf8 lesson notes");
        assert_strict_crlf(&lesson_notes);
        assert!(lesson_notes.contains("Assets & Activity Notes\r\n-----------------------\r\n"));
        assert!(lesson_notes.contains("## Asset Group: Snowman Craft"));
        assert!(lesson_notes.contains("Pre-cut templates.\r\nSet out glue sticks."));
        assert!(lesson_notes.contains("### Body Template (body_template.pdf)"));
        assert!(lesson_notes.contains("Print 2 copies on white cardstock."));
        assert!(lesson_notes.contains("### Assembly Tips"));
        assert!(lesson_notes.contains("1. Glue large circle first.\r\n2. Add scarf last."));
        assert!(lesson_notes.contains("## Asset Group: Quick Song Pack"));
        assert!(lesson_notes.contains("### Lyrics"));
        assert!(lesson_notes.contains("Frosty the Snowman..."));
        assert!(
            !lesson_notes.contains("example.png"),
            "unannotated member should not clutter lesson notes:\n{lesson_notes}"
        );
        assert!(
            !lesson_notes.contains("song.mp3"),
            "unannotated member should not clutter lesson notes:\n{lesson_notes}"
        );
    }

    #[test]
    fn export_bundle_resolves_asset_group_subfolder_name_collisions_and_hostile_names() {
        let dir = TempDir::new().expect("temp dir");
        let vault_root = dir.path().join("GroupCollisionVault");
        let out_dir = dir.path().join("Downloads");
        let mut vault = Vault::create(&vault_root).expect("create vault");

        let lesson = vault
            .create_lesson(CreateLessonInput {
                title: "Collision Test".to_string(),
                theme_ids: vec![],
            })
            .expect("create lesson");

        let src_dir = dir.path().join("src");
        std::fs::create_dir_all(&src_dir).expect("create src dir");
        let sibling_file = src_dir.join("Snowman_Craft");
        let g1_file = src_dir.join("one.pdf");
        let g2_file = src_dir.join("two.pdf");
        let g3_file = src_dir.join("three.pdf");
        let con_notes = src_dir.join("00_Group_Notes.txt");
        let con_col1 = src_dir.join("a:b.pdf");
        let con_col2 = src_dir.join("a?b.pdf");

        std::fs::write(&sibling_file, b"direct sibling file").expect("write sibling");
        std::fs::write(&g1_file, b"g1 pdf").expect("write g1");
        std::fs::write(&g2_file, b"g2 pdf").expect("write g2");
        std::fs::write(&g3_file, b"g3 pdf").expect("write g3");
        std::fs::write(&con_notes, b"member named group notes").expect("write con_notes");
        std::fs::write(&con_col1, b"col1").expect("write col1");
        std::fs::write(&con_col2, b"col2").expect("write col2");

        // Direct asset named Snowman_Craft collides case-insensitively with group "snowman craft"
        import_lesson_files(&mut vault, &lesson.summary.id, &[sibling_file])
            .expect("import direct sibling");

        let imported = vault
            .import_file_assets(ImportFileAssetsInput {
                source_paths: vec![
                    g1_file.to_string_lossy().into_owned(),
                    g2_file.to_string_lossy().into_owned(),
                    g3_file.to_string_lossy().into_owned(),
                    con_notes.to_string_lossy().into_owned(),
                    con_col1.to_string_lossy().into_owned(),
                    con_col2.to_string_lossy().into_owned(),
                ],
                theme_ids: vec![],
                tag_names: vec![],
                lesson_id: None,
                group_id: None,
                move_originals: false,
            })
            .expect("import group files");

        let g_snowman = vault
            .create_asset_group(CreateAssetGroupInput {
                title: Some("snowman craft".to_string()),
                asset_ids: vec![imported.assets[0].id.clone()],
                theme_ids: vec![],
                tag_names: vec![],
            })
            .expect("create g_snowman");
        let g_craft1 = vault
            .create_asset_group(CreateAssetGroupInput {
                title: Some("Craft: Day?".to_string()),
                asset_ids: vec![imported.assets[1].id.clone()],
                theme_ids: vec![],
                tag_names: vec![],
            })
            .expect("create g_craft1");
        let g_craft2 = vault
            .create_asset_group(CreateAssetGroupInput {
                title: Some("craft/day*".to_string()),
                asset_ids: vec![imported.assets[2].id.clone()],
                theme_ids: vec![],
                tag_names: vec![],
            })
            .expect("create g_craft2");
        let g_con = vault
            .create_asset_group(CreateAssetGroupInput {
                title: Some("CON".to_string()),
                asset_ids: vec![
                    imported.assets[3].id.clone(),
                    imported.assets[4].id.clone(),
                    imported.assets[5].id.clone(),
                ],
                theme_ids: vec![],
                tag_names: vec![],
            })
            .expect("create g_con");
        vault
            .update_asset_group(UpdateAssetGroupInput {
                id: g_con.id.clone(),
                title: None,
                notes_markdown: Some("Reserved group notes.".to_string()),
            })
            .expect("set g_con notes");

        vault
            .link_asset_groups_to_lesson(
                &lesson.summary.id,
                &[
                    g_snowman.id.clone(),
                    g_craft1.id.clone(),
                    g_craft2.id.clone(),
                    g_con.id.clone(),
                ],
            )
            .expect("link colliding groups");

        let result = vault
            .export_bundle_to_dir(&[lesson.summary.id.clone()], &out_dir, "2026-11-30")
            .expect("export collision bundle");

        assert_eq!(result.asset_count, 7);
        assert!(result.missing_assets.is_empty());

        let entries = read_zip_entries(Path::new(&result.zip_path));

        // Every segment must be Windows-safe
        let forbidden = ['<', '>', ':', '"', '\\', '|', '?', '*'];
        let reserved = [
            "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7",
            "COM8", "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
        ];
        for path in entries.keys() {
            for segment in path.split('/') {
                assert!(!segment.is_empty(), "empty segment in {path}");
                assert!(
                    !segment.ends_with('.') && !segment.ends_with(' '),
                    "trailing dot/space in {path}"
                );
                assert!(
                    !segment.chars().any(|c| forbidden.contains(&c) || (c as u32) < 0x20),
                    "forbidden or control char in {path}"
                );
                let stem = segment.split('.').next().unwrap_or(segment).to_uppercase();
                assert!(
                    !reserved.contains(&stem.as_str()),
                    "Windows reserved device name in {path}"
                );
            }
        }

        // Direct sibling file kept at root, snowman craft group deduplicated to _2
        assert_eq!(
            entries
                .get("01_Collision_Test/Snowman_Craft")
                .map(Vec::as_slice),
            Some(b"direct sibling file".as_slice())
        );
        assert_eq!(
            entries
                .get("01_Collision_Test/snowman_craft_2/one.pdf")
                .map(Vec::as_slice),
            Some(b"g1 pdf".as_slice())
        );

        // Two colliding Craft Day groups got distinct subfolders
        assert_eq!(
            entries
                .get("01_Collision_Test/Craft_Day/two.pdf")
                .map(Vec::as_slice),
            Some(b"g2 pdf".as_slice())
        );
        assert_eq!(
            entries
                .get("01_Collision_Test/craft_day_2/three.pdf")
                .map(Vec::as_slice),
            Some(b"g3 pdf".as_slice())
        );

        // _CON subfolder contains 00_Group_Notes.txt plus all 3 member files without overwriting
        let con_entries: Vec<&String> = entries
            .keys()
            .filter(|k| k.starts_with("01_Collision_Test/_CON/"))
            .collect();
        assert_eq!(
            con_entries.len(),
            4,
            "expected 00_Group_Notes.txt + 3 member files in _CON, got {con_entries:?}"
        );
    }

    #[test]
    fn exports_office_assets_verbatim_without_conversion_for_direct_and_grouped_files() {
        let dir = TempDir::new().expect("temp dir");
        let vault_root = dir.path().join("OfficeBundleVault");
        let source_dir = dir.path().join("Sources");
        let export_dir = dir.path().join("Exports");
        fs::create_dir_all(&source_dir).expect("source dir");
        fs::create_dir_all(&export_dir).expect("export dir");

        let docx_bytes = b"PK\x03\x04fake-docx-verbatim-payload";
        let pptx_bytes = b"PK\x03\x04fake-pptx-verbatim-payload";
        let xlsx_bytes = b"PK\x03\x04fake-xlsx-verbatim-payload";
        let doc_bytes = b"\xD0\xCF\x11\xE0legacy-doc-bytes";

        let docx_src = source_dir.join("Reading_Passage.docx");
        let pptx_src = source_dir.join("Vocab_Slides.pptx");
        let xlsx_src = source_dir.join("Word_List.xlsx");
        let doc_src = source_dir.join("Legacy_Handout.doc");
        fs::write(&docx_src, docx_bytes).expect("write docx");
        fs::write(&pptx_src, pptx_bytes).expect("write pptx");
        fs::write(&xlsx_src, xlsx_bytes).expect("write xlsx");
        fs::write(&doc_src, doc_bytes).expect("write doc");

        let mut vault = Vault::create(&vault_root).expect("create vault");
        let lesson = vault
            .create_lesson(CreateLessonInput {
                title: "Office Week".to_string(),
                theme_ids: vec![],
            })
            .expect("create lesson");

        let direct = vault
            .import_file_assets(ImportFileAssetsInput {
                source_paths: vec![
                    docx_src.to_string_lossy().into_owned(),
                    pptx_src.to_string_lossy().into_owned(),
                ],
                lesson_id: Some(lesson.summary.id.clone()),
                ..Default::default()
            })
            .expect("import direct office");
        assert!(direct.assets.iter().all(|a| a.kind == AssetKind::Office));

        let group = vault
            .create_asset_group(CreateAssetGroupInput {
                title: Some("Spreadsheet Pack".to_string()),
                ..Default::default()
            })
            .expect("create group");
        let grouped = vault
            .import_file_assets(ImportFileAssetsInput {
                source_paths: vec![
                    xlsx_src.to_string_lossy().into_owned(),
                    doc_src.to_string_lossy().into_owned(),
                ],
                group_id: Some(group.id.clone()),
                ..Default::default()
            })
            .expect("import grouped office");
        assert!(grouped.assets.iter().all(|a| a.kind == AssetKind::Office));
        vault
            .link_asset_groups_to_lesson(&lesson.summary.id, &[group.id.clone()])
            .expect("link group");

        let result = vault
            .export_bundle_to_dir(&[lesson.summary.id.clone()], &export_dir, "2026-12-03")
            .expect("export bundle");
        assert_eq!(result.asset_count, 4);

        let entries = read_zip_entries(&PathBuf::from(&result.zip_path));
        assert_eq!(
            entries
                .get("01_Office_Week/Reading_Passage.docx")
                .map(Vec::as_slice),
            Some(docx_bytes.as_slice())
        );
        assert_eq!(
            entries
                .get("01_Office_Week/Vocab_Slides.pptx")
                .map(Vec::as_slice),
            Some(pptx_bytes.as_slice())
        );
        assert_eq!(
            entries
                .get("01_Office_Week/Spreadsheet_Pack/Word_List.xlsx")
                .map(Vec::as_slice),
            Some(xlsx_bytes.as_slice())
        );
        assert_eq!(
            entries
                .get("01_Office_Week/Spreadsheet_Pack/Legacy_Handout.doc")
                .map(Vec::as_slice),
            Some(doc_bytes.as_slice())
        );
        // No converted PDFs or thumbnail PNGs added
        assert!(
            !entries
                .keys()
                .any(|k| k.ends_with(".pdf") || k.ends_with(".png")),
            "unexpected converted or thumbnail files in bundle: {:?}",
            entries.keys().collect::<Vec<_>>()
        );
    }
}
