use serde::{Deserialize, Serialize};
use specta::Type;

use crate::vault::{
    Asset, AssetFilterKind, AssetGroup, AssetLibraryItem, BulkUpdateAssetMetadataInput,
    BundleExportResult, BundleSizeEstimate, CreateAssetGroupInput, CreateLessonFromAssetsInput,
    CreateLessonInput, CreateTextAssetInput, CreateThemeInput, ImportAssetsResult,
    ImportFileAssetsInput, LessonDetail, LessonSummary, ListAssetsInput, ListLessonsInput,
    NavSelection, PropItem, Tag, Theme, UpdateAssetGroupInput, UpdateAssetInput, UpdateLessonInput,
    UpdateThemeInput, VaultInfo,
};

#[derive(Debug, Clone, Serialize, Deserialize, Type, PartialEq, Eq)]
#[serde(
    tag = "status",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum StartupVaultState {
    None,
    #[serde(rename_all = "camelCase")]
    Opened {
        vault: VaultInfo,
    },
    #[serde(rename_all = "camelCase")]
    Missing {
        missing_path: String,
    },
    #[serde(rename_all = "camelCase")]
    Error {
        path: String,
        message: String,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize, Type, PartialEq, Eq)]
#[serde(tag = "channel", content = "payload", rename_all = "camelCase")]
pub enum VaultRequest {
    Session(VaultSessionCmd),
    Query(VaultQuery),
    Mutate(VaultMutation),
}

#[derive(Debug, Clone, Serialize, Deserialize, Type, PartialEq, Eq)]
#[serde(tag = "channel", content = "payload", rename_all = "camelCase")]
pub enum VaultReply {
    Session(VaultSessionReply),
    Query(VaultQueryReply),
    Mutate(VaultMutationReply),
}

#[derive(Debug, Clone, Serialize, Deserialize, Type, PartialEq, Eq)]
#[serde(tag = "op", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum VaultSessionCmd {
    Startup,
    #[serde(rename_all = "camelCase")]
    CreateVault {
        path: String,
    },
    #[serde(rename_all = "camelCase")]
    OpenVault {
        path: String,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize, Type, PartialEq, Eq)]
#[serde(tag = "op", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum VaultSessionReply {
    #[serde(rename_all = "camelCase")]
    Startup {
        data: StartupVaultState,
    },
    #[serde(rename_all = "camelCase")]
    CreateVault {
        data: VaultInfo,
    },
    #[serde(rename_all = "camelCase")]
    OpenVault {
        data: VaultInfo,
    },
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, Type, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct VaultSnapshotInput {
    #[serde(default)]
    #[specta(optional)]
    pub nav_selection: NavSelection,
    #[serde(default)]
    #[specta(optional)]
    pub active_tag_id: Option<String>,
    #[serde(default)]
    #[specta(optional)]
    pub asset_filter_tag_ids: Vec<String>,
    #[serde(default)]
    #[specta(optional)]
    pub asset_filter_kind: Option<AssetFilterKind>,
    #[serde(default)]
    #[specta(optional)]
    pub asset_unused_only: bool,
    #[serde(default)]
    #[specta(optional)]
    pub search_query: Option<String>,
    #[serde(default)]
    #[specta(optional)]
    pub active_lesson_id: Option<String>,
    #[serde(default)]
    #[specta(optional)]
    pub inspected_asset_id: Option<String>,
    #[serde(default)]
    #[specta(optional)]
    pub inspected_asset_group_id: Option<String>,
    #[serde(default)]
    #[specta(optional)]
    pub bundle_lesson_ids: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type, PartialEq, Eq)]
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
}

