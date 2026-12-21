use std::collections::HashSet;
use std::path::PathBuf;

use serde::Deserialize;
use serde_json::{json, Value};

use crate::mcp::base64;
use crate::mcp::protocol::{ToolAnnotations, ToolCallResult, ToolDefinition};
use crate::mcp::McpMode;
use crate::vault::print_types::{
    ColorMode, DuplexMode, PaperSize, PaperSource, PrintSettingsPatch, ScalingMode,
};
use crate::vault::{
    AddToInboxInput, AssetReplacementSource, BulkUpdateAssetMetadataInput, CreateAssetGroupInput,
    CreateFileAssetFromBytesInput, CreateTextAssetInput, ImportFileAssetsInput,
    UpdateAssetGroupInput, UpdateAssetInput, UpdateAssetPrintSettingsInput, Vault, VaultError,
    MAX_GENERATED_ASSET_BYTES,
};

#[derive(Debug, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
struct SaveGeneratedFileAssetArgs {
    filename: String,
    #[serde(default)]
    text_content: Option<String>,
    #[serde(default)]
    base64_content: Option<String>,
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    notes_markdown: Option<String>,
    #[serde(default)]
    theme_ids: Vec<String>,
    #[serde(default)]
    tag_names: Vec<String>,
    #[serde(default)]
    allow_new_tags: Option<bool>,
    #[serde(default)]
    lesson_id: Option<String>,
    #[serde(default)]
    group_id: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
struct ImportFilesToVaultArgs {
    source_paths: Vec<String>,
    #[serde(default)]
    theme_ids: Vec<String>,
    #[serde(default)]
    tag_names: Vec<String>,
    #[serde(default)]
    lesson_id: Option<String>,
    #[serde(default)]
    group_id: Option<String>,
    #[serde(default)]
    create_group_title: Option<String>,
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    notes_markdown: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
struct AddToInboxArgs {
    source_paths: Vec<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
struct ReplaceAssetFileArgs {
    asset_id: String,
    #[serde(default)]
    source_path: Option<String>,
    #[serde(default)]
    text_content: Option<String>,
    #[serde(default)]
    base64_content: Option<String>,
    #[serde(default)]
    filename: Option<String>,
    #[serde(default)]
    reset_prep_progress: Option<bool>,
    #[serde(default)]
    confirm_shared_replacement: bool,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
struct CreateTextAssetArgs {
    title: String,
    #[serde(default)]
    notes_markdown: String,
    #[serde(default)]
    theme_ids: Option<Vec<String>>,
    #[serde(default)]
    tag_names: Vec<String>,
    #[serde(default)]
    lesson_id: Option<String>,
    #[serde(default)]
    group_id: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct UpdateAssetPrintOverridesArgs {
    #[serde(default, alias = "paperSize")]
    paper_size: Option<PaperSize>,
    #[serde(default, alias = "paperSource")]
    paper_source: Option<PaperSource>,
    #[serde(default)]
    copies: Option<u16>,
    #[serde(default, alias = "colorMode")]
    color_mode: Option<ColorMode>,
    #[serde(default, alias = "duplexMode")]
    duplex_mode: Option<DuplexMode>,
    #[serde(default, alias = "pageRange")]
    page_range: Option<String>,
    #[serde(default, alias = "scalingMode")]
    scaling_mode: Option<ScalingMode>,
    #[serde(default)]
    collate: Option<bool>,
}

impl From<UpdateAssetPrintOverridesArgs> for PrintSettingsPatch {
    fn from(v: UpdateAssetPrintOverridesArgs) -> Self {
        Self {
            paper_size: v.paper_size,
            paper_source: v.paper_source,
            copies: v.copies,
            color_mode: v.color_mode,
            duplex_mode: v.duplex_mode,
            page_range: v.page_range,
            scaling_mode: v.scaling_mode,
            collate: v.collate,
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
struct UpdateAssetArgs {
    #[serde(default)]
    asset_id: Option<String>,
    #[serde(default)]
    asset_ids: Option<Vec<String>>,
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    notes_markdown: Option<String>,
    #[serde(default)]
    theme_ids: Option<Vec<String>>,
    #[serde(default)]
    tag_names: Option<Vec<String>>,
    #[serde(default)]
    group_id: Option<String>,
    #[serde(default)]
    remove_from_group: bool,
    #[serde(default)]
    print_profile_id: Option<String>,
    #[serde(default)]
    clear_print_profile: bool,
    #[serde(default)]
    print_overrides: Option<UpdateAssetPrintOverridesArgs>,
    #[serde(default)]
    clear_print_overrides: bool,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
struct ManageAssetGroupArgs {
    #[serde(default)]
    group_id: Option<String>,
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    notes_markdown: Option<String>,
    #[serde(default)]
    theme_ids: Option<Vec<String>>,
    #[serde(default)]
    tag_names: Option<Vec<String>>,
    #[serde(default)]
    add_asset_ids: Vec<String>,
    #[serde(default)]
    remove_asset_ids: Vec<String>,
}

pub fn tool_definitions() -> Vec<ToolDefinition> {
    tool_definitions_for_mode(McpMode::LocalDesktop)
}

pub fn tool_definitions_for_mode(mode: McpMode) -> Vec<ToolDefinition> {
    let save_generated_description = match mode {
        McpMode::EmbeddedMobile => format!(
            "Save AI-generated content directly as a new file-backed Asset inside assets/<asset_id>/<filename>. On iPhone, generated materials default to Temporary Previews; call this tool ONLY when the teacher explicitly asks to save or attach a generated file to the Vault. Supply 'filename' and exactly one of 'text_content' (UTF-8) or 'base64_content' (base64 bytes, max {} bytes). Rejects unknown Theme IDs; resolves 'tag_names' against existing Vault Tags case-insensitively and ignores unknown names unless 'allow_new_tags' is explicitly set to true on explicit teacher instruction.",
            MAX_GENERATED_ASSET_BYTES
        ),
        McpMode::LocalDesktop => format!(
            "Save AI-generated content directly as a new file-backed Asset inside assets/<asset_id>/<filename>. Supply 'filename' and exactly one of 'text_content' (UTF-8) or 'base64_content' (base64 bytes, max {} bytes). Rejects unknown Theme IDs; reuses existing Tags case-insensitively and creates new Tags when needed (set 'allow_new_tags' to false to restrict to existing Tags only).",
            MAX_GENERATED_ASSET_BYTES
        ),
    };
    let tag_names_description = match mode {
        McpMode::EmbeddedMobile => {
            "Optional Tag names (resolved case-insensitively against existing Vault Tags only; unknown names are ignored unless allow_new_tags is true)."
        }
        McpMode::LocalDesktop => {
            "Optional Tag names (reused case-insensitively or created if new unless allow_new_tags is false)."
        }
    };
    vec![
        ToolDefinition {
            name: "save_generated_file_asset".to_string(),
            description: save_generated_description,
            input_schema: json!({
                "type": "object",
                "properties": {
                    "filename": {
                        "type": "string",
                        "description": "Target filename (e.g. 'weather-worksheet.html', 'cutout.svg'). Must not contain path separators, '..', or start with '.'."
                    },
                    "text_content": {
                        "type": "string",
                        "description": "UTF-8 text file content. Mutually exclusive with base64_content."
                    },
                    "base64_content": {
                        "type": "string",
                        "description": "RFC 4648 base64-encoded binary content. Mutually exclusive with text_content."
                    },
                    "title": {
                        "type": "string",
                        "description": "Optional display title (defaults to filename)."
                    },
                    "notes_markdown": {
                        "type": "string",
                        "description": "Optional Markdown notes for the Asset."
                    },
                    "theme_ids": {
                        "type": "array",
                        "items": { "type": "string" },
                        "description": "Optional existing Theme IDs. Unknown Theme IDs are rejected."
                    },
                    "tag_names": {
                        "type": "array",
                        "items": { "type": "string" },
                        "description": tag_names_description
                    },
                    "allow_new_tags": {
                        "type": "boolean",
                        "description": "Optional flag allowing creation of unknown Tag names (defaults to false on iPhone; set true ONLY on explicit teacher instruction)."
                    },
                    "lesson_id": {
                        "type": "string",
                        "description": "Optional Lesson ID to link this Asset to (cannot be combined with group_id)."
                    },
                    "group_id": {
                        "type": "string",
                        "description": "Optional Asset Group ID to add this Asset into (cannot be combined with lesson_id; grouped Assets inherit group Themes/Tags per ADR-0006)."
                    }
                },
                "required": ["filename"],
                "additionalProperties": false
            }),
            annotations: ToolAnnotations::write(),
        },
        ToolDefinition {
            name: "import_files_to_vault".to_string(),
            description: "Copy one or more existing local files directly into the Vault as organized file-backed Assets under assets/<asset_id>/<filename>. Strictly copy-only: original files outside the Vault are never modified or trashed. Rejects unknown Theme IDs; reuses existing Tags case-insensitively.".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "source_paths": {
                        "type": "array",
                        "items": { "type": "string" },
                        "minItems": 1,
                        "description": "Absolute local file paths to copy into the Vault."
                    },
                    "theme_ids": {
                        "type": "array",
                        "items": { "type": "string" },
                        "description": "Optional existing Theme IDs. Unknown Theme IDs are rejected."
                    },
                    "tag_names": {
                        "type": "array",
                        "items": { "type": "string" },
                        "description": "Optional Tag names (reused case-insensitively or created if new)."
                    },
                    "lesson_id": {
                        "type": "string",
                        "description": "Optional Lesson ID to link the imported Asset(s) or created Asset Group to."
                    },
                    "group_id": {
                        "type": "string",
                        "description": "Optional existing Asset Group ID to import into (mutually exclusive with create_group_title and lesson_id)."
                    },
                    "create_group_title": {
                        "type": "string",
                        "description": "Optional title to create a new Asset Group containing all imported files (mutually exclusive with group_id)."
                    },
                    "title": {
                        "type": "string",
                        "description": "Optional custom Asset title (supported when importing a single file)."
                    },
                    "notes_markdown": {
                        "type": "string",
                        "description": "Optional Markdown notes applied to the imported Asset(s)."
                    }
                },
                "required": ["source_paths"],
                "additionalProperties": false
            }),
            annotations: ToolAnnotations::write(),
        },
        ToolDefinition {
            name: "add_to_inbox".to_string(),
            description: "Copy one or more local files or nested folders into vault/inbox/ for later triage, preserving folder hierarchy, collision suffixing, and ADR-0008 ignore rules. Strictly copy-only: original files outside the Vault are never modified or trashed.".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "source_paths": {
                        "type": "array",
                        "items": { "type": "string" },
                        "minItems": 1,
                        "description": "Absolute local file or folder paths to copy into vault/inbox/."
                    }
                },
                "required": ["source_paths"],
                "additionalProperties": false
            }),
            annotations: ToolAnnotations::write(),
        },
        ToolDefinition {
            name: "replace_asset_file".to_string(),
            description: format!(
                "Replace a file-backed Asset's backing file in place under the same asset_id (preserving title, notes, Themes, Tags, Asset Group, Lesson/Timetable links, Print Profile, and Prep Step defaults) while routing the old file to Trash. Rejects text-only Assets. Supply 'asset_id' and exactly one of 'source_path' (absolute local path, copy-only), 'text_content' (UTF-8, requires 'filename'), or 'base64_content' (base64 bytes, max {} bytes, requires 'filename'). If the Asset is shared across more than one Lesson (directly or via its Asset Group) and 'confirm_shared_replacement' is not true, returns a non-mutating confirmation_required response listing affected Lessons so you can confirm with the teacher first. Defaults 'reset_prep_progress' to true (clears Already Made and current/future week Prep Checklist completions while leaving past weeks untouched).",
                MAX_GENERATED_ASSET_BYTES
            ),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "asset_id": {
                        "type": "string",
                        "description": "Existing file-backed Asset ID whose file should be replaced."
                    },
                    "source_path": {
                        "type": "string",
                        "description": "Absolute local file path to copy as the replacement file (copy-only; mutually exclusive with text_content and base64_content)."
                    },
                    "text_content": {
                        "type": "string",
                        "description": "UTF-8 text file content (requires 'filename'; mutually exclusive with source_path and base64_content)."
                    },
                    "base64_content": {
                        "type": "string",
                        "description": "RFC 4648 base64-encoded binary content (requires 'filename'; mutually exclusive with source_path and text_content)."
                    },
                    "filename": {
                        "type": "string",
                        "description": "Target filename (required for text_content/base64_content; optional filename override when using source_path)."
                    },
                    "reset_prep_progress": {
                        "type": "boolean",
                        "description": "Whether to clear Already Made and current/future Timetable Week Prep Checklist completions (default true; past weeks are never modified)."
                    },
                    "confirm_shared_replacement": {
                        "type": "boolean",
                        "description": "Must be set to true after confirming with the teacher when the Asset affects more than one Lesson (default false)."
                    }
                },
                "required": ["asset_id"],
                "additionalProperties": false
            }),
            annotations: ToolAnnotations::write(),
        },
        ToolDefinition {
            name: "create_text_asset".to_string(),
            description: "Create a text-only Asset (AssetKind::Text) such as a brainstorming note, song lyrics, or activity idea. Rejects unknown Theme IDs; reuses existing Tags case-insensitively and creates new Tags when needed.".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "title": {
                        "type": "string",
                        "description": "Non-empty Asset title."
                    },
                    "notes_markdown": {
                        "type": "string",
                        "description": "Markdown body content for the text Asset."
                    },
                    "theme_ids": {
                        "type": "array",
                        "items": { "type": "string" },
                        "description": "Optional existing Theme IDs. Unknown Theme IDs are rejected."
                    },
                    "tag_names": {
                        "type": "array",
                        "items": { "type": "string" },
                        "description": "Optional Tag names (reused case-insensitively or created if new)."
                    },
                    "lesson_id": {
                        "type": "string",
                        "description": "Optional Lesson ID to link this Asset to (cannot be combined with group_id)."
                    },
                    "group_id": {
                        "type": "string",
                        "description": "Optional Asset Group ID to add this Asset into (cannot be combined with lesson_id)."
                    }
                },
                "required": ["title"],
                "additionalProperties": false
            }),
            annotations: ToolAnnotations::write(),
        },
        ToolDefinition {
            name: "update_asset".to_string(),
            description: "Update a single Asset's title, notes, Themes, Tags, or Asset Group membership (pass 'asset_id'), or apply bulk Theme/Tag/group updates across multiple Assets (pass 'asset_ids'). Preserves ADR-0006 exclusive Asset Group ownership (grouped Assets cannot have independent Themes/Tags; removing an Asset from a group copies the group's Themes/Tags back out).".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "asset_id": {
                        "type": "string",
                        "description": "Single Asset ID to update (mutually exclusive with asset_ids)."
                    },
                    "asset_ids": {
                        "type": "array",
                        "items": { "type": "string" },
                        "minItems": 1,
                        "description": "Multiple Asset IDs for bulk metadata/group updates (mutually exclusive with asset_id)."
                    },
                    "title": {
                        "type": "string",
                        "description": "New non-empty title (single-asset update only)."
                    },
                    "notes_markdown": {
                        "type": "string",
                        "description": "New Markdown notes (single-asset update only)."
                    },
                    "theme_ids": {
                        "type": "array",
                        "items": { "type": "string" },
                        "description": "In single-asset mode, replaces the Asset's Themes. In bulk mode, adds these Themes to all target Assets. Unknown Theme IDs are rejected."
                    },
                    "tag_names": {
                        "type": "array",
                        "items": { "type": "string" },
                        "description": "In single-asset mode, replaces the Asset's Tags. In bulk mode, adds these Tags to all target Assets. Reused case-insensitively or created when new."
                    },
                    "group_id": {
                        "type": "string",
                        "description": "Move the Asset(s) into this Asset Group (or pass remove_from_group: true to remove from their current Asset Group)."
                    },
                    "remove_from_group": {
                        "type": "boolean",
                        "description": "If true, remove the Asset(s) from their current Asset Group (copying group Themes/Tags back out per ADR-0006)."
                    },
                    "print_profile_id": {
                        "type": "string",
                        "description": "Optional Vault Print Profile ID or name to set as the Asset's default Print Profile. Pass empty string or clear_print_profile: true to clear."
                    },
                    "clear_print_profile": {
                        "type": "boolean",
                        "description": "If true, clears the Asset's default Print Profile."
                    },
                    "print_overrides": {
                        "type": "object",
                        "properties": {
                            "paper_size": { "type": "string", "enum": ["a4", "a3"] },
                            "paper_source": { "type": "string", "enum": ["auto", "bypassTray"] },
                            "copies": { "type": "integer", "minimum": 1, "maximum": 999 },
                            "color_mode": { "type": "string", "enum": ["grayscale", "color"] },
                            "duplex_mode": { "type": "string", "enum": ["oneSided", "twoSidedLongEdge", "twoSidedShortEdge"] },
                            "page_range": { "type": "string" },
                            "scaling_mode": { "type": "string", "enum": ["fitToPage", "actualSize"] },
                            "collate": { "type": "boolean" }
                        },
                        "additionalProperties": false,
                        "description": "Optional default per-Asset print setting overrides saved in the Vault. Pass null or clear_print_overrides: true to clear."
                    },
                    "clear_print_overrides": {
                        "type": "boolean",
                        "description": "If true, clears the Asset's saved print overrides."
                    }
                },
                "additionalProperties": false
            }),
            annotations: ToolAnnotations::write(),
        },
        ToolDefinition {
            name: "manage_asset_group".to_string(),
            description: "Create a new Asset Group (omit 'group_id') or update an existing Asset Group (provide 'group_id'): set title, notes, Themes, Tags, and add/remove member Assets. Enforces ADR-0006 flat exclusive membership and group-level Theme/Tag ownership.".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "group_id": {
                        "type": "string",
                        "description": "Existing Asset Group ID to update. Omit to create a new Asset Group."
                    },
                    "title": {
                        "type": "string",
                        "description": "Asset Group title (optional on create, defaults to 'Untitled Group')."
                    },
                    "notes_markdown": {
                        "type": "string",
                        "description": "Optional Markdown notes for the Asset Group."
                    },
                    "theme_ids": {
                        "type": "array",
                        "items": { "type": "string" },
                        "description": "Existing Theme IDs owned by the Asset Group (replaces Themes on update). Unknown Theme IDs are rejected."
                    },
                    "tag_names": {
                        "type": "array",
                        "items": { "type": "string" },
                        "description": "Tag names owned by the Asset Group (replaces Tags on update; reused case-insensitively or created when new)."
                    },
                    "add_asset_ids": {
                        "type": "array",
                        "items": { "type": "string" },
                        "description": "Ungrouped Asset IDs to add as members of this Asset Group (also used as initial members on create)."
                    },
                    "remove_asset_ids": {
                        "type": "array",
                        "items": { "type": "string" },
                        "description": "Member Asset IDs to remove from an existing Asset Group (released Assets receive a copy of the group's Themes and Tags per ADR-0006)."
                    }
                },
                "additionalProperties": false
            }),
            annotations: ToolAnnotations::write(),
        },
    ]
}

