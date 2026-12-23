use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::Path;

use chrono::{Duration, NaiveDate};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

use super::{
    format_iso_date, normalize_week_start_date, DeduplicatedPropEntry, LessonPrepPlacementSource,
    LessonPropsEntry, TimetableItemTarget, TimetablePlacedItem, TimetablePrepBundleEstimate,
    TimetableWeek, TimetableWeekPrepSummary,
};
use crate::vault::bundle::{
    account_asset_for_estimate_with_context, account_lesson_for_estimate, build_asset_note,
    build_lesson_card, build_prop_groups, is_notable_asset, render_validated_pdf,
    render_weekly_prep_guide_html, resolve_unique_asset_name, resolve_unique_subfolder_name,
    resolve_unique_zip_path, sanitize_folder_title, weekly_prep_guide_filename,
    write_lesson_folder_to_zip, BundlePdfRenderer, PrepGuideAssetNote, PrepGuideCalendarEvent,
    PrepGuideDay, PrepGuideLessonCard, PrepGuideScheduledItem, PrepGuideSlot,
    PrepGuideStandaloneNote, StubBundlePdfRenderer, WeeklyPrepGuideDoc,
    NOMINAL_GROUP_NOTES_OVERHEAD_BYTES, NOMINAL_PDF_BASE_OVERHEAD_BYTES,
};
use crate::vault::{
    Asset, AssetGroup, AssetKind, BundleExportResult, BundleSizeEstimate, CalendarEvent,
    LessonDetail, MissingAssetWarning, Vault, VaultError,
};

const TIMETABLE_ASSETS_DIR: &str = "Timetable_Assets";
const UNSCHEDULED_ASSETS_DIR: &str = "Unscheduled_Assets";
const TIMETABLE_ASSETS_OWNER_ID: &str = "timetable-assets";
const TIMETABLE_ASSETS_OWNER_TITLE: &str = "Timetable Assets";
const UNSCHEDULED_ASSETS_OWNER_ID: &str = "unscheduled-assets";
const UNSCHEDULED_ASSETS_OWNER_TITLE: &str = "Unscheduled Assets";

struct TimetableBundlePlan {
    scheduled_lessons: Vec<LessonDetail>,
    scheduled_direct_assets: Vec<Asset>,
    scheduled_direct_groups: Vec<AssetGroup>,
    unscheduled_lessons: Vec<LessonDetail>,
    unscheduled_direct_assets: Vec<Asset>,
    unscheduled_direct_groups: Vec<AssetGroup>,
    excluded_inactive_item_count: usize,
}

impl TimetableBundlePlan {
    fn is_empty(&self) -> bool {
        self.scheduled_lessons.is_empty()
            && self.scheduled_direct_assets.is_empty()
            && self.scheduled_direct_groups.is_empty()
            && self.unscheduled_lessons.is_empty()
            && self.unscheduled_direct_assets.is_empty()
            && self.unscheduled_direct_groups.is_empty()
    }
}

fn build_timetable_bundle_plan(
    vault: &Vault,
    week: &TimetableWeek,
) -> Result<TimetableBundlePlan, VaultError> {
    let day_off_weekdays: HashSet<u8> = week
        .days
        .iter()
        .filter(|day| day.is_day_off)
        .map(|day| day.weekday)
        .collect();

    let mut excluded_inactive_item_count: usize = 0;
    for row in &week.rows {
        for slot in &row.slots {
            if row.is_hidden || day_off_weekdays.contains(&slot.weekday) {
                excluded_inactive_item_count += slot.items.len();
            }
        }
    }

    let mut seen_lesson_ids: HashSet<String> = HashSet::new();
    let mut seen_direct_asset_ids: HashSet<String> = HashSet::new();
    let mut seen_direct_group_ids: HashSet<String> = HashSet::new();

    let mut scheduled_lesson_ids: Vec<String> = Vec::new();
    let mut scheduled_direct_assets: Vec<Asset> = Vec::new();
    let mut scheduled_direct_groups: Vec<AssetGroup> = Vec::new();

    // Chronological walk: weekday ASC -> row sort_order ASC -> item sort_order ASC
    for day in &week.days {
        if day.is_day_off {
            continue;
        }
        for row in &week.rows {
            if row.is_hidden {
                continue;
            }
            let Some(slot) = row.slots.iter().find(|s| s.weekday == day.weekday) else {
                continue;
            };
            for item in &slot.items {
                match &item.target {
                    TimetableItemTarget::Lesson { lesson, .. } => {
                        if seen_lesson_ids.insert(lesson.id.clone()) {
                            scheduled_lesson_ids.push(lesson.id.clone());
                        }
                    }
                    TimetableItemTarget::Asset { asset } => {
                        if seen_direct_asset_ids.insert(asset.id.clone()) {
                            scheduled_direct_assets.push(asset.clone());
                        }
                    }
                    TimetableItemTarget::AssetGroup { group } => {
                        if seen_direct_group_ids.insert(group.id.clone()) {
                            scheduled_direct_groups.push(group.clone());
                        }
                    }
                }
            }
        }
    }

    let mut unscheduled_lesson_ids: Vec<String> = Vec::new();
    let mut unscheduled_direct_assets: Vec<Asset> = Vec::new();
    let mut unscheduled_direct_groups: Vec<AssetGroup> = Vec::new();

    for item in &week.unscheduled_items {
        match &item.target {
            TimetableItemTarget::Lesson { lesson, .. } => {
                if seen_lesson_ids.insert(lesson.id.clone()) {
                    unscheduled_lesson_ids.push(lesson.id.clone());
                }
            }
            TimetableItemTarget::Asset { asset } => {
                if seen_direct_asset_ids.insert(asset.id.clone()) {
                    unscheduled_direct_assets.push(asset.clone());
                }
            }
            TimetableItemTarget::AssetGroup { group } => {
                if seen_direct_group_ids.insert(group.id.clone()) {
                    unscheduled_direct_groups.push(group.clone());
                }
            }
        }
    }

    let scheduled_lessons = vault.get_lessons_batch(&scheduled_lesson_ids, false)?;
    let unscheduled_lessons = vault.get_lessons_batch(&unscheduled_lesson_ids, false)?;

    Ok(TimetableBundlePlan {
        scheduled_lessons,
        scheduled_direct_assets,
        scheduled_direct_groups,
        unscheduled_lessons,
        unscheduled_direct_assets,
        unscheduled_direct_groups,
        excluded_inactive_item_count,
    })
}

fn account_direct_bucket_for_estimate(
    owner_id: &str,
    owner_title: &str,
    assets: &[Asset],
    groups: &[AssetGroup],
    total_bytes: &mut u64,
    asset_count: &mut usize,
    missing_assets: &mut Vec<MissingAssetWarning>,
) {
    for asset in assets {
        account_asset_for_estimate_with_context(
            owner_id,
            owner_title,
            asset,
            None,
            total_bytes,
            asset_count,
            missing_assets,
        );
    }

    for group in groups {
        if !group.notes_markdown.trim().is_empty() {
            let notes_bytes = (group.title.len() + group.notes_markdown.len()) as u64;
            *total_bytes += notes_bytes.max(NOMINAL_GROUP_NOTES_OVERHEAD_BYTES);
        }
        let mut seen_group_assets: HashSet<&str> = HashSet::new();
        for asset in &group.assets {
            if !seen_group_assets.insert(asset.id.as_str()) {
                continue;
            }
            account_asset_for_estimate_with_context(
                owner_id,
                owner_title,
                asset,
                Some((group.id.as_str(), group.title.as_str())),
                total_bytes,
                asset_count,
                missing_assets,
            );
        }
    }
}

fn compute_bundle_estimate_from_plan(plan: &TimetableBundlePlan) -> BundleSizeEstimate {
    if plan.is_empty() {
        return BundleSizeEstimate {
            total_bytes: 0,
            asset_count: 0,
            missing_assets: Vec::new(),
        };
    }

    let mut total_bytes: u64 = NOMINAL_PDF_BASE_OVERHEAD_BYTES;
    let mut asset_count: usize = 0;
    let mut missing_assets: Vec<MissingAssetWarning> = Vec::new();

    for lesson in &plan.scheduled_lessons {
        account_lesson_for_estimate(
            lesson,
            &mut total_bytes,
            &mut asset_count,
            &mut missing_assets,
        );
    }

    account_direct_bucket_for_estimate(
        TIMETABLE_ASSETS_OWNER_ID,
        TIMETABLE_ASSETS_OWNER_TITLE,
        &plan.scheduled_direct_assets,
        &plan.scheduled_direct_groups,
        &mut total_bytes,
        &mut asset_count,
        &mut missing_assets,
    );

    for lesson in &plan.unscheduled_lessons {
        account_lesson_for_estimate(
            lesson,
            &mut total_bytes,
            &mut asset_count,
            &mut missing_assets,
        );
    }

    account_direct_bucket_for_estimate(
        UNSCHEDULED_ASSETS_OWNER_ID,
        UNSCHEDULED_ASSETS_OWNER_TITLE,
        &plan.unscheduled_direct_assets,
        &plan.unscheduled_direct_groups,
        &mut total_bytes,
        &mut asset_count,
        &mut missing_assets,
    );

    BundleSizeEstimate {
        total_bytes,
        asset_count,
        missing_assets,
    }
}