#[derive(Debug, Clone, Serialize, Deserialize, Type, PartialEq, Eq)]
#[serde(tag = "op", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum VaultQuery {
    ListThemes,
    ListTags,
    #[serde(rename_all = "camelCase")]
    ListScopedAssetTags {
        #[serde(default)]
        #[specta(optional)]
        filter: NavSelection,
    },
    #[serde(rename_all = "camelCase")]
    ListLessons {
        #[serde(default)]
        #[specta(optional)]
        input: ListLessonsInput,
    },
    #[serde(rename_all = "camelCase")]
    GetLesson {
        id: String,
    },
    #[serde(rename_all = "camelCase")]
    ListAssets {
        #[serde(default)]
        #[specta(optional)]
        input: ListAssetsInput,
    },
    #[serde(rename_all = "camelCase")]
    ListAssetLessons {
        asset_id: String,
    },
    #[serde(rename_all = "camelCase")]
    GetAssetGroup {
        id: String,
    },
    #[serde(rename_all = "camelCase")]
    ListAssetGroups {
        #[serde(default)]
        #[specta(optional)]
        input: ListAssetsInput,
    },
    #[serde(rename_all = "camelCase")]
    ListAssetLibraryItems {
        #[serde(default)]
        #[specta(optional)]
        input: ListAssetsInput,
    },
    #[serde(rename_all = "camelCase")]
    ListAssetGroupLessons {
        group_id: String,
    },
    #[serde(rename_all = "camelCase")]
    EstimateBundleSize {
        lesson_ids: Vec<String>,
    },
    #[serde(rename_all = "camelCase")]
    GetVaultSnapshot {
        #[serde(default)]
        #[specta(optional)]
        input: VaultSnapshotInput,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize, Type, PartialEq, Eq)]
#[serde(tag = "op", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum VaultQueryReply {
    #[serde(rename_all = "camelCase")]
    ListThemes {
        data: Vec<Theme>,
    },
    #[serde(rename_all = "camelCase")]
    ListTags {
        data: Vec<Tag>,
    },
    #[serde(rename_all = "camelCase")]
    ListScopedAssetTags {
        data: Vec<Tag>,
    },
    #[serde(rename_all = "camelCase")]
    ListLessons {
        data: Vec<LessonSummary>,
    },
    #[serde(rename_all = "camelCase")]
    GetLesson {
        data: LessonDetail,
    },
    #[serde(rename_all = "camelCase")]
    ListAssets {
        data: Vec<Asset>,
    },
    #[serde(rename_all = "camelCase")]
    ListAssetLessons {
        data: Vec<LessonSummary>,
    },
    #[serde(rename_all = "camelCase")]
    GetAssetGroup {
        data: AssetGroup,
    },
    #[serde(rename_all = "camelCase")]
    ListAssetGroups {
        data: Vec<AssetGroup>,
    },
    #[serde(rename_all = "camelCase")]
    ListAssetLibraryItems {
        data: Vec<AssetLibraryItem>,
    },
    #[serde(rename_all = "camelCase")]
    ListAssetGroupLessons {
        data: Vec<LessonSummary>,
    },
    #[serde(rename_all = "camelCase")]
    EstimateBundleSize {
        data: BundleSizeEstimate,
    },
    #[serde(rename_all = "camelCase")]
    GetVaultSnapshot {
        data: VaultSnapshot,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize, Type, PartialEq, Eq)]