pub fn call_tool(vault: &mut Vault, name: &str, arguments: Value) -> Option<ToolCallResult> {
    call_tool_for_mode(vault, McpMode::LocalDesktop, name, arguments)
}

pub fn call_tool_for_mode(
    vault: &mut Vault,
    mode: McpMode,
    name: &str,
    arguments: Value,
) -> Option<ToolCallResult> {
    match name {
        "save_generated_file_asset" => {
            Some(handle_save_generated_file_asset(vault, mode, arguments))
        }
        "import_files_to_vault" => Some(handle_import_files_to_vault(vault, arguments)),
        "add_to_inbox" => Some(handle_add_to_inbox(vault, arguments)),
        "replace_asset_file" => Some(handle_replace_asset_file(vault, arguments)),
        "create_text_asset" => Some(handle_create_text_asset(vault, arguments)),
        "update_asset" => Some(handle_update_asset(vault, arguments)),
        "manage_asset_group" => Some(handle_manage_asset_group(vault, arguments)),
        _ => None,
    }
}

fn ensure_known_theme_ids(vault: &Vault, theme_ids: &[String]) -> Result<(), VaultError> {
    if theme_ids.is_empty() {
        return Ok(());
    }
    let known: HashSet<String> = vault
        .list_themes()?
        .into_iter()
        .map(|theme| theme.id)
        .collect();
    for theme_id in theme_ids {
        if !known.contains(theme_id) {
            return Err(VaultError::NotFound(format!("Theme not found: {theme_id}")));
        }
    }
    Ok(())
}

