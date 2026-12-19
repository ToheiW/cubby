use std::collections::HashMap;
use std::str::FromStr;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::mcp::protocol::{ToolAnnotations, ToolCallResult, ToolDefinition};
use crate::vault::{
    Asset, AssetFilterKind, AssetGroup, AssetKind, InboxItem, LessonRecentReflectionsInput,
    LessonReflectionSummary, LessonSummary, ListAssetsInput, ListLessonsInput, NavSelection,
    PropItem, Tag, Theme, Vault, VaultError,
};

const DEFAULT_SEARCH_LIMIT: usize = 25;
const MAX_SEARCH_LIMIT: usize = 100;

pub fn tool_definitions() -> Vec<ToolDefinition> {
    vec![
        search_vault_tool_definition(),
        get_lesson_tool_definition(),
        get_asset_tool_definition(),
        list_inbox_tool_definition(),
    ]
}

pub fn call_tool(vault: &Vault, name: &str, arguments: Value) -> Option<ToolCallResult> {
    match name {
        "search_vault" => Some(handle_search_vault(vault, arguments)),
        "get_lesson" => Some(handle_get_lesson(vault, arguments)),
        "get_asset" => Some(handle_get_asset(vault, arguments)),
        "list_inbox" => Some(handle_list_inbox(vault, arguments)),
        _ => None,
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct ThemeRef {
    id: String,
    name: String,
    icon: String,
    color: String,
}

impl From<Theme> for ThemeRef {
    fn from(theme: Theme) -> Self {
        Self {
            id: theme.id,
            name: theme.name,
            icon: theme.icon,
            color: theme.color,
        }
    }
}

fn load_theme_map(vault: &Vault) -> Result<HashMap<String, ThemeRef>, String> {
    let themes = vault
        .list_themes()
        .map_err(|err| format!("Failed to load Themes: {err}"))?;
    Ok(themes
        .into_iter()
        .map(|theme| (theme.id.clone(), ThemeRef::from(theme)))
        .collect())
}

fn resolve_themes(theme_map: &HashMap<String, ThemeRef>, theme_ids: &[String]) -> Vec<ThemeRef> {
    theme_ids
        .iter()
        .filter_map(|id| theme_map.get(id).cloned())
        .collect()
}

fn asset_absolute_path(vault: &Vault, asset: &Asset) -> Option<String> {
    asset
        .relative_path
        .as_deref()
        .map(|rel| vault.root().join(rel).to_string_lossy().into_owned())
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct McpAssetView {
    id: String,
    group_id: Option<String>,
    title: String,
    notes_markdown: String,
    filename: Option<String>,
    relative_path: Option<String>,
    absolute_path: Option<String>,
    mime_type: String,
    kind: AssetKind,
    size_bytes: i64,
    is_missing: bool,
    theme_ids: Vec<String>,
    tags: Vec<Tag>,
    lesson_ids: Vec<String>,
    created_at: String,
    updated_at: String,
}

impl McpAssetView {
    fn from_asset(vault: &Vault, asset: Asset) -> Self {
        let absolute_path = asset_absolute_path(vault, &asset);
        Self {
            id: asset.id,
            group_id: asset.group_id,
            title: asset.title,
            notes_markdown: asset.notes_markdown,
            filename: asset.filename,
            relative_path: asset.relative_path,
            absolute_path,
            mime_type: asset.mime_type,
            kind: asset.kind,
            size_bytes: asset.size_bytes,
            is_missing: asset.is_missing,
            theme_ids: asset.theme_ids,
            tags: asset.tags,
            lesson_ids: asset.lesson_ids,
            created_at: asset.created_at,
            updated_at: asset.updated_at,
        }
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct McpAssetGroupView {
    id: String,
    title: String,
    notes_markdown: String,
    cover_asset_id: Option<String>,
    has_missing_files: bool,
    theme_ids: Vec<String>,
    themes: Vec<ThemeRef>,
    tags: Vec<Tag>,
    lesson_ids: Vec<String>,
    assets: Vec<McpAssetView>,
    created_at: String,
    updated_at: String,
}

impl McpAssetGroupView {
    fn from_group(
        vault: &Vault,
        theme_map: &HashMap<String, ThemeRef>,
        group: AssetGroup,
    ) -> Self {
        let themes = resolve_themes(theme_map, &group.theme_ids);
        let assets = group
            .assets
            .into_iter()
            .map(|asset| McpAssetView::from_asset(vault, asset))
            .collect();
        Self {
            id: group.id,
            title: group.title,
            notes_markdown: group.notes_markdown,
            cover_asset_id: group.cover_asset_id,
            has_missing_files: group.has_missing_files,
            theme_ids: group.theme_ids,
            themes,
            tags: group.tags,
            lesson_ids: group.lesson_ids,
            assets,
            created_at: group.created_at,
            updated_at: group.updated_at,
        }
    }
}

fn search_vault_tool_definition() -> ToolDefinition {
    ToolDefinition {
        name: "search_vault".to_string(),
        description: "Unified read-only search across Lessons (title, aims, Props, Tags, linked Assets/Asset Groups), Assets (title, filename, notes, Tags), Asset Groups (title, notes, Tags, member titles/filenames/notes), and optionally Inbox items (filename and subfolder path). Inbox items are excluded by default unless 'inbox' is explicitly included in entity_types.".to_string(),
        input_schema: json!({
            "type": "object",
            "properties": {
                "query": {
                    "type": "string",
                    "description": "Optional case-insensitive substring query."
                },
                "theme_id": {
                    "type": "string",
                    "description": "Optional Theme ID to scope results. Cannot be combined with unassigned_only."
                },
                "unassigned_only": {
                    "type": "boolean",
                    "description": "When true, return only items not assigned to any Theme."
                },
                "tag_ids": {
                    "type": "array",
                    "items": { "type": "string" },
                    "description": "Optional list of Tag IDs (all specified Tags must match)."
                },
                "tag_names": {
                    "type": "array",
                    "items": { "type": "string" },
                    "description": "Optional list of Tag names matched case-insensitively (all specified Tags must match)."
                },
                "kind": {
                    "type": "string",
                    "enum": ["group", "image", "pdf", "office", "audio", "text", "other"],
                    "description": "Optional Asset kind filter (applies to Assets, Asset Groups, and Inbox)."
                },
                "unused_only": {
                    "type": "boolean",
                    "description": "When true, return only Assets or Asset Groups not linked to any Lesson."
                },
                "entity_types": {
                    "type": "array",
                    "items": {
                        "type": "string",
                        "enum": ["lessons", "assets", "asset_groups", "inbox"]
                    },
                    "description": "Entity types to include. Defaults to ['lessons', 'assets', 'asset_groups']. Include 'inbox' explicitly to search untriaged Inbox files."
                },
                "limit": {
                    "type": "integer",
                    "minimum": 1,
                    "maximum": 100,
                    "description": "Maximum number of items to return per entity section (default 25, max 100). Total match counts are always returned."
                }
            },
            "additionalProperties": false
        }),
        annotations: ToolAnnotations::read_only(),
    }
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct SearchVaultArgs {
    #[serde(default)]
    query: Option<String>,
    #[serde(default)]
    theme_id: Option<String>,
    #[serde(default)]
    unassigned_only: bool,
    #[serde(default)]
    tag_ids: Vec<String>,
    #[serde(default)]
    tag_names: Vec<String>,
    #[serde(default)]
    kind: Option<String>,
    #[serde(default)]
    unused_only: bool,
    #[serde(default)]
    entity_types: Option<Vec<String>>,
    #[serde(default)]
    limit: Option<usize>,
}

#[derive(Debug, Clone, Copy)]
struct SearchScope {
    lessons: bool,
    assets: bool,
    asset_groups: bool,
    inbox: bool,
}

impl SearchScope {
    fn parse(entity_types: Option<&[String]>) -> Result<Self, String> {
        let Some(types) = entity_types else {
            return Ok(Self {
                lessons: true,
                assets: true,
                asset_groups: true,
                inbox: false,
            });
        };
        if types.is_empty() {
            return Err("entity_types cannot be empty when specified.".to_string());
        }
        let mut scope = Self {
            lessons: false,
            assets: false,
            asset_groups: false,
            inbox: false,
        };
        for raw in types {
            match raw.trim().to_lowercase().as_str() {
                "lessons" => scope.lessons = true,
                "assets" => scope.assets = true,
                "asset_groups" => scope.asset_groups = true,
                "inbox" => scope.inbox = true,
                other => {
                    return Err(format!(
                        "Invalid entity_type '{other}'. Expected one of: lessons, assets, asset_groups, inbox."
                    ));
                }
            }
        }
        Ok(scope)
    }
}

fn parse_asset_filter_kind(raw: &str) -> Result<AssetFilterKind, String> {
    match raw.trim().to_lowercase().as_str() {
        "group" => Ok(AssetFilterKind::Group),
        "image" => Ok(AssetFilterKind::Image),
        "pdf" => Ok(AssetFilterKind::Pdf),
        "office" => Ok(AssetFilterKind::Office),
        "audio" => Ok(AssetFilterKind::Audio),
        "text" => Ok(AssetFilterKind::Text),
        "other" => Ok(AssetFilterKind::Other),
        other => Err(format!(
            "Invalid kind '{other}'. Expected one of: group, image, pdf, office, audio, text, other."
        )),
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct SearchSection<T> {
    total_count: usize,
    truncated: bool,
    items: Vec<T>,
}

impl<T> SearchSection<T> {
    fn from_vec(mut all: Vec<T>, limit: usize) -> Self {
        let total_count = all.len();
        let truncated = total_count > limit;
        if truncated {
            all.truncate(limit);
        }
        Self {
            total_count,
            truncated,
            items: all,
        }
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct LessonSearchItem {
    id: String,
    title: String,
    aims_markdown: String,
    theme_ids: Vec<String>,
    tags: Vec<Tag>,
    created_at: String,
    updated_at: String,
}

impl From<LessonSummary> for LessonSearchItem {
    fn from(summary: LessonSummary) -> Self {
        Self {
            id: summary.id,
            title: summary.title,
            aims_markdown: summary.aims_markdown,
            theme_ids: summary.theme_ids,
            tags: summary.tags,
            created_at: summary.created_at,
            updated_at: summary.updated_at,
        }
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct MemberAssetBrief {
    id: String,
    title: String,
    filename: Option<String>,
    kind: AssetKind,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct AssetGroupSearchItem {
    id: String,
    title: String,
    notes_markdown: String,
    member_count: usize,
    members: Vec<MemberAssetBrief>,
    theme_ids: Vec<String>,
    tags: Vec<Tag>,
    lesson_ids: Vec<String>,
    has_missing_files: bool,
    search_match_hint: Option<String>,
    created_at: String,
    updated_at: String,
}

impl From<AssetGroup> for AssetGroupSearchItem {
    fn from(group: AssetGroup) -> Self {
        let member_count = group.assets.len();
        let members = group
            .assets
            .into_iter()
            .map(|a| MemberAssetBrief {
                id: a.id,
                title: a.title,
                filename: a.filename,
                kind: a.kind,
            })
            .collect();
        Self {
            id: group.id,
            title: group.title,
            notes_markdown: group.notes_markdown,
            member_count,
            members,
            theme_ids: group.theme_ids,
            tags: group.tags,
            lesson_ids: group.lesson_ids,
            has_missing_files: group.has_missing_files,
            search_match_hint: group.search_match_hint,
            created_at: group.created_at,
            updated_at: group.updated_at,
        }
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct SearchVaultResponse {
    limit: usize,
    total_matches: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    lessons: Option<SearchSection<LessonSearchItem>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    assets: Option<SearchSection<McpAssetView>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    asset_groups: Option<SearchSection<AssetGroupSearchItem>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    inbox: Option<SearchSection<InboxItem>>,
}

fn handle_search_vault(vault: &Vault, arguments: Value) -> ToolCallResult {
    let args: SearchVaultArgs = match serde_json::from_value(arguments) {
        Ok(args) => args,
        Err(err) => return ToolCallResult::error(format!("Invalid search_vault arguments: {err}")),
    };

    let limit = match args.limit {
        Some(0) => return ToolCallResult::error("limit must be at least 1."),
        Some(n) => n.min(MAX_SEARCH_LIMIT),
        None => DEFAULT_SEARCH_LIMIT,
    };

    let theme_id = args
        .theme_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned);

    if theme_id.is_some() && args.unassigned_only {
        return ToolCallResult::error("theme_id and unassigned_only cannot both be set.");
    }

    let filter = if args.unassigned_only {
        NavSelection::Unassigned
    } else if let Some(ref tid) = theme_id {
        NavSelection::Theme {
            theme_id: tid.clone(),
        }
    } else {
        NavSelection::All
    };

    let scope = match SearchScope::parse(args.entity_types.as_deref()) {
        Ok(scope) => scope,
        Err(msg) => return ToolCallResult::error(msg),
    };

    let kind_filter = match args.kind.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        Some(raw) => match parse_asset_filter_kind(raw) {
            Ok(kind) => Some(kind),
            Err(msg) => return ToolCallResult::error(msg),
        },
        None => None,
    };

    let search_query = args
        .query
        .as_deref()
        .map(str::trim)
        .filter(|q| !q.is_empty())
        .map(ToOwned::to_owned);

    let mut resolved_tag_ids: Vec<String> = Vec::new();
    for raw_id in &args.tag_ids {
        let trimmed = raw_id.trim();
        if !trimmed.is_empty() && !resolved_tag_ids.iter().any(|existing| existing == trimmed) {
            resolved_tag_ids.push(trimmed.to_string());
        }
    }

    let mut impossible_tag_filter = false;
    let non_empty_tag_names: Vec<&str> = args
        .tag_names
        .iter()
        .map(String::as_str)
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .collect();
    if !non_empty_tag_names.is_empty() {
        let all_tags = match vault.list_tags() {
            Ok(tags) => tags,
            Err(err) => return ToolCallResult::error(format!("Failed to list Tags: {err}")),
        };
        for name in non_empty_tag_names {
            if let Some(tag) = all_tags
                .iter()
                .find(|t| t.name.eq_ignore_ascii_case(name))
            {
                if !resolved_tag_ids.iter().any(|existing| existing == &tag.id) {
                    resolved_tag_ids.push(tag.id.clone());
                }
            } else {
                impossible_tag_filter = true;
                break;
            }
        }
    }

    let lessons_section = if scope.lessons {
        let matches = if impossible_tag_filter || kind_filter.is_some() || args.unused_only {
            Vec::new()
        } else {
            let lessons = match vault.list_lessons(ListLessonsInput {
                filter: filter.clone(),
                tag_id: resolved_tag_ids.first().cloned(),
                search_query: search_query.clone(),
            }) {
                Ok(lessons) => lessons,
                Err(err) => {
                    return ToolCallResult::error(format!("Failed to search Lessons: {err}"))
                }
            };
            lessons
                .into_iter()
                .filter(|lesson| {
                    resolved_tag_ids
                        .iter()
                        .all(|tid| lesson.tags.iter().any(|tag| tag.id == *tid))
                })
                .map(LessonSearchItem::from)
                .collect()
        };
        Some(SearchSection::from_vec(matches, limit))
    } else {
        None
    };

    let assets_section = if scope.assets {
        let matches = if impossible_tag_filter {
            Vec::new()
        } else {
            let assets = match vault.list_assets(ListAssetsInput {
                filter: filter.clone(),
                tag_ids: resolved_tag_ids.clone(),
                kind: kind_filter,
                unused_only: args.unused_only,
                search_query: search_query.clone(),
            }) {
                Ok(assets) => assets,
                Err(err) => return ToolCallResult::error(format!("Failed to search Assets: {err}")),
            };
            assets
                .into_iter()
                .map(|asset| McpAssetView::from_asset(vault, asset))
                .collect()
        };
        Some(SearchSection::from_vec(matches, limit))
    } else {
        None
    };

    let asset_groups_section = if scope.asset_groups {
        let matches = if impossible_tag_filter {
            Vec::new()
        } else {
            let groups = match vault.list_asset_groups(ListAssetsInput {
                filter: filter.clone(),
                tag_ids: resolved_tag_ids.clone(),
                kind: kind_filter,
                unused_only: args.unused_only,
                search_query: search_query.clone(),
            }) {
                Ok(groups) => groups,
                Err(err) => {
                    return ToolCallResult::error(format!("Failed to search Asset Groups: {err}"))
                }
            };
            groups
                .into_iter()
                .map(AssetGroupSearchItem::from)
                .collect()
        };
        Some(SearchSection::from_vec(matches, limit))
    } else {
        None
    };

    let inbox_section = if scope.inbox {
        let matches = if impossible_tag_filter
            || theme_id.is_some()
            || !resolved_tag_ids.is_empty()
            || kind_filter == Some(AssetFilterKind::Group)
        {
            Vec::new()
        } else {
            let inbox_items = match vault.scan_inbox() {
                Ok(items) => items,
                Err(err) => return ToolCallResult::error(format!("Failed to search Inbox: {err}")),
            };
            let asset_kind_filter = kind_filter.and_then(AssetFilterKind::as_asset_kind);
            let needle = search_query.as_deref().map(str::to_lowercase);
            inbox_items
                .into_iter()
                .filter(|item| asset_kind_filter.is_none_or(|k| item.kind == k))
                .filter(|item| {
                    needle
                        .as_deref()
                        .is_none_or(|q| inbox_item_matches_query(item, q))
                })
                .collect()
        };
        Some(SearchSection::from_vec(matches, limit))
    } else {
        None
    };

    let total_matches = lessons_section.as_ref().map_or(0, |s| s.total_count)
        + assets_section.as_ref().map_or(0, |s| s.total_count)
        + asset_groups_section.as_ref().map_or(0, |s| s.total_count)
        + inbox_section.as_ref().map_or(0, |s| s.total_count);

    ToolCallResult::json(&SearchVaultResponse {
        limit,
        total_matches,
        lessons: lessons_section,
        assets: assets_section,
        asset_groups: asset_groups_section,
        inbox: inbox_section,
    })
}

fn get_lesson_tool_definition() -> ToolDefinition {
    ToolDefinition {
        name: "get_lesson".to_string(),
        description: "Return full detail for a single Lesson by ID, including title, Markdown aims, Props checklist, Themes, Tags, linked standalone Assets (with absolute disk paths for file-backed Assets), linked Asset Groups (with member Assets), the latest 2 Lesson Reflections (recentReflections, each with relativeAge, className, and cohortRelation) and the total reflectionCount. Reflections are soft hints, not rules.".to_string(),
        input_schema: json!({
            "type": "object",
            "properties": {
                "lesson_id": {
                    "type": "string",
                    "description": "The Lesson ID to retrieve."
                }
            },
            "required": ["lesson_id"],
            "additionalProperties": false
        }),
        annotations: ToolAnnotations::read_only(),
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct GetLessonArgs {
    lesson_id: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct LessonDetailResponse {
    id: String,
    title: String,
    aims_markdown: String,
    cover_asset_id: Option<String>,
    theme_ids: Vec<String>,
    themes: Vec<ThemeRef>,
    tags: Vec<Tag>,
    props: Vec<PropItem>,
    assets: Vec<McpAssetView>,
    asset_groups: Vec<McpAssetGroupView>,
    recent_reflections: Vec<LessonReflectionSummary>,
    reflection_count: i64,
    created_at: String,
    updated_at: String,
}

fn handle_get_lesson(vault: &Vault, arguments: Value) -> ToolCallResult {
    let args: GetLessonArgs = match serde_json::from_value(arguments) {
        Ok(args) => args,
        Err(err) => return ToolCallResult::error(format!("Invalid get_lesson arguments: {err}")),
    };

    let lesson_id = args.lesson_id.trim();
    if lesson_id.is_empty() {
        return ToolCallResult::error("lesson_id cannot be empty.");
    }

    let detail = match vault.get_lesson(lesson_id) {
        Ok(detail) => detail,
        Err(err) => return ToolCallResult::error(err.to_string()),
    };

    let theme_map = match load_theme_map(vault) {
        Ok(map) => map,
        Err(msg) => return ToolCallResult::error(msg),
    };

    let themes = resolve_themes(&theme_map, &detail.summary.theme_ids);
    let assets = detail
        .assets
        .into_iter()
        .map(|asset| McpAssetView::from_asset(vault, asset))
        .collect();
    let asset_groups = detail
        .asset_groups
        .into_iter()
        .map(|group| McpAssetGroupView::from_group(vault, &theme_map, group))
        .collect();

    let reflections = match vault.get_lesson_recent_reflections(LessonRecentReflectionsInput {
        lesson_id: lesson_id.to_string(),
        ..Default::default()
    }) {
        Ok(reflections) => reflections,
        Err(err) => return ToolCallResult::error(err.to_string()),
    };

    ToolCallResult::json(&LessonDetailResponse {
        id: detail.summary.id,
        title: detail.summary.title,
        aims_markdown: detail.summary.aims_markdown,
        cover_asset_id: detail.summary.cover_asset_id,
        theme_ids: detail.summary.theme_ids,
        themes,
        tags: detail.summary.tags,
        props: detail.props,
        assets,
        asset_groups,
        recent_reflections: reflections.recent_reflections,
        reflection_count: reflections.total_reflection_count,
        created_at: detail.summary.created_at,
        updated_at: detail.summary.updated_at,
    })
}

fn get_asset_tool_definition() -> ToolDefinition {
    ToolDefinition {
        name: "get_asset".to_string(),
        description: "Return full metadata for an Asset or Asset Group by ID, including title, notes, filename, kind, MIME type, byte size, missing-file status, Themes, Tags, group membership or member Assets, linked Lessons, and absolute disk paths for file-backed Assets.".to_string(),
        input_schema: json!({
            "type": "object",
            "properties": {
                "id": {
                    "type": "string",
                    "description": "The Asset ID or Asset Group ID to retrieve."
                }
            },
            "required": ["id"],
            "additionalProperties": false
        }),
        annotations: ToolAnnotations::read_only(),
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct GetAssetArgs {
    id: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct LessonRef {
    id: String,
    title: String,
}

impl From<LessonSummary> for LessonRef {
    fn from(summary: LessonSummary) -> Self {
        Self {
            id: summary.id,
            title: summary.title,
        }
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct ParentGroupRef {
    id: String,
    title: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct AssetDetailResponse {
    entity_type: &'static str,
    id: String,
    group_id: Option<String>,
    group: Option<ParentGroupRef>,
    title: String,
    notes_markdown: String,
    filename: Option<String>,
    relative_path: Option<String>,
    absolute_path: Option<String>,
    mime_type: String,
    kind: AssetKind,
    size_bytes: i64,
    is_missing: bool,
    theme_ids: Vec<String>,
    themes: Vec<ThemeRef>,
    tags: Vec<Tag>,
    lesson_ids: Vec<String>,
    linked_lessons: Vec<LessonRef>,
    created_at: String,
    updated_at: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct AssetGroupDetailResponse {
    entity_type: &'static str,
    id: String,
    title: String,
    notes_markdown: String,
    cover_asset_id: Option<String>,
    has_missing_files: bool,
    theme_ids: Vec<String>,
    themes: Vec<ThemeRef>,
    tags: Vec<Tag>,
    lesson_ids: Vec<String>,
    linked_lessons: Vec<LessonRef>,
    assets: Vec<McpAssetView>,
    created_at: String,
    updated_at: String,
}

fn handle_get_asset(vault: &Vault, arguments: Value) -> ToolCallResult {
    let args: GetAssetArgs = match serde_json::from_value(arguments) {
        Ok(args) => args,
        Err(err) => return ToolCallResult::error(format!("Invalid get_asset arguments: {err}")),
    };

    let id = args.id.trim();
    if id.is_empty() {
        return ToolCallResult::error("id cannot be empty.");
    }

    let theme_map = match load_theme_map(vault) {
        Ok(map) => map,
        Err(msg) => return ToolCallResult::error(msg),
    };

    match vault.get_asset(id) {
        Ok(asset) => {
            let absolute_path = asset_absolute_path(vault, &asset);
            let parent_group = match asset.group_id.as_deref() {
                Some(gid) => match vault.get_asset_group(gid) {
                    Ok(g) => Some(g),
                    Err(err) => return ToolCallResult::error(err.to_string()),
                },
                None => None,
            };

            let (effective_theme_ids, effective_tags, linked_lessons, group_ref) =
                if let Some(group) = parent_group {
                    let lessons: Vec<LessonRef> = match vault.list_asset_group_lessons(&group.id) {
                        Ok(lessons) => lessons.into_iter().map(LessonRef::from).collect(),
                        Err(err) => return ToolCallResult::error(err.to_string()),
                    };
                    let group_ref = ParentGroupRef {
                        id: group.id,
                        title: group.title,
                    };
                    (group.theme_ids, group.tags, lessons, Some(group_ref))
                } else {
                    let lessons: Vec<LessonRef> = match vault.list_asset_lessons(&asset.id) {
                        Ok(lessons) => lessons.into_iter().map(LessonRef::from).collect(),
                        Err(err) => return ToolCallResult::error(err.to_string()),
                    };
                    (asset.theme_ids, asset.tags, lessons, None)
                };

            let themes = resolve_themes(&theme_map, &effective_theme_ids);
            let lesson_ids: Vec<String> = linked_lessons.iter().map(|l| l.id.clone()).collect();

            ToolCallResult::json(&AssetDetailResponse {
                entity_type: "asset",
                id: asset.id,
                group_id: asset.group_id,
                group: group_ref,
                title: asset.title,
                notes_markdown: asset.notes_markdown,
                filename: asset.filename,
                relative_path: asset.relative_path,
                absolute_path,
                mime_type: asset.mime_type,
                kind: asset.kind,
                size_bytes: asset.size_bytes,
                is_missing: asset.is_missing,
                theme_ids: effective_theme_ids,
                themes,
                tags: effective_tags,
                lesson_ids,
                linked_lessons,
                created_at: asset.created_at,
                updated_at: asset.updated_at,
            })
        }
        Err(VaultError::NotFound(_)) => match vault.get_asset_group(id) {
            Ok(group) => {
                let linked_lessons: Vec<LessonRef> = match vault.list_asset_group_lessons(&group.id)
                {
                    Ok(lessons) => lessons.into_iter().map(LessonRef::from).collect(),
                    Err(err) => return ToolCallResult::error(err.to_string()),
                };
                let themes = resolve_themes(&theme_map, &group.theme_ids);
                let assets = group
                    .assets
                    .into_iter()
                    .map(|asset| McpAssetView::from_asset(vault, asset))
                    .collect();

                ToolCallResult::json(&AssetGroupDetailResponse {
                    entity_type: "asset_group",
                    id: group.id,
                    title: group.title,
                    notes_markdown: group.notes_markdown,
                    cover_asset_id: group.cover_asset_id,
                    has_missing_files: group.has_missing_files,
                    theme_ids: group.theme_ids,
                    themes,
                    tags: group.tags,
                    lesson_ids: group.lesson_ids,
                    linked_lessons,
                    assets,
                    created_at: group.created_at,
                    updated_at: group.updated_at,
                })
            }
            Err(VaultError::NotFound(_)) => {
                ToolCallResult::error(format!("Asset or Asset Group not found: {id}"))
            }
            Err(err) => ToolCallResult::error(err.to_string()),
        },
        Err(err) => ToolCallResult::error(err.to_string()),
    }
}

fn list_inbox_tool_definition() -> ToolDefinition {
    ToolDefinition {
        name: "list_inbox".to_string(),
        description: "List all untriaged Inbox items waiting in vault/inbox/ with relativePath, filename, subfolder, titleSuggestion, mimeType, kind, sizeBytes, and modifiedAt. Supports optional substring query and kind filters, respecting ADR-0008 ignore rules.".to_string(),
        input_schema: json!({
            "type": "object",
            "properties": {
                "query": {
                    "type": "string",
                    "description": "Optional case-insensitive substring filter matching filename, subfolder, relativePath, or titleSuggestion."
                },
                "kind": {
                    "type": "string",
                    "enum": ["image", "pdf", "office", "audio", "text", "other"],
                    "description": "Optional Asset kind filter."
                }
            },
            "additionalProperties": false
        }),
        annotations: ToolAnnotations::read_only(),
    }
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct ListInboxArgs {
    #[serde(default)]
    query: Option<String>,
    #[serde(default)]
    kind: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct ListInboxResponse {
    total_count: usize,
    items: Vec<InboxItem>,
}

fn inbox_item_matches_query(item: &InboxItem, needle: &str) -> bool {
    item.filename.to_lowercase().contains(needle)
        || item.relative_path.to_lowercase().contains(needle)
        || item
            .subfolder
            .as_deref()
            .is_some_and(|sub| sub.to_lowercase().contains(needle))
        || item.title_suggestion.to_lowercase().contains(needle)
}

fn handle_list_inbox(vault: &Vault, arguments: Value) -> ToolCallResult {
    let args: ListInboxArgs = match serde_json::from_value(arguments) {
        Ok(args) => args,
        Err(err) => return ToolCallResult::error(format!("Invalid list_inbox arguments: {err}")),
    };

    let kind_filter = match args.kind.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        Some(raw) => match AssetKind::from_str(&raw.to_lowercase()) {
            Ok(kind) => Some(kind),
            Err(err) => return ToolCallResult::error(err.to_string()),
        },
        None => None,
    };

    let needle = args
        .query
        .as_deref()
        .map(str::trim)
        .filter(|q| !q.is_empty())
        .map(str::to_lowercase);

    let items = match vault.scan_inbox() {
        Ok(items) => items,
        Err(err) => return ToolCallResult::error(format!("Failed to list Inbox: {err}")),
    };

    let filtered: Vec<InboxItem> = items
        .into_iter()
        .filter(|item| kind_filter.is_none_or(|k| item.kind == k))
        .filter(|item| {
            needle
                .as_deref()
                .is_none_or(|q| inbox_item_matches_query(item, q))
        })
        .collect();

    ToolCallResult::json(&ListInboxResponse {
        total_count: filtered.len(),
        items: filtered,
    })
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::io::Cursor;

    use serde_json::{json, Value};
    use tempfile::TempDir;

    use crate::mcp::McpServer;
    use crate::vault::Vault;

    fn run_session(vault: Vault, messages: &[Value]) -> Vec<Value> {
        let mut input = String::new();
        for msg in messages {
            input.push_str(&serde_json::to_string(msg).expect("serialize request"));
            input.push('\n');
        }

        let mut output = Vec::new();
        let mut server = McpServer::new(vault);
        server
            .serve(Cursor::new(input.as_bytes()), &mut output)
            .expect("serve stdio");

        String::from_utf8(output)
            .expect("utf8 stdout")
            .lines()
            .filter(|line| !line.trim().is_empty())
            .map(|line| serde_json::from_str::<Value>(line).expect("parse response json"))
            .collect()
    }

    fn parse_tool_json(response: &Value) -> Value {
        assert_eq!(
            response["result"]["isError"], false,
            "expected tool success, got: {response}"
        );
        let text = response["result"]["content"][0]["text"]
            .as_str()
            .expect("tool response text");
        serde_json::from_str(text).expect("valid JSON tool payload")
    }

    #[test]
    fn list_inbox_returns_untriaged_items_with_filters_and_ignore_rules() {
        let temp = TempDir::new().expect("tempdir");
        let vault = Vault::create(&temp.path().join("InboxVault")).expect("create vault");

        fs::create_dir_all(vault.inbox_dir().join("Weather Pack")).expect("create subfolder");
        fs::write(
            vault.inbox_dir().join("Weather Pack/rain_song.pdf"),
            b"%PDF-1.4 rain",
        )
        .expect("write pdf");
        fs::write(vault.inbox_dir().join("sun_sketch.png"), b"\x89PNG\r\n\x1a\n")
            .expect("write png");
        // ADR-0008 ignored files must never appear
        fs::write(vault.inbox_dir().join(".DS_Store"), b"junk").expect("write .DS_Store");
        fs::write(vault.inbox_dir().join("~$temp_plan.docx"), b"lock").expect("write temp lock");

        let responses = run_session(
            vault,
            &[
                json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list" }),
                json!({
                    "jsonrpc": "2.0",
                    "id": 2,
                    "method": "tools/call",
                    "params": { "name": "list_inbox", "arguments": {} }
                }),
                json!({
                    "jsonrpc": "2.0",
                    "id": 3,
                    "method": "tools/call",
                    "params": { "name": "list_inbox", "arguments": { "query": "weather" } }
                }),
                json!({
                    "jsonrpc": "2.0",
                    "id": 4,
                    "method": "tools/call",
                    "params": { "name": "list_inbox", "arguments": { "kind": "image" } }
                }),
                json!({
                    "jsonrpc": "2.0",
                    "id": 5,
                    "method": "tools/call",
                    "params": { "name": "list_inbox", "arguments": { "kind": "not_a_kind" } }
                }),
            ],
        );

        let tools = responses[0]["result"]["tools"].as_array().expect("tools");
        let list_inbox_tool = tools
            .iter()
            .find(|t| t["name"] == "list_inbox")
            .expect("list_inbox tool registered");
        assert_eq!(list_inbox_tool["annotations"]["readOnlyHint"], true);

        let all_inbox = parse_tool_json(&responses[1]);
        assert_eq!(all_inbox["totalCount"], 2);
        let items = all_inbox["items"].as_array().expect("items array");
        assert_eq!(items.len(), 2);

        let pdf_item = items
            .iter()
            .find(|i| i["filename"] == "rain_song.pdf")
            .expect("rain_song.pdf present");
        assert_eq!(pdf_item["relativePath"], "Weather Pack/rain_song.pdf");
        assert_eq!(pdf_item["subfolder"], "Weather Pack");
        assert_eq!(pdf_item["titleSuggestion"], "rain_song");
        assert_eq!(pdf_item["mimeType"], "application/pdf");
        assert_eq!(pdf_item["kind"], "pdf");
        assert!(pdf_item["sizeBytes"].as_i64().unwrap() > 0);
        assert!(pdf_item["modifiedAt"].as_str().is_some());

        let by_subfolder = parse_tool_json(&responses[2]);
        assert_eq!(by_subfolder["totalCount"], 1);
        assert_eq!(by_subfolder["items"][0]["filename"], "rain_song.pdf");

        let by_kind = parse_tool_json(&responses[3]);
        assert_eq!(by_kind["totalCount"], 1);
        assert_eq!(by_kind["items"][0]["filename"], "sun_sketch.png");

        assert_eq!(responses[4]["result"]["isError"], true);
    }

    #[test]
    fn get_lesson_returns_full_detail_with_props_linked_items_and_missing_id_error() {
        use crate::vault::{
            CreateAssetGroupInput, CreateLessonInput, CreateTextAssetInput, CreateThemeInput,
            ImportFileAssetsInput, UpdateLessonInput,
        };

        let temp = TempDir::new().expect("tempdir");
        let mut vault = Vault::create(&temp.path().join("LessonVault")).expect("create vault");

        let theme = vault
            .create_theme(CreateThemeInput {
                name: "Weather & Seasons".to_string(),
                icon: "cloud".to_string(),
                color: "#38bdf8".to_string(),
            })
            .expect("create theme");

        let lesson = vault
            .create_lesson(CreateLessonInput {
                title: "Raindrop Rhythm".to_string(),
                theme_ids: vec![theme.id.clone()],
            })
            .expect("create lesson");
        vault
            .update_lesson(UpdateLessonInput {
                id: lesson.summary.id.clone(),
                title: None,
                aims_markdown: Some("## Aims\n- Practice steady beat".to_string()),
            })
            .expect("update aims");
        vault
            .attach_tag_to_lesson(&lesson.summary.id, "Music")
            .expect("attach tag");
        vault
            .add_prop(&lesson.summary.id, "Wooden tambourine")
            .expect("add prop 1");
        vault
            .add_prop(&lesson.summary.id, "Blue silk scarves")
            .expect("add prop 2");

        let src_dir = temp.path().join("sources");
        fs::create_dir_all(&src_dir).expect("create src_dir");
        let standalone_src = src_dir.join("rain_chart.pdf");
        fs::write(&standalone_src, b"%PDF-1.4 chart").expect("write standalone pdf");
        let member_src = src_dir.join("cloud_cutout.png");
        fs::write(&member_src, b"\x89PNG\r\n\x1a\n").expect("write member png");

        let standalone_file = vault
            .import_file_assets(ImportFileAssetsInput {
                source_paths: vec![standalone_src.to_string_lossy().into_owned()],
                theme_ids: vec![theme.id.clone()],
                tag_names: vec![],
                lesson_id: Some(lesson.summary.id.clone()),
                group_id: None,
                move_originals: false,
            })
            .expect("import standalone")
            .assets
            .remove(0);

        let standalone_text = vault
            .create_text_asset(CreateTextAssetInput {
                title: "Rain Chant Lyrics".to_string(),
                notes_markdown: "Pitter patter on the roof".to_string(),
                theme_ids: Some(vec![theme.id.clone()]),
                tag_names: vec![],
                lesson_id: Some(lesson.summary.id.clone()),
                group_id: None,
            })
            .expect("create text asset");

        let group_member = vault
            .import_file_assets(ImportFileAssetsInput {
                source_paths: vec![member_src.to_string_lossy().into_owned()],
                theme_ids: vec![theme.id.clone()],
                tag_names: vec![],
                lesson_id: None,
                group_id: None,
                move_originals: false,
            })
            .expect("import member")
            .assets
            .remove(0);

        let group = vault
            .create_asset_group(CreateAssetGroupInput {
                title: Some("Cloud Craft Kit".to_string()),
                asset_ids: vec![group_member.id.clone()],
                theme_ids: vec![theme.id.clone()],
                tag_names: vec!["Craft".to_string()],
            })
            .expect("create group");
        vault
            .link_asset_groups_to_lesson(&lesson.summary.id, &[group.id.clone()])
            .expect("link group");

        let expected_standalone_path = vault
            .root()
            .join(standalone_file.relative_path.as_deref().unwrap())
            .to_string_lossy()
            .into_owned();
        let expected_member_path = vault
            .root()
            .join(group_member.relative_path.as_deref().unwrap())
            .to_string_lossy()
            .into_owned();

        let responses = run_session(
            vault,
            &[
                json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list" }),
                json!({
                    "jsonrpc": "2.0",
                    "id": 2,
                    "method": "tools/call",
                    "params": { "name": "get_lesson", "arguments": { "lesson_id": lesson.summary.id } }
                }),
                json!({
                    "jsonrpc": "2.0",
                    "id": 3,
                    "method": "tools/call",
                    "params": { "name": "get_lesson", "arguments": { "lesson_id": "missing-lesson-id" } }
                }),
            ],
        );

        let tools = responses[0]["result"]["tools"].as_array().expect("tools");
        let tool = tools
            .iter()
            .find(|t| t["name"] == "get_lesson")
            .expect("get_lesson tool registered");
        assert_eq!(tool["annotations"]["readOnlyHint"], true);

        let detail = parse_tool_json(&responses[1]);
        assert_eq!(detail["title"], "Raindrop Rhythm");
        assert_eq!(detail["aimsMarkdown"], "## Aims\n- Practice steady beat");
        assert_eq!(detail["themes"][0]["name"], "Weather & Seasons");
        assert_eq!(detail["tags"][0]["name"], "Music");
        assert_eq!(detail["props"].as_array().unwrap().len(), 2);
        assert_eq!(detail["props"][0]["label"], "Wooden tambourine");
        assert_eq!(detail["props"][1]["label"], "Blue silk scarves");

        let assets = detail["assets"].as_array().expect("assets");
        assert_eq!(assets.len(), 2);
        let file_asset_json = assets
            .iter()
            .find(|a| a["id"] == standalone_file.id)
            .expect("file asset present");
        assert_eq!(file_asset_json["absolutePath"], expected_standalone_path);
        let text_asset_json = assets
            .iter()
            .find(|a| a["id"] == standalone_text.id)
            .expect("text asset present");
        assert!(text_asset_json["absolutePath"].is_null());

        let groups = detail["assetGroups"].as_array().expect("assetGroups");
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0]["title"], "Cloud Craft Kit");
        assert_eq!(groups[0]["assets"][0]["id"], group_member.id);
        assert_eq!(groups[0]["assets"][0]["absolutePath"], expected_member_path);

        assert_eq!(responses[2]["result"]["isError"], true);
    }

    #[test]
    fn get_asset_returns_metadata_for_standalone_grouped_asset_group_and_missing_id() {
        use crate::vault::{
            CreateAssetGroupInput, CreateLessonInput, CreateThemeInput, ImportFileAssetsInput,
            UpdateAssetGroupInput, UpdateAssetInput,
        };

        let temp = TempDir::new().expect("tempdir");
        let mut vault = Vault::create(&temp.path().join("AssetVault")).expect("create vault");

        let theme = vault
            .create_theme(CreateThemeInput {
                name: "Nature".to_string(),
                icon: "leaf".to_string(),
                color: "#22c55e".to_string(),
            })
            .expect("create theme");
        let lesson = vault
            .create_lesson(CreateLessonInput {
                title: "Forest Walk".to_string(),
                theme_ids: vec![theme.id.clone()],
            })
            .expect("create lesson");

        let src_dir = temp.path().join("src");
        fs::create_dir_all(&src_dir).expect("src dir");
        let leaf_src = src_dir.join("leaf_guide.pdf");
        fs::write(&leaf_src, b"%PDF-1.4 leaf").expect("leaf pdf");
        let pine_src = src_dir.join("pinecone.png");
        fs::write(&pine_src, b"\x89PNG\r\n\x1a\n").expect("pine png");

        let standalone = vault
            .import_file_assets(ImportFileAssetsInput {
                source_paths: vec![leaf_src.to_string_lossy().into_owned()],
                theme_ids: vec![theme.id.clone()],
                tag_names: vec!["FieldGuide".to_string()],
                lesson_id: Some(lesson.summary.id.clone()),
                group_id: None,
                move_originals: false,
            })
            .expect("import standalone")
            .assets
            .remove(0);
        vault
            .update_asset(UpdateAssetInput {
                id: standalone.id.clone(),
                title: Some("Leaf Guide".to_string()),
                notes_markdown: Some("Bring magnifiers".to_string()),
            })
            .expect("update standalone");

        let member = vault
            .import_file_assets(ImportFileAssetsInput {
                source_paths: vec![pine_src.to_string_lossy().into_owned()],
                theme_ids: vec![],
                tag_names: vec![],
                lesson_id: None,
                group_id: None,
                move_originals: false,
            })
            .expect("import member")
            .assets
            .remove(0);

        let group = vault
            .create_asset_group(CreateAssetGroupInput {
                title: Some("Forest Craft Set".to_string()),
                asset_ids: vec![member.id.clone()],
                theme_ids: vec![theme.id.clone()],
                tag_names: vec!["Craft".to_string()],
            })
            .expect("create group");
        vault
            .update_asset_group(UpdateAssetGroupInput {
                id: group.id.clone(),
                title: None,
                notes_markdown: Some("Autumn craft supplies".to_string()),
            })
            .expect("update group notes");
        vault
            .link_asset_groups_to_lesson(&lesson.summary.id, &[group.id.clone()])
            .expect("link group");

        let expected_standalone_path = vault
            .root()
            .join(standalone.relative_path.as_deref().unwrap())
            .to_string_lossy()
            .into_owned();
        let expected_member_path = vault
            .root()
            .join(member.relative_path.as_deref().unwrap())
            .to_string_lossy()
            .into_owned();

        let responses = run_session(
            vault,
            &[
                json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list" }),
                json!({
                    "jsonrpc": "2.0",
                    "id": 2,
                    "method": "tools/call",
                    "params": { "name": "get_asset", "arguments": { "id": standalone.id } }
                }),
                json!({
                    "jsonrpc": "2.0",
                    "id": 3,
                    "method": "tools/call",
                    "params": { "name": "get_asset", "arguments": { "id": member.id } }
                }),
                json!({
                    "jsonrpc": "2.0",
                    "id": 4,
                    "method": "tools/call",
                    "params": { "name": "get_asset", "arguments": { "id": group.id } }
                }),
                json!({
                    "jsonrpc": "2.0",
                    "id": 5,
                    "method": "tools/call",
                    "params": { "name": "get_asset", "arguments": { "id": "does-not-exist" } }
                }),
            ],
        );

        let tools = responses[0]["result"]["tools"].as_array().expect("tools");
        let tool = tools
            .iter()
            .find(|t| t["name"] == "get_asset")
            .expect("get_asset tool registered");
        assert_eq!(tool["annotations"]["readOnlyHint"], true);

        let standalone_json = parse_tool_json(&responses[1]);
        assert_eq!(standalone_json["entityType"], "asset");
        assert_eq!(standalone_json["title"], "Leaf Guide");
        assert_eq!(standalone_json["notesMarkdown"], "Bring magnifiers");
        assert_eq!(standalone_json["filename"], "leaf_guide.pdf");
        assert_eq!(standalone_json["kind"], "pdf");
        assert_eq!(standalone_json["mimeType"], "application/pdf");
        assert_eq!(standalone_json["isMissing"], false);
        assert_eq!(standalone_json["absolutePath"], expected_standalone_path);
        assert_eq!(standalone_json["themes"][0]["name"], "Nature");
        assert_eq!(standalone_json["tags"][0]["name"], "FieldGuide");
        assert_eq!(standalone_json["linkedLessons"][0]["id"], lesson.summary.id);
        assert_eq!(standalone_json["linkedLessons"][0]["title"], "Forest Walk");
        assert!(standalone_json["group"].is_null());

        let member_json = parse_tool_json(&responses[2]);
        assert_eq!(member_json["entityType"], "asset");
        assert_eq!(member_json["groupId"], group.id);
        assert_eq!(member_json["group"]["id"], group.id);
        assert_eq!(member_json["group"]["title"], "Forest Craft Set");
        assert_eq!(member_json["absolutePath"], expected_member_path);
        assert_eq!(member_json["themes"][0]["name"], "Nature");
        assert_eq!(member_json["tags"][0]["name"], "Craft");

        let group_json = parse_tool_json(&responses[3]);
        assert_eq!(group_json["entityType"], "asset_group");
        assert_eq!(group_json["title"], "Forest Craft Set");
        assert_eq!(group_json["notesMarkdown"], "Autumn craft supplies");
        assert_eq!(group_json["hasMissingFiles"], false);
        assert_eq!(group_json["themes"][0]["name"], "Nature");
        assert_eq!(group_json["tags"][0]["name"], "Craft");
        assert_eq!(group_json["linkedLessons"][0]["id"], lesson.summary.id);
        assert_eq!(group_json["assets"][0]["id"], member.id);
        assert_eq!(group_json["assets"][0]["absolutePath"], expected_member_path);

        assert_eq!(responses[4]["result"]["isError"], true);
    }

    #[test]
    fn search_vault_queries_props_assets_groups_and_isolates_inbox() {
        use crate::vault::{
            CreateAssetGroupInput, CreateLessonInput, CreateTextAssetInput, CreateThemeInput,
            ImportFileAssetsInput, UpdateLessonInput,
        };

        let temp = TempDir::new().expect("tempdir");
        let mut vault = Vault::create(&temp.path().join("SearchVault")).expect("create vault");

        let weather = vault
            .create_theme(CreateThemeInput {
                name: "Weather & Seasons".to_string(),
                icon: "cloud".to_string(),
                color: "#38bdf8".to_string(),
            })
            .expect("weather theme");

        let lesson = vault
            .create_lesson(CreateLessonInput {
                title: "Stormy Beats".to_string(),
                theme_ids: vec![weather.id.clone()],
            })
            .expect("lesson");
        vault
            .update_lesson(UpdateLessonInput {
                id: lesson.summary.id.clone(),
                title: None,
                aims_markdown: Some("Explore thunder dynamics".to_string()),
            })
            .expect("update aims");
        vault
            .add_prop(&lesson.summary.id, "Wooden tambourine")
            .expect("add prop");

        let src_dir = temp.path().join("src");
        fs::create_dir_all(&src_dir).expect("src dir");
        let member_src = src_dir.join("snowman_template.pdf");
        fs::write(&member_src, b"%PDF-1.4 snowman").expect("snowman pdf");

        let member = vault
            .import_file_assets(ImportFileAssetsInput {
                source_paths: vec![member_src.to_string_lossy().into_owned()],
                theme_ids: vec![],
                tag_names: vec![],
                lesson_id: None,
                group_id: None,
                move_originals: false,
            })
            .expect("import snowman")
            .assets
            .remove(0);

        let group = vault
            .create_asset_group(CreateAssetGroupInput {
                title: Some("Winter Craft Bundle".to_string()),
                asset_ids: vec![member.id.clone()],
                theme_ids: vec![weather.id.clone()],
                tag_names: vec!["Winter".to_string()],
            })
            .expect("create group");

        let note = vault
            .create_text_asset(CreateTextAssetInput {
                title: "Raindrop Chant".to_string(),
                notes_markdown: "Tap fingers gently like raindrops".to_string(),
                theme_ids: Some(vec![weather.id.clone()]),
                tag_names: vec!["Songs".to_string()],
                lesson_id: None,
                group_id: None,
            })
            .expect("text asset");

        // Untriaged Inbox file with a distinctive keyword that should NEVER leak unless inbox is requested
        fs::create_dir_all(vault.inbox_dir().join("Winter Incoming")).expect("inbox dir");
        fs::write(
            vault.inbox_dir().join("Winter Incoming/snowman_sketch.png"),
            b"\x89PNG\r\n\x1a\n",
        )
        .expect("inbox png");

        let responses = run_session(
            vault,
            &[
                json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list" }),
                // Search by Prop label ("tambourine")
                json!({
                    "jsonrpc": "2.0",
                    "id": 2,
                    "method": "tools/call",
                    "params": { "name": "search_vault", "arguments": { "query": "tambourine" } }
                }),
                // Search by Asset Group member filename ("snowman") — Inbox must NOT leak by default
                json!({
                    "jsonrpc": "2.0",
                    "id": 3,
                    "method": "tools/call",
                    "params": { "name": "search_vault", "arguments": { "query": "snowman" } }
                }),
                // Explicitly include "inbox" in entity_types
                json!({
                    "jsonrpc": "2.0",
                    "id": 4,
                    "method": "tools/call",
                    "params": {
                        "name": "search_vault",
                        "arguments": {
                            "query": "snowman",
                            "entity_types": ["lessons", "assets", "asset_groups", "inbox"]
                        }
                    }
                }),
                // Search Asset notes ("raindrops")
                json!({
                    "jsonrpc": "2.0",
                    "id": 5,
                    "method": "tools/call",
                    "params": { "name": "search_vault", "arguments": { "query": "raindrops" } }
                }),
            ],
        );

        let tools = responses[0]["result"]["tools"].as_array().expect("tools");
        let tool = tools
            .iter()
            .find(|t| t["name"] == "search_vault")
            .expect("search_vault tool registered");
        assert_eq!(tool["annotations"]["readOnlyHint"], true);

        let prop_res = parse_tool_json(&responses[1]);
        assert_eq!(prop_res["lessons"]["totalCount"], 1);
        assert_eq!(prop_res["lessons"]["items"][0]["id"], lesson.summary.id);
        assert_eq!(prop_res["assets"]["totalCount"], 0);
        assert_eq!(prop_res["assetGroups"]["totalCount"], 0);
        assert!(prop_res["inbox"].is_null());

        let snowman_default = parse_tool_json(&responses[2]);
        assert_eq!(snowman_default["assetGroups"]["totalCount"], 1);
        assert_eq!(snowman_default["assetGroups"]["items"][0]["id"], group.id);
        assert_eq!(snowman_default["assets"]["totalCount"], 0);
        assert!(
            snowman_default["inbox"].is_null(),
            "untriaged Inbox must never leak when not requested"
        );

        let snowman_with_inbox = parse_tool_json(&responses[3]);
        assert_eq!(snowman_with_inbox["assetGroups"]["totalCount"], 1);
        assert_eq!(snowman_with_inbox["inbox"]["totalCount"], 1);
        assert_eq!(
            snowman_with_inbox["inbox"]["items"][0]["relativePath"],
            "Winter Incoming/snowman_sketch.png"
        );

        let note_res = parse_tool_json(&responses[4]);
        assert_eq!(note_res["assets"]["totalCount"], 1);
        assert_eq!(note_res["assets"]["items"][0]["id"], note.id);
    }

    #[test]
    fn search_vault_supports_filters_limit_truncation_and_validation() {
        use crate::vault::{
            CreateLessonInput, CreateTextAssetInput, CreateThemeInput, ImportFileAssetsInput,
        };

        let temp = TempDir::new().expect("tempdir");
        let mut vault = Vault::create(&temp.path().join("FilterVault")).expect("create vault");

        let weather = vault
            .create_theme(CreateThemeInput {
                name: "Weather".to_string(),
                icon: "cloud".to_string(),
                color: "#38bdf8".to_string(),
            })
            .expect("weather");
        let animals = vault
            .create_theme(CreateThemeInput {
                name: "Animals".to_string(),
                icon: "paw".to_string(),
                color: "#f59e0b".to_string(),
            })
            .expect("animals");

        let lesson_w = vault
            .create_lesson(CreateLessonInput {
                title: "Sunny Day".to_string(),
                theme_ids: vec![weather.id.clone()],
            })
            .expect("lesson w");
        vault
            .attach_tag_to_lesson(&lesson_w.summary.id, "CircleTime")
            .expect("tag 1");
        vault
            .attach_tag_to_lesson(&lesson_w.summary.id, "Songs")
            .expect("tag 2");

        let _lesson_unassigned = vault
            .create_lesson(CreateLessonInput {
                title: "Loose Idea".to_string(),
                theme_ids: vec![],
            })
            .expect("unassigned lesson");

        let src_dir = temp.path().join("src");
        fs::create_dir_all(&src_dir).expect("src dir");
        let pdf_src = src_dir.join("cloud_sheet.pdf");
        fs::write(&pdf_src, b"%PDF-1.4 cloud").expect("pdf");

        let linked_pdf = vault
            .import_file_assets(ImportFileAssetsInput {
                source_paths: vec![pdf_src.to_string_lossy().into_owned()],
                theme_ids: vec![weather.id.clone()],
                tag_names: vec!["CircleTime".to_string()],
                lesson_id: Some(lesson_w.summary.id.clone()),
                group_id: None,
                move_originals: false,
            })
            .expect("linked pdf")
            .assets
            .remove(0);

        let unused_text_1 = vault
            .create_text_asset(CreateTextAssetInput {
                title: "Unused Animal Note 1".to_string(),
                notes_markdown: "Bear song".to_string(),
                theme_ids: Some(vec![animals.id.clone()]),
                tag_names: vec!["Songs".to_string()],
                lesson_id: None,
                group_id: None,
            })
            .expect("unused 1");
        let _unused_text_2 = vault
            .create_text_asset(CreateTextAssetInput {
                title: "Unused Animal Note 2".to_string(),
                notes_markdown: "Fox song".to_string(),
                theme_ids: Some(vec![animals.id.clone()]),
                tag_names: vec!["Songs".to_string()],
                lesson_id: None,
                group_id: None,
            })
            .expect("unused 2");
        let _unused_text_3 = vault
            .create_text_asset(CreateTextAssetInput {
                title: "Unused Animal Note 3".to_string(),
                notes_markdown: "Owl song".to_string(),
                theme_ids: Some(vec![animals.id.clone()]),
                tag_names: vec!["Songs".to_string()],
                lesson_id: None,
                group_id: None,
            })
            .expect("unused 3");

        let tags = vault.list_tags().expect("list tags");
        let circle_tag_id = tags
            .iter()
            .find(|t| t.name == "CircleTime")
            .expect("CircleTime tag")
            .id
            .clone();

        let responses = run_session(
            vault,
            &[
                // theme_id + kind=pdf
                json!({
                    "jsonrpc": "2.0",
                    "id": 1,
                    "method": "tools/call",
                    "params": {
                        "name": "search_vault",
                        "arguments": { "theme_id": weather.id, "kind": "pdf" }
                    }
                }),
                // unassigned_only
                json!({
                    "jsonrpc": "2.0",
                    "id": 2,
                    "method": "tools/call",
                    "params": {
                        "name": "search_vault",
                        "arguments": { "unassigned_only": true }
                    }
                }),
                // tag_ids + tag_names (case-insensitive AND across both tags)
                json!({
                    "jsonrpc": "2.0",
                    "id": 3,
                    "method": "tools/call",
                    "params": {
                        "name": "search_vault",
                        "arguments": {
                            "tag_ids": [circle_tag_id],
                            "tag_names": ["songs"]
                        }
                    }
                }),
                // unknown tag_name returns 0 matches (never silently ignored)
                json!({
                    "jsonrpc": "2.0",
                    "id": 4,
                    "method": "tools/call",
                    "params": {
                        "name": "search_vault",
                        "arguments": { "tag_names": ["NonExistentTag"] }
                    }
                }),
                // unused_only + limit=2 truncation check
                json!({
                    "jsonrpc": "2.0",
                    "id": 5,
                    "method": "tools/call",
                    "params": {
                        "name": "search_vault",
                        "arguments": {
                            "unused_only": true,
                            "entity_types": ["assets"],
                            "limit": 2
                        }
                    }
                }),
                // invalid: theme_id + unassigned_only
                json!({
                    "jsonrpc": "2.0",
                    "id": 6,
                    "method": "tools/call",
                    "params": {
                        "name": "search_vault",
                        "arguments": { "theme_id": weather.id, "unassigned_only": true }
                    }
                }),
                // invalid: limit 0
                json!({
                    "jsonrpc": "2.0",
                    "id": 7,
                    "method": "tools/call",
                    "params": {
                        "name": "search_vault",
                        "arguments": { "limit": 0 }
                    }
                }),
            ],
        );

        let pdf_res = parse_tool_json(&responses[0]);
        assert_eq!(pdf_res["assets"]["totalCount"], 1);
        assert_eq!(pdf_res["assets"]["items"][0]["id"], linked_pdf.id);

        let unassigned_res = parse_tool_json(&responses[1]);
        assert_eq!(unassigned_res["lessons"]["totalCount"], 1);
        assert_eq!(unassigned_res["lessons"]["items"][0]["title"], "Loose Idea");
        assert_eq!(unassigned_res["assets"]["totalCount"], 0);

        let multi_tag_res = parse_tool_json(&responses[2]);
        assert_eq!(multi_tag_res["lessons"]["totalCount"], 1);
        assert_eq!(multi_tag_res["lessons"]["items"][0]["id"], lesson_w.summary.id);
        assert_eq!(multi_tag_res["assets"]["totalCount"], 0);

        let unknown_tag_res = parse_tool_json(&responses[3]);
        assert_eq!(unknown_tag_res["totalMatches"], 0);
        assert_eq!(unknown_tag_res["lessons"]["totalCount"], 0);
        assert_eq!(unknown_tag_res["assets"]["totalCount"], 0);

        let unused_limited = parse_tool_json(&responses[4]);
        assert_eq!(unused_limited["assets"]["totalCount"], 3);
        assert_eq!(unused_limited["assets"]["items"].as_array().unwrap().len(), 2);
        assert_eq!(unused_limited["assets"]["truncated"], true);
        assert_eq!(unused_limited["totalMatches"], 3);
        assert!(unused_limited["lessons"].is_null());
        let _ = unused_text_1;

        assert_eq!(responses[5]["result"]["isError"], true);
        assert_eq!(responses[6]["result"]["isError"], true);
    }
}