fn build_prep_summary_from_plan(plan: &TimetableBundlePlan) -> TimetableWeekPrepSummary {
    let estimate = compute_bundle_estimate_from_plan(plan);

    let mut props_by_lesson: Vec<LessonPropsEntry> =
        Vec::with_capacity(plan.scheduled_lessons.len() + plan.unscheduled_lessons.len());
    let mut deduplicated_props: Vec<DeduplicatedPropEntry> = Vec::new();
    let mut prop_index_by_key: HashMap<String, usize> = HashMap::new();

    let all_lessons = plan
        .scheduled_lessons
        .iter()
        .map(|lesson| (LessonPrepPlacementSource::Scheduled, lesson))
        .chain(
            plan.unscheduled_lessons
                .iter()
                .map(|lesson| (LessonPrepPlacementSource::Unscheduled, lesson)),
        );

    for (placement_source, lesson) in all_lessons {
        let mut lesson_props: Vec<String> = Vec::with_capacity(lesson.props.len());
        let mut seen_keys_in_lesson: HashSet<String> = HashSet::new();

        for prop in &lesson.props {
            let trimmed = prop.label.trim();
            if trimmed.is_empty() {
                continue;
            }
            lesson_props.push(trimmed.to_string());

            let key = trimmed.to_lowercase();
            if !seen_keys_in_lesson.insert(key.clone()) {
                continue;
            }

            if let Some(&idx) = prop_index_by_key.get(&key) {
                deduplicated_props[idx]
                    .lesson_titles
                    .push(lesson.summary.title.clone());
            } else {
                let idx = deduplicated_props.len();
                prop_index_by_key.insert(key, idx);
                deduplicated_props.push(DeduplicatedPropEntry {
                    label: trimmed.to_string(),
                    lesson_titles: vec![lesson.summary.title.clone()],
                });
            }
        }

        props_by_lesson.push(LessonPropsEntry {
            lesson_id: lesson.summary.id.clone(),
            lesson_title: lesson.summary.title.clone(),
            placement_source,
            props: lesson_props,
        });
    }

    TimetableWeekPrepSummary {
        props_by_lesson,
        deduplicated_props,
        missing_assets: estimate.missing_assets,
        excluded_inactive_item_count: plan.excluded_inactive_item_count,
        bundle_estimate: TimetablePrepBundleEstimate {
            asset_count: estimate.asset_count,
            total_bytes: estimate.total_bytes,
        },
    }
}

impl Vault {
    pub(in crate::vault::timetable) fn estimate_timetable_week_bundle(
        &self,
        week: &TimetableWeek,
    ) -> Result<(BundleSizeEstimate, usize), VaultError> {
        let plan = build_timetable_bundle_plan(self, week)?;
        let estimate = compute_bundle_estimate_from_plan(&plan);
        Ok((estimate, plan.excluded_inactive_item_count))
    }

    pub fn get_timetable_week_prep_summary_for_week(
        &self,
        week: &TimetableWeek,
    ) -> Result<TimetableWeekPrepSummary, VaultError> {
        let plan = build_timetable_bundle_plan(self, week)?;
        Ok(build_prep_summary_from_plan(&plan))
    }

    pub fn get_timetable_week_prep_summary(
        &self,
        week_start_date: &str,
    ) -> Result<TimetableWeekPrepSummary, VaultError> {
        let week = self.get_timetable_week(week_start_date)?;
        self.get_timetable_week_prep_summary_for_week(&week)
    }

    pub fn export_timetable_week_bundle_to_dir(
        &self,
        week_start_date: &str,
        output_dir: &Path,
    ) -> Result<BundleExportResult, VaultError> {
        self.export_timetable_week_bundle_to_dir_with_renderer(
            week_start_date,
            output_dir,
            &StubBundlePdfRenderer,
        )
    }

