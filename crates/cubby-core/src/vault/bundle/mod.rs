use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

use crate::vault::assets::split_filename;
use crate::vault::{Asset, AssetKind, LessonDetail, Vault, VaultError};

pub mod pdf_doc;
pub mod pdf_renderer;

pub use pdf_doc::{
    escape_html, lesson_prep_guide_filename, render_lesson_prep_guide_html,
    render_markdown_to_safe_html, render_weekly_prep_guide_html, weekly_prep_guide_filename,
    wrap_a4_document_html, LessonPrepGuideDoc, PrepGuideAssetGroupNote, PrepGuideAssetNote,
    PrepGuideCalendarEvent, PrepGuideDay, PrepGuideLessonCard, PrepGuidePropGroup,
    PrepGuideScheduledItem, PrepGuideSlot, PrepGuideStandaloneNote, WeeklyPrepGuideDoc,
    A4_PRINT_CSS, LESSON_PREP_GUIDE_FILENAME_PREFIX, WEEKLY_PREP_GUIDE_FILENAME_PREFIX,
};
pub use pdf_renderer::{BundlePdfRenderer, StubBundlePdfRenderer};

pub(super) const NOMINAL_PDF_BASE_OVERHEAD_BYTES: u64 = 64 * 1024;
pub(super) const NOMINAL_PDF_PER_LESSON_OVERHEAD_BYTES: u64 = 8 * 1024;
pub(super) const NOMINAL_TEXT_ASSET_OVERHEAD_BYTES: u64 = 512;
pub(super) const NOMINAL_GROUP_NOTES_OVERHEAD_BYTES: u64 = 512;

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

pub(super) fn is_notable_asset(asset: &Asset) -> bool {
    asset.kind == AssetKind::Text || !asset.notes_markdown.trim().is_empty()
}

pub(super) fn render_validated_pdf(
    renderer: &dyn BundlePdfRenderer,
    html: &str,
) -> Result<Vec<u8>, VaultError> {
    let bytes = renderer.render_html_to_a4_pdf(html)?;
    if bytes.is_empty() || !bytes.starts_with(b"%PDF-") {
        return Err(VaultError::Validation(
            "Bundle PDF renderer returned empty or invalid PDF data.".to_string(),
        ));
    }
    Ok(bytes)
}

pub(super) fn build_asset_note(asset: &Asset) -> PrepGuideAssetNote {
    let filename = match asset.kind {
        AssetKind::Text => None,
        _ => asset.filename.clone(),
    };
    PrepGuideAssetNote {
        title: asset.title.clone(),
        filename,
        notes_markdown: asset.notes_markdown.clone(),
        is_missing: asset.kind != AssetKind::Text && asset.is_missing,
    }
}

pub(super) fn build_lesson_card(
    lesson: &LessonDetail,
    index_label: Option<String>,
    theme_names: &HashMap<String, String>,
) -> PrepGuideLessonCard {
    let themes: Vec<String> = lesson
        .summary
        .theme_ids
        .iter()
        .filter_map(|id| theme_names.get(id).cloned())
        .collect();
    let tags: Vec<String> = lesson
        .summary
        .tags
        .iter()
        .map(|t| t.name.clone())
        .collect();
    let props: Vec<String> = lesson
        .props
        .iter()
        .map(|p| p.label.trim())
        .filter(|s| !s.is_empty())
        .map(ToString::to_string)
        .collect();

    let grouped_asset_ids: HashSet<&str> = lesson
        .asset_groups
        .iter()
        .flat_map(|group| group.assets.iter().map(|asset| asset.id.as_str()))
        .collect();

    let asset_notes: Vec<PrepGuideAssetNote> = lesson
        .assets
        .iter()
        .filter(|asset| !grouped_asset_ids.contains(asset.id.as_str()) && is_notable_asset(asset))
        .map(build_asset_note)
        .collect();

    let group_notes: Vec<PrepGuideAssetGroupNote> = lesson
        .asset_groups
        .iter()
        .filter_map(|group| {
            let has_group_notes = !group.notes_markdown.trim().is_empty();
            let members: Vec<PrepGuideAssetNote> = group
                .assets
                .iter()
                .filter(|asset| is_notable_asset(asset))
                .map(build_asset_note)
                .collect();
            if has_group_notes || !members.is_empty() {
                Some(PrepGuideAssetGroupNote {
                    title: group.title.clone(),
                    notes_markdown: group.notes_markdown.clone(),
                    members,
                })
            } else {
                None
            }
        })
        .collect();

    PrepGuideLessonCard {
        title: lesson.summary.title.clone(),
        index_label,
        themes,
        tags,
        aims_markdown: lesson.summary.aims_markdown.clone(),
        props,
        asset_notes,
        group_notes,
    }
}

pub(super) fn build_prop_groups(lessons: &[LessonDetail]) -> Vec<PrepGuidePropGroup> {
    lessons
        .iter()
        .filter_map(|lesson| {
            let props: Vec<String> = lesson
                .props
                .iter()
                .map(|p| p.label.trim())
                .filter(|s| !s.is_empty())
                .map(ToString::to_string)
                .collect();
            if props.is_empty() {
                None
            } else {
                Some(PrepGuidePropGroup {
                    lesson_title: lesson.summary.title.clone(),
                    props,
                })
            }
        })
        .collect()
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
    *total_bytes += NOMINAL_PDF_PER_LESSON_OVERHEAD_BYTES;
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
        total_bytes += NOMINAL_PDF_BASE_OVERHEAD_BYTES;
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
    exported_asset_count: &mut usize,
    missing_assets: &mut Vec<MissingAssetWarning>,
) -> Result<(), VaultError> {
    let mut used_entry_names = HashSet::new();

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
        self.export_bundle_to_dir_with_renderer(
            lesson_ids,
            output_dir,
            date_str,
            &StubBundlePdfRenderer,
        )
    }

    pub fn export_bundle_to_dir_with_renderer(
        &self,
        lesson_ids: &[String],
        output_dir: &Path,
        date_str: &str,
        pdf_renderer: &dyn BundlePdfRenderer,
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

        let lesson_cards: Vec<PrepGuideLessonCard> = lessons
            .iter()
            .enumerate()
            .map(|(idx, lesson)| {
                build_lesson_card(lesson, Some(format!("{:02}", idx + 1)), &theme_names)
            })
            .collect();
        let doc = LessonPrepGuideDoc {
            date_str: date_str.to_string(),
            subtitle: None,
            prop_groups: build_prop_groups(&lessons),
            lessons: lesson_cards,
        };
        let pdf_html = render_lesson_prep_guide_html(&doc);
        let pdf_filename = lesson_prep_guide_filename(date_str);

        fs::create_dir_all(output_dir)?;
        let (zip_path, zip_filename) = resolve_unique_zip_path(output_dir, date_str);

        let write_result: Result<(usize, Vec<MissingAssetWarning>), VaultError> = (|| {
            let file = File::create(&zip_path)?;
            let mut zip = ZipWriter::new(file);
            let options = SimpleFileOptions::default()
                .compression_method(CompressionMethod::Deflated)
                .unix_permissions(0o644);

            // 1. Single root-level printable A4 PDF (fail loudly if renderer errors or returns invalid PDF)
            let pdf_bytes = render_validated_pdf(pdf_renderer, &pdf_html)?;
            zip.start_file(&pdf_filename, options)?;
            zip.write_all(&pdf_bytes)?;

            let mut used_folder_titles = HashSet::new();
            let mut exported_asset_count: usize = 0;
            let mut missing_assets = Vec::new();

            // 2. Numbered per-Lesson folders (file-backed Assets only)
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
mod tests;