fn normalize_optional_id(raw: Option<String>) -> Option<String> {
    raw.and_then(|s| {
        let trimmed = s.trim();
        if trimmed.is_empty() {
            None
        } else {
            Some(trimmed.to_string())
        }
    })
}

fn handle_replace_asset_file(vault: &mut Vault, arguments: Value) -> ToolCallResult {
    let args: ReplaceAssetFileArgs = match serde_json::from_value(arguments) {
        Ok(args) => args,
        Err(err) => {
            return ToolCallResult::error(format!("Invalid replace_asset_file arguments: {err}"));
        }
    };

    let source_count = usize::from(args.source_path.is_some())
        + usize::from(args.text_content.is_some())
        + usize::from(args.base64_content.is_some());
    if source_count == 0 {
        return ToolCallResult::error(
            "Provide exactly one of 'source_path', 'text_content', or 'base64_content'.",
        );
    }
    if source_count > 1 {
        return ToolCallResult::error(
            "Provide only one of 'source_path', 'text_content', or 'base64_content', not multiple.",
        );
    }

    let source = if let Some(source_path) = args.source_path {
        let trimmed = source_path.trim();
        if trimmed.is_empty() {
            return ToolCallResult::error("'source_path' cannot be empty.");
        }
        AssetReplacementSource::ExternalPath {
            path: PathBuf::from(trimmed),
            filename_override: args.filename,
        }
    } else if let Some(text) = args.text_content {
        let Some(filename) = args
            .filename
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
        else {
            return ToolCallResult::error("'filename' is required when using 'text_content'.");
        };
        AssetReplacementSource::Bytes {
            filename,
            bytes: text.into_bytes(),
        }
    } else {
        let b64 = args.base64_content.expect("checked source_count == 1");
        let Some(filename) = args
            .filename
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
        else {
            return ToolCallResult::error("'filename' is required when using 'base64_content'.");
        };
        let bytes = match base64::decode_with_limit(&b64, MAX_GENERATED_ASSET_BYTES) {
            Ok(decoded) => decoded,
            Err(err) => return ToolCallResult::error(err),
        };
        AssetReplacementSource::Bytes { filename, bytes }
    };

    let preflight = match vault.inspect_asset_replacement(&args.asset_id, source.clone()) {
        Ok(preflight) => preflight,
        Err(err) => return ToolCallResult::error(err.to_string()),
    };

    if preflight.affected_lessons.len() > 1 && !args.confirm_shared_replacement {
        let lesson_titles: Vec<&str> = preflight
            .affected_lessons
            .iter()
            .map(|l| l.title.as_str())
            .collect();
        let asset_group = preflight.group_id.as_ref().map(|gid| {
            json!({
                "id": gid,
                "title": preflight.group_title,
            })
        });
        return ToolCallResult::json(&json!({
            "status": "confirmation_required",
            "replaced": false,
            "assetId": preflight.asset_id,
            "title": preflight.title,
            "currentFilename": preflight.current_filename,
            "proposed": preflight.proposed,
            "isIdenticalToCurrent": preflight.is_identical_to_current,
            "affectedLessons": preflight.affected_lessons,
            "assetGroup": asset_group,
            "alreadyMade": preflight.already_made,
            "activeTimetableWeekStarts": preflight.active_timetable_week_starts,
            "completedPrepWeekStarts": preflight.completed_prep_week_starts,
            "matchingOtherAssets": preflight.matching_other_assets,
            "message": format!(
                "Asset '{}' is shared across {} Lessons ({}). Confirm with the teacher that they want to replace the file across all affected Lessons, then re-call replace_asset_file with confirm_shared_replacement: true.",
                preflight.title,
                preflight.affected_lessons.len(),
                lesson_titles.join(", ")
            ),
        }));
    }

    let reset_prep_progress = args.reset_prep_progress.unwrap_or(true);
    match vault.replace_asset_file(&args.asset_id, source, reset_prep_progress) {
        Ok(res) => ToolCallResult::json(&json!({
            "status": if res.unchanged { "unchanged" } else { "replaced" },
            "replaced": !res.unchanged,
            "unchanged": res.unchanged,
            "asset": res.asset,
            "previousFilename": res.previous_filename,
            "previousRelativePath": res.previous_relative_path,
            "clearedAlreadyMade": res.cleared_already_made,
            "resetPrepWeekStarts": res.reset_prep_week_starts,
            "affectedLessons": res.affected_lessons,
            "matchingOtherAssets": preflight.matching_other_assets,
        })),
        Err(err) => ToolCallResult::error(err.to_string()),
    }
}

fn handle_save_generated_file_asset(
    vault: &mut Vault,
    mode: McpMode,
    arguments: Value,
) -> ToolCallResult {
    let args: SaveGeneratedFileAssetArgs = match serde_json::from_value(arguments) {
        Ok(args) => args,
        Err(err) => {
            return ToolCallResult::error(format!(
                "Invalid save_generated_file_asset arguments: {err}"
            ));
        }
    };

    let bytes = match (args.text_content, args.base64_content) {
        (Some(text), None) => text.into_bytes(),
        (None, Some(b64)) => match base64::decode_with_limit(&b64, MAX_GENERATED_ASSET_BYTES) {
            Ok(decoded) => decoded,
            Err(err) => return ToolCallResult::error(err),
        },
        (Some(_), Some(_)) => {
            return ToolCallResult::error(
                "Provide either 'text_content' or 'base64_content', not both.",
            );
        }
        (None, None) => {
            return ToolCallResult::error("Provide either 'text_content' or 'base64_content'.");
        }
    };

    let allow_new_tags = args
        .allow_new_tags
        .unwrap_or(mode == McpMode::LocalDesktop);
    let resolved_tag_names = if allow_new_tags {
        args.tag_names
    } else {
        match vault.resolve_existing_tag_names(&args.tag_names) {
            Ok(tags) => tags,
            Err(err) => return ToolCallResult::error(err.to_string()),
        }
    };

    let input = CreateFileAssetFromBytesInput {
        filename: args.filename,
        bytes,
        title: args.title,
        notes_markdown: args.notes_markdown.unwrap_or_default(),
        theme_ids: args.theme_ids,
        tag_names: resolved_tag_names,
        lesson_id: normalize_optional_id(args.lesson_id),
        group_id: normalize_optional_id(args.group_id),
    };

    match vault.create_file_asset_from_bytes(input) {
        Ok(asset) => ToolCallResult::json(&asset),
        Err(err) => ToolCallResult::error(err.to_string()),
    }
}

fn handle_import_files_to_vault(vault: &mut Vault, arguments: Value) -> ToolCallResult {
    let args: ImportFilesToVaultArgs = match serde_json::from_value(arguments) {
        Ok(args) => args,
        Err(err) => {
            return ToolCallResult::error(format!("Invalid import_files_to_vault arguments: {err}"));
        }
    };

    if args.source_paths.is_empty() {
        return ToolCallResult::error("Provide at least one local file path in 'source_paths'.");
    }

    let group_id = normalize_optional_id(args.group_id);
    let lesson_id = normalize_optional_id(args.lesson_id);

    let create_group_title = match args.create_group_title {
        Some(raw) => {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                return ToolCallResult::error("Asset Group title cannot be empty.");
            }
            Some(trimmed.to_string())
        }
        None => None,
    };

    if group_id.is_some() && create_group_title.is_some() {
        return ToolCallResult::error(
            "Cannot specify both 'group_id' and 'create_group_title'.",
        );
    }

    let custom_title = match args.title {
        Some(raw) => {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                return ToolCallResult::error("Asset title cannot be empty.");
            }
            if args.source_paths.len() > 1 {
                return ToolCallResult::error(
                    "'title' is only supported when importing a single file; use 'create_group_title' to title a multi-file Asset Group.",
                );
            }
            Some(trimmed.to_string())
        }
        None => None,
    };

    if let Err(err) = ensure_known_theme_ids(vault, &args.theme_ids) {
        return ToolCallResult::error(err.to_string());
    }

    if let Some(group_title) = create_group_title {
        if let Some(ref lid) = lesson_id {
            if let Err(err) = vault.get_lesson(lid) {
                return ToolCallResult::error(err.to_string());
            }
        }

        // Copy-only import of files first (never touches or trashes originals)
        let imported = match vault.import_file_assets(ImportFileAssetsInput {
            source_paths: args.source_paths,
            theme_ids: Vec::new(),
            tag_names: Vec::new(),
            lesson_id: None,
            group_id: None,
            move_originals: false,
        }) {
            Ok(res) => res,
            Err(err) => return ToolCallResult::error(err.to_string()),
        };

        let imported_ids: Vec<String> = imported.assets.iter().map(|a| a.id.clone()).collect();
        for asset in &imported.assets {
            if custom_title.is_some() || args.notes_markdown.is_some() {
                if let Err(err) = vault.update_asset(UpdateAssetInput {
                    id: asset.id.clone(),
                    title: custom_title.clone(),
                    notes_markdown: args.notes_markdown.clone(),
                }) {
                    for aid in &imported_ids {
                        let _ = vault.delete_asset(aid);
                    }
                    return ToolCallResult::error(err.to_string());
                }
            }
        }

        let mut group = match vault.create_asset_group(CreateAssetGroupInput {
            title: Some(group_title),
            asset_ids: imported_ids.clone(),
            theme_ids: args.theme_ids,
            tag_names: args.tag_names,
        }) {
            Ok(group) => group,
            Err(err) => {
                for aid in &imported_ids {
                    let _ = vault.delete_asset(aid);
                }
                return ToolCallResult::error(err.to_string());
            }
        };

        if let Some(ref lid) = lesson_id {
            if let Err(err) = vault.link_asset_groups_to_lesson(lid, &[group.id.clone()]) {
                let _ = vault.delete_asset_group(&group.id, true);
                return ToolCallResult::error(err.to_string());
            }
            match vault.get_asset_group(&group.id) {
                Ok(refreshed) => group = refreshed,
                Err(err) => return ToolCallResult::error(err.to_string()),
            }
        }

        return ToolCallResult::json(&json!({
            "assets": group.assets,
            "createdGroup": group,
        }));
    }

    let imported = match vault.import_file_assets(ImportFileAssetsInput {
        source_paths: args.source_paths,
        theme_ids: args.theme_ids,
        tag_names: args.tag_names,
        lesson_id,
        group_id,
        move_originals: false,
    }) {
        Ok(res) => res,
        Err(err) => return ToolCallResult::error(err.to_string()),
    };

    let mut final_assets = Vec::with_capacity(imported.assets.len());
    for asset in imported.assets {
        if custom_title.is_some() || args.notes_markdown.is_some() {
            match vault.update_asset(UpdateAssetInput {
                id: asset.id.clone(),
                title: custom_title.clone(),
                notes_markdown: args.notes_markdown.clone(),
            }) {
                Ok(updated) => final_assets.push(updated),
                Err(err) => return ToolCallResult::error(err.to_string()),
            }
        } else {
            final_assets.push(asset);
        }
    }

    ToolCallResult::json(&json!({
        "assets": final_assets,
        "createdGroup": null,
    }))
}