#[serde(tag = "op", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum VaultMutation {
    // Themes (4)
    #[serde(rename_all = "camelCase")]
    CreateTheme {
        input: CreateThemeInput,
    },
    #[serde(rename_all = "camelCase")]
    UpdateTheme {
        input: UpdateThemeInput,
    },
    #[serde(rename_all = "camelCase")]
    ReorderThemes {
        ordered_ids: Vec<String>,
    },
    #[serde(rename_all = "camelCase")]
    DeleteTheme {
        id: String,
    },

    // Lessons (6)
    #[serde(rename_all = "camelCase")]
    CreateLesson {
        input: CreateLessonInput,
    },
    #[serde(rename_all = "camelCase")]
    CreateLessonFromAssets {
        input: CreateLessonFromAssetsInput,
    },
    #[serde(rename_all = "camelCase")]
    UpdateLesson {
        input: UpdateLessonInput,
    },
    #[serde(rename_all = "camelCase")]
    SetLessonThemes {
        lesson_id: String,
        theme_ids: Vec<String>,
    },
    #[serde(rename_all = "camelCase")]
    SetLessonCoverAsset {
        lesson_id: String,
        #[serde(default)]
        #[specta(optional)]
        asset_id: Option<String>,
    },
    #[serde(rename_all = "camelCase")]
    DeleteLesson {
        id: String,
    },

    // Tags (4)
    #[serde(rename_all = "camelCase")]
    AttachTagToLesson {
        lesson_id: String,
        name: String,
    },
    #[serde(rename_all = "camelCase")]
    DetachTagFromLesson {
        lesson_id: String,
        tag_id: String,
    },
    #[serde(rename_all = "camelCase")]
    AttachTagToAsset {
        asset_id: String,
        name: String,
    },
    #[serde(rename_all = "camelCase")]
    DetachTagFromAsset {
        asset_id: String,
        tag_id: String,
    },

    // Props (4)
    #[serde(rename_all = "camelCase")]
    AddProp {
        lesson_id: String,
        label: String,
    },
    #[serde(rename_all = "camelCase")]
    UpdateProp {
        id: String,
        label: String,
    },
    #[serde(rename_all = "camelCase")]
    ReorderProps {
        lesson_id: String,
        ordered_ids: Vec<String>,
    },
    #[serde(rename_all = "camelCase")]
    DeleteProp {
        id: String,
    },

    // Assets (9)
    #[serde(rename_all = "camelCase")]
    CreateTextAsset {
        input: CreateTextAssetInput,
    },
    #[serde(rename_all = "camelCase")]
    ImportFileAssets {
        input: ImportFileAssetsInput,
    },
    #[serde(rename_all = "camelCase")]
    UpdateAsset {
        input: UpdateAssetInput,
    },
    #[serde(rename_all = "camelCase")]
    SetAssetThemes {
        asset_id: String,
        theme_ids: Vec<String>,
    },
    #[serde(rename_all = "camelCase")]
    LinkAssetsToLesson {
        lesson_id: String,
        asset_ids: Vec<String>,
    },
    #[serde(rename_all = "camelCase")]
    UnlinkAssetFromLesson {
        lesson_id: String,
        asset_id: String,
    },
    #[serde(rename_all = "camelCase")]
    BulkUpdateAssetMetadata {
        input: BulkUpdateAssetMetadataInput,
    },
    #[serde(rename_all = "camelCase")]
    TrashOriginalFiles {
        paths: Vec<String>,
    },
    #[serde(rename_all = "camelCase")]
    DeleteAsset {
        asset_id: String,
    },

    // Asset Groups (12)
    #[serde(rename_all = "camelCase")]
    CreateAssetGroup {
        #[serde(default)]
        #[specta(optional)]
        input: CreateAssetGroupInput,
    },
    #[serde(rename_all = "camelCase")]
    UpdateAssetGroup {
        input: UpdateAssetGroupInput,
    },
    #[serde(rename_all = "camelCase")]
    SetAssetGroupThemes {
        group_id: String,
        theme_ids: Vec<String>,
    },
    #[serde(rename_all = "camelCase")]
    AttachTagToAssetGroup {
        group_id: String,
        name: String,
    },
    #[serde(rename_all = "camelCase")]
    DetachTagFromAssetGroup {
        group_id: String,
        tag_id: String,
    },
    #[serde(rename_all = "camelCase")]
    AddAssetsToGroup {
        group_id: String,
        asset_ids: Vec<String>,
    },
    #[serde(rename_all = "camelCase")]
    ReorderAssetGroupMembers {
        group_id: String,
        ordered_ids: Vec<String>,
    },
    #[serde(rename_all = "camelCase")]
    SetAssetGroupCover {
        group_id: String,
        #[serde(default)]
        #[specta(optional)]
        asset_id: Option<String>,
    },
    #[serde(rename_all = "camelCase")]
    RemoveAssetFromGroup {
        group_id: String,
        asset_id: String,
    },
    #[serde(rename_all = "camelCase")]
    UngroupAssetGroup {
        group_id: String,
    },
    #[serde(rename_all = "camelCase")]
    DeleteAssetGroup {
        group_id: String,
        delete_assets: bool,
    },
    #[serde(rename_all = "camelCase")]
    LinkAssetGroupsToLesson {
        lesson_id: String,
        group_ids: Vec<String>,
    },
    #[serde(rename_all = "camelCase")]
    UnlinkAssetGroupFromLesson {
        lesson_id: String,
        group_id: String,
    },

    // Bundle (1)
    #[serde(rename_all = "camelCase")]
    ExportBundleZip {
        lesson_ids: Vec<String>,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize, Type, PartialEq, Eq)]
