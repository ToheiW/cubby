use std::collections::HashSet;

use serde::{Deserialize, Serialize};

use crate::vault::bundle::estimate_bundle_size_for_lessons;
use crate::vault::{
    Asset, AssetFilterKind, AssetGroup, AssetLibraryItem, BundleSizeEstimate, CalendarEvent,
    CalendarTodo, InboxItem, LessonDetail, LessonSummary, ListAssetsInput, ListLessonsInput,
    NavSelection, PrintProfile, Tag, Theme, TimetableSnapshot, Vault, VaultError, VaultInfo,
};

fn default_true() -> bool {
    true
}

fn filter_and_dedup_ids(ids: Vec<String>, allowed: &HashSet<&str>) -> Vec<String> {
    let mut seen = HashSet::new();
    ids.into_iter()
        .filter(|id| allowed.contains(id.as_str()) && seen.insert(id.clone()))
        .collect()
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct VaultSnapshotInput {
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub nav_selection: NavSelection,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub active_tag_id: Option<String>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub asset_filter_tag_ids: Vec<String>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub asset_filter_kind: Option<AssetFilterKind>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub asset_unused_only: bool,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub search_query: Option<String>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub active_lesson_id: Option<String>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub inspected_asset_id: Option<String>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub inspected_asset_group_id: Option<String>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub bundle_lesson_ids: Vec<String>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub timetable_week_start: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct VaultSnapshot {
    pub vault: VaultInfo,
    pub effective_nav_selection: NavSelection,
    pub effective_active_tag_id: Option<String>,
    pub effective_asset_filter_tag_ids: Vec<String>,
    pub themes: Vec<Theme>,
    pub tags: Vec<Tag>,
    pub scoped_asset_tags: Vec<Tag>,
    pub lessons: Vec<LessonSummary>,
    pub assets: Vec<Asset>,
    pub asset_library_items: Vec<AssetLibraryItem>,
    pub active_lesson: Option<LessonDetail>,
    pub inspected_asset: Option<Asset>,
    pub inspected_asset_lessons: Vec<LessonSummary>,
    pub inspected_asset_group: Option<AssetGroup>,
    pub inspected_asset_group_lessons: Vec<LessonSummary>,
    pub bundle_items: Vec<LessonSummary>,
    pub bundle_estimate: BundleSizeEstimate,
    pub inbox_items: Vec<InboxItem>,
    pub print_profiles: Vec<PrintProfile>,
    pub timetable: Option<TimetableSnapshot>,
    pub calendar_events: Vec<CalendarEvent>,
    pub calendar_todos: Vec<CalendarTodo>,
    pub classroom_unsorted_notes_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct AssetPickerInput {
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub filter: NavSelection,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub tag_ids: Vec<String>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub kind: Option<AssetFilterKind>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub search_query: Option<String>,
    #[serde(default = "default_true")]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub include_groups: bool,
}

impl Default for AssetPickerInput {
    fn default() -> Self {
        Self {
            filter: NavSelection::All,
            tag_ids: Vec::new(),
            kind: None,
            search_query: None,
            include_groups: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct AssetPickerResult {
    pub scoped_tags: Vec<Tag>,
    pub effective_tag_ids: Vec<String>,
    pub items: Vec<AssetLibraryItem>,
}

impl Vault {
    pub fn get_vault_snapshot(
        &self,
        input: VaultSnapshotInput,
    ) -> Result<VaultSnapshot, VaultError> {
        let tx = self.conn.unchecked_transaction()?;

        let inbox_items = self.scan_inbox_with_duplicates()?;
        let vault_info = self.info_with_inbox_count(inbox_items.len())?;
        let themes = self.list_themes()?;
        let tags = self.list_tags()?;
        let print_profiles = self.list_print_profiles()?;

        let theme_ids: HashSet<&str> = themes.iter().map(|t| t.id.as_str()).collect();
        let tag_ids: HashSet<&str> = tags.iter().map(|t| t.id.as_str()).collect();

        let effective_nav_selection = match input.nav_selection {
            NavSelection::Theme { theme_id } if theme_ids.contains(theme_id.as_str()) => {
                NavSelection::Theme { theme_id }
            }
            NavSelection::Theme { .. } => NavSelection::All,
            other => other,
        };

        let effective_active_tag_id = input
            .active_tag_id
            .filter(|id| tag_ids.contains(id.as_str()));

        let effective_asset_filter_tag_ids =
            filter_and_dedup_ids(input.asset_filter_tag_ids, &tag_ids);

        let scoped_asset_tags = self.list_scoped_asset_tags(effective_nav_selection.clone())?;
        let lessons = self.list_lessons(ListLessonsInput {
            filter: effective_nav_selection.clone(),
            tag_id: effective_active_tag_id.clone(),
            search_query: input.search_query.clone(),
        })?;
        let asset_library_items = self.list_asset_library_items(ListAssetsInput {
            filter: effective_nav_selection.clone(),
            tag_ids: effective_asset_filter_tag_ids.clone(),
            kind: input.asset_filter_kind,
            unused_only: input.asset_unused_only,
            search_query: input.search_query.clone(),
        })?;
        let assets = asset_library_items
            .iter()
            .filter_map(|item| match item {
                AssetLibraryItem::Asset { asset } => Some(asset.clone()),
                AssetLibraryItem::Group { .. } => None,
            })
            .collect();

        let active_lesson = match input.active_lesson_id.as_deref() {
            Some(lesson_id) => match self.get_lesson(lesson_id) {
                Ok(detail) => Some(detail),
                Err(VaultError::NotFound(_)) => None,
                Err(err) => return Err(err),
            },
            None => None,
        };

        let (inspected_asset, inspected_asset_lessons) = match input.inspected_asset_id.as_deref() {
            Some(asset_id) => match self.get_asset(asset_id) {
                Ok(asset) => {
                    let linked_lessons = self.list_asset_lessons(asset_id)?;
                    (Some(asset), linked_lessons)
                }
                Err(VaultError::NotFound(_)) => (None, Vec::new()),
                Err(err) => return Err(err),
            },
            None => (None, Vec::new()),
        };

        let (inspected_asset_group, inspected_asset_group_lessons) =
            match input.inspected_asset_group_id.as_deref() {
                Some(group_id) => match self.get_asset_group(group_id) {
                    Ok(group) => {
                        let linked_lessons = self.list_asset_group_lessons(group_id)?;
                        (Some(group), linked_lessons)
                    }
                    Err(VaultError::NotFound(_)) => (None, Vec::new()),
                    Err(err) => return Err(err),
                },
                None => (None, Vec::new()),
            };

        let surviving_bundle_details = self.get_lessons_batch(&input.bundle_lesson_ids, true)?;

        let bundle_estimate = estimate_bundle_size_for_lessons(&surviving_bundle_details);
        let bundle_items = surviving_bundle_details
            .into_iter()
            .map(|detail| detail.summary)
            .collect();

        let timetable = if effective_nav_selection == NavSelection::Timetable {
            Some(self.get_timetable_snapshot(input.timetable_week_start.as_deref())?)
        } else {
            None
        };

        let calendar_events = self.list_calendar_events()?;
        let calendar_todos = self.list_calendar_todos()?;
        let classroom_unsorted_notes_count = self.count_active_classroom_unsorted_notes()?;

        tx.commit()?;

        Ok(VaultSnapshot {
            vault: vault_info,
            effective_nav_selection,
            effective_active_tag_id,
            effective_asset_filter_tag_ids,
            themes,
            tags,
            scoped_asset_tags,
            lessons,
            assets,
            asset_library_items,
            active_lesson,
            inspected_asset,
            inspected_asset_lessons,
            inspected_asset_group,
            inspected_asset_group_lessons,
            bundle_items,
            bundle_estimate,
            inbox_items,
            print_profiles,
            timetable,
            calendar_events,
            calendar_todos,
            classroom_unsorted_notes_count,
        })
    }

    pub fn get_asset_picker_items(
        &self,
        input: AssetPickerInput,
    ) -> Result<AssetPickerResult, VaultError> {
        let tx = self.conn.unchecked_transaction()?;

        let scoped_tags =
            self.list_scoped_asset_tags_with_groups(input.filter.clone(), input.include_groups)?;
        let scoped_tag_ids: HashSet<&str> = scoped_tags.iter().map(|t| t.id.as_str()).collect();

        let effective_tag_ids = filter_and_dedup_ids(input.tag_ids, &scoped_tag_ids);

        let items = if input.include_groups {
            self.list_asset_library_items(ListAssetsInput {
                filter: input.filter,
                tag_ids: effective_tag_ids.clone(),
                kind: input.kind,
                unused_only: false,
                search_query: input.search_query,
            })?
        } else if input.kind == Some(AssetFilterKind::Group) {
            Vec::new()
        } else {
            self.list_assets(ListAssetsInput {
                filter: input.filter,
                tag_ids: effective_tag_ids.clone(),
                kind: input.kind,
                unused_only: false,
                search_query: input.search_query,
            })?
            .into_iter()
            .map(|asset| AssetLibraryItem::Asset { asset })
            .collect()
        };

        tx.commit()?;

        Ok(AssetPickerResult {
            scoped_tags,
            effective_tag_ids,
            items,
        })
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use tempfile::TempDir;

    use super::*;
    use crate::vault::{
        CreateAssetGroupInput, CreateLessonInput, CreateTextAssetInput, CreateThemeInput,
        ImportFileAssetsInput,
    };

    #[test]
    fn get_vault_snapshot_returns_exact_counts_and_filtered_collections() {
        let dir = TempDir::new().expect("temp dir");
        let mut vault = Vault::create(&dir.path().join("SnapshotVault")).expect("create vault");

        let weather = vault
            .create_theme(CreateThemeInput {
                name: "Weather".to_string(),
                icon: "cloud".to_string(),
                color: "sky".to_string(),
            })
            .expect("create weather");
        let music = vault
            .create_theme(CreateThemeInput {
                name: "Music".to_string(),
                icon: "music".to_string(),
                color: "violet".to_string(),
            })
            .expect("create music");

        let rain_lesson = vault
            .create_lesson(CreateLessonInput {
                title: "Rainstorm Song".to_string(),
                theme_ids: vec![weather.id.clone()],
            })
            .expect("create rain lesson");
        vault
            .attach_tag_to_lesson(&rain_lesson.summary.id, "Songs")
            .expect("attach tag to rain lesson");

        vault
            .create_lesson(CreateLessonInput {
                title: "Drum Circle".to_string(),
                theme_ids: vec![music.id.clone()],
            })
            .expect("create drum lesson");

        let weather_asset = vault
            .create_text_asset(CreateTextAssetInput {
                title: "Rain Chant".to_string(),
                theme_ids: Some(vec![weather.id.clone()]),
                tag_names: vec!["Warmup".to_string()],
                lesson_id: Some(rain_lesson.summary.id.clone()),
                ..Default::default()
            })
            .expect("create weather asset");
        vault
            .create_text_asset(CreateTextAssetInput {
                title: "Drum Notes".to_string(),
                theme_ids: Some(vec![music.id.clone()]),
                tag_names: vec!["Rhythm".to_string()],
                ..Default::default()
            })
            .expect("create music asset");

        let snapshot = vault
            .get_vault_snapshot(VaultSnapshotInput {
                nav_selection: NavSelection::Theme {
                    theme_id: weather.id.clone(),
                },
                asset_filter_kind: Some(AssetFilterKind::Text),
                ..Default::default()
            })
            .expect("get_vault_snapshot");

        assert!(vault.conn().is_autocommit(), "transaction must commit cleanly");
        assert_eq!(snapshot.vault.name, "SnapshotVault");
        assert_eq!(snapshot.vault.theme_count, 2);
        assert_eq!(snapshot.vault.lesson_count, 2);
        assert_eq!(snapshot.vault.asset_count, 2);
        assert_eq!(
            snapshot.effective_nav_selection,
            NavSelection::Theme {
                theme_id: weather.id.clone()
            }
        );
        assert_eq!(snapshot.effective_active_tag_id, None);
        assert!(snapshot.effective_asset_filter_tag_ids.is_empty());
        assert_eq!(snapshot.themes.len(), 2);
        assert_eq!(snapshot.tags.len(), 3);
        assert_eq!(
            snapshot
                .scoped_asset_tags
                .iter()
                .map(|t| t.name.as_str())
                .collect::<Vec<_>>(),
            vec!["Warmup"]
        );
        assert_eq!(
            snapshot
                .lessons
                .iter()
                .map(|l| l.id.as_str())
                .collect::<Vec<_>>(),
            vec![rain_lesson.summary.id.as_str()]
        );
        assert_eq!(
            snapshot
                .assets
                .iter()
                .map(|a| a.id.as_str())
                .collect::<Vec<_>>(),
            vec![weather_asset.id.as_str()]
        );
        assert!(snapshot.active_lesson.is_none());
        assert!(snapshot.inspected_asset.is_none());
        assert!(snapshot.inspected_asset_lessons.is_empty());
        assert!(snapshot.inspected_asset_group.is_none());
        assert!(snapshot.inspected_asset_group_lessons.is_empty());
        assert!(snapshot.bundle_items.is_empty());
        assert_eq!(snapshot.bundle_estimate.total_bytes, 0);
        assert_eq!(snapshot.bundle_estimate.asset_count, 0);
        assert!(snapshot.bundle_estimate.missing_assets.is_empty());
    }

    #[test]
    fn get_vault_snapshot_normalizes_stale_theme_and_tag_filters_in_single_pass() {
        let dir = TempDir::new().expect("temp dir");
        let mut vault = Vault::create(&dir.path().join("NormalizeVault")).expect("create vault");

        let weather = vault
            .create_theme(CreateThemeInput {
                name: "Weather".to_string(),
                icon: "cloud".to_string(),
                color: "sky".to_string(),
            })
            .expect("create weather");

        let lesson = vault
            .create_lesson(CreateLessonInput {
                title: "Sunny Day".to_string(),
                theme_ids: vec![weather.id.clone()],
            })
            .expect("create lesson");
        let asset = vault
            .create_text_asset(CreateTextAssetInput {
                title: "Sun Poem".to_string(),
                tag_names: vec!["Warmup".to_string(), "Circle".to_string()],
                ..Default::default()
            })
            .expect("create asset");

        let warmup_id = asset
            .tags
            .iter()
            .find(|t| t.name == "Warmup")
            .expect("Warmup tag")
            .id
            .clone();
        let circle_id = asset
            .tags
            .iter()
            .find(|t| t.name == "Circle")
            .expect("Circle tag")
            .id
            .clone();

        vault.delete_theme(&weather.id).expect("delete weather");

        let snapshot = vault
            .get_vault_snapshot(VaultSnapshotInput {
                nav_selection: NavSelection::Theme {
                    theme_id: weather.id.clone(),
                },
                active_tag_id: Some("deleted-tag-id".to_string()),
                asset_filter_tag_ids: vec![
                    "deleted-tag-a".to_string(),
                    circle_id.clone(),
                    warmup_id.clone(),
                    circle_id.clone(),
                    "deleted-tag-b".to_string(),
                ],
                ..Default::default()
            })
            .expect("get_vault_snapshot");

        assert_eq!(snapshot.effective_nav_selection, NavSelection::All);
        assert_eq!(snapshot.effective_active_tag_id, None);
        assert_eq!(
            snapshot.effective_asset_filter_tag_ids,
            vec![circle_id.clone(), warmup_id.clone()]
        );
        assert_eq!(
            snapshot
                .lessons
                .iter()
                .map(|l| l.id.as_str())
                .collect::<Vec<_>>(),
            vec![lesson.summary.id.as_str()]
        );
        assert_eq!(
            snapshot
                .assets
                .iter()
                .map(|a| a.id.as_str())
                .collect::<Vec<_>>(),
            vec![asset.id.as_str()]
        );
        assert_eq!(snapshot.scoped_asset_tags.len(), 2);
    }

    #[test]
    fn get_vault_snapshot_resolves_active_lesson_and_inspected_entities_and_handles_missing_ids() {
        let dir = TempDir::new().expect("temp dir");
        let mut vault = Vault::create(&dir.path().join("FocusVault")).expect("create vault");

        let weather = vault
            .create_theme(CreateThemeInput {
                name: "Weather".to_string(),
                icon: "cloud".to_string(),
                color: "sky".to_string(),
            })
            .expect("create weather");
        let music = vault
            .create_theme(CreateThemeInput {
                name: "Music".to_string(),
                icon: "music".to_string(),
                color: "violet".to_string(),
            })
            .expect("create music");

        let lesson = vault
            .create_lesson(CreateLessonInput {
                title: "Rainstorm".to_string(),
                theme_ids: vec![weather.id.clone()],
            })
            .expect("create lesson");

        let src_file = dir.path().join("poster.pdf");
        fs::write(&src_file, b"%PDF-1.4 weather poster").expect("write fixture");
        let imported = vault
            .import_file_assets(ImportFileAssetsInput {
                source_paths: vec![src_file.to_string_lossy().into_owned()],
                lesson_id: Some(lesson.summary.id.clone()),
                group_id: None,
                theme_ids: vec![weather.id.clone()],
                tag_names: vec![],
                move_originals: false,
            })
            .expect("import pdf");
        let asset = &imported.assets[0];

        let group = vault
            .create_asset_group(CreateAssetGroupInput {
                title: Some("Storm Pack".to_string()),
                asset_ids: vec![],
                theme_ids: vec![weather.id.clone()],
                tag_names: vec![],
            })
            .expect("create group");
        vault
            .link_asset_groups_to_lesson(&lesson.summary.id, &[group.id.clone()])
            .expect("link group");

        let canonical = vault
            .root()
            .join(asset.relative_path.as_ref().expect("rel path"));
        fs::remove_file(&canonical).expect("unlink asset file");

        let snapshot = vault
            .get_vault_snapshot(VaultSnapshotInput {
                nav_selection: NavSelection::Theme {
                    theme_id: music.id.clone(),
                },
                asset_filter_kind: Some(AssetFilterKind::Text),
                active_lesson_id: Some(lesson.summary.id.clone()),
                inspected_asset_id: Some(asset.id.clone()),
                inspected_asset_group_id: Some(group.id.clone()),
                ..Default::default()
            })
            .expect("get_vault_snapshot");

        assert!(snapshot.assets.is_empty());
        let active = snapshot.active_lesson.expect("active lesson resolved");
        assert_eq!(active.summary.id, lesson.summary.id);
        assert_eq!(active.assets.len(), 1);
        assert!(active.assets[0].is_missing);

        let inspected = snapshot.inspected_asset.expect("inspected asset resolved");
        assert_eq!(inspected.id, asset.id);
        assert!(inspected.is_missing);
        assert_eq!(
            snapshot
                .inspected_asset_lessons
                .iter()
                .map(|l| l.id.as_str())
                .collect::<Vec<_>>(),
            vec![lesson.summary.id.as_str()]
        );

        let inspected_group = snapshot
            .inspected_asset_group
            .expect("inspected group resolved");
        assert_eq!(inspected_group.id, group.id);
        assert_eq!(
            snapshot
                .inspected_asset_group_lessons
                .iter()
                .map(|l| l.id.as_str())
                .collect::<Vec<_>>(),
            vec![lesson.summary.id.as_str()]
        );

        let missing_snapshot = vault
            .get_vault_snapshot(VaultSnapshotInput {
                active_lesson_id: Some("missing-lesson-id".to_string()),
                inspected_asset_id: Some("missing-asset-id".to_string()),
                inspected_asset_group_id: Some("missing-group-id".to_string()),
                ..Default::default()
            })
            .expect("get_vault_snapshot missing");
        assert!(missing_snapshot.active_lesson.is_none());
        assert!(missing_snapshot.inspected_asset.is_none());
        assert!(missing_snapshot.inspected_asset_lessons.is_empty());
        assert!(missing_snapshot.inspected_asset_group.is_none());
        assert!(missing_snapshot.inspected_asset_group_lessons.is_empty());
    }

    #[test]
    fn get_vault_snapshot_reconciles_bundle_items_in_user_order_and_computes_estimate() {
        let dir = TempDir::new().expect("temp dir");
        let mut vault =
            Vault::create(&dir.path().join("BundleSnapshotVault")).expect("create vault");

        let first = vault
            .create_lesson(CreateLessonInput {
                title: "Alpha Lesson".to_string(),
                theme_ids: vec![],
            })
            .expect("create first");
        let second = vault
            .create_lesson(CreateLessonInput {
                title: "Beta Lesson".to_string(),
                theme_ids: vec![],
            })
            .expect("create second");
        let doomed = vault
            .create_lesson(CreateLessonInput {
                title: "Doomed Lesson".to_string(),
                theme_ids: vec![],
            })
            .expect("create doomed");

        let present_src = dir.path().join("track.mp3");
        fs::write(&present_src, vec![0u8; 4096]).expect("write mp3");
        let missing_src = dir.path().join("lost.pdf");
        fs::write(&missing_src, b"%PDF-1.4 missing").expect("write pdf");

        vault
            .import_file_assets(ImportFileAssetsInput {
                source_paths: vec![present_src.to_string_lossy().into_owned()],
                lesson_id: Some(second.summary.id.clone()),
                group_id: None,
                theme_ids: vec![],
                tag_names: vec![],
                move_originals: false,
            })
            .expect("import present");
        let missing_import = vault
            .import_file_assets(ImportFileAssetsInput {
                source_paths: vec![missing_src.to_string_lossy().into_owned()],
                lesson_id: Some(first.summary.id.clone()),
                group_id: None,
                theme_ids: vec![],
                tag_names: vec![],
                move_originals: false,
            })
            .expect("import missing");
        let missing_asset = &missing_import.assets[0];
        fs::remove_file(
            vault
                .root()
                .join(missing_asset.relative_path.as_ref().expect("rel path")),
        )
        .expect("unlink missing asset");

        vault
            .delete_lesson(&doomed.summary.id)
            .expect("delete doomed");

        let snapshot = vault
            .get_vault_snapshot(VaultSnapshotInput {
                bundle_lesson_ids: vec![
                    doomed.summary.id.clone(),
                    second.summary.id.clone(),
                    first.summary.id.clone(),
                    second.summary.id.clone(),
                    "nonexistent-lesson".to_string(),
                ],
                ..Default::default()
            })
            .expect("get_vault_snapshot");

        assert_eq!(
            snapshot
                .bundle_items
                .iter()
                .map(|l| l.id.as_str())
                .collect::<Vec<_>>(),
            vec![second.summary.id.as_str(), first.summary.id.as_str()]
        );

        let expected_estimate = vault
            .estimate_bundle_size(&[second.summary.id.clone(), first.summary.id.clone()])
            .expect("estimate");
        assert_eq!(snapshot.bundle_estimate, expected_estimate);
        assert_eq!(snapshot.bundle_estimate.asset_count, 1);
        assert_eq!(snapshot.bundle_estimate.missing_assets.len(), 1);
        assert_eq!(
            snapshot.bundle_estimate.missing_assets[0].asset_id,
            missing_asset.id
        );

        let empty_bundle = vault
            .get_vault_snapshot(VaultSnapshotInput {
                bundle_lesson_ids: vec![doomed.summary.id, "also-missing".to_string()],
                ..Default::default()
            })
            .expect("get_vault_snapshot empty");
        assert!(empty_bundle.bundle_items.is_empty());
        assert_eq!(empty_bundle.bundle_estimate.total_bytes, 0);
        assert_eq!(empty_bundle.bundle_estimate.asset_count, 0);
        assert!(empty_bundle.bundle_estimate.missing_assets.is_empty());
    }

    #[test]
    fn get_asset_picker_items_respects_include_groups_for_items_and_scoped_tags() {
        let dir = TempDir::new().expect("temp dir");
        let mut vault = Vault::create(&dir.path().join("PickerGroupsVault")).expect("create vault");

        let weather = vault
            .create_theme(CreateThemeInput {
                name: "Weather".to_string(),
                icon: "cloud".to_string(),
                color: "sky".to_string(),
            })
            .expect("create weather");

        let standalone = vault
            .create_text_asset(CreateTextAssetInput {
                title: "Rain Chant".to_string(),
                theme_ids: Some(vec![weather.id.clone()]),
                tag_names: vec!["StandaloneTag".to_string(), "SharedTag".to_string()],
                ..Default::default()
            })
            .expect("create standalone asset");

        let grouped_member = vault
            .create_text_asset(CreateTextAssetInput {
                title: "Thunder Lyrics".to_string(),
                ..Default::default()
            })
            .expect("create member asset");

        let group = vault
            .create_asset_group(CreateAssetGroupInput {
                title: Some("Storm Pack".to_string()),
                asset_ids: vec![grouped_member.id.clone()],
                theme_ids: vec![weather.id.clone()],
                tag_names: vec!["GroupOnlyTag".to_string(), "SharedTag".to_string()],
            })
            .expect("create group");

        // include_groups: true (default) returns both standalone Asset and Asset Group,
        // and scoped_tags includes GroupOnlyTag, SharedTag, StandaloneTag.
        let with_groups = vault
            .get_asset_picker_items(AssetPickerInput {
                filter: NavSelection::Theme {
                    theme_id: weather.id.clone(),
                },
                ..Default::default()
            })
            .expect("picker with groups");

        assert!(vault.conn().is_autocommit(), "transaction must commit cleanly");
        assert_eq!(
            with_groups
                .scoped_tags
                .iter()
                .map(|t| t.name.as_str())
                .collect::<Vec<_>>(),
            vec!["GroupOnlyTag", "SharedTag", "StandaloneTag"]
        );
        assert!(with_groups.effective_tag_ids.is_empty());
        assert_eq!(with_groups.items.len(), 2);
        assert!(with_groups.items.iter().any(|item| matches!(
            item,
            AssetLibraryItem::Asset { asset } if asset.id == standalone.id
        )));
        assert!(with_groups.items.iter().any(|item| matches!(
            item,
            AssetLibraryItem::Group { group: g } if g.id == group.id
        )));

        // include_groups: false excludes Asset Groups from both items and scoped_tags.
        let standalone_only = vault
            .get_asset_picker_items(AssetPickerInput {
                filter: NavSelection::Theme {
                    theme_id: weather.id.clone(),
                },
                include_groups: false,
                ..Default::default()
            })
            .expect("picker standalone only");

        assert_eq!(
            standalone_only
                .scoped_tags
                .iter()
                .map(|t| t.name.as_str())
                .collect::<Vec<_>>(),
            vec!["SharedTag", "StandaloneTag"]
        );
        assert_eq!(standalone_only.items.len(), 1);
        assert!(matches!(
            &standalone_only.items[0],
            AssetLibraryItem::Asset { asset } if asset.id == standalone.id
        ));

        // include_groups: false + kind: Group returns empty items while preserving standalone scoped_tags & effective_tag_ids.
        let standalone_tag_id = standalone_only
            .scoped_tags
            .iter()
            .find(|t| t.name == "StandaloneTag")
            .expect("StandaloneTag")
            .id
            .clone();
        let group_kind_excluded = vault
            .get_asset_picker_items(AssetPickerInput {
                filter: NavSelection::Theme {
                    theme_id: weather.id,
                },
                tag_ids: vec![standalone_tag_id.clone()],
                kind: Some(AssetFilterKind::Group),
                include_groups: false,
                ..Default::default()
            })
            .expect("picker group kind when groups excluded");

        assert!(group_kind_excluded.items.is_empty());
        assert_eq!(
            group_kind_excluded
                .scoped_tags
                .iter()
                .map(|t| t.name.as_str())
                .collect::<Vec<_>>(),
            vec!["SharedTag", "StandaloneTag"]
        );
        assert_eq!(group_kind_excluded.effective_tag_ids, vec![standalone_tag_id]);
    }

    #[test]
    fn get_asset_picker_items_prunes_and_deduplicates_stale_tags_across_scopes() {
        let dir = TempDir::new().expect("temp dir");
        let mut vault = Vault::create(&dir.path().join("PickerPruneVault")).expect("create vault");

        let weather = vault
            .create_theme(CreateThemeInput {
                name: "Weather".to_string(),
                icon: "cloud".to_string(),
                color: "sky".to_string(),
            })
            .expect("create weather");
        let music = vault
            .create_theme(CreateThemeInput {
                name: "Music".to_string(),
                icon: "music".to_string(),
                color: "violet".to_string(),
            })
            .expect("create music");

        let weather_asset = vault
            .create_text_asset(CreateTextAssetInput {
                title: "Rain Chant".to_string(),
                theme_ids: Some(vec![weather.id.clone()]),
                tag_names: vec!["WeatherOnly".to_string(), "Shared".to_string()],
                ..Default::default()
            })
            .expect("create weather asset");
        let music_asset = vault
            .create_text_asset(CreateTextAssetInput {
                title: "Drum Beat".to_string(),
                theme_ids: Some(vec![music.id.clone()]),
                tag_names: vec!["MusicOnly".to_string(), "Shared".to_string()],
                ..Default::default()
            })
            .expect("create music asset");
        let unassigned_asset = vault
            .create_text_asset(CreateTextAssetInput {
                title: "Free Play".to_string(),
                theme_ids: Some(vec![]),
                tag_names: vec!["UnassignedOnly".to_string()],
                ..Default::default()
            })
            .expect("create unassigned asset");

        let weather_only_id = weather_asset
            .tags
            .iter()
            .find(|t| t.name == "WeatherOnly")
            .unwrap()
            .id
            .clone();
        let shared_id = weather_asset
            .tags
            .iter()
            .find(|t| t.name == "Shared")
            .unwrap()
            .id
            .clone();
        let music_only_id = music_asset
            .tags
            .iter()
            .find(|t| t.name == "MusicOnly")
            .unwrap()
            .id
            .clone();
        let unassigned_only_id = unassigned_asset
            .tags
            .iter()
            .find(|t| t.name == "UnassignedOnly")
            .unwrap()
            .id
            .clone();

        // Switch to Music scope while carrying stale WeatherOnly, deleted, and duplicate tag IDs.
        let music_res = vault
            .get_asset_picker_items(AssetPickerInput {
                filter: NavSelection::Theme {
                    theme_id: music.id,
                },
                tag_ids: vec![
                    weather_only_id.clone(),
                    music_only_id.clone(),
                    "deleted-tag".to_string(),
                    shared_id.clone(),
                    music_only_id.clone(),
                ],
                ..Default::default()
            })
            .expect("music picker");

        // Preserves order of surviving tags and deduplicates.
        assert_eq!(
            music_res.effective_tag_ids,
            vec![music_only_id.clone(), shared_id.clone()]
        );
        assert_eq!(music_res.items.len(), 1);
        assert!(matches!(
            &music_res.items[0],
            AssetLibraryItem::Asset { asset } if asset.id == music_asset.id
        ));

        // Unassigned scope prunes all Theme-only tags and returns unassigned_asset without empty flash.
        let unassigned_res = vault
            .get_asset_picker_items(AssetPickerInput {
                filter: NavSelection::Unassigned,
                tag_ids: vec![weather_only_id, music_only_id],
                include_groups: false,
                ..Default::default()
            })
            .expect("unassigned picker");

        assert!(unassigned_res.effective_tag_ids.is_empty());
        assert_eq!(
            unassigned_res
                .scoped_tags
                .iter()
                .map(|t| t.id.as_str())
                .collect::<Vec<_>>(),
            vec![unassigned_only_id.as_str()]
        );
        assert_eq!(unassigned_res.items.len(), 1);
        assert!(matches!(
            &unassigned_res.items[0],
            AssetLibraryItem::Asset { asset } if asset.id == unassigned_asset.id
        ));
    }

    #[test]
    fn get_asset_picker_items_filters_by_kind_and_search_query_in_both_modes() {
        let dir = TempDir::new().expect("temp dir");
        let mut vault = Vault::create(&dir.path().join("PickerFilterVault")).expect("create vault");

        let pdf_src = dir.path().join("rainbow_cards.pdf");
        fs::write(&pdf_src, b"%PDF-1.4 rainbow").expect("write pdf");
        let pdf_asset = vault
            .import_file_assets(ImportFileAssetsInput {
                source_paths: vec![pdf_src.to_string_lossy().into_owned()],
                ..Default::default()
            })
            .expect("import pdf")
            .assets
            .remove(0);

        let text_asset = vault
            .create_text_asset(CreateTextAssetInput {
                title: "Rainbow Warmup".to_string(),
                notes_markdown: "Clap on every color".to_string(),
                ..Default::default()
            })
            .expect("create text asset");

        let group_pdf_src = dir.path().join("storm_sheet.pdf");
        fs::write(&group_pdf_src, b"%PDF-1.4 storm").expect("write group pdf");
        let group_pdf = vault
            .import_file_assets(ImportFileAssetsInput {
                source_paths: vec![group_pdf_src.to_string_lossy().into_owned()],
                ..Default::default()
            })
            .expect("import group pdf")
            .assets
            .remove(0);

        let group = vault
            .create_asset_group(CreateAssetGroupInput {
                title: Some("Rainbow Pack".to_string()),
                asset_ids: vec![group_pdf.id.clone()],
                ..Default::default()
            })
            .expect("create group");

        // include_groups: true + kind: Group returns only the Asset Group.
        let only_groups = vault
            .get_asset_picker_items(AssetPickerInput {
                kind: Some(AssetFilterKind::Group),
                include_groups: true,
                ..Default::default()
            })
            .expect("filter kind group");
        assert_eq!(only_groups.items.len(), 1);
        assert!(matches!(
            &only_groups.items[0],
            AssetLibraryItem::Group { group: g } if g.id == group.id
        ));

        // include_groups: true + kind: Pdf returns standalone PDF + Asset Group containing a PDF.
        let pdf_with_groups = vault
            .get_asset_picker_items(AssetPickerInput {
                kind: Some(AssetFilterKind::Pdf),
                include_groups: true,
                ..Default::default()
            })
            .expect("filter kind pdf with groups");
        assert_eq!(pdf_with_groups.items.len(), 2);

        // include_groups: false + kind: Pdf returns only the standalone PDF.
        let pdf_standalone = vault
            .get_asset_picker_items(AssetPickerInput {
                kind: Some(AssetFilterKind::Pdf),
                include_groups: false,
                ..Default::default()
            })
            .expect("filter kind pdf standalone");
        assert_eq!(pdf_standalone.items.len(), 1);
        assert!(matches!(
            &pdf_standalone.items[0],
            AssetLibraryItem::Asset { asset } if asset.id == pdf_asset.id
        ));

        // Search query "rainbow" with include_groups: true matches pdf_asset, text_asset, and group.
        let search_with_groups = vault
            .get_asset_picker_items(AssetPickerInput {
                search_query: Some("rainbow".to_string()),
                include_groups: true,
                ..Default::default()
            })
            .expect("search rainbow with groups");
        assert_eq!(search_with_groups.items.len(), 3);

        // Search query "rainbow" with include_groups: false + kind: Text matches only text_asset.
        let search_standalone_text = vault
            .get_asset_picker_items(AssetPickerInput {
                kind: Some(AssetFilterKind::Text),
                search_query: Some("rainbow".to_string()),
                include_groups: false,
                ..Default::default()
            })
            .expect("search rainbow standalone text");
        assert_eq!(search_standalone_text.items.len(), 1);
        assert!(matches!(
            &search_standalone_text.items[0],
            AssetLibraryItem::Asset { asset } if asset.id == text_asset.id
        ));
    }

    #[test]
    fn get_vault_snapshot_reconciles_timetable_projection_only_when_nav_is_timetable() {
        use crate::vault::{
            SaveScheduleTemplateInput, ScheduleTemplateRowInput, ScheduleTemplateSlotInput,
            SetTimetableWeekNoteInput,
        };

        let dir = TempDir::new().expect("temp dir");
        let mut vault =
            Vault::create(&dir.path().join("TimetableSnapshotVault")).expect("create vault");

        vault
            .create_lesson(CreateLessonInput {
                title: "Circle Song".to_string(),
                theme_ids: vec![],
            })
            .expect("create lesson");
        vault
            .save_schedule_template(SaveScheduleTemplateInput {
                active_weekdays: vec![1, 2, 3, 4, 5],
                rows: vec![ScheduleTemplateRowInput {
                    id: None,
                    start_time: "08:30".to_string(),
                    end_time: Some("09:00".to_string()),
                    default_label: Some("Circle Time".to_string()),
                    slots: vec![ScheduleTemplateSlotInput {
                        weekday: 2,
                        label_override: Some("P.E.".to_string()),
                        no_plan_needed: true,
                    }],
                }],
            })
            .expect("save schedule template");

        // Non-timetable nav omits timetable projection and returns library items
        let all_snap = vault
            .get_vault_snapshot(VaultSnapshotInput::default())
            .expect("all snapshot");
        assert!(all_snap.timetable.is_none());
        assert_eq!(all_snap.lessons.len(), 1);

        // Timetable nav returns template + resolved week and leaves library lists empty
        let tt_snap = vault
            .get_vault_snapshot(VaultSnapshotInput {
                nav_selection: NavSelection::Timetable,
                timetable_week_start: Some("2026-03-11".to_string()),
                ..Default::default()
            })
            .expect("timetable snapshot");
        assert!(vault.conn().is_autocommit());
        assert_eq!(tt_snap.effective_nav_selection, NavSelection::Timetable);
        assert!(tt_snap.lessons.is_empty());
        assert!(tt_snap.assets.is_empty());
        assert!(tt_snap.asset_library_items.is_empty());
        assert_eq!(tt_snap.vault.lesson_count, 1);

        let tt = tt_snap.timetable.expect("timetable snapshot present");
        assert_eq!(tt.week.week_start_date, "2026-03-09");
        assert!(!tt.week.is_materialized);
        assert!(!tt.template_differs);
        assert_eq!(tt.template.rows.len(), 1);
        assert_eq!(tt.week.rows[0].slots[1].effective_label.as_deref(), Some("P.E."));
        assert!(tt.week.rows[0].slots[1].effective_no_plan_needed);

        vault
            .set_timetable_week_note(SetTimetableWeekNoteInput {
                week_start_date: "2026-03-09".to_string(),
                note: Some("Parent Visit Week".to_string()),
            })
            .expect("set week note");

        let refreshed = vault
            .get_vault_snapshot(VaultSnapshotInput {
                nav_selection: NavSelection::Timetable,
                timetable_week_start: Some("2026-03-09".to_string()),
                ..Default::default()
            })
            .expect("refreshed timetable snapshot");
        let refreshed_tt = refreshed.timetable.expect("timetable present");
        assert!(refreshed_tt.week.is_materialized);
        assert_eq!(refreshed_tt.week.note.as_deref(), Some("Parent Visit Week"));
    }

    #[test]
    fn get_vault_snapshot_includes_calendar_events_and_todos_across_all_nav_views() {
        use crate::vault::{CreateCalendarEventInput, CreateCalendarTodoInput};

        let dir = TempDir::new().expect("temp dir");
        let mut vault =
            Vault::create(&dir.path().join("CalendarSnapshotVault")).expect("create vault");

        vault
            .create_lesson(CreateLessonInput {
                title: "Winter Circle".to_string(),
                theme_ids: vec![],
            })
            .expect("create lesson");

        let event = vault
            .create_calendar_event(CreateCalendarEventInput {
                title: "Christmas Performance".to_string(),
                start_date: "2026-12-18".to_string(),
                color: Some("amber".to_string()),
                ..Default::default()
            })
            .expect("create calendar event");

        let todo = vault
            .create_calendar_todo(CreateCalendarTodoInput {
                title: "Send costume note".to_string(),
                due_date: Some("2026-12-10".to_string()),
                event_id: Some(event.id.clone()),
                ..Default::default()
            })
            .expect("create calendar todo");

        // Included even when viewing All
        let all_snap = vault
            .get_vault_snapshot(VaultSnapshotInput::default())
            .expect("all snapshot");
        assert_eq!(all_snap.calendar_events, vec![event.clone()]);
        assert_eq!(all_snap.calendar_todos, vec![todo.clone()]);
        assert_eq!(all_snap.lessons.len(), 1);

        // Included on Timetable nav as well (read-only day header feed)
        let tt_snap = vault
            .get_vault_snapshot(VaultSnapshotInput {
                nav_selection: NavSelection::Timetable,
                timetable_week_start: Some("2026-12-14".to_string()),
                ..Default::default()
            })
            .expect("timetable snapshot");
        assert_eq!(tt_snap.calendar_events, vec![event.clone()]);
        assert_eq!(tt_snap.calendar_todos, vec![todo.clone()]);

        // Calendar nav omits library lists and timetable projection while returning calendar data
        let cal_snap = vault
            .get_vault_snapshot(VaultSnapshotInput {
                nav_selection: NavSelection::Calendar,
                ..Default::default()
            })
            .expect("calendar snapshot");
        assert!(vault.conn().is_autocommit());
        assert_eq!(cal_snap.effective_nav_selection, NavSelection::Calendar);
        assert!(cal_snap.lessons.is_empty());
        assert!(cal_snap.assets.is_empty());
        assert!(cal_snap.asset_library_items.is_empty());
        assert!(cal_snap.scoped_asset_tags.is_empty());
        assert!(cal_snap.timetable.is_none());
        assert_eq!(cal_snap.calendar_events, vec![event]);
        assert_eq!(cal_snap.calendar_todos, vec![todo]);
    }
}