fn handle_add_to_inbox(vault: &Vault, arguments: Value) -> ToolCallResult {
    let args: AddToInboxArgs = match serde_json::from_value(arguments) {
        Ok(args) => args,
        Err(err) => return ToolCallResult::error(format!("Invalid add_to_inbox arguments: {err}")),
    };

    if args.source_paths.is_empty() {
        return ToolCallResult::error("Provide at least one local path in 'source_paths'.");
    }

    match vault.add_to_inbox(AddToInboxInput {
        source_paths: args.source_paths,
    }) {
        Ok(result) => ToolCallResult::json(&result),
        Err(err) => ToolCallResult::error(err.to_string()),
    }
}

fn handle_create_text_asset(vault: &mut Vault, arguments: Value) -> ToolCallResult {
    let args: CreateTextAssetArgs = match serde_json::from_value(arguments) {
        Ok(args) => args,
        Err(err) => {
            return ToolCallResult::error(format!("Invalid create_text_asset arguments: {err}"));
        }
    };

    if let Some(ref theme_ids) = args.theme_ids {
        if let Err(err) = ensure_known_theme_ids(vault, theme_ids) {
            return ToolCallResult::error(err.to_string());
        }
    }

    match vault.create_text_asset(CreateTextAssetInput {
        title: args.title,
        notes_markdown: args.notes_markdown,
        theme_ids: args.theme_ids,
        tag_names: args.tag_names,
        lesson_id: normalize_optional_id(args.lesson_id),
        group_id: normalize_optional_id(args.group_id),
    }) {
        Ok(asset) => ToolCallResult::json(&asset),
        Err(err) => ToolCallResult::error(err.to_string()),
    }
}

fn sync_asset_tags(vault: &mut Vault, asset_id: &str, desired_names: &[String]) -> Result<(), VaultError> {
    let current = vault.get_asset(asset_id)?;
    if current.group_id.is_some() {
        return Err(VaultError::Validation(
            "Cannot modify Tags on a grouped Asset; update its Asset Group instead.".to_string(),
        ));
    }

    let mut desired_clean: Vec<String> = Vec::new();
    let mut desired_lower: HashSet<String> = HashSet::new();
    for raw in desired_names {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            continue;
        }
        if desired_lower.insert(trimmed.to_lowercase()) {
            desired_clean.push(trimmed.to_string());
        }
    }

    for existing_tag in &current.tags {
        if !desired_lower.contains(&existing_tag.name.to_lowercase()) {
            vault.detach_tag_from_asset(asset_id, &existing_tag.id)?;
        }
    }

    for tag_name in &desired_clean {
        vault.attach_tag_to_asset(asset_id, tag_name)?;
    }

    Ok(())
}

fn sync_group_tags(vault: &mut Vault, group_id: &str, desired_names: &[String]) -> Result<(), VaultError> {
    let current = vault.get_asset_group(group_id)?;
    let mut desired_clean: Vec<String> = Vec::new();
    let mut desired_lower: HashSet<String> = HashSet::new();
    for raw in desired_names {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            continue;
        }
        if desired_lower.insert(trimmed.to_lowercase()) {
            desired_clean.push(trimmed.to_string());
        }
    }

    for existing_tag in &current.tags {
        if !desired_lower.contains(&existing_tag.name.to_lowercase()) {
            vault.detach_tag_from_asset_group(group_id, &existing_tag.id)?;
        }
    }

    for tag_name in &desired_clean {
        vault.attach_tag_to_asset_group(group_id, tag_name)?;
    }

    Ok(())
}

fn move_asset_group_membership(
    vault: &mut Vault,
    asset_id: &str,
    target_group_id: Option<&str>,
    remove_from_group: bool,
) -> Result<(), VaultError> {
    let asset = vault.get_asset(asset_id)?;
    if remove_from_group {
        if let Some(current_gid) = asset.group_id {
            vault.remove_asset_from_group(&current_gid, asset_id)?;
        }
        return Ok(());
    }

    if let Some(target_gid) = target_group_id {
        let _ = vault.get_asset_group(target_gid)?;
        if asset.group_id.as_deref() == Some(target_gid) {
            return Ok(());
        }
        if let Some(current_gid) = asset.group_id {
            vault.remove_asset_from_group(&current_gid, asset_id)?;
        }
        vault.add_assets_to_group(target_gid, &[asset_id.to_string()])?;
    }

    Ok(())
}

fn dedup_preserving_order(ids: Vec<String>) -> Vec<String> {
    let mut seen = HashSet::with_capacity(ids.len());
    let mut out = Vec::with_capacity(ids.len());
    for id in ids {
        if seen.insert(id.clone()) {
            out.push(id);
        }
    }
    out
}

fn resolve_print_profile_id(vault: &Vault, selector: &str) -> Result<String, VaultError> {
    let trimmed = selector.trim();
    if let Ok(profile) = vault.get_print_profile(trimmed) {
        return Ok(profile.id);
    }
    let profiles = vault.list_print_profiles()?;
    profiles
        .into_iter()
        .find(|p| p.name.eq_ignore_ascii_case(trimmed))
        .map(|p| p.id)
        .ok_or_else(|| VaultError::NotFound(format!("Print Profile not found: {trimmed}")))
}

fn apply_asset_print_settings_update(
    vault: &Vault,
    asset_id: &str,
    existing_profile_id: Option<String>,
    existing_overrides: Option<PrintSettingsPatch>,
    set_profile: Option<Option<String>>,
    set_overrides: Option<Option<PrintSettingsPatch>>,
) -> Result<(), VaultError> {
    if set_profile.is_none() && set_overrides.is_none() {
        return Ok(());
    }
    let next_profile_id = match set_profile {
        Some(v) => v,
        None => existing_profile_id,
    };
    let next_overrides = match set_overrides {
        Some(v) => v,
        None => existing_overrides,
    };
    vault.update_asset_print_settings(UpdateAssetPrintSettingsInput {
        asset_id: asset_id.to_string(),
        print_profile_id: next_profile_id,
        print_overrides: next_overrides,
    })?;
    Ok(())
}