#[serde(tag = "op", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum VaultMutationReply {
    // Themes (4)
    #[serde(rename_all = "camelCase")]
    CreateTheme {
        data: Theme,
    },
    #[serde(rename_all = "camelCase")]
    UpdateTheme {
        data: Theme,
    },
    #[serde(rename_all = "camelCase")]
    ReorderThemes {
        data: Vec<Theme>,
    },
    #[serde(rename_all = "camelCase")]
    DeleteTheme {
        data: (),
    },

    // Lessons (6)
    #[serde(rename_all = "camelCase")]
    CreateLesson {
        data: LessonDetail,
    },
    #[serde(rename_all = "camelCase")]
    CreateLessonFromAssets {
        data: LessonDetail,
    },
    #[serde(rename_all = "camelCase")]
    UpdateLesson {
        data: LessonDetail,
    },
    #[serde(rename_all = "camelCase")]
    SetLessonThemes {
        data: LessonDetail,
    },
    #[serde(rename_all = "camelCase")]
    SetLessonCoverAsset {
        data: LessonDetail,
    },
    #[serde(rename_all = "camelCase")]
    DeleteLesson {
        data: (),
    },

    // Tags (4)
    #[serde(rename_all = "camelCase")]
    AttachTagToLesson {
        data: LessonDetail,
    },
    #[serde(rename_all = "camelCase")]
    DetachTagFromLesson {
        data: LessonDetail,
    },
    #[serde(rename_all = "camelCase")]
    AttachTagToAsset {
        data: Asset,
    },
    #[serde(rename_all = "camelCase")]
    DetachTagFromAsset {
        data: Asset,
    },

    // Props (4)
    #[serde(rename_all = "camelCase")]
    AddProp {
        data: PropItem,
    },
    #[serde(rename_all = "camelCase")]
    UpdateProp {
        data: PropItem,
    },
    #[serde(rename_all = "camelCase")]
    ReorderProps {
        data: Vec<PropItem>,
    },
    #[serde(rename_all = "camelCase")]
    DeleteProp {
        data: (),
    },

    // Assets (9)
    #[serde(rename_all = "camelCase")]
    CreateTextAsset {
        data: Asset,
    },
    #[serde(rename_all = "camelCase")]
    ImportFileAssets {
        data: ImportAssetsResult,
    },
    #[serde(rename_all = "camelCase")]
    UpdateAsset {
        data: Asset,
    },
    #[serde(rename_all = "camelCase")]
    SetAssetThemes {
        data: Asset,
    },
    #[serde(rename_all = "camelCase")]
    LinkAssetsToLesson {
        data: LessonDetail,
    },
    #[serde(rename_all = "camelCase")]
    UnlinkAssetFromLesson {
        data: LessonDetail,
    },
    #[serde(rename_all = "camelCase")]
    BulkUpdateAssetMetadata {
        data: Vec<Asset>,
    },
    #[serde(rename_all = "camelCase")]
    TrashOriginalFiles {
        data: usize,
    },
    #[serde(rename_all = "camelCase")]
    DeleteAsset {
        data: (),
    },

    // Asset Groups (12)
    #[serde(rename_all = "camelCase")]
    CreateAssetGroup {
        data: AssetGroup,
    },
    #[serde(rename_all = "camelCase")]
    UpdateAssetGroup {
        data: AssetGroup,
    },
    #[serde(rename_all = "camelCase")]
    SetAssetGroupThemes {
        data: AssetGroup,
    },
    #[serde(rename_all = "camelCase")]
    AttachTagToAssetGroup {
        data: AssetGroup,
    },
    #[serde(rename_all = "camelCase")]
    DetachTagFromAssetGroup {
        data: AssetGroup,
    },
    #[serde(rename_all = "camelCase")]
    AddAssetsToGroup {
        data: AssetGroup,
    },
    #[serde(rename_all = "camelCase")]
    ReorderAssetGroupMembers {
        data: AssetGroup,
    },
    #[serde(rename_all = "camelCase")]
    SetAssetGroupCover {
        data: AssetGroup,
    },
    #[serde(rename_all = "camelCase")]
    RemoveAssetFromGroup {
        data: AssetGroup,
    },
    #[serde(rename_all = "camelCase")]
    UngroupAssetGroup {
        data: (),
    },
    #[serde(rename_all = "camelCase")]
    DeleteAssetGroup {
        data: (),
    },
    #[serde(rename_all = "camelCase")]
    LinkAssetGroupsToLesson {
        data: LessonDetail,
    },
    #[serde(rename_all = "camelCase")]
    UnlinkAssetGroupFromLesson {
        data: LessonDetail,
    },

    // Bundle (1)
    #[serde(rename_all = "camelCase")]
    ExportBundleZip {
        data: BundleExportResult,
    },
}
