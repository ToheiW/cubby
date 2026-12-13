use crate::vault::{ListAssetsInput, ListLessonsInput, NavSelection, Vault, VaultError};

use super::{
    TimetableItemKind, TimetableItemTarget, TimetableLibraryInput, TimetableLibraryResult,
};

impl Vault {
    pub fn get_timetable_library_items(
        &self,
        input: TimetableLibraryInput,
    ) -> Result<TimetableLibraryResult, VaultError> {
        let tx = self.conn.unchecked_transaction()?;

        let filter = match input
            .theme_id
            .as_deref()
            .map(str::trim)
            .filter(|id| !id.is_empty())
        {
            Some(theme_id) => NavSelection::Theme {
                theme_id: theme_id.to_string(),
            },
            None => NavSelection::All,
        };

        let tag_id = input
            .tag_id
            .as_deref()
            .map(str::trim)
            .filter(|id| !id.is_empty())
            .map(str::to_string);
        let tag_ids: Vec<String> = tag_id.iter().cloned().collect();

        let include_lessons = matches!(input.item_kind, None | Some(TimetableItemKind::Lesson));
        let include_assets = matches!(input.item_kind, None | Some(TimetableItemKind::Asset));
        let include_groups = matches!(input.item_kind, None | Some(TimetableItemKind::AssetGroup));

        let mut items: Vec<TimetableItemTarget> = Vec::new();

        if include_lessons {
            let lessons = self.list_lessons(ListLessonsInput {
                filter: filter.clone(),
                tag_id: tag_id.clone(),
                search_query: input.search_query.clone(),
            })?;
            let lesson_id_refs: Vec<&str> = lessons.iter().map(|l| l.id.as_str()).collect();
            let props_by_lesson = self.list_lessons_props_batch(&lesson_id_refs)?;
            for lesson in lessons {
                let prop_labels: Vec<String> = props_by_lesson
                    .get(&lesson.id)
                    .map(|props| props.iter().map(|prop| prop.label.clone()).collect())
                    .unwrap_or_default();
                let prop_count = prop_labels.len();
                items.push(TimetableItemTarget::Lesson {
                    lesson,
                    prop_count,
                    prop_labels,
                });
            }
        }

        if include_assets {
            let assets = self.list_assets(ListAssetsInput {
                filter: filter.clone(),
                tag_ids: tag_ids.clone(),
                kind: None,
                unused_only: false,
                search_query: input.search_query.clone(),
            })?;
            for asset in assets {
                items.push(TimetableItemTarget::Asset { asset });
            }
        }

        if include_groups {
            let groups = self.list_asset_groups(ListAssetsInput {
                filter,
                tag_ids,
                kind: None,
                unused_only: false,
                search_query: input.search_query,
            })?;
            for group in groups {
                items.push(TimetableItemTarget::AssetGroup { group });
            }
        }

        tx.commit()?;
        Ok(TimetableLibraryResult { items })
    }
}
