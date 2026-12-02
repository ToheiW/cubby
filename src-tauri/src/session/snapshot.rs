use std::collections::HashSet;

use crate::session::{VaultSession, VaultSnapshot, VaultSnapshotInput};
use crate::vault::{
    estimate_bundle_size_for_lessons, AssetLibraryItem, ListAssetsInput, ListLessonsInput,
    NavSelection, VaultError,
};

impl VaultSession {
    pub(super) fn get_vault_snapshot(
        &self,
        input: VaultSnapshotInput,
    ) -> Result<VaultSnapshot, VaultError> {
        self.with_vault(|vault| {
            let vault_info = vault.info()?;
            let themes = vault.list_themes()?;
            let tags = vault.list_tags()?;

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

            let mut seen_filter_tags = HashSet::new();
            let effective_asset_filter_tag_ids: Vec<String> = input
                .asset_filter_tag_ids
                .into_iter()
                .filter(|id| {
                    tag_ids.contains(id.as_str()) && seen_filter_tags.insert(id.clone())
                })
                .collect();

            let scoped_asset_tags =
                vault.list_scoped_asset_tags(effective_nav_selection.clone())?;
            let lessons = vault.list_lessons(ListLessonsInput {
                filter: effective_nav_selection.clone(),
                tag_id: effective_active_tag_id.clone(),
                search_query: input.search_query.clone(),
            })?;
            let asset_library_items = vault.list_asset_library_items(ListAssetsInput {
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
                Some(lesson_id) => match vault.get_lesson(lesson_id) {
                    Ok(detail) => Some(detail),
                    Err(VaultError::NotFound(_)) => None,
                    Err(err) => return Err(err),
                },
                None => None,
            };

            let (inspected_asset, inspected_asset_lessons) =
                match input.inspected_asset_id.as_deref() {
                    Some(asset_id) => match vault.get_asset(asset_id) {
                        Ok(asset) => {
                            let linked_lessons = vault.list_asset_lessons(asset_id)?;
                            (Some(asset), linked_lessons)
                        }
                        Err(VaultError::NotFound(_)) => (None, Vec::new()),
                        Err(err) => return Err(err),
                    },
                    None => (None, Vec::new()),
                };

            let (inspected_asset_group, inspected_asset_group_lessons) =
                match input.inspected_asset_group_id.as_deref() {
                    Some(group_id) => match vault.get_asset_group(group_id) {
                        Ok(group) => {
                            let linked_lessons = vault.list_asset_group_lessons(group_id)?;
                            (Some(group), linked_lessons)
                        }
                        Err(VaultError::NotFound(_)) => (None, Vec::new()),
                        Err(err) => return Err(err),
                    },
                    None => (None, Vec::new()),
                };

            let mut seen_bundle_ids = HashSet::new();
            let mut surviving_bundle_details = Vec::with_capacity(input.bundle_lesson_ids.len());
            for lesson_id in &input.bundle_lesson_ids {
                if !seen_bundle_ids.insert(lesson_id.as_str()) {
                    continue;
                }
                match vault.get_lesson(lesson_id) {
                    Ok(detail) => surviving_bundle_details.push(detail),
                    Err(VaultError::NotFound(_)) => continue,
                    Err(err) => return Err(err),
                }
            }

            let bundle_estimate = estimate_bundle_size_for_lessons(&surviving_bundle_details);
            let bundle_items = surviving_bundle_details
                .into_iter()
                .map(|detail| detail.summary)
                .collect();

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
            })
        })
    }
}