    pub fn export_timetable_week_bundle_to_dir_with_renderer(
        &self,
        week_start_date: &str,
        output_dir: &Path,
        pdf_renderer: &dyn BundlePdfRenderer,
    ) -> Result<BundleExportResult, VaultError> {
        let monday = normalize_week_start_date(week_start_date)?;
        let week_start_iso = format_iso_date(monday);
        let week_end_iso = format_iso_date(monday + Duration::days(6));
        let week = self.get_timetable_week(&week_start_iso)?;
        let plan = build_timetable_bundle_plan(self, &week)?;

        if plan.is_empty() {
            return Err(VaultError::EmptyBundle);
        }

        let theme_names: HashMap<String, String> = self
            .list_themes()?
            .into_iter()
            .map(|t| (t.id, t.name))
            .collect();
        let calendar_events =
            self.list_calendar_events_overlapping(&week_start_iso, &week_end_iso)?;

        // Precompute deterministic archive paths so the root PDF can reference every
        // Lesson folder, direct file Asset, and Asset Group accurately.
        let mut lesson_archive_paths: HashMap<String, String> = HashMap::new();
        let mut asset_archive_paths: HashMap<String, String> = HashMap::new();
        let mut group_archive_paths: HashMap<String, String> = HashMap::new();

        let scheduled_lesson_folders = allocate_lesson_folders(&plan.scheduled_lessons, None);
        for (lesson, folder_path) in plan.scheduled_lessons.iter().zip(&scheduled_lesson_folders) {
            if lesson_has_present_file_assets(&self.root, lesson) {
                lesson_archive_paths.insert(lesson.summary.id.clone(), format!("{folder_path}/"));
            }
        }

        let scheduled_bucket = plan_direct_bucket_layout(
            &self.root,
            TIMETABLE_ASSETS_DIR,
            &plan.scheduled_direct_assets,
            &plan.scheduled_direct_groups,
            HashSet::new(),
        );
        for (id, path) in &scheduled_bucket.asset_paths {
            asset_archive_paths.insert(id.clone(), path.clone());
        }
        for (id, path) in &scheduled_bucket.group_paths {
            group_archive_paths.insert(id.clone(), path.clone());
        }

        let unscheduled_lesson_folders =
            allocate_lesson_folders(&plan.unscheduled_lessons, Some(UNSCHEDULED_ASSETS_DIR));
        let mut reserved_unscheduled_entries: HashSet<String> = HashSet::new();
        for (lesson, folder_path) in plan
            .unscheduled_lessons
            .iter()
            .zip(&unscheduled_lesson_folders)
        {
            if lesson_has_present_file_assets(&self.root, lesson) {
                lesson_archive_paths.insert(lesson.summary.id.clone(), format!("{folder_path}/"));
            }
            if let Some(leaf) = folder_path.rsplit('/').next() {
                reserved_unscheduled_entries.insert(leaf.to_lowercase());
            }
        }

        let unscheduled_bucket = plan_direct_bucket_layout(
            &self.root,
            UNSCHEDULED_ASSETS_DIR,
            &plan.unscheduled_direct_assets,
            &plan.unscheduled_direct_groups,
            reserved_unscheduled_entries,
        );
        for (id, path) in &unscheduled_bucket.asset_paths {
            asset_archive_paths.insert(id.clone(), path.clone());
        }
        for (id, path) in &unscheduled_bucket.group_paths {
            group_archive_paths.insert(id.clone(), path.clone());
        }

        let pdf_doc = build_weekly_prep_guide_doc(
            &week,
            &plan,
            monday,
            &week_start_iso,
            &week_end_iso,
            &calendar_events,
            &theme_names,
            &lesson_archive_paths,
            &asset_archive_paths,
            &group_archive_paths,
        );
        let pdf_html = render_weekly_prep_guide_html(&pdf_doc);
        let pdf_filename = weekly_prep_guide_filename(&week_start_iso);

        fs::create_dir_all(output_dir)?;
        let (zip_path, zip_filename) = resolve_unique_zip_path(output_dir, &week_start_iso);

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

            let mut exported_asset_count: usize = 0;
            let mut missing_assets: Vec<MissingAssetWarning> = Vec::new();

            // 2. Scheduled Lesson folders (01_<Lesson>/, 02_.../)
            for (lesson, folder_path) in
                plan.scheduled_lessons.iter().zip(&scheduled_lesson_folders)
            {
                write_lesson_folder_to_zip(
                    &self.root,
                    &mut zip,
                    options,
                    folder_path,
                    lesson,
                    &mut exported_asset_count,
                    &mut missing_assets,
                )?;
            }

            // 3. Timetable_Assets/ (directly scheduled standalone file Assets & Asset Groups)
            if !plan.scheduled_direct_assets.is_empty() || !plan.scheduled_direct_groups.is_empty()
            {
                write_direct_bucket_to_zip(
                    &self.root,
                    &mut zip,
                    options,
                    TIMETABLE_ASSETS_DIR,
                    TIMETABLE_ASSETS_OWNER_ID,
                    TIMETABLE_ASSETS_OWNER_TITLE,
                    &plan.scheduled_direct_assets,
                    &plan.scheduled_direct_groups,
                    &scheduled_bucket,
                    &mut exported_asset_count,
                    &mut missing_assets,
                )?;
            }

            // 4. Unscheduled_Assets/ (unscheduled-only Lessons, file Assets & Asset Groups)
            for (lesson, folder_path) in plan
                .unscheduled_lessons
                .iter()
                .zip(&unscheduled_lesson_folders)
            {
                write_lesson_folder_to_zip(
                    &self.root,
                    &mut zip,
                    options,
                    folder_path,
                    lesson,
                    &mut exported_asset_count,
                    &mut missing_assets,
                )?;
            }

            if !plan.unscheduled_direct_assets.is_empty()
                || !plan.unscheduled_direct_groups.is_empty()
            {
                write_direct_bucket_to_zip(
                    &self.root,
                    &mut zip,
                    options,
                    UNSCHEDULED_ASSETS_DIR,
                    UNSCHEDULED_ASSETS_OWNER_ID,
                    UNSCHEDULED_ASSETS_OWNER_TITLE,
                    &plan.unscheduled_direct_assets,
                    &plan.unscheduled_direct_groups,
                    &unscheduled_bucket,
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
                    lesson_count: plan.scheduled_lessons.len() + plan.unscheduled_lessons.len(),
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

struct DirectBucketLayout {
    file_names: HashMap<String, String>,
    group_folders: HashMap<String, String>,
    asset_paths: HashMap<String, String>,
    group_paths: HashMap<String, String>,
}

fn allocate_lesson_folders(lessons: &[LessonDetail], prefix: Option<&str>) -> Vec<String> {
    let mut used_folder_titles: HashSet<String> = HashSet::new();
    lessons
        .iter()
        .enumerate()
        .map(|(idx, lesson)| {
            let base_title = sanitize_folder_title(&lesson.summary.title);
            let mut unique_title = base_title.clone();
            let mut suffix: usize = 2;
            while !used_folder_titles.insert(unique_title.to_lowercase()) {
                unique_title = format!("{base_title}_{suffix}");
                suffix += 1;
            }
            let folder_name = format!("{:02}_{unique_title}", idx + 1);
            match prefix {
                Some(dir) => format!("{dir}/{folder_name}"),
                None => folder_name,
            }
        })
        .collect()
}

fn is_present_file_asset(vault_root: &Path, asset: &Asset) -> bool {
    if asset.kind == AssetKind::Text || asset.is_missing {
        return false;
    }
    let Some(ref relative_path) = asset.relative_path else {
        return false;
    };
    vault_root.join(relative_path).is_file()
}

fn group_has_present_file_assets(vault_root: &Path, group: &AssetGroup) -> bool {
    group
        .assets
        .iter()
        .any(|asset| is_present_file_asset(vault_root, asset))
}

fn lesson_has_present_file_assets(vault_root: &Path, lesson: &LessonDetail) -> bool {
    lesson
        .assets
        .iter()
        .any(|asset| is_present_file_asset(vault_root, asset))
        || lesson
            .asset_groups
            .iter()
            .any(|group| group_has_present_file_assets(vault_root, group))
}

fn plan_direct_bucket_layout(
    vault_root: &Path,
    bucket_dir: &str,
    assets: &[Asset],
    groups: &[AssetGroup],
    mut used_entry_names: HashSet<String>,
) -> DirectBucketLayout {
    let mut file_names = HashMap::new();
    let mut group_folders = HashMap::new();
    let mut asset_paths = HashMap::new();
    let mut group_paths = HashMap::new();

    for asset in assets {
        if asset.kind == AssetKind::Text {
            continue;
        }
        let filename = asset.filename.as_deref().unwrap_or(asset.title.as_str());
        let safe_name = resolve_unique_asset_name(filename, &mut used_entry_names);
        asset_paths.insert(asset.id.clone(), format!("{bucket_dir}/{safe_name}"));
        file_names.insert(asset.id.clone(), safe_name);
    }

    for group in groups {
        let folder = resolve_unique_subfolder_name(&group.title, &mut used_entry_names);
        if group_has_present_file_assets(vault_root, group) {
            group_paths.insert(group.id.clone(), format!("{bucket_dir}/{folder}/"));
        }
        group_folders.insert(group.id.clone(), folder);
    }

    DirectBucketLayout {
        file_names,
        group_folders,
        asset_paths,
        group_paths,
    }
}

fn collect_standalone_notes(
    scope_label: &str,
    assets: &[Asset],
    groups: &[AssetGroup],
    out: &mut Vec<PrepGuideStandaloneNote>,
) {
    for asset in assets.iter().filter(|a| is_notable_asset(a)) {
        out.push(PrepGuideStandaloneNote {
            scope_label: scope_label.to_string(),
            title: match asset.filename.as_deref() {
                Some(filename) if asset.kind != AssetKind::Text && asset.title != filename => {
                    format!("{} ({filename})", asset.title)
                }
                _ => asset.title.clone(),
            },
            is_group: false,
            notes_markdown: asset.notes_markdown.clone(),
            members: Vec::new(),
        });
    }

    for group in groups {
        let has_group_notes = !group.notes_markdown.trim().is_empty();
        let members: Vec<PrepGuideAssetNote> = group
            .assets
            .iter()
            .filter(|asset| is_notable_asset(asset))
            .map(build_asset_note)
            .collect();
        if !has_group_notes && members.is_empty() {
            continue;
        }
        out.push(PrepGuideStandaloneNote {
            scope_label: scope_label.to_string(),
            title: group.title.clone(),
            is_group: true,
            notes_markdown: group.notes_markdown.clone(),
            members,
        });
    }
}

#[allow(clippy::too_many_arguments)]
fn write_direct_bucket_to_zip(
    vault_root: &Path,
    zip: &mut ZipWriter<File>,
    options: SimpleFileOptions,
    bucket_dir: &str,
    owner_id: &str,
    owner_title: &str,
    assets: &[Asset],
    groups: &[AssetGroup],
    layout: &DirectBucketLayout,
    exported_asset_count: &mut usize,
    missing_assets: &mut Vec<MissingAssetWarning>,
) -> Result<(), VaultError> {
    for asset in assets {
        if asset.kind == AssetKind::Text {
            continue;
        }
        let Some(ref relative_path) = asset.relative_path else {
            continue;
        };
        let filename = asset.filename.as_deref().unwrap_or(asset.title.as_str());
        let disk_path = vault_root.join(relative_path);
        if asset.is_missing || !disk_path.is_file() {
            missing_assets.push(MissingAssetWarning {
                lesson_id: owner_id.to_string(),
                lesson_title: owner_title.to_string(),
                asset_group_id: None,
                asset_group_title: None,
                asset_id: asset.id.clone(),
                filename: filename.to_string(),
            });
            continue;
        }

        let Some(safe_name) = layout.file_names.get(&asset.id) else {
            continue;
        };
        zip.start_file(format!("{bucket_dir}/{safe_name}"), options)?;
        let mut asset_file = File::open(&disk_path)?;
        io::copy(&mut asset_file, zip)?;
        *exported_asset_count += 1;
    }

    for group in groups {
        let Some(group_folder) = layout.group_folders.get(&group.id) else {
            continue;
        };
        let mut used_group_entry_names = HashSet::new();

        for asset in &group.assets {
            if asset.kind == AssetKind::Text {
                continue;
            }
            let Some(ref relative_path) = asset.relative_path else {
                continue;
            };
            let filename = asset.filename.as_deref().unwrap_or(asset.title.as_str());
            let disk_path = vault_root.join(relative_path);
            if asset.is_missing || !disk_path.is_file() {
                missing_assets.push(MissingAssetWarning {
                    lesson_id: owner_id.to_string(),
                    lesson_title: owner_title.to_string(),
                    asset_group_id: Some(group.id.clone()),
                    asset_group_title: Some(group.title.clone()),
                    asset_id: asset.id.clone(),
                    filename: filename.to_string(),
                });
                continue;
            }

            let safe_name = resolve_unique_asset_name(filename, &mut used_group_entry_names);
            zip.start_file(format!("{bucket_dir}/{group_folder}/{safe_name}"), options)?;
            let mut asset_file = File::open(&disk_path)?;
            io::copy(&mut asset_file, zip)?;
            *exported_asset_count += 1;
        }
    }

    Ok(())
}

fn weekday_long_name(weekday: u8) -> &'static str {
    match weekday {
        1 => "Monday",
        2 => "Tuesday",
        3 => "Wednesday",
        4 => "Thursday",
        5 => "Friday",
        6 => "Saturday",
        7 => "Sunday",
        _ => "Day",
    }
}

fn format_row_time_range(start_time: &str, end_time: Option<&str>) -> String {
    match end_time {
        Some(end) if !end.trim().is_empty() => format!("{start_time}–{end}"),
        _ => start_time.to_string(),
    }
}

fn events_overlapping_date<'a>(
    calendar_events: &'a [CalendarEvent],
    date_iso: &str,
) -> Vec<&'a CalendarEvent> {
    calendar_events
        .iter()
        .filter(|event| event.start_date.as_str() <= date_iso && event.end_date.as_str() >= date_iso)
        .collect()
}

fn to_prep_guide_calendar_event(event: &CalendarEvent, title_override: Option<String>) -> PrepGuideCalendarEvent {
    let time_label = event
        .start_time
        .as_deref()
        .map(|start| format_row_time_range(start, event.end_time.as_deref()));
    PrepGuideCalendarEvent {
        title: title_override.unwrap_or_else(|| event.title.clone()),
        time_label,
        location: None,
    }
}

fn to_prep_guide_scheduled_item(
    item: &TimetablePlacedItem,
    lesson_paths: &HashMap<String, String>,
    asset_paths: &HashMap<String, String>,
    group_paths: &HashMap<String, String>,
) -> PrepGuideScheduledItem {
    match &item.target {
        TimetableItemTarget::Lesson { lesson, .. } => PrepGuideScheduledItem {
            title: lesson.title.clone(),
            kind_label: "Lesson".to_string(),
            archive_path: lesson_paths.get(&lesson.id).cloned(),
            is_missing: false,
        },
        TimetableItemTarget::Asset { asset } => {
            let is_missing = asset.kind != AssetKind::Text && asset.is_missing;
            let kind_label = if asset.kind == AssetKind::Text {
                "Text"
            } else {
                "Asset"
            };
            PrepGuideScheduledItem {
                title: asset.title.clone(),
                kind_label: kind_label.to_string(),
                archive_path: if is_missing || asset.kind == AssetKind::Text {
                    None
                } else {
                    asset_paths.get(&asset.id).cloned()
                },
                is_missing,
            }
        }
        TimetableItemTarget::AssetGroup { group } => PrepGuideScheduledItem {
            title: group.title.clone(),
            kind_label: "Asset Group".to_string(),
            archive_path: group_paths.get(&group.id).cloned(),
            is_missing: false,
        },
    }
}

#[allow(clippy::too_many_arguments)]
fn build_weekly_prep_guide_doc(
    week: &TimetableWeek,
    plan: &TimetableBundlePlan,
    monday: NaiveDate,
    week_start_iso: &str,
    week_end_iso: &str,
    calendar_events: &[CalendarEvent],
    theme_names: &HashMap<String, String>,
    lesson_paths: &HashMap<String, String>,
    asset_paths: &HashMap<String, String>,
    group_paths: &HashMap<String, String>,
) -> WeeklyPrepGuideDoc {
    let visible_rows: Vec<_> = week.rows.iter().filter(|row| !row.is_hidden).collect();
    let active_weekdays: HashSet<u8> = week.days.iter().map(|day| day.weekday).collect();

    let mut days = Vec::with_capacity(week.days.len());
    for day in &week.days {
        let mut label = format!("{}, {}", weekday_long_name(day.weekday), day.date);
        if day.is_extra_day {
            label.push_str(" (Extra Day)");
        }

        let day_calendar_events = events_overlapping_date(calendar_events, &day.date)
            .into_iter()
            .map(|ev| to_prep_guide_calendar_event(ev, None))
            .collect();

        let day_off_reason = if day.is_day_off {
            Some(day.day_off_reason.clone().unwrap_or_default())
        } else {
            None
        };

        let slots = if day.is_day_off {
            Vec::new()
        } else {
            visible_rows
                .iter()
                .map(|row| {
                    let slot = row.slots.iter().find(|s| s.weekday == day.weekday);
                    let time_label = slot
                        .and_then(|s| s.time_override.as_deref())
                        .map(ToString::to_string)
                        .unwrap_or_else(|| {
                            format_row_time_range(&row.start_time, row.end_time.as_deref())
                        });
                    let slot_label = slot
                        .and_then(|s| s.effective_label.as_deref())
                        .or(row.default_label.as_deref())
                        .unwrap_or("Slot")
                        .to_string();
                    let items = slot
                        .map(|s| {
                            s.items
                                .iter()
                                .map(|item| {
                                    to_prep_guide_scheduled_item(
                                        item,
                                        lesson_paths,
                                        asset_paths,
                                        group_paths,
                                    )
                                })
                                .collect()
                        })
                        .unwrap_or_default();
                    PrepGuideSlot {
                        time_label,
                        label: slot_label,
                        no_plan_needed: slot
                            .map(|s| s.effective_no_plan_needed)
                            .unwrap_or(false),
                        note: slot.and_then(|s| s.freeform_note.clone()),
                        items,
                    }
                })
                .collect()
        };

        days.push(PrepGuideDay {
            label,
            day_off_reason,
            calendar_events: day_calendar_events,
            slots,
        });
    }

    let mut weekend_events = Vec::new();
    for (weekday, day_offset) in [(6u8, 5i64), (7u8, 6i64)] {
        if active_weekdays.contains(&weekday) {
            continue;
        }
        let date_iso = format_iso_date(monday + Duration::days(day_offset));
        for ev in events_overlapping_date(calendar_events, &date_iso) {
            let label = format!("{}, {} — {}", weekday_long_name(weekday), date_iso, ev.title);
            weekend_events.push(to_prep_guide_calendar_event(ev, Some(label)));
        }
    }

    let unscheduled_items = week
        .unscheduled_items
        .iter()
        .map(|item| to_prep_guide_scheduled_item(item, lesson_paths, asset_paths, group_paths))
        .collect();

    let mut lessons: Vec<PrepGuideLessonCard> = Vec::with_capacity(
        plan.scheduled_lessons.len() + plan.unscheduled_lessons.len(),
    );
    for (idx, lesson) in plan.scheduled_lessons.iter().enumerate() {
        lessons.push(build_lesson_card(
            lesson,
            Some(format!("{:02}", idx + 1)),
            theme_names,
        ));
    }
    for (idx, lesson) in plan.unscheduled_lessons.iter().enumerate() {
        lessons.push(build_lesson_card(
            lesson,
            Some(format!("Unscheduled {:02}", idx + 1)),
            theme_names,
        ));
    }

    let mut standalone_notes = Vec::new();
    collect_standalone_notes(
        TIMETABLE_ASSETS_OWNER_TITLE,
        &plan.scheduled_direct_assets,
        &plan.scheduled_direct_groups,
        &mut standalone_notes,
    );
    collect_standalone_notes(
        UNSCHEDULED_ASSETS_OWNER_TITLE,
        &plan.unscheduled_direct_assets,
        &plan.unscheduled_direct_groups,
        &mut standalone_notes,
    );

    WeeklyPrepGuideDoc {
        week_start_date: week_start_iso.to_string(),
        date_range_label: format!("{week_start_iso} to {week_end_iso}"),
        week_note_markdown: week.note.clone(),
        days,
        weekend_events,
        unscheduled_items,
        prop_groups: build_prop_groups(&plan.scheduled_lessons),
        unscheduled_prop_groups: build_prop_groups(&plan.unscheduled_lessons),
        lessons,
        standalone_notes,
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use tempfile::TempDir;

    use crate::vault::{
        AddTimetableSlotItemInput, AddTimetableUnscheduledItemInput, CreateAssetGroupInput,
        CreateCalendarEventInput, CreateCalendarTodoInput, CreateLessonInput,
        CreateTextAssetInput, HideTimetableWeekRowInput, ImportFileAssetsInput,
        SaveScheduleTemplateInput, ScheduleTemplateRowInput, SetTimetableDayOffInput,
        TimetableItemKind, ToggleTimetableExtraDayInput, Vault,
    };

    #[test]
    fn timetable_snapshot_estimates_deduplicated_bundle_size_and_counts_excluded_inactive_items() {
        let dir = TempDir::new().expect("temp dir");
        let vault_root = dir.path().join("TimetableEstimateVault");
        let mut vault = Vault::create(&vault_root).expect("create vault");

        let template = vault
            .save_schedule_template(SaveScheduleTemplateInput {
                active_weekdays: vec![1, 2, 3, 4, 5],
                rows: vec![
                    ScheduleTemplateRowInput {
                        id: None,
                        start_time: "08:30".to_string(),
                        end_time: Some("09:00".to_string()),
                        default_label: Some("Circle Time".to_string()),
                        slots: vec![],
                    },
                    ScheduleTemplateRowInput {
                        id: None,
                        start_time: "10:30".to_string(),
                        end_time: None,
                        default_label: Some("IB".to_string()),
                        slots: vec![],
                    },
                ],
            })
            .expect("save template");
        let row0 = template.rows[0].id.clone();

        // Untouched week -> 0 bytes, 0 excluded, zero SQLite writes
        let empty_snap = vault
            .get_timetable_snapshot(Some("2026-03-09"))
            .expect("untouched snapshot");
        assert!(!empty_snap.week.is_materialized);
        assert_eq!(empty_snap.bundle_estimate.total_bytes, 0);
        assert_eq!(empty_snap.bundle_estimate.asset_count, 0);
        assert!(empty_snap.bundle_estimate.missing_assets.is_empty());
        assert_eq!(empty_snap.excluded_inactive_item_count, 0);

        let src_dir = dir.path().join("src");
        fs::create_dir_all(&src_dir).expect("create src");
        let lesson_pdf = src_dir.join("lesson_sheet.pdf");
        let direct_mp3 = src_dir.join("hello_song.mp3");
        let group_img = src_dir.join("craft_example.png");
        let missing_pdf = src_dir.join("missing_backup.pdf");
        let day_off_pdf = src_dir.join("day_off_only.pdf");
        fs::write(&lesson_pdf, vec![b'a'; 2_000]).expect("write lesson_pdf");
        fs::write(&direct_mp3, vec![b'b'; 3_000]).expect("write direct_mp3");
        fs::write(&group_img, vec![b'c'; 4_000]).expect("write group_img");
        fs::write(&missing_pdf, vec![b'd'; 1_500]).expect("write missing_pdf");
        fs::write(&day_off_pdf, vec![b'e'; 9_000]).expect("write day_off_pdf");

        let lesson = vault
            .create_lesson(CreateLessonInput {
                title: "Rainy Circle".to_string(),
                theme_ids: vec![],
            })
            .expect("create lesson");
        vault
            .import_file_assets(ImportFileAssetsInput {
                source_paths: vec![lesson_pdf.to_string_lossy().into_owned()],
                lesson_id: Some(lesson.summary.id.clone()),
                ..Default::default()
            })
            .expect("import lesson pdf");

        let imported = vault
            .import_file_assets(ImportFileAssetsInput {
                source_paths: vec![
                    direct_mp3.to_string_lossy().into_owned(),
                    group_img.to_string_lossy().into_owned(),
                    missing_pdf.to_string_lossy().into_owned(),
                    day_off_pdf.to_string_lossy().into_owned(),
                ],
                ..Default::default()
            })
            .expect("import standalone assets");
        let song_asset = &imported.assets[0];
        let craft_img_asset = &imported.assets[1];
        let missing_asset = &imported.assets[2];
        let day_off_asset = &imported.assets[3];

        // Delete missing_backup.pdf from disk externally
        fs::remove_file(vault.root().join(missing_asset.relative_path.as_deref().unwrap()))
            .expect("remove missing file");

        let craft_group = vault
            .create_asset_group(CreateAssetGroupInput {
                title: Some("Spring Craft".to_string()),
                asset_ids: vec![craft_img_asset.id.clone()],
                theme_ids: vec![],
                tag_names: vec![],
            })
            .expect("create group");

        let text_backup = vault
            .create_text_asset(CreateTextAssetInput {
                title: "Backup Chant".to_string(),
                notes_markdown: "Clap twice!".to_string(),
                ..Default::default()
            })
            .expect("create text asset");

        // Place lesson twice (Mon row0 + Wed row0) AND in Unscheduled Tray -> counted ONCE
        for weekday in [1u8, 3u8] {
            vault
                .add_timetable_slot_item(AddTimetableSlotItemInput {
                    week_start_date: "2026-03-09".to_string(),
                    week_row_id: row0.clone(),
                    weekday,
                    item_kind: TimetableItemKind::Lesson,
                    item_id: lesson.summary.id.clone(),
                    target_index: None,
                })
                .expect("schedule lesson");
        }
        vault
            .add_timetable_unscheduled_item(AddTimetableUnscheduledItemInput {
                week_start_date: "2026-03-09".to_string(),
                item_kind: TimetableItemKind::Lesson,
                item_id: lesson.summary.id.clone(),
                target_index: None,
            })
            .expect("tray duplicate lesson");

        // Place direct song asset twice (Mon row0 + Unscheduled Tray) -> counted ONCE
        vault
            .add_timetable_slot_item(AddTimetableSlotItemInput {
                week_start_date: "2026-03-09".to_string(),
                week_row_id: row0.clone(),
                weekday: 1,
                item_kind: TimetableItemKind::Asset,
                item_id: song_asset.id.clone(),
                target_index: None,
            })
            .expect("schedule song");
        vault
            .add_timetable_unscheduled_item(AddTimetableUnscheduledItemInput {
                week_start_date: "2026-03-09".to_string(),
                item_kind: TimetableItemKind::Asset,
                item_id: song_asset.id.clone(),
                target_index: None,
            })
            .expect("tray duplicate song");

        // Place craft group in Mon row0 -> counted once (4,000 bytes)
        vault
            .add_timetable_slot_item(AddTimetableSlotItemInput {
                week_start_date: "2026-03-09".to_string(),
                week_row_id: row0.clone(),
                weekday: 1,
                item_kind: TimetableItemKind::AssetGroup,
                item_id: craft_group.id.clone(),
                target_index: None,
            })
            .expect("schedule craft group");

        // Place missing asset and text asset in Unscheduled Tray
        vault
            .add_timetable_unscheduled_item(AddTimetableUnscheduledItemInput {
                week_start_date: "2026-03-09".to_string(),
                item_kind: TimetableItemKind::Asset,
                item_id: missing_asset.id.clone(),
                target_index: None,
            })
            .expect("tray missing asset");
        vault
            .add_timetable_unscheduled_item(AddTimetableUnscheduledItemInput {
                week_start_date: "2026-03-09".to_string(),
                item_kind: TimetableItemKind::Asset,
                item_id: text_backup.id.clone(),
                target_index: None,
            })
            .expect("tray text asset");

        // Place day_off_asset on Tuesday (which we'll mark Day Off) and in row1 on Monday (which we'll hide)
        let week_after_tue = vault
            .add_timetable_slot_item(AddTimetableSlotItemInput {
                week_start_date: "2026-03-09".to_string(),
                week_row_id: row0.clone(),
                weekday: 2,
                item_kind: TimetableItemKind::Asset,
                item_id: day_off_asset.id.clone(),
                target_index: None,
            })
            .expect("schedule on tuesday");
        let mat_row1_id = week_after_tue.rows[1].id.clone();
        vault
            .add_timetable_slot_item(AddTimetableSlotItemInput {
                week_start_date: "2026-03-09".to_string(),
                week_row_id: mat_row1_id.clone(),
                weekday: 1,
                item_kind: TimetableItemKind::Asset,
                item_id: day_off_asset.id.clone(),
                target_index: None,
            })
            .expect("schedule on row1");
        // Also place one item on Tuesday row1 (both Day Off AND hidden row) -> must be counted once, not twice
        vault
            .add_timetable_slot_item(AddTimetableSlotItemInput {
                week_start_date: "2026-03-09".to_string(),
                week_row_id: mat_row1_id.clone(),
                weekday: 2,
                item_kind: TimetableItemKind::Asset,
                item_id: day_off_asset.id.clone(),
                target_index: None,
            })
            .expect("schedule on tuesday row1");

        vault
            .set_timetable_day_off(SetTimetableDayOffInput {
                week_start_date: "2026-03-09".to_string(),
                weekday: 2,
                is_day_off: true,
                reason: Some("Holiday".to_string()),
            })
            .expect("mark tuesday day off");
        vault
            .hide_timetable_week_row(HideTimetableWeekRowInput {
                week_start_date: "2026-03-09".to_string(),
                row_id: mat_row1_id,
            })
            .expect("hide row1");

        let snap = vault
            .get_timetable_snapshot(Some("2026-03-09"))
            .expect("snapshot with items");

        // 3 inactive items: Tue row0, Mon row1, Tue row1
        assert_eq!(snap.excluded_inactive_item_count, 3);
        // Active deduplicated present file assets: lesson_sheet.pdf (2000) + hello_song.mp3 (3000) + craft_example.png (4000) = 3 assets, 9000 bytes + PDF nominal overhead
        // day_off_only.pdf (9000 bytes) MUST NOT be counted!
        assert_eq!(snap.bundle_estimate.asset_count, 3);
        let expected_base = crate::vault::bundle::NOMINAL_PDF_BASE_OVERHEAD_BYTES
            + crate::vault::bundle::NOMINAL_PDF_PER_LESSON_OVERHEAD_BYTES
            + crate::vault::bundle::NOMINAL_TEXT_ASSET_OVERHEAD_BYTES;
        assert_eq!(
            snap.bundle_estimate.total_bytes,
            expected_base + 9_000,
            "expected deduplicated size without 9KB day-off file or duplicate files, got {}",
            snap.bundle_estimate.total_bytes
        );
        assert_eq!(snap.bundle_estimate.missing_assets.len(), 1);
        assert_eq!(
            snap.bundle_estimate.missing_assets[0].filename,
            "missing_backup.pdf"
        );
        assert_eq!(
            snap.bundle_estimate.missing_assets[0].lesson_title,
            "Unscheduled Assets"
        );
    }

    fn read_zip_entries(zip_path: &std::path::Path) -> std::collections::BTreeMap<String, Vec<u8>> {
        use std::io::Read;
        let file = fs::File::open(zip_path).expect("open zip");
        let mut archive = zip::ZipArchive::new(file).expect("parse zip");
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

    fn assert_pdf_text(bytes: &[u8]) -> String {
        assert!(
            bytes.starts_with(b"%PDF-"),
            "expected PDF magic bytes (%PDF-), got {:?}",
            &bytes[..bytes.len().min(16)]
        );
        String::from_utf8_lossy(bytes).into_owned()
    }

    fn assert_no_txt_entries(entries: &std::collections::BTreeMap<String, Vec<u8>>) {
        for name in entries.keys() {
            assert!(
                !name.to_lowercase().ends_with(".txt"),
                "unexpected .txt file in bundle ZIP: {name}"
            );
        }
    }

    struct FailingBundlePdfRenderer;

    impl crate::vault::BundlePdfRenderer for FailingBundlePdfRenderer {
        fn render_html_to_a4_pdf(&self, _html: &str) -> Result<Vec<u8>, crate::vault::VaultError> {
            Err(crate::vault::VaultError::Validation(
                "simulated PDF failure".to_string(),
            ))
        }
    }

    #[test]
    fn export_timetable_week_bundle_builds_deduplicated_pdf_archive_excluding_days_off_and_hidden_rows()
    {
        use crate::vault::{
            SetTimetableWeekNoteInput, ToggleTimetableExtraDayInput, UpdateAssetGroupInput,
            UpdateAssetInput, UpdateTimetableSlotInput,
        };

        let dir = TempDir::new().expect("temp dir");
        let vault_root = dir.path().join("TimetableExportVault");
        let out_dir = dir.path().join("Downloads");
        let mut vault = Vault::create(&vault_root).expect("create vault");

        let template = vault
            .save_schedule_template(SaveScheduleTemplateInput {
                active_weekdays: vec![1, 2, 3],
                rows: vec![
                    ScheduleTemplateRowInput {
                        id: None,
                        start_time: "08:30".to_string(),
                        end_time: Some("09:00".to_string()),
                        default_label: Some("Circle Time".to_string()),
                        slots: vec![],
                    },
                    ScheduleTemplateRowInput {
                        id: None,
                        start_time: "10:30".to_string(),
                        end_time: Some("11:15".to_string()),
                        default_label: Some("IB".to_string()),
                        slots: vec![],
                    },
                ],
            })
            .expect("save template");
        let row0_tpl = template.rows[0].id.clone();

        // Week note + extra Saturday
        let week = vault
            .set_timetable_week_note(SetTimetableWeekNoteInput {
                week_start_date: "2026-03-11".to_string(), // Wednesday -> normalizes to 2026-03-09
                note: Some("Spring Celebration Week".to_string()),
            })
            .expect("set week note");
        let row0 = week.rows[0].id.clone();
        let row1 = week.rows[1].id.clone();
        assert_eq!(row0_tpl, week.rows[0].source_template_row_id.clone().unwrap());

        vault
            .toggle_timetable_extra_day(ToggleTimetableExtraDayInput {
                week_start_date: "2026-03-09".to_string(),
                weekday: 6,
                enabled: true,
            })
            .expect("enable saturday");

        // Create Lessons
        let lesson_circle = vault
            .create_lesson(CreateLessonInput {
                title: "Morning Circle".to_string(),
                theme_ids: vec![],
            })
            .expect("create circle lesson");
        vault
            .add_prop(&lesson_circle.summary.id, "Tambourine")
            .expect("add prop");

        let lesson_art = vault
            .create_lesson(CreateLessonInput {
                title: "Leaf Rubbing".to_string(),
                theme_ids: vec![],
            })
            .expect("create art lesson");
        vault
            .add_prop(&lesson_art.summary.id, "Wax crayons")
            .expect("add prop");

        let lesson_backup = vault
            .create_lesson(CreateLessonInput {
                title: "Rainy Day Backup".to_string(),
                theme_ids: vec![],
            })
            .expect("create backup lesson");
        vault
            .add_prop(&lesson_backup.summary.id, "Paper cups")
            .expect("add prop");

        let lesson_day_off = vault
            .create_lesson(CreateLessonInput {
                title: "Cancelled Lesson".to_string(),
                theme_ids: vec![],
            })
            .expect("create day off lesson");
        vault
            .add_prop(&lesson_day_off.summary.id, "Cancelled Prop")
            .expect("add prop");

        // Create files
        let src_dir = dir.path().join("src");
        fs::create_dir_all(&src_dir).expect("create src");
        let circle_pdf = src_dir.join("circle_cards.pdf");
        let hello_mp3 = src_dir.join("hello_song.mp3");
        let craft_pdf = src_dir.join("leaf_template.pdf");
        let tray_pdf = src_dir.join("extra_coloring.pdf");
        let tray_group_png = src_dir.join("puzzle_ref.png");
        let backup_lesson_pdf = src_dir.join("cup_game.pdf");
        let day_off_pdf = src_dir.join("never_export.pdf");

        fs::write(&circle_pdf, b"%PDF circle cards").expect("write");
        fs::write(&hello_mp3, b"ID3 hello song").expect("write");
        fs::write(&craft_pdf, b"%PDF leaf template").expect("write");
        fs::write(&tray_pdf, b"%PDF extra coloring").expect("write");
        fs::write(&tray_group_png, b"PNG puzzle ref").expect("write");
        fs::write(&backup_lesson_pdf, b"%PDF cup game").expect("write");
        fs::write(&day_off_pdf, b"%PDF never export").expect("write");

        vault
            .import_file_assets(ImportFileAssetsInput {
                source_paths: vec![circle_pdf.to_string_lossy().into_owned()],
                lesson_id: Some(lesson_circle.summary.id.clone()),
                ..Default::default()
            })
            .expect("import circle pdf");
        vault
            .import_file_assets(ImportFileAssetsInput {
                source_paths: vec![backup_lesson_pdf.to_string_lossy().into_owned()],
                lesson_id: Some(lesson_backup.summary.id.clone()),
                ..Default::default()
            })
            .expect("import backup pdf");
        vault
            .import_file_assets(ImportFileAssetsInput {
                source_paths: vec![day_off_pdf.to_string_lossy().into_owned()],
                lesson_id: Some(lesson_day_off.summary.id.clone()),
                ..Default::default()
            })
            .expect("import day off pdf");

        let imported = vault
            .import_file_assets(ImportFileAssetsInput {
                source_paths: vec![
                    hello_mp3.to_string_lossy().into_owned(),
                    craft_pdf.to_string_lossy().into_owned(),
                    tray_pdf.to_string_lossy().into_owned(),
                    tray_group_png.to_string_lossy().into_owned(),
                ],
                ..Default::default()
            })
            .expect("import direct assets");
        let hello_asset = &imported.assets[0];
        let craft_pdf_asset = &imported.assets[1];
        let tray_pdf_asset = &imported.assets[2];
        let tray_group_png_asset = &imported.assets[3];

        // Annotate hello_song.mp3 so it appears in Timetable_Assets/00_Asset_Notes.txt
        vault
            .update_asset(UpdateAssetInput {
                id: hello_asset.id.clone(),
                title: Some("Hello Song".to_string()),
                notes_markdown: Some("Sing twice with hand waves.".to_string()),
            })
            .expect("annotate hello song");

        let direct_text = vault
            .create_text_asset(CreateTextAssetInput {
                title: "Freeze Game".to_string(),
                notes_markdown: "Pause when music stops.".to_string(),
                ..Default::default()
            })
            .expect("create direct text");

        let tray_text = vault
            .create_text_asset(CreateTextAssetInput {
                title: "Quiet Transition Rhyme".to_string(),
                notes_markdown: "Whisper line-up rhyme.".to_string(),
                ..Default::default()
            })
            .expect("create tray text");

        let craft_group = vault
            .create_asset_group(CreateAssetGroupInput {
                title: Some("Autumn Craft Kit".to_string()),
                asset_ids: vec![craft_pdf_asset.id.clone()],
                theme_ids: vec![],
                tag_names: vec![],
            })
            .expect("create craft group");
        vault
            .update_asset_group(UpdateAssetGroupInput {
                id: craft_group.id.clone(),
                title: None,
                notes_markdown: Some("Pre-cut leaves before class.".to_string()),
            })
            .expect("set craft group notes");

        let tray_group = vault
            .create_asset_group(CreateAssetGroupInput {
                title: Some("Puzzle Backup".to_string()),
                asset_ids: vec![tray_group_png_asset.id.clone()],
                theme_ids: vec![],
                tag_names: vec![],
            })
            .expect("create tray group");

        // Monday row0: Morning Circle + Hello Song + Freeze Game + freeform note + time/label override
        vault
            .add_timetable_slot_item(AddTimetableSlotItemInput {
                week_start_date: "2026-03-09".to_string(),
                week_row_id: row0.clone(),
                weekday: 1,
                item_kind: TimetableItemKind::Lesson,
                item_id: lesson_circle.summary.id.clone(),
                target_index: None,
            })
            .expect("mon circle");
        vault
            .add_timetable_slot_item(AddTimetableSlotItemInput {
                week_start_date: "2026-03-09".to_string(),
                week_row_id: row0.clone(),
                weekday: 1,
                item_kind: TimetableItemKind::Asset,
                item_id: hello_asset.id.clone(),
                target_index: None,
            })
            .expect("mon hello");
        vault
            .add_timetable_slot_item(AddTimetableSlotItemInput {
                week_start_date: "2026-03-09".to_string(),
                week_row_id: row0.clone(),
                weekday: 1,
                item_kind: TimetableItemKind::Asset,
                item_id: direct_text.id.clone(),
                target_index: None,
            })
            .expect("mon text");
        vault
            .update_timetable_slot(UpdateTimetableSlotInput {
                week_start_date: "2026-03-09".to_string(),
                week_row_id: row0.clone(),
                weekday: 1,
                freeform_note: Some("Leo's Birthday".to_string()),
                label_override: Some("Birthday Circle".to_string()),
                time_override: Some("08:45-09:15".to_string()),
                ..Default::default()
            })
            .expect("mon slot override");

        // Tuesday row0: Cancelled Lesson -> mark Tuesday Day Off ("National Day")
        vault
            .add_timetable_slot_item(AddTimetableSlotItemInput {
                week_start_date: "2026-03-09".to_string(),
                week_row_id: row0.clone(),
                weekday: 2,
                item_kind: TimetableItemKind::Lesson,
                item_id: lesson_day_off.summary.id.clone(),
                target_index: None,
            })
            .expect("tue cancelled");
        vault
            .set_timetable_day_off(SetTimetableDayOffInput {
                week_start_date: "2026-03-09".to_string(),
                weekday: 2,
                is_day_off: true,
                reason: Some("National Day".to_string()),
            })
            .expect("tue day off");

        // Wednesday row0: Repeat Morning Circle + Repeat Hello Song + Autumn Craft Kit
        vault
            .add_timetable_slot_item(AddTimetableSlotItemInput {
                week_start_date: "2026-03-09".to_string(),
                week_row_id: row0.clone(),
                weekday: 3,
                item_kind: TimetableItemKind::Lesson,
                item_id: lesson_circle.summary.id.clone(),
                target_index: None,
            })
            .expect("wed repeat circle");
        vault
            .add_timetable_slot_item(AddTimetableSlotItemInput {
                week_start_date: "2026-03-09".to_string(),
                week_row_id: row0.clone(),
                weekday: 3,
                item_kind: TimetableItemKind::Asset,
                item_id: hello_asset.id.clone(),
                target_index: None,
            })
            .expect("wed repeat hello");
        vault
            .add_timetable_slot_item(AddTimetableSlotItemInput {
                week_start_date: "2026-03-09".to_string(),
                week_row_id: row0.clone(),
                weekday: 3,
                item_kind: TimetableItemKind::AssetGroup,
                item_id: craft_group.id.clone(),
                target_index: None,
            })
            .expect("wed craft group");

        // Saturday (extra day) row0: Leaf Rubbing
        vault
            .add_timetable_slot_item(AddTimetableSlotItemInput {
                week_start_date: "2026-03-09".to_string(),
                week_row_id: row0.clone(),
                weekday: 6,
                item_kind: TimetableItemKind::Lesson,
                item_id: lesson_art.summary.id.clone(),
                target_index: None,
            })
            .expect("sat art");

        // Hidden row1 on Monday: Cancelled Lesson -> excluded because row1 is hidden
        vault
            .add_timetable_slot_item(AddTimetableSlotItemInput {
                week_start_date: "2026-03-09".to_string(),
                week_row_id: row1.clone(),
                weekday: 1,
                item_kind: TimetableItemKind::Lesson,
                item_id: lesson_day_off.summary.id.clone(),
                target_index: None,
            })
            .expect("hidden row lesson");
        vault
            .hide_timetable_week_row(HideTimetableWeekRowInput {
                week_start_date: "2026-03-09".to_string(),
                row_id: row1,
            })
            .expect("hide row1");

        // Unscheduled Tray:
        // - Morning Circle (already scheduled -> deduplicated!)
        // - Hello Song (already in Timetable_Assets/ -> deduplicated!)
        // - Rainy Day Backup (unscheduled-only Lesson -> Unscheduled_Assets/01_Rainy_Day_Backup/)
        // - extra_coloring.pdf (unscheduled-only Asset -> Unscheduled_Assets/extra_coloring.pdf)
        // - Quiet Transition Rhyme (unscheduled-only text Asset -> Unscheduled_Assets/00_Asset_Notes.txt)
        // - Puzzle Backup (unscheduled-only Group -> Unscheduled_Assets/Puzzle_Backup/puzzle_ref.png)
        for (kind, id) in [
            (TimetableItemKind::Lesson, lesson_circle.summary.id.clone()),
            (TimetableItemKind::Asset, hello_asset.id.clone()),
            (TimetableItemKind::Lesson, lesson_backup.summary.id.clone()),
            (TimetableItemKind::Asset, tray_pdf_asset.id.clone()),
            (TimetableItemKind::Asset, tray_text.id.clone()),
            (TimetableItemKind::AssetGroup, tray_group.id.clone()),
        ] {
            vault
                .add_timetable_unscheduled_item(AddTimetableUnscheduledItemInput {
                    week_start_date: "2026-03-09".to_string(),
                    item_kind: kind,
                    item_id: id,
                    target_index: None,
                })
                .expect("add tray item");
        }

        // Export using mid-week Wednesday date -> filename must use Monday 2026-03-09!
        let result = vault
            .export_timetable_week_bundle_to_dir("2026-03-11", &out_dir)
            .expect("export weekly bundle");

        assert_eq!(result.zip_filename, "Week_Prep_2026-03-09.zip");
        assert_eq!(result.lesson_count, 3); // Morning Circle, Leaf Rubbing, Rainy Day Backup
        assert_eq!(result.asset_count, 6); // circle_cards.pdf, hello_song.mp3, leaf_template.pdf, cup_game.pdf, extra_coloring.pdf, puzzle_ref.png
        assert!(result.missing_assets.is_empty());

        let entries = read_zip_entries(std::path::Path::new(&result.zip_path));
        assert_no_txt_entries(&entries);

        // 1. Scheduled Lessons in chronological first-appearance order (deduplicated, file-backed only)
        assert_eq!(
            entries.get("01_Morning_Circle/circle_cards.pdf").map(Vec::as_slice),
            Some(b"%PDF circle cards".as_slice())
        );
        assert!(!entries.keys().any(|k| k.contains("Cancelled_Lesson")));
        assert!(!entries.keys().any(|k| k.contains("never_export.pdf")));
        assert!(!entries.keys().any(|k| k.starts_with("03_")));

        // 2. Timetable_Assets/ (deduplicated, file-backed only)
        assert_eq!(
            entries.get("Timetable_Assets/hello_song.mp3").map(Vec::as_slice),
            Some(b"ID3 hello song".as_slice())
        );
        assert_eq!(
            entries
                .get("Timetable_Assets/Autumn_Craft_Kit/leaf_template.pdf")
                .map(Vec::as_slice),
            Some(b"%PDF leaf template".as_slice())
        );

        // 3. Unscheduled_Assets/ (deduplicated against scheduled Slots, file-backed only)
        assert_eq!(
            entries
                .get("Unscheduled_Assets/01_Rainy_Day_Backup/cup_game.pdf")
                .map(Vec::as_slice),
            Some(b"%PDF cup game".as_slice())
        );
        assert_eq!(
            entries
                .get("Unscheduled_Assets/extra_coloring.pdf")
                .map(Vec::as_slice),
            Some(b"%PDF extra coloring".as_slice())
        );
        assert_eq!(
            entries
                .get("Unscheduled_Assets/Puzzle_Backup/puzzle_ref.png")
                .map(Vec::as_slice),
            Some(b"PNG puzzle ref".as_slice())
        );
        // Deduplicated items must NOT be duplicated in Unscheduled_Assets/
        assert!(!entries.contains_key("Unscheduled_Assets/hello_song.mp3"));
        assert!(!entries
            .keys()
            .any(|k| k.starts_with("Unscheduled_Assets/") && k.contains("Morning_Circle")));

        // 4. Unified root-level Weekly Prep Guide (2026-03-09).pdf
        let pdf_text = assert_pdf_text(&entries["Weekly Prep Guide (2026-03-09).pdf"]);

        // Timetable overview: range, note, Days Off + reason, overrides, repeated items, Unscheduled
        assert!(pdf_text.contains("2026-03-09"));
        assert!(pdf_text.contains("2026-03-15"));
        assert!(pdf_text.contains("Spring Celebration Week"));
        assert!(pdf_text.contains("08:45–09:15"));
        assert!(pdf_text.contains("Birthday Circle"));
        assert!(pdf_text.contains("Leo&#x27;s Birthday"));
        assert!(pdf_text.contains("Tuesday, 2026-03-10"));
        assert!(pdf_text.contains("Day Off"));
        assert!(pdf_text.contains("National Day"));
        assert!(!pdf_text.contains("Cancelled Lesson"));
        assert!(pdf_text.contains("Saturday, 2026-03-14"));

        // Props checklist (scheduled + Unscheduled section, no Cancelled Prop)
        assert!(pdf_text.contains("Prop Checklist"));
        assert!(pdf_text.contains("Tambourine"));
        assert!(pdf_text.contains("Wax crayons"));
        assert!(pdf_text.contains("Paper cups"));
        assert!(!pdf_text.contains("Cancelled Prop"));

        // Standalone & Group notes moved into the unified PDF
        assert!(pdf_text.contains("Hello Song (hello_song.mp3)"));
        assert!(pdf_text.contains("Sing twice with hand waves."));
        assert!(pdf_text.contains("Freeze Game"));
        assert!(pdf_text.contains("Pause when music stops."));
        assert!(pdf_text.contains("Pre-cut leaves before class."));
        assert!(pdf_text.contains("Quiet Transition Rhyme"));
        assert!(pdf_text.contains("Whisper line-up rhyme."));
        assert!(pdf_text.contains("Autumn Craft Kit"));
        assert!(pdf_text.contains("Rainy Day Backup"));
        assert!(pdf_text.contains("Puzzle Backup"));
    }

    #[test]
    fn export_timetable_week_bundle_handles_collisions_missing_files_sanitization_and_empty_week() {
        let dir = TempDir::new().expect("temp dir");
        let vault_root = dir.path().join("TimetableEdgeVault");
        let out_dir = dir.path().join("Downloads");
        let mut vault = Vault::create(&vault_root).expect("create vault");

        let template = vault
            .save_schedule_template(SaveScheduleTemplateInput {
                active_weekdays: vec![1, 2],
                rows: vec![ScheduleTemplateRowInput {
                    id: None,
                    start_time: "09:00".to_string(),
                    end_time: None,
                    default_label: Some("Morning".to_string()),
                    slots: vec![],
                }],
            })
            .expect("save template");
        let row0 = template.rows[0].id.clone();

        // Empty week -> EmptyBundle
        let empty_err = vault
            .export_timetable_week_bundle_to_dir("2026-03-09", &out_dir)
            .expect_err("empty week must fail");
        assert!(matches!(empty_err, crate::vault::VaultError::EmptyBundle));

        // Item placed only on a Day Off -> EmptyBundle
        let lesson = vault
            .create_lesson(CreateLessonInput {
                title: "CON".to_string(), // Windows reserved name
                theme_ids: vec![],
            })
            .expect("create lesson");
        vault
            .add_timetable_slot_item(AddTimetableSlotItemInput {
                week_start_date: "2026-03-09".to_string(),
                week_row_id: row0.clone(),
                weekday: 2,
                item_kind: TimetableItemKind::Lesson,
                item_id: lesson.summary.id.clone(),
                target_index: None,
            })
            .expect("schedule on tue");
        vault
            .set_timetable_day_off(SetTimetableDayOffInput {
                week_start_date: "2026-03-09".to_string(),
                weekday: 2,
                is_day_off: true,
                reason: Some("Holiday".to_string()),
            })
            .expect("tue day off");
        let only_day_off_err = vault
            .export_timetable_week_bundle_to_dir("2026-03-09", &out_dir)
            .expect_err("day-off-only week must fail");
        assert!(matches!(
            only_day_off_err,
            crate::vault::VaultError::EmptyBundle
        ));

        // Add active Lesson + missing direct file Asset + present direct file Asset with hostile name
        let src_dir = dir.path().join("src");
        fs::create_dir_all(&src_dir).expect("src");
        let ok_file = src_dir.join("a:b?.pdf");
        let missing_file = src_dir.join("lost_song.mp3");
        fs::write(&ok_file, b"%PDF hostile").expect("write ok");
        fs::write(&missing_file, b"ID3 lost").expect("write missing");

        let imported = vault
            .import_file_assets(ImportFileAssetsInput {
                source_paths: vec![
                    ok_file.to_string_lossy().into_owned(),
                    missing_file.to_string_lossy().into_owned(),
                ],
                ..Default::default()
            })
            .expect("import");
        fs::remove_file(
            vault
                .root()
                .join(imported.assets[1].relative_path.as_deref().unwrap()),
        )
        .expect("unlink missing");

        vault
            .add_timetable_slot_item(AddTimetableSlotItemInput {
                week_start_date: "2026-03-09".to_string(),
                week_row_id: row0.clone(),
                weekday: 1,
                item_kind: TimetableItemKind::Lesson,
                item_id: lesson.summary.id.clone(),
                target_index: None,
            })
            .expect("mon lesson");
        vault
            .add_timetable_slot_item(AddTimetableSlotItemInput {
                week_start_date: "2026-03-09".to_string(),
                week_row_id: row0.clone(),
                weekday: 1,
                item_kind: TimetableItemKind::Asset,
                item_id: imported.assets[0].id.clone(),
                target_index: None,
            })
            .expect("mon ok");
        vault
            .add_timetable_slot_item(AddTimetableSlotItemInput {
                week_start_date: "2026-03-09".to_string(),
                week_row_id: row0,
                weekday: 1,
                item_kind: TimetableItemKind::Asset,
                item_id: imported.assets[1].id.clone(),
                target_index: None,
            })
            .expect("mon missing");

        let r1 = vault
            .export_timetable_week_bundle_to_dir("2026-03-09", &out_dir)
            .expect("export 1");
        let r2 = vault
            .export_timetable_week_bundle_to_dir("2026-03-09", &out_dir)
            .expect("export 2");

        assert_eq!(r1.zip_filename, "Week_Prep_2026-03-09.zip");
        assert_eq!(r2.zip_filename, "Week_Prep_2026-03-09-2.zip");
        assert_eq!(r1.asset_count, 1);
        assert_eq!(r1.missing_assets.len(), 1);
        assert_eq!(r1.missing_assets[0].filename, "lost_song.mp3");
        assert_eq!(r1.missing_assets[0].lesson_title, "Timetable Assets");

        let entries = read_zip_entries(std::path::Path::new(&r1.zip_path));
        assert_no_txt_entries(&entries);
        assert!(entries.contains_key("Weekly Prep Guide (2026-03-09).pdf"));
        assert!(entries.contains_key("Timetable_Assets/a_b_.pdf"));
        assert!(!entries.contains_key("Timetable_Assets/lost_song.mp3"));
    }

    #[test]
    fn export_timetable_week_bundle_includes_calendar_events_and_excludes_todos() {
        let dir = TempDir::new().expect("temp dir");
        let vault_root = dir.path().join("TimetableCalendarBundleVault");
        let out_dir = dir.path().join("Downloads");
        let mut vault = Vault::create(&vault_root).expect("create vault");

        let template = vault
            .save_schedule_template(SaveScheduleTemplateInput {
                active_weekdays: vec![1, 2, 3, 4, 5],
                rows: vec![ScheduleTemplateRowInput {
                    id: None,
                    start_time: "08:30".to_string(),
                    end_time: Some("09:00".to_string()),
                    default_label: Some("Circle Time".to_string()),
                    slots: vec![],
                }],
            })
            .expect("save template");
        let row0 = template.rows[0].id.clone();

        // Week of Mon 2026-12-07 .. Sun 2026-12-13
        // 1. Cross-week multi-day all-day event overlapping Mon–Tue (Dec 6 – Dec 8)
        vault
            .create_calendar_event(CreateCalendarEventInput {
                title: "Book Fair".to_string(),
                start_date: "2026-12-06".to_string(),
                end_date: Some("2026-12-08".to_string()),
                color: Some("emerald".to_string()),
                ..Default::default()
            })
            .expect("create Book Fair");

        // 2. Multi-day timed event on Wed–Thu (Dec 9 – Dec 10, 15:00–18:00)
        let conferences = vault
            .create_calendar_event(CreateCalendarEventInput {
                title: "Parent-Teacher Conferences".to_string(),
                start_date: "2026-12-09".to_string(),
                end_date: Some("2026-12-10".to_string()),
                start_time: Some("15:00".to_string()),
                end_time: Some("18:00".to_string()),
                color: Some("amber".to_string()),
                ..Default::default()
            })
            .expect("create Conferences");

        // 3. Single-day start-time-only event on Wednesday (Dec 9, 09:30)
        vault
            .create_calendar_event(CreateCalendarEventInput {
                title: "Fire Drill".to_string(),
                start_date: "2026-12-09".to_string(),
                start_time: Some("09:30".to_string()),
                color: Some("rose".to_string()),
                ..Default::default()
            })
            .expect("create Fire Drill");

        // 4. Weekend events: Sat Dec 12 (timed) and Sun Dec 13 (all-day)
        vault
            .create_calendar_event(CreateCalendarEventInput {
                title: "Christmas Fair".to_string(),
                start_date: "2026-12-12".to_string(),
                start_time: Some("10:00".to_string()),
                end_time: Some("14:00".to_string()),
                color: Some("sky".to_string()),
                ..Default::default()
            })
            .expect("create Christmas Fair");

        vault
            .create_calendar_event(CreateCalendarEventInput {
                title: "Community Caroling".to_string(),
                start_date: "2026-12-13".to_string(),
                color: Some("violet".to_string()),
                ..Default::default()
            })
            .expect("create Community Caroling");

        // 5. Out-of-week event that must NOT appear
        vault
            .create_calendar_event(CreateCalendarEventInput {
                title: "Next Week Assembly".to_string(),
                start_date: "2026-12-14".to_string(),
                color: Some("sky".to_string()),
                ..Default::default()
            })
            .expect("create Next Week Assembly");

        // 6. Calendar Todos (linked + standalone, dated + undated) that must NEVER appear in Bundles
        vault
            .create_calendar_todo(CreateCalendarTodoInput {
                title: "Send conference sign-up sheet".to_string(),
                due_date: Some("2026-12-08".to_string()),
                event_id: Some(conferences.id),
                notes: Some("Secret todo note".to_string()),
            })
            .expect("create linked todo");
        vault
            .create_calendar_todo(CreateCalendarTodoInput {
                title: "Order stage tinsel".to_string(),
                due_date: None,
                event_id: None,
                notes: None,
            })
            .expect("create standalone todo");

        // Empty week with Calendar Events + Todos alone still fails with EmptyBundle
        let empty_err = vault
            .export_timetable_week_bundle_to_dir("2026-12-07", &out_dir)
            .expect_err("week with only calendar events must fail as EmptyBundle");
        assert!(matches!(empty_err, crate::vault::VaultError::EmptyBundle));

        // Schedule a real Lesson on Monday and mark Thursday as Day Off (Conferences still listed on Thu)
        let lesson = vault
            .create_lesson(CreateLessonInput {
                title: "Winter Song Circle".to_string(),
                theme_ids: vec![],
            })
            .expect("create lesson");
        // Seed Prep Steps, Already Made, and a Lesson Reflection to prove the sharing boundary excludes them
        let prep_asset = vault
            .create_text_asset(CreateTextAssetInput {
                title: "Winter Song Sheet".to_string(),
                notes_markdown: "Public song lyrics".to_string(),
                lesson_id: Some(lesson.summary.id.clone()),
                ..Default::default()
            })
            .expect("create lesson text asset");
        vault
            .update_asset_prep_config(crate::vault::UpdateAssetPrepConfigInput {
                asset_id: prep_asset.id,
                prep_steps: Some(vec!["laminate".to_string()]),
                reset_prep_steps_to_default: false,
                prep_no_prep_needed: None,
                already_made: Some(true),
            })
            .expect("seed prep step and already_made");
        vault
            .create_lesson_reflection(crate::vault::CreateLessonReflectionInput {
                lesson_id: lesson.summary.id.clone(),
                class_id: None,
                taught_on: Some("2026-12-07".to_string()),
                signals: vec![],
                notes: Some("Private reflection note about pacing".to_string()),
            })
            .expect("seed lesson reflection");
        vault
            .add_timetable_slot_item(AddTimetableSlotItemInput {
                week_start_date: "2026-12-07".to_string(),
                week_row_id: row0.clone(),
                weekday: 1,
                item_kind: TimetableItemKind::Lesson,
                item_id: lesson.summary.id.clone(),
                target_index: None,
            })
            .expect("schedule lesson on Monday");
        vault
            .set_timetable_day_off(SetTimetableDayOffInput {
                week_start_date: "2026-12-07".to_string(),
                weekday: 4,
                is_day_off: true,
                reason: Some("Conference Prep".to_string()),
            })
            .expect("mark Thursday day off");

        let exported = vault
            .export_timetable_week_bundle_to_dir("2026-12-07", &out_dir)
            .expect("export week with calendar events");
        let entries = read_zip_entries(std::path::Path::new(&exported.zip_path));
        assert_no_txt_entries(&entries);
        let overview = assert_pdf_text(&entries["Weekly Prep Guide (2026-12-07).pdf"]);

        // Verify per-day placement: Book Fair under Mon & Tue; Fire Drill & Conferences under Wed;
        // Conferences still under Day-Off Thu; no events under Fri.
        let mon_idx = overview.find("Monday, 2026-12-07").expect("Monday header");
        let tue_idx = overview.find("Tuesday, 2026-12-08").expect("Tuesday header");
        let wed_idx = overview.find("Wednesday, 2026-12-09").expect("Wednesday header");
        let thu_idx = overview.find("Thursday, 2026-12-10").expect("Thursday header");
        let fri_idx = overview.find("Friday, 2026-12-11").expect("Friday header");
        let weekend_idx = overview
            .find("Weekend Calendar Events")
            .expect("Weekend Calendar Events section");
        let ref_idx = overview
            .find("Lesson &amp; Asset Reference Sheets")
            .expect("Reference Sheets section");

        let mon_section = &overview[mon_idx..tue_idx];
        let tue_section = &overview[tue_idx..wed_idx];
        let wed_section = &overview[wed_idx..thu_idx];
        let thu_section = &overview[thu_idx..fri_idx];
        let fri_section = &overview[fri_idx..weekend_idx];
        let weekend_section = &overview[weekend_idx..ref_idx];

        assert!(mon_section.contains("Book Fair"), "Mon missing Book Fair:\n{mon_section}");
        assert!(tue_section.contains("Book Fair"), "Tue missing Book Fair:\n{tue_section}");
        assert!(
            wed_section.contains("15:00–18:00") && wed_section.contains("Parent-Teacher Conferences"),
            "Wed missing Conferences:\n{wed_section}"
        );
        assert!(
            wed_section.contains("09:30") && wed_section.contains("Fire Drill"),
            "Wed missing Fire Drill:\n{wed_section}"
        );
        assert!(
            thu_section.contains("15:00–18:00") && thu_section.contains("Parent-Teacher Conferences"),
            "Day-off Thu missing Conferences:\n{thu_section}"
        );
        assert!(
            !fri_section.contains("Calendar Events"),
            "Fri with no events should not print Calendar Events header:\n{fri_section}"
        );
        assert!(
            weekend_section.contains("Saturday, 2026-12-12")
                && weekend_section.contains("10:00–14:00")
                && weekend_section.contains("Christmas Fair"),
            "Weekend missing Saturday Christmas Fair:\n{weekend_section}"
        );
        assert!(
            weekend_section.contains("Sunday, 2026-12-13")
                && weekend_section.contains("Community Caroling"),
            "Weekend missing Sunday Community Caroling:\n{weekend_section}"
        );

        // Out-of-week events, Todos, Prep Steps, Already Made, and Lesson Reflections must NOT appear
        assert!(!overview.contains("Next Week Assembly"));
        assert!(!overview.contains("Prop Checklist"), "Prop Checklist must be omitted when no Props exist");
        for (name, bytes) in &entries {
            let text = String::from_utf8_lossy(bytes);
            assert!(
                !text.contains("Send conference sign-up sheet"),
                "Todo leaked into {name}:\n{text}"
            );
            assert!(
                !text.contains("Order stage tinsel"),
                "Todo leaked into {name}:\n{text}"
            );
            assert!(
                !text.contains("Secret todo note"),
                "Todo note leaked into {name}:\n{text}"
            );
            assert!(!text.contains("Already Made"), "Already Made leaked into {name}");
            assert!(!text.contains("already_made"), "already_made leaked into {name}");
            assert!(!text.contains("laminate"), "Prep Step leaked into {name}");
            assert!(!text.contains("Lesson Reflection"), "Lesson Reflection leaked into {name}");
            assert!(
                !text.contains("Private reflection note about pacing"),
                "Lesson Reflection note leaked into {name}:\n{text}"
            );
        }

        // Activating Saturday as an Extra Day moves Saturday's event into Saturday's active day section
        // and keeps only inactive Sunday in Weekend Calendar Events.
        vault
            .toggle_timetable_extra_day(ToggleTimetableExtraDayInput {
                week_start_date: "2026-12-07".to_string(),
                weekday: 6,
                enabled: true,
            })
            .expect("enable Saturday extra day");
        let exported_with_sat = vault
            .export_timetable_week_bundle_to_dir("2026-12-07", &out_dir)
            .expect("export with extra Saturday");
        let sat_entries = read_zip_entries(std::path::Path::new(&exported_with_sat.zip_path));
        assert_no_txt_entries(&sat_entries);
        let sat_overview = assert_pdf_text(&sat_entries["Weekly Prep Guide (2026-12-07).pdf"]);
        let sat_day_idx = sat_overview
            .find("Saturday, 2026-12-12 (Extra Day)")
            .expect("Extra Saturday section");
        let sat_weekend_idx = sat_overview
            .find("Weekend Calendar Events")
            .expect("Weekend section for remaining inactive Sunday");
        let sat_day_section = &sat_overview[sat_day_idx..sat_weekend_idx];
        let sat_weekend_section = &sat_overview[sat_weekend_idx..];
        assert!(sat_day_section.contains("Christmas Fair"));
        assert!(!sat_weekend_section.contains("Christmas Fair"));
        assert!(sat_weekend_section.contains("Community Caroling"));

        // Week with NO overlapping Calendar Events (2026-12-21) emits no Calendar Events headers
        vault
            .add_timetable_slot_item(AddTimetableSlotItemInput {
                week_start_date: "2026-12-21".to_string(),
                week_row_id: row0,
                weekday: 1,
                item_kind: TimetableItemKind::Lesson,
                item_id: lesson.summary.id,
                target_index: None,
            })
            .expect("schedule lesson on event-free week");
        let no_event_export = vault
            .export_timetable_week_bundle_to_dir("2026-12-21", &out_dir)
            .expect("export event-free week");
        let no_event_entries = read_zip_entries(std::path::Path::new(&no_event_export.zip_path));
        assert_no_txt_entries(&no_event_entries);
        let no_event_overview = assert_pdf_text(&no_event_entries["Weekly Prep Guide (2026-12-21).pdf"]);
        assert!(!no_event_overview.contains("Calendar Events"));
    }

    #[test]
    fn export_timetable_week_bundle_fails_loudly_and_cleans_up_partial_zip_on_pdf_error() {
        let dir = TempDir::new().expect("temp dir");
        let vault_root = dir.path().join("TimetablePdfFailVault");
        let out_dir = dir.path().join("Downloads");
        let mut vault = Vault::create(&vault_root).expect("create vault");

        let template = vault
            .save_schedule_template(SaveScheduleTemplateInput {
                active_weekdays: vec![1],
                rows: vec![ScheduleTemplateRowInput {
                    id: None,
                    start_time: "09:00".to_string(),
                    end_time: None,
                    default_label: Some("Morning".to_string()),
                    slots: vec![],
                }],
            })
            .expect("save template");
        let lesson = vault
            .create_lesson(CreateLessonInput {
                title: "Music Time".to_string(),
                theme_ids: vec![],
            })
            .expect("create lesson");
        vault
            .add_timetable_slot_item(AddTimetableSlotItemInput {
                week_start_date: "2026-03-09".to_string(),
                week_row_id: template.rows[0].id.clone(),
                weekday: 1,
                item_kind: TimetableItemKind::Lesson,
                item_id: lesson.summary.id,
                target_index: None,
            })
            .expect("schedule lesson");

        let err = vault
            .export_timetable_week_bundle_to_dir_with_renderer(
                "2026-03-09",
                &out_dir,
                &FailingBundlePdfRenderer,
            )
            .expect_err("PDF renderer failure must abort weekly export");
        assert!(err.to_string().contains("simulated PDF failure"));
        assert!(
            !out_dir.join("Week_Prep_2026-03-09.zip").exists(),
            "partial weekly zip must be deleted on PDF error"
        );
    }
}