fn handle_update_asset(vault: &mut Vault, arguments: Value) -> ToolCallResult {
    let explicit_null_group = arguments.get("group_id").is_some_and(Value::is_null);
    let explicit_null_profile = arguments.get("print_profile_id").is_some_and(Value::is_null);
    let explicit_empty_profile = arguments
        .get("print_profile_id")
        .and_then(Value::as_str)
        .is_some_and(|s| s.trim().is_empty());
    let explicit_null_overrides = arguments.get("print_overrides").is_some_and(Value::is_null);

    let args: UpdateAssetArgs = match serde_json::from_value(arguments) {
        Ok(args) => args,
        Err(err) => return ToolCallResult::error(format!("Invalid update_asset arguments: {err}")),
    };

    let remove_from_group = args.remove_from_group || explicit_null_group;
    let target_group_id = normalize_optional_id(args.group_id);

    if remove_from_group && target_group_id.is_some() {
        return ToolCallResult::error(
            "Cannot both set 'group_id' and 'remove_from_group: true' at the same time.",
        );
    }

    let clear_print_profile =
        args.clear_print_profile || explicit_null_profile || explicit_empty_profile;
    let target_print_profile = normalize_optional_id(args.print_profile_id);
    if clear_print_profile && target_print_profile.is_some() {
        return ToolCallResult::error(
            "Cannot both set 'print_profile_id' and 'clear_print_profile: true' at the same time.",
        );
    }
    let set_profile: Option<Option<String>> = if clear_print_profile {
        Some(None)
    } else if let Some(ref selector) = target_print_profile {
        match resolve_print_profile_id(vault, selector) {
            Ok(pid) => Some(Some(pid)),
            Err(err) => return ToolCallResult::error(err.to_string()),
        }
    } else {
        None
    };

    let clear_print_overrides = args.clear_print_overrides || explicit_null_overrides;
    if clear_print_overrides && args.print_overrides.is_some() {
        return ToolCallResult::error(
            "Cannot both set 'print_overrides' and 'clear_print_overrides: true' at the same time.",
        );
    }
    let set_overrides: Option<Option<PrintSettingsPatch>> = if clear_print_overrides {
        Some(None)
    } else {
        args.print_overrides.map(|o| Some(PrintSettingsPatch::from(o)))
    };

    if let Some(ref title) = args.title {
        if title.trim().is_empty() {
            return ToolCallResult::error("Asset title cannot be empty.");
        }
    }

    let updating_taxonomy = args.theme_ids.is_some() || args.tag_names.is_some();

    match (args.asset_id, args.asset_ids) {
        (Some(_), Some(_)) => {
            ToolCallResult::error("Provide either 'asset_id' or 'asset_ids', not both.")
        }
        (None, None) => {
            ToolCallResult::error("Provide 'asset_id' (single) or 'asset_ids' (bulk).")
        }
        (Some(asset_id), None) => {
            let existing = match vault.get_asset(&asset_id) {
                Ok(asset) => asset,
                Err(err) => return ToolCallResult::error(err.to_string()),
            };
            if let Some(ref theme_ids) = args.theme_ids {
                if let Err(err) = ensure_known_theme_ids(vault, theme_ids) {
                    return ToolCallResult::error(err.to_string());
                }
            }
            if let Some(ref gid) = target_group_id {
                if let Err(err) = vault.get_asset_group(gid) {
                    return ToolCallResult::error(err.to_string());
                }
            }

            let will_be_grouped =
                target_group_id.is_some() || (!remove_from_group && existing.group_id.is_some());
            if will_be_grouped && updating_taxonomy {
                return ToolCallResult::error(
                    "Grouped Assets cannot own individual Themes or Tags (ADR-0006); update the parent Asset Group via manage_asset_group instead.",
                );
            }

            if args.title.is_some() || args.notes_markdown.is_some() {
                if let Err(err) = vault.update_asset(UpdateAssetInput {
                    id: asset_id.clone(),
                    title: args.title,
                    notes_markdown: args.notes_markdown,
                }) {
                    return ToolCallResult::error(err.to_string());
                }
            }

            if remove_from_group || target_group_id.is_some() {
                if let Err(err) = move_asset_group_membership(
                    vault,
                    &asset_id,
                    target_group_id.as_deref(),
                    remove_from_group,
                ) {
                    return ToolCallResult::error(err.to_string());
                }
            }

            if let Some(ref theme_ids) = args.theme_ids {
                if let Err(err) = vault.set_asset_themes(&asset_id, theme_ids) {
                    return ToolCallResult::error(err.to_string());
                }
            }

            if let Some(ref tag_names) = args.tag_names {
                if let Err(err) = sync_asset_tags(vault, &asset_id, tag_names) {
                    return ToolCallResult::error(err.to_string());
                }
            }

            if let Err(err) = apply_asset_print_settings_update(
                vault,
                &asset_id,
                existing.print_profile_id,
                existing.print_overrides,
                set_profile,
                set_overrides,
            ) {
                return ToolCallResult::error(err.to_string());
            }

            match vault.get_asset(&asset_id) {
                Ok(asset) => ToolCallResult::json(&asset),
                Err(err) => ToolCallResult::error(err.to_string()),
            }
        }
        (None, Some(raw_asset_ids)) => {
            let asset_ids = dedup_preserving_order(raw_asset_ids);
            if asset_ids.is_empty() {
                return ToolCallResult::error("Provide at least one Asset ID in 'asset_ids'.");
            }
            if asset_ids.len() > 1 && (args.title.is_some() || args.notes_markdown.is_some()) {
                return ToolCallResult::error(
                    "'title' and 'notes_markdown' cannot be used with multiple 'asset_ids'; update one Asset at a time with 'asset_id'.",
                );
            }

            let mut existing_assets = Vec::with_capacity(asset_ids.len());
            for aid in &asset_ids {
                match vault.get_asset(aid) {
                    Ok(asset) => existing_assets.push(asset),
                    Err(err) => return ToolCallResult::error(err.to_string()),
                }
            }
            if let Some(ref theme_ids) = args.theme_ids {
                if let Err(err) = ensure_known_theme_ids(vault, theme_ids) {
                    return ToolCallResult::error(err.to_string());
                }
            }
            if let Some(ref gid) = target_group_id {
                if let Err(err) = vault.get_asset_group(gid) {
                    return ToolCallResult::error(err.to_string());
                }
            }

            let any_will_be_grouped = target_group_id.is_some()
                || (!remove_from_group && existing_assets.iter().any(|a| a.group_id.is_some()));
            if any_will_be_grouped && updating_taxonomy {
                return ToolCallResult::error(
                    "Grouped Assets cannot own individual Themes or Tags (ADR-0006); update the parent Asset Group via manage_asset_group instead.",
                );
            }

            if asset_ids.len() == 1 && (args.title.is_some() || args.notes_markdown.is_some()) {
                if let Err(err) = vault.update_asset(UpdateAssetInput {
                    id: asset_ids[0].clone(),
                    title: args.title,
                    notes_markdown: args.notes_markdown,
                }) {
                    return ToolCallResult::error(err.to_string());
                }
            }

            if remove_from_group || target_group_id.is_some() {
                for aid in &asset_ids {
                    if let Err(err) = move_asset_group_membership(
                        vault,
                        aid,
                        target_group_id.as_deref(),
                        remove_from_group,
                    ) {
                        return ToolCallResult::error(err.to_string());
                    }
                }
            }

            let bulk_themes = args.theme_ids.unwrap_or_default();
            let bulk_tags = args.tag_names.unwrap_or_default();
            if !bulk_themes.is_empty() || !bulk_tags.is_empty() {
                if let Err(err) = vault.bulk_update_asset_metadata(BulkUpdateAssetMetadataInput {
                    asset_ids: asset_ids.clone(),
                    asset_group_ids: Vec::new(),
                    tag_names: bulk_tags,
                    theme_ids: bulk_themes,
                }) {
                    return ToolCallResult::error(err.to_string());
                }
            }

            if set_profile.is_some() || set_overrides.is_some() {
                for existing in &existing_assets {
                    if let Err(err) = apply_asset_print_settings_update(
                        vault,
                        &existing.id,
                        existing.print_profile_id.clone(),
                        existing.print_overrides.clone(),
                        set_profile.clone(),
                        set_overrides.clone(),
                    ) {
                        return ToolCallResult::error(err.to_string());
                    }
                }
            }

            let mut updated = Vec::with_capacity(asset_ids.len());
            for aid in &asset_ids {
                match vault.get_asset(aid) {
                    Ok(asset) => updated.push(asset),
                    Err(err) => return ToolCallResult::error(err.to_string()),
                }
            }

            ToolCallResult::json(&json!({ "assets": updated }))
        }
    }
}

fn handle_manage_asset_group(vault: &mut Vault, arguments: Value) -> ToolCallResult {
    let args: ManageAssetGroupArgs = match serde_json::from_value(arguments) {
        Ok(args) => args,
        Err(err) => {
            return ToolCallResult::error(format!("Invalid manage_asset_group arguments: {err}"));
        }
    };

    if let Some(ref theme_ids) = args.theme_ids {
        if let Err(err) = ensure_known_theme_ids(vault, theme_ids) {
            return ToolCallResult::error(err.to_string());
        }
    }

    let add_asset_ids = dedup_preserving_order(args.add_asset_ids);
    let remove_asset_ids = dedup_preserving_order(args.remove_asset_ids);

    let group_id = normalize_optional_id(args.group_id);
    match group_id {
        None => {
            if !remove_asset_ids.is_empty() {
                return ToolCallResult::error(
                    "'remove_asset_ids' cannot be used when creating a new Asset Group.",
                );
            }

            let mut group = match vault.create_asset_group(CreateAssetGroupInput {
                title: args.title,
                asset_ids: add_asset_ids,
                theme_ids: args.theme_ids.unwrap_or_default(),
                tag_names: args.tag_names.unwrap_or_default(),
            }) {
                Ok(group) => group,
                Err(err) => return ToolCallResult::error(err.to_string()),
            };

            if let Some(notes) = args.notes_markdown {
                match vault.update_asset_group(UpdateAssetGroupInput {
                    id: group.id.clone(),
                    title: None,
                    notes_markdown: Some(notes),
                }) {
                    Ok(updated) => group = updated,
                    Err(err) => return ToolCallResult::error(err.to_string()),
                }
            }

            ToolCallResult::json(&group)
        }
        Some(gid) => {
            if let Err(err) = vault.get_asset_group(&gid) {
                return ToolCallResult::error(err.to_string());
            }

            if let Some(ref title) = args.title {
                if title.trim().is_empty() {
                    return ToolCallResult::error("Asset Group title cannot be empty.");
                }
            }

            let remove_set: HashSet<&str> = remove_asset_ids.iter().map(String::as_str).collect();
            for aid in &add_asset_ids {
                if remove_set.contains(aid.as_str()) {
                    return ToolCallResult::error(format!(
                        "Asset '{aid}' cannot appear in both 'add_asset_ids' and 'remove_asset_ids'."
                    ));
                }
                let asset = match vault.get_asset(aid) {
                    Ok(asset) => asset,
                    Err(err) => return ToolCallResult::error(err.to_string()),
                };
                if asset.group_id.is_some() {
                    return ToolCallResult::error(format!(
                        "Asset '{aid}' already belongs to an Asset Group (ADR-0006)."
                    ));
                }
            }

            for aid in &remove_asset_ids {
                let asset = match vault.get_asset(aid) {
                    Ok(asset) => asset,
                    Err(err) => return ToolCallResult::error(err.to_string()),
                };
                if asset.group_id.as_deref() != Some(gid.as_str()) {
                    return ToolCallResult::error(format!(
                        "Asset '{aid}' does not belong to Asset Group '{gid}'."
                    ));
                }
            }

            if args.title.is_some() || args.notes_markdown.is_some() {
                if let Err(err) = vault.update_asset_group(UpdateAssetGroupInput {
                    id: gid.clone(),
                    title: args.title,
                    notes_markdown: args.notes_markdown,
                }) {
                    return ToolCallResult::error(err.to_string());
                }
            }

            if let Some(ref theme_ids) = args.theme_ids {
                if let Err(err) = vault.set_asset_group_themes(&gid, theme_ids) {
                    return ToolCallResult::error(err.to_string());
                }
            }

            if let Some(ref tag_names) = args.tag_names {
                if let Err(err) = sync_group_tags(vault, &gid, tag_names) {
                    return ToolCallResult::error(err.to_string());
                }
            }

            if !add_asset_ids.is_empty() {
                if let Err(err) = vault.add_assets_to_group(&gid, &add_asset_ids) {
                    return ToolCallResult::error(err.to_string());
                }
            }

            for asset_id in &remove_asset_ids {
                if let Err(err) = vault.remove_asset_from_group(&gid, asset_id) {
                    return ToolCallResult::error(err.to_string());
                }
            }

            match vault.get_asset_group(&gid) {
                Ok(group) => ToolCallResult::json(&group),
                Err(err) => ToolCallResult::error(err.to_string()),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::io::Cursor;
    use std::sync::Arc;

    use serde_json::{json, Value};
    use tempfile::TempDir;

    use crate::mcp::McpServer;
    use crate::vault::trash::FakeTrashAdapter;
    use crate::vault::{CreateLessonInput, CreateThemeInput, Vault};

    fn call_mcp(server: &mut McpServer, method: &str, params: Value) -> Value {
        let req = json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": method,
            "params": params
        });
        let input = format!("{}\n", serde_json::to_string(&req).expect("serialize"));
        let mut output = Vec::new();
        server
            .serve(Cursor::new(input.as_bytes()), &mut output)
            .expect("serve");
        let line = String::from_utf8(output).expect("utf8");
        serde_json::from_str(line.trim()).expect("parse json response")
    }

    fn parse_tool_json(resp: &Value) -> Value {
        assert_eq!(resp["result"]["isError"], false, "unexpected error: {resp}");
        let text = resp["result"]["content"][0]["text"]
            .as_str()
            .expect("tool text");
        serde_json::from_str(text).expect("tool json")
    }

    #[test]
    fn mcp_save_generated_file_asset_handles_utf8_base64_and_validation_guards() {
        let dir = TempDir::new().expect("tempdir");
        let mut vault = Vault::create(&dir.path().join("GeneratedMcpVault")).expect("create vault");
        let weather = vault
            .create_theme(CreateThemeInput {
                name: "Weather & Seasons".to_string(),
                icon: "cloud".to_string(),
                color: "sky".to_string(),
            })
            .expect("theme");
        let lesson = vault
            .create_lesson(CreateLessonInput {
                title: "Cloud Songs".to_string(),
                theme_ids: vec![weather.id.clone()],
            })
            .expect("lesson");
        vault
            .attach_tag_to_lesson(&lesson.summary.id, "Printable")
            .expect("attach tag");

        let mut server = McpServer::new(vault);

        // 1. UTF-8 text_content
        let utf8_resp = call_mcp(
            &mut server,
            "tools/call",
            json!({
                "name": "save_generated_file_asset",
                "arguments": {
                    "filename": "lyrics.md",
                    "text_content": "# Raindrop Song\nDrip drop!",
                    "title": "Raindrop Lyrics",
                    "notes_markdown": "Sing slowly.",
                    "theme_ids": [weather.id],
                    "tag_names": ["printable", "Song"],
                    "lesson_id": lesson.summary.id
                }
            }),
        );
        let utf8_asset = parse_tool_json(&utf8_resp);
        assert_eq!(utf8_asset["title"], "Raindrop Lyrics");
        assert_eq!(utf8_asset["filename"], "lyrics.md");
        assert_eq!(utf8_asset["mimeType"], "text/markdown");
        let tags: Vec<&str> = utf8_asset["tags"]
            .as_array()
            .expect("tags")
            .iter()
            .map(|t| t["name"].as_str().unwrap())
            .collect();
        assert_eq!(tags, vec!["Printable", "Song"]);
        let written_path = server
            .vault()
            .root()
            .join(utf8_asset["relativePath"].as_str().unwrap());
        assert_eq!(
            fs::read_to_string(&written_path).expect("read md"),
            "# Raindrop Song\nDrip drop!"
        );

        // 2. base64_content ("PDF!" = "UERGIQ==")
        let b64_resp = call_mcp(
            &mut server,
            "tools/call",
            json!({
                "name": "save_generated_file_asset",
                "arguments": {
                    "filename": "worksheet.pdf",
                    "base64_content": "UERGIQ=="
                }
            }),
        );
        let b64_asset = parse_tool_json(&b64_resp);
        assert_eq!(b64_asset["kind"], "pdf");
        assert_eq!(b64_asset["sizeBytes"], 4);
        let pdf_path = server
            .vault()
            .root()
            .join(b64_asset["relativePath"].as_str().unwrap());
        assert_eq!(fs::read(&pdf_path).expect("read pdf"), b"PDF!");

        // 3. Rejects traversal filename, invalid base64, missing/both content, and unknown Theme ID
        for bad_args in [
            json!({ "filename": "../escape.txt", "text_content": "no" }),
            json!({ "filename": ".hidden", "text_content": "no" }),
            json!({ "filename": "bad.bin", "base64_content": "not-valid-base64!" }),
            json!({ "filename": "missing.txt" }),
            json!({ "filename": "both.txt", "text_content": "a", "base64_content": "YQ==" }),
            json!({ "filename": "bad-theme.txt", "text_content": "hi", "theme_ids": ["unknown-theme"] }),
        ] {
            let err_resp = call_mcp(
                &mut server,
                "tools/call",
                json!({ "name": "save_generated_file_asset", "arguments": bad_args }),
            );
            assert_eq!(err_resp["result"]["isError"], true, "expected error for {bad_args}");
        }
        assert_eq!(server.vault().list_themes().expect("themes").len(), 1);
    }

    #[test]
    fn mcp_import_files_to_vault_and_add_to_inbox_are_strictly_copy_only() {
        let dir = TempDir::new().expect("tempdir");
        let source_dir = dir.path().join("Downloads");
        let nested_dir = source_dir.join("WeatherPack").join("Sub");
        fs::create_dir_all(&nested_dir).expect("create nested");

        let file_a = source_dir.join("cloud-craft.pdf");
        let file_b = source_dir.join("example.png");
        let nested_file = nested_dir.join("guide.txt");
        let ignored_ds = source_dir.join("WeatherPack").join(".DS_Store");
        fs::write(&file_a, b"%PDF-1.4 craft").expect("write a");
        fs::write(&file_b, b"png-bytes").expect("write b");
        fs::write(&nested_file, b"guide text").expect("write nested");
        fs::write(&ignored_ds, b"junk").expect("write ds_store");

        let fake_trash = Arc::new(FakeTrashAdapter::new());
        let mut vault = Vault::create(&dir.path().join("ImportMcpVault"))
            .expect("create vault")
            .with_trash_adapter(fake_trash.clone());
        let theme = vault
            .create_theme(CreateThemeInput {
                name: "Weather".to_string(),
                icon: "cloud".to_string(),
                color: "sky".to_string(),
            })
            .expect("theme");
        let lesson = vault
            .create_lesson(CreateLessonInput {
                title: "Storm Day".to_string(),
                theme_ids: vec![theme.id.clone()],
            })
            .expect("lesson");

        let mut server = McpServer::new(vault);

        // 1. Single-file import with custom title & notes
        let single_resp = call_mcp(
            &mut server,
            "tools/call",
            json!({
                "name": "import_files_to_vault",
                "arguments": {
                    "source_paths": [file_a.to_string_lossy()],
                    "theme_ids": [theme.id],
                    "tag_names": ["Craft"],
                    "title": "Cloud Craft Template",
                    "notes_markdown": "Cut along dashed lines."
                }
            }),
        );
        let single = parse_tool_json(&single_resp);
        assert_eq!(single["assets"].as_array().unwrap().len(), 1);
        assert_eq!(single["assets"][0]["title"], "Cloud Craft Template");
        assert_eq!(single["assets"][0]["notesMarkdown"], "Cut along dashed lines.");
        assert!(single["createdGroup"].is_null());

        // 2. Multi-file import creating an Asset Group linked to a Lesson
        let grouped_resp = call_mcp(
            &mut server,
            "tools/call",
            json!({
                "name": "import_files_to_vault",
                "arguments": {
                    "source_paths": [file_a.to_string_lossy(), file_b.to_string_lossy()],
                    "theme_ids": [theme.id],
                    "tag_names": ["craft", "Visual"],
                    "lesson_id": lesson.summary.id,
                    "create_group_title": "Cloud Craft Set"
                }
            }),
        );
        let grouped = parse_tool_json(&grouped_resp);
        assert_eq!(grouped["createdGroup"]["title"], "Cloud Craft Set");
        assert_eq!(grouped["createdGroup"]["assets"].as_array().unwrap().len(), 2);
        assert_eq!(grouped["createdGroup"]["lessonIds"][0], lesson.summary.id);
        let group_tags: Vec<&str> = grouped["createdGroup"]["tags"]
            .as_array()
            .unwrap()
            .iter()
            .map(|t| t["name"].as_str().unwrap())
            .collect();
        assert_eq!(group_tags, vec!["Craft", "Visual"]);

        // 3. Rejects unknown Theme ID without importing
        let bad_theme_resp = call_mcp(
            &mut server,
            "tools/call",
            json!({
                "name": "import_files_to_vault",
                "arguments": {
                    "source_paths": [file_b.to_string_lossy()],
                    "theme_ids": ["nonexistent-theme"]
                }
            }),
        );
        assert_eq!(bad_theme_resp["result"]["isError"], true);

        // 4. add_to_inbox copies files & nested folders preserving hierarchy, collision suffixing & ignore rules
        let inbox_resp_1 = call_mcp(
            &mut server,
            "tools/call",
            json!({
                "name": "add_to_inbox",
                "arguments": {
                    "source_paths": [
                        file_a.to_string_lossy(),
                        source_dir.join("WeatherPack").to_string_lossy()
                    ]
                }
            }),
        );
        let inbox_1 = parse_tool_json(&inbox_resp_1);
        assert_eq!(inbox_1["addedCount"], 2);
        assert!(server.vault().inbox_dir().join("cloud-craft.pdf").is_file());
        assert!(server
            .vault()
            .inbox_dir()
            .join("WeatherPack/Sub/guide.txt")
            .is_file());
        assert!(!server
            .vault()
            .inbox_dir()
            .join("WeatherPack/.DS_Store")
            .exists());

        // Second copy of same file gets collision suffix (-2)
        let inbox_resp_2 = call_mcp(
            &mut server,
            "tools/call",
            json!({
                "name": "add_to_inbox",
                "arguments": {
                    "source_paths": [file_a.to_string_lossy()]
                }
            }),
        );
        let inbox_2 = parse_tool_json(&inbox_resp_2);
        assert_eq!(inbox_2["addedCount"], 1);
        assert!(server.vault().inbox_dir().join("cloud-craft-2.pdf").is_file());

        // Strictly copy-only: every original file remains intact and TrashAdapter was never called
        assert!(file_a.is_file());
        assert!(file_b.is_file());
        assert!(nested_file.is_file());
        assert!(fake_trash.trashed_paths().is_empty());
    }

    #[test]
    fn mcp_create_text_asset_update_asset_and_manage_asset_group_enforce_adr0006() {
        let dir = TempDir::new().expect("tempdir");
        let vault = Vault::create(&dir.path().join("OrganizeMcpVault")).expect("create vault");
        let music = vault
            .create_theme(CreateThemeInput {
                name: "Music".to_string(),
                icon: "music".to_string(),
                color: "violet".to_string(),
            })
            .expect("music");
        let senses = vault
            .create_theme(CreateThemeInput {
                name: "The Senses".to_string(),
                icon: "ear".to_string(),
                color: "amber".to_string(),
            })
            .expect("senses");

        let mut server = McpServer::new(vault);

        // 1. create_text_asset (and reject unknown theme)
        let bad_text_resp = call_mcp(
            &mut server,
            "tools/call",
            json!({
                "name": "create_text_asset",
                "arguments": {
                    "title": "Bad Theme Note",
                    "theme_ids": ["unknown-theme"]
                }
            }),
        );
        assert_eq!(bad_text_resp["result"]["isError"], true);

        let a1 = parse_tool_json(&call_mcp(
            &mut server,
            "tools/call",
            json!({
                "name": "create_text_asset",
                "arguments": {
                    "title": "Freeze Dance",
                    "notes_markdown": "Pause music randomly.",
                    "theme_ids": [music.id],
                    "tag_names": ["Movement"]
                }
            }),
        ));
        let a2 = parse_tool_json(&call_mcp(
            &mut server,
            "tools/call",
            json!({
                "name": "create_text_asset",
                "arguments": {
                    "title": "Shaker Rhythm",
                    "notes_markdown": "Shake fast and slow."
                }
            }),
        ));
        let a3 = parse_tool_json(&call_mcp(
            &mut server,
            "tools/call",
            json!({
                "name": "create_text_asset",
                "arguments": {
                    "title": "Listening Bell",
                    "notes_markdown": "Ring once for quiet."
                }
            }),
        ));
        let a1_id = a1["id"].as_str().unwrap().to_string();
        let a2_id = a2["id"].as_str().unwrap().to_string();
        let a3_id = a3["id"].as_str().unwrap().to_string();
        assert_eq!(a1["kind"], "text");
        assert_eq!(a1["themeIds"], json!([music.id]));

        // 2. Single update_asset: title, notes, themes, tags
        let updated_a1 = parse_tool_json(&call_mcp(
            &mut server,
            "tools/call",
            json!({
                "name": "update_asset",
                "arguments": {
                    "asset_id": a1_id,
                    "title": "Freeze Dance Game",
                    "notes_markdown": "Pause music every 10 seconds.",
                    "theme_ids": [music.id, senses.id],
                    "tag_names": ["movement", "Circle Time"]
                }
            }),
        ));
        assert_eq!(updated_a1["title"], "Freeze Dance Game");
        assert_eq!(updated_a1["themeIds"].as_array().unwrap().len(), 2);
        let a1_tags: Vec<&str> = updated_a1["tags"]
            .as_array()
            .unwrap()
            .iter()
            .map(|t| t["name"].as_str().unwrap())
            .collect();
        assert_eq!(a1_tags, vec!["Circle Time", "Movement"]);

        // 3. Bulk update_asset across a2 and a3
        let bulk_res = parse_tool_json(&call_mcp(
            &mut server,
            "tools/call",
            json!({
                "name": "update_asset",
                "arguments": {
                    "asset_ids": [a2_id, a3_id],
                    "theme_ids": [senses.id],
                    "tag_names": ["Quiet"]
                }
            }),
        ));
        assert_eq!(bulk_res["assets"].as_array().unwrap().len(), 2);
        assert_eq!(bulk_res["assets"][0]["themeIds"], json!([senses.id]));
        assert_eq!(bulk_res["assets"][1]["tags"][0]["name"], "Quiet");

        // 4. manage_asset_group: create group with a1 and a2
        let group1 = parse_tool_json(&call_mcp(
            &mut server,
            "tools/call",
            json!({
                "name": "manage_asset_group",
                "arguments": {
                    "title": "Rhythm Kit",
                    "notes_markdown": "Core rhythm activities.",
                    "theme_ids": [music.id],
                    "tag_names": ["Kit"],
                    "add_asset_ids": [a1_id, a2_id]
                }
            }),
        ));
        let g1_id = group1["id"].as_str().unwrap().to_string();
        assert_eq!(group1["title"], "Rhythm Kit");
        assert_eq!(group1["notesMarkdown"], "Core rhythm activities.");
        assert_eq!(group1["assets"].as_array().unwrap().len(), 2);

        // ADR-0006: grouped member a1 cannot have independent Themes/Tags edited
        let grouped_edit_err = call_mcp(
            &mut server,
            "tools/call",
            json!({
                "name": "update_asset",
                "arguments": {
                    "asset_id": a1_id,
                    "theme_ids": [senses.id]
                }
            }),
        );
        assert_eq!(grouped_edit_err["result"]["isError"], true);

        // ADR-0006: cannot create a second group containing already-grouped a1
        let exclusive_err = call_mcp(
            &mut server,
            "tools/call",
            json!({
                "name": "manage_asset_group",
                "arguments": {
                    "title": "Conflicting Group",
                    "add_asset_ids": [a1_id]
                }
            }),
        );
        assert_eq!(exclusive_err["result"]["isError"], true);

        // 5. manage_asset_group: update title, themes, tags, add a3, remove a2
        let updated_g1 = parse_tool_json(&call_mcp(
            &mut server,
            "tools/call",
            json!({
                "name": "manage_asset_group",
                "arguments": {
                    "group_id": g1_id,
                    "title": "Rhythm & Listening Kit",
                    "theme_ids": [music.id],
                    "tag_names": ["Kit", "Updated"],
                    "add_asset_ids": [a3_id],
                    "remove_asset_ids": [a2_id]
                }
            }),
        ));
        assert_eq!(updated_g1["title"], "Rhythm & Listening Kit");
        let member_ids: Vec<&str> = updated_g1["assets"]
            .as_array()
            .unwrap()
            .iter()
            .map(|a| a["id"].as_str().unwrap())
            .collect();
        assert_eq!(member_ids, vec![a1_id.as_str(), a3_id.as_str()]);

        // Released a2 received a copy of the group's Themes and Tags per ADR-0006
        let released_a2 = server.vault().get_asset(&a2_id).expect("get a2");
        assert!(released_a2.group_id.is_none());
        assert_eq!(released_a2.theme_ids, vec![music.id.clone()]);
        let a2_tag_names: Vec<&str> = released_a2.tags.iter().map(|t| t.name.as_str()).collect();
        assert_eq!(a2_tag_names, vec!["Kit", "Updated"]);

        // 6. update_asset can remove a1 from group via remove_from_group: true
        let ungrouped_a1 = parse_tool_json(&call_mcp(
            &mut server,
            "tools/call",
            json!({
                "name": "update_asset",
                "arguments": {
                    "asset_id": a1_id,
                    "remove_from_group": true
                }
            }),
        ));
        assert!(ungrouped_a1["groupId"].is_null());
        assert_eq!(ungrouped_a1["themeIds"], json!([music.id]));
    }

    #[test]
    fn update_asset_and_manage_asset_group_reject_invalid_requests_without_partial_mutations_and_deny_unknown_fields()
    {
        let dir = TempDir::new().expect("temp dir");
        let vault = Vault::create(&dir.path().join("AtomicAssetsVault")).expect("create vault");
        let weather = vault
            .create_theme(CreateThemeInput {
                name: "Weather".to_string(),
                icon: "cloud".to_string(),
                color: "sky".to_string(),
            })
            .expect("weather theme");
        let music = vault
            .create_theme(CreateThemeInput {
                name: "Music".to_string(),
                icon: "music".to_string(),
                color: "amber".to_string(),
            })
            .expect("music theme");
        let mut server = McpServer::new(vault);

        // Seed 3 standalone assets and 1 group containing a1
        let a1 = parse_tool_json(&call_mcp(
            &mut server,
            "tools/call",
            json!({
                "name": "create_text_asset",
                "arguments": {
                    "title": "A1 Original",
                    "theme_ids": [weather.id],
                    "tag_names": ["OrigA1"]
                }
            }),
        ));
        let a2 = parse_tool_json(&call_mcp(
            &mut server,
            "tools/call",
            json!({
                "name": "create_text_asset",
                "arguments": {
                    "title": "A2 Original",
                    "theme_ids": [weather.id],
                    "tag_names": ["OrigA2"]
                }
            }),
        ));
        let a3 = parse_tool_json(&call_mcp(
            &mut server,
            "tools/call",
            json!({
                "name": "create_text_asset",
                "arguments": {
                    "title": "A3 Original",
                    "theme_ids": [music.id],
                    "tag_names": ["OrigA3"]
                }
            }),
        ));
        let a1_id = a1["id"].as_str().unwrap().to_string();
        let a2_id = a2["id"].as_str().unwrap().to_string();
        let a3_id = a3["id"].as_str().unwrap().to_string();

        let group = parse_tool_json(&call_mcp(
            &mut server,
            "tools/call",
            json!({
                "name": "manage_asset_group",
                "arguments": {
                    "title": "Group Original",
                    "theme_ids": [weather.id],
                    "tag_names": ["GroupOrig"],
                    "add_asset_ids": [a1_id]
                }
            }),
        ));
        let g_id = group["id"].as_str().unwrap().to_string();

        // 1. Single update_asset on grouped asset with title + theme_ids -> must fail with zero title change
        let resp1 = call_mcp(
            &mut server,
            "tools/call",
            json!({
                "name": "update_asset",
                "arguments": {
                    "asset_id": a1_id,
                    "title": "A1 Should Not Stick",
                    "theme_ids": [music.id]
                }
            }),
        );
        assert_eq!(resp1["result"]["isError"], true);
        let a1_after1 = server.vault().get_asset(&a1_id).expect("get a1");
        assert_eq!(a1_after1.title, "A1 Original");

        // 2. Single update_asset on standalone asset with group_id + theme_ids -> must fail and NOT move or strip metadata
        let resp2 = call_mcp(
            &mut server,
            "tools/call",
            json!({
                "name": "update_asset",
                "arguments": {
                    "asset_id": a2_id,
                    "title": "A2 Should Not Stick",
                    "group_id": g_id,
                    "theme_ids": [music.id]
                }
            }),
        );
        assert_eq!(resp2["result"]["isError"], true);
        let a2_after2 = server.vault().get_asset(&a2_id).expect("get a2");
        assert_eq!(a2_after2.title, "A2 Original");
        assert!(a2_after2.group_id.is_none());
        assert_eq!(a2_after2.theme_ids, vec![weather.id.clone()]);
        assert_eq!(a2_after2.tags.len(), 1);
        assert_eq!(a2_after2.tags[0].name, "OrigA2");

        // 3. Bulk update_asset with duplicate IDs + group_id + tag_names -> must fail and NOT move or strip metadata
        let resp3 = call_mcp(
            &mut server,
            "tools/call",
            json!({
                "name": "update_asset",
                "arguments": {
                    "asset_ids": [a2_id, a2_id, a3_id],
                    "group_id": g_id,
                    "tag_names": ["ShouldFail"]
                }
            }),
        );
        assert_eq!(resp3["result"]["isError"], true);
        let a2_after3 = server.vault().get_asset(&a2_id).expect("get a2");
        let a3_after3 = server.vault().get_asset(&a3_id).expect("get a3");
        assert!(a2_after3.group_id.is_none());
        assert_eq!(a2_after3.theme_ids, vec![weather.id.clone()]);
        assert!(a3_after3.group_id.is_none());
        assert_eq!(a3_after3.theme_ids, vec![music.id.clone()]);

        // 4. manage_asset_group update with invalid add_asset_ids (a1 already grouped) -> must NOT mutate title/themes/tags
        let resp4 = call_mcp(
            &mut server,
            "tools/call",
            json!({
                "name": "manage_asset_group",
                "arguments": {
                    "group_id": g_id,
                    "title": "Group Should Not Stick",
                    "theme_ids": [music.id],
                    "tag_names": ["ChangedTag"],
                    "add_asset_ids": [a1_id]
                }
            }),
        );
        assert_eq!(resp4["result"]["isError"], true);
        let g_after4 = server.vault().get_asset_group(&g_id).expect("get group");
        assert_eq!(g_after4.title, "Group Original");
        assert_eq!(g_after4.theme_ids, vec![weather.id.clone()]);
        let g4_tags: Vec<&str> = g_after4.tags.iter().map(|t| t.name.as_str()).collect();
        assert_eq!(g4_tags, vec!["GroupOrig", "OrigA1"]);

        // 5. manage_asset_group update with invalid remove_asset_ids (a2 not in group) -> must NOT mutate title
        let resp5 = call_mcp(
            &mut server,
            "tools/call",
            json!({
                "name": "manage_asset_group",
                "arguments": {
                    "group_id": g_id,
                    "title": "Group Should Not Stick Either",
                    "remove_asset_ids": [a2_id]
                }
            }),
        );
        assert_eq!(resp5["result"]["isError"], true);
        let g_after5 = server.vault().get_asset_group(&g_id).expect("get group");
        assert_eq!(g_after5.title, "Group Original");

        // 6. Unknown fields rejected across assets.rs tools
        for (tool, args) in [
            (
                "import_files_to_vault",
                json!({ "source_paths": ["/tmp/x.txt"], "move_originals": true }),
            ),
            (
                "manage_asset_group",
                json!({ "title": "Bad Alias", "asset_ids": [a2_id] }),
            ),
            (
                "update_asset",
                json!({ "asset_id": a2_id, "themes": [weather.id] }),
            ),
            (
                "create_text_asset",
                json!({ "title": "Note", "extra": 1 }),
            ),
            (
                "save_generated_file_asset",
                json!({ "filename": "a.txt", "text_content": "hi", "extra": true }),
            ),
            (
                "add_to_inbox",
                json!({ "source_paths": ["/tmp/x.txt"], "move_originals": true }),
            ),
            (
                "replace_asset_file",
                json!({ "asset_id": a2_id, "text_content": "hi", "filename": "a.txt", "extra": 1 }),
            ),
        ] {
            let resp = call_mcp(
                &mut server,
                "tools/call",
                json!({ "name": tool, "arguments": args }),
            );
            assert_eq!(
                resp["result"]["isError"], true,
                "expected {tool} with unknown field to fail"
            );
        }
    }

    #[test]
    fn replace_asset_file_enforces_shared_confirmation_prep_reset_text_rejection_and_mobile_exclusion()
    {
        use std::fs;
        use std::sync::Arc;
        use crate::mcp::McpMode;
        use crate::vault::trash::FakeTrashAdapter;
        use crate::vault::{
            resolve_week_start_iso, AddTimetableUnscheduledItemInput,
            CreateFileAssetFromBytesInput, CreateLessonInput, CreateTextAssetInput,
            SetWeekAssetPrepStepInput, TimetableItemKind, UpdateAssetPrepConfigInput,
        };

        let dir = TempDir::new().expect("temp dir");
        let trash = Arc::new(FakeTrashAdapter::new());
        let mut vault = Vault::create(&dir.path().join("Vault"))
            .expect("create vault")
            .with_trash_adapter(trash.clone());

        let lesson1 = vault
            .create_lesson(CreateLessonInput {
                title: "Lesson Alpha".to_string(),
                theme_ids: vec![],
            })
            .expect("lesson1");
        let lesson2 = vault
            .create_lesson(CreateLessonInput {
                title: "Lesson Beta".to_string(),
                theme_ids: vec![],
            })
            .expect("lesson2");

        let single_asset = vault
            .create_file_asset_from_bytes(CreateFileAssetFromBytesInput {
                filename: "single.txt".to_string(),
                bytes: b"single-v1".to_vec(),
                title: Some("Single Sheet".to_string()),
                lesson_id: Some(lesson1.summary.id.clone()),
                ..Default::default()
            })
            .expect("single asset");
        let shared_asset = vault
            .create_file_asset_from_bytes(CreateFileAssetFromBytesInput {
                filename: "shared.docx".to_string(),
                bytes: b"shared-v1".to_vec(),
                title: Some("Shared Flashcards".to_string()),
                lesson_id: Some(lesson1.summary.id.clone()),
                ..Default::default()
            })
            .expect("shared asset");
        vault
            .link_assets_to_lesson(&lesson2.summary.id, &[shared_asset.id.clone()])
            .expect("link lesson2");
        let text_asset = vault
            .create_text_asset(CreateTextAssetInput {
                title: "Notes Only".to_string(),
                notes_markdown: "Hello".to_string(),
                ..Default::default()
            })
            .expect("text asset");

        let current_monday = resolve_week_start_iso(None).expect("current monday");
        for aid in [&single_asset.id, &shared_asset.id] {
            vault
                .update_asset_prep_config(UpdateAssetPrepConfigInput {
                    asset_id: aid.clone(),
                    already_made: Some(true),
                    ..Default::default()
                })
                .expect("already made");
            vault
                .add_timetable_unscheduled_item(AddTimetableUnscheduledItemInput {
                    week_start_date: current_monday.clone(),
                    item_kind: TimetableItemKind::Asset,
                    item_id: aid.clone(),
                    target_index: None,
                })
                .expect("schedule");
            vault
                .set_week_asset_prep_step(SetWeekAssetPrepStepInput {
                    week_start_date: current_monday.clone(),
                    asset_id: aid.clone(),
                    step: "print".to_string(),
                    completed: true,
                })
                .expect("complete print");
        }

        let external_file = dir.path().join("revised-from-disk.pdf");
        fs::write(&external_file, b"%PDF-1.7 disk-replacement").expect("write external");

        let mut server = McpServer::new(vault);

        // 1. Single-Lesson replacement via source_path + filename override succeeds immediately
        //    and defaults reset_prep_progress to true.
        let r1 = call_mcp(
            &mut server,
            "tools/call",
            json!({
                "name": "replace_asset_file",
                "arguments": {
                    "asset_id": single_asset.id,
                    "source_path": external_file.to_string_lossy(),
                    "filename": "single-revised.pdf"
                }
            }),
        );
        assert_ne!(r1["result"]["isError"], true, "single replace ok: {r1}");
        let p1 = parse_tool_json(&r1);
        assert_eq!(p1["status"], "replaced");
        assert_eq!(p1["replaced"], true);
        assert_eq!(p1["asset"]["filename"], "single-revised.pdf");
        assert_eq!(p1["asset"]["kind"], "pdf");
        assert_eq!(p1["clearedAlreadyMade"], true);
        assert_eq!(p1["resetPrepWeekStarts"], json!([current_monday]));

        // 2. Multi-Lesson replacement WITHOUT confirm_shared_replacement returns confirmation_required
        //    without mutating disk, DB, or prep state.
        let r2 = call_mcp(
            &mut server,
            "tools/call",
            json!({
                "name": "replace_asset_file",
                "arguments": {
                    "asset_id": shared_asset.id,
                    "text_content": "<html>revised shared</html>",
                    "filename": "shared-v2.html"
                }
            }),
        );
        assert_ne!(r2["result"]["isError"], true, "confirmation response ok: {r2}");
        let p2 = parse_tool_json(&r2);
        assert_eq!(p2["status"], "confirmation_required");
        assert_eq!(p2["replaced"], false);
        assert_eq!(p2["alreadyMade"], true);
        assert_eq!(p2["affectedLessons"].as_array().unwrap().len(), 2);
        assert_eq!(p2["completedPrepWeekStarts"], json!([current_monday]));
        assert_eq!(
            server
                .vault()
                .get_asset(&shared_asset.id)
                .expect("still untouched")
                .filename
                .as_deref(),
            Some("shared.docx")
        );

        // 3. Re-calling WITH confirm_shared_replacement: true and reset_prep_progress: false
        //    replaces the file while preserving Already Made and week prep completions.
        let r3 = call_mcp(
            &mut server,
            "tools/call",
            json!({
                "name": "replace_asset_file",
                "arguments": {
                    "asset_id": shared_asset.id,
                    "text_content": "<html>revised shared</html>",
                    "filename": "shared-v2.html",
                    "reset_prep_progress": false,
                    "confirm_shared_replacement": true
                }
            }),
        );
        assert_ne!(r3["result"]["isError"], true, "confirmed replace ok: {r3}");
        let p3 = parse_tool_json(&r3);
        assert_eq!(p3["status"], "replaced");
        assert_eq!(p3["replaced"], true);
        assert_eq!(p3["asset"]["filename"], "shared-v2.html");
        assert_eq!(p3["asset"]["alreadyMade"], true);
        assert_eq!(p3["clearedAlreadyMade"], false);
        assert_eq!(p3["resetPrepWeekStarts"], json!([]));

        // 4. Text-only Asset rejected cleanly.
        let r4 = call_mcp(
            &mut server,
            "tools/call",
            json!({
                "name": "replace_asset_file",
                "arguments": {
                    "asset_id": text_asset.id,
                    "text_content": "nope",
                    "filename": "note.txt"
                }
            }),
        );
        assert_eq!(r4["result"]["isError"], true);

        // 5. EmbeddedMobile mode MUST NOT list or allow replace_asset_file.
        let mobile_vault = Vault::open(server.vault().root()).expect("reopen for mobile");
        let mut mobile_server = McpServer::new_with_mode(mobile_vault, McpMode::EmbeddedMobile);
        let list_resp = call_mcp(&mut mobile_server, "tools/list", json!({}));
        let tool_names: Vec<&str> = list_resp["result"]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|t| t["name"].as_str())
            .collect();
        assert!(
            !tool_names.contains(&"replace_asset_file"),
            "replace_asset_file must not be registered in EmbeddedMobile mode"
        );
        let blocked_call = call_mcp(
            &mut mobile_server,
            "tools/call",
            json!({
                "name": "replace_asset_file",
                "arguments": {
                    "asset_id": single_asset.id,
                    "text_content": "blocked",
                    "filename": "blocked.txt"
                }
            }),
        );
        assert_eq!(blocked_call["result"]["isError"], true);
    }
}
