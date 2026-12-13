use std::collections::HashSet;

use serde::Deserialize;
use serde_json::{json, Value};

use crate::mcp::protocol::{ToolAnnotations, ToolCallResult, ToolDefinition};
use crate::vault::{CreateLessonInput, UpdateLessonInput, Vault, VaultError};

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct CreateLessonArgs {
    title: String,
    #[serde(default)]
    aims_markdown: Option<String>,
    #[serde(default)]
    theme_ids: Vec<String>,
    #[serde(default)]
    tag_names: Vec<String>,
    #[serde(default)]
    props: Vec<String>,
    #[serde(default)]
    asset_ids: Vec<String>,
    #[serde(default)]
    group_ids: Vec<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RenamePropArg {
    prop_id: String,
    label: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct UpdateLessonArgs {
    lesson_id: String,
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    aims_markdown: Option<String>,
    #[serde(default)]
    theme_ids: Option<Vec<String>>,
    #[serde(default)]
    tag_names: Option<Vec<String>>,
    #[serde(default)]
    add_props: Vec<String>,
    #[serde(default)]
    rename_props: Vec<RenamePropArg>,
    #[serde(default)]
    remove_prop_ids: Vec<String>,
    #[serde(default)]
    reorder_prop_ids: Option<Vec<String>>,
    #[serde(default)]
    link_asset_ids: Vec<String>,
    #[serde(default)]
    unlink_asset_ids: Vec<String>,
    #[serde(default)]
    link_group_ids: Vec<String>,
    #[serde(default)]
    unlink_group_ids: Vec<String>,
}

pub fn tool_definitions() -> Vec<ToolDefinition> {
    vec![
        ToolDefinition {
            name: "create_lesson".to_string(),
            description: "Create a new Lesson in the Vault with title, optional Markdown learning aims, existing Theme IDs, Tag names (case-insensitively reused or created), initial Prop checklist labels, and optional linked standalone Asset IDs and Asset Group IDs. Unknown Theme, Asset, or Asset Group IDs fail cleanly without creating Themes or the Lesson. Grouped member Assets cannot be linked individually (link their Asset Group instead).".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "title": {
                        "type": "string",
                        "description": "Non-empty Lesson title."
                    },
                    "aims_markdown": {
                        "type": "string",
                        "description": "Optional Markdown learning aims and teaching notes."
                    },
                    "theme_ids": {
                        "type": "array",
                        "items": { "type": "string" },
                        "description": "Existing Theme IDs to assign to this Lesson. Unknown Theme IDs are rejected without creating Themes."
                    },
                    "tag_names": {
                        "type": "array",
                        "items": { "type": "string" },
                        "description": "Tag names to attach (reuses existing Tags case-insensitively, creates new Tags when needed)."
                    },
                    "props": {
                        "type": "array",
                        "items": { "type": "string" },
                        "description": "Initial Prop checklist labels in display order."
                    },
                    "asset_ids": {
                        "type": "array",
                        "items": { "type": "string" },
                        "description": "Existing standalone Asset IDs to link. Rejects Assets that belong to an Asset Group (link their Asset Group via group_ids instead)."
                    },
                    "group_ids": {
                        "type": "array",
                        "items": { "type": "string" },
                        "description": "Existing Asset Group IDs to link to this Lesson."
                    }
                },
                "required": ["title"],
                "additionalProperties": false
            }),
            annotations: ToolAnnotations::write(),
        },
        ToolDefinition {
            name: "update_lesson".to_string(),
            description: "Partially update an existing Lesson in the Vault. Omitted fields remain unchanged. Supports updating title, aims_markdown, replacing theme_ids (existing Theme IDs only), replacing tag_names (case-insensitive reuse + freeform creation), managing Props (add_props, rename_props, remove_prop_ids, reorder_prop_ids), and linking/unlinking standalone Assets (link_asset_ids, unlink_asset_ids) and Asset Groups (link_group_ids, unlink_group_ids). Linking a grouped member Asset individually is rejected; link its Asset Group instead.".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "lesson_id": {
                        "type": "string",
                        "description": "ID of the existing Lesson to update."
                    },
                    "title": {
                        "type": "string",
                        "description": "Optional replacement Lesson title (must be non-empty)."
                    },
                    "aims_markdown": {
                        "type": "string",
                        "description": "Optional replacement Markdown learning aims and notes."
                    },
                    "theme_ids": {
                        "type": "array",
                        "items": { "type": "string" },
                        "description": "Optional full replacement list of existing Theme IDs (pass [] to clear Themes)."
                    },
                    "tag_names": {
                        "type": "array",
                        "items": { "type": "string" },
                        "description": "Optional full replacement list of Tag names (case-insensitive reuse + freeform creation; pass [] to clear Tags)."
                    },
                    "add_props": {
                        "type": "array",
                        "items": { "type": "string" },
                        "description": "Prop labels to append to this Lesson."
                    },
                    "rename_props": {
                        "type": "array",
                        "items": {
                            "type": "object",
                            "properties": {
                                "prop_id": { "type": "string" },
                                "label": { "type": "string" }
                            },
                            "required": ["prop_id", "label"],
                            "additionalProperties": false
                        },
                        "description": "Existing Props on this Lesson to rename."
                    },
                    "remove_prop_ids": {
                        "type": "array",
                        "items": { "type": "string" },
                        "description": "Existing Prop IDs on this Lesson to remove."
                    },
                    "reorder_prop_ids": {
                        "type": "array",
                        "items": { "type": "string" },
                        "description": "Prop IDs on this Lesson specifying the desired display order."
                    },
                    "link_asset_ids": {
                        "type": "array",
                        "items": { "type": "string" },
                        "description": "Standalone Asset IDs to link. Rejects grouped member Assets (link their Asset Group via link_group_ids instead)."
                    },
                    "unlink_asset_ids": {
                        "type": "array",
                        "items": { "type": "string" },
                        "description": "Asset IDs to unlink from this Lesson."
                    },
                    "link_group_ids": {
                        "type": "array",
                        "items": { "type": "string" },
                        "description": "Asset Group IDs to link to this Lesson."
                    },
                    "unlink_group_ids": {
                        "type": "array",
                        "items": { "type": "string" },
                        "description": "Asset Group IDs to unlink from this Lesson."
                    }
                },
                "required": ["lesson_id"],
                "additionalProperties": false
            }),
            annotations: ToolAnnotations::write(),
        },
    ]
}

fn dedup_strings(values: &[String]) -> Vec<String> {
    let mut out = Vec::with_capacity(values.len());
    for v in values {
        if !out.contains(v) {
            out.push(v.clone());
        }
    }
    out
}

fn validate_themes_exist(vault: &Vault, theme_ids: &[String]) -> Result<(), VaultError> {
    if theme_ids.is_empty() {
        return Ok(());
    }
    let existing: HashSet<String> = vault
        .list_themes()?
        .into_iter()
        .map(|t| t.id)
        .collect();
    for id in theme_ids {
        if !existing.contains(id) {
            return Err(VaultError::NotFound(format!("Theme not found: {id}")));
        }
    }
    Ok(())
}

fn validate_non_empty_items(items: &[String], label: &str) -> Result<Vec<String>, VaultError> {
    let mut normalized = Vec::with_capacity(items.len());
    for item in items {
        let trimmed = item.trim();
        if trimmed.is_empty() {
            return Err(VaultError::Validation(format!("{label} cannot be empty.")));
        }
        normalized.push(trimmed.to_string());
    }
    Ok(normalized)
}

fn validate_standalone_assets(vault: &Vault, asset_ids: &[String]) -> Result<(), VaultError> {
    for asset_id in asset_ids {
        let asset = vault.get_asset(asset_id)?;
        if let Some(group_id) = asset.group_id {
            return Err(VaultError::Validation(format!(
                "Asset '{asset_id}' belongs to Asset Group '{group_id}'; link the Asset Group instead of linking a grouped member Asset individually."
            )));
        }
    }
    Ok(())
}

fn validate_groups_exist(vault: &Vault, group_ids: &[String]) -> Result<(), VaultError> {
    for group_id in group_ids {
        let _ = vault.get_asset_group(group_id)?;
    }
    Ok(())
}

fn create_lesson_impl(
    vault: &mut Vault,
    args: CreateLessonArgs,
) -> Result<crate::vault::LessonDetail, VaultError> {
    let title = args.title.trim().to_string();
    if title.is_empty() {
        return Err(VaultError::Validation(
            "Lesson title cannot be empty.".to_string(),
        ));
    }

    let theme_ids = dedup_strings(&args.theme_ids);
    let tag_names = validate_non_empty_items(&args.tag_names, "Tag name")?;
    let props = validate_non_empty_items(&args.props, "Prop label")?;
    let asset_ids = dedup_strings(&args.asset_ids);
    let group_ids = dedup_strings(&args.group_ids);

    // Pre-validate all referenced entities before mutating the Vault so failures leave no partial Lesson.
    validate_themes_exist(vault, &theme_ids)?;
    validate_standalone_assets(vault, &asset_ids)?;
    validate_groups_exist(vault, &group_ids)?;

    let created = vault.create_lesson(CreateLessonInput { title, theme_ids })?;
    let lesson_id = created.summary.id;

    if let Some(aims) = args.aims_markdown {
        if !aims.is_empty() {
            vault.update_lesson(UpdateLessonInput {
                id: lesson_id.clone(),
                title: None,
                aims_markdown: Some(aims),
            })?;
        }
    }

    for tag_name in &tag_names {
        vault.attach_tag_to_lesson(&lesson_id, tag_name)?;
    }

    for prop_label in &props {
        vault.add_prop(&lesson_id, prop_label)?;
    }

    if !asset_ids.is_empty() {
        vault.link_assets_to_lesson(&lesson_id, &asset_ids)?;
    }

    if !group_ids.is_empty() {
        vault.link_asset_groups_to_lesson(&lesson_id, &group_ids)?;
    }

    vault.get_lesson(&lesson_id)
}

pub fn handle_create_lesson(vault: &mut Vault, arguments: Value) -> ToolCallResult {
    let args: CreateLessonArgs = match serde_json::from_value(arguments) {
        Ok(args) => args,
        Err(err) => {
            return ToolCallResult::error(format!("Invalid create_lesson arguments: {err}"))
        }
    };

    match create_lesson_impl(vault, args) {
        Ok(lesson) => ToolCallResult::json(&lesson),
        Err(err) => ToolCallResult::error(err.to_string()),
    }
}

fn update_lesson_impl(
    vault: &mut Vault,
    args: UpdateLessonArgs,
) -> Result<crate::vault::LessonDetail, VaultError> {
    let existing = vault.get_lesson(&args.lesson_id)?;

    // Pre-validate all fields before applying any mutations so failed calls leave the Lesson untouched.
    let next_title = match args.title {
        Some(raw) => {
            let trimmed = raw.trim().to_string();
            if trimmed.is_empty() {
                return Err(VaultError::Validation(
                    "Lesson title cannot be empty.".to_string(),
                ));
            }
            Some(trimmed)
        }
        None => None,
    };

    let next_theme_ids = match args.theme_ids {
        Some(ids) => {
            let unique = dedup_strings(&ids);
            validate_themes_exist(vault, &unique)?;
            Some(unique)
        }
        None => None,
    };

    let next_tag_names = match args.tag_names {
        Some(names) => Some(validate_non_empty_items(&names, "Tag name")?),
        None => None,
    };

    let add_props = validate_non_empty_items(&args.add_props, "Prop label")?;
    let remove_prop_ids = dedup_strings(&args.remove_prop_ids);
    let existing_prop_ids: HashSet<&str> =
        existing.props.iter().map(|prop| prop.id.as_str()).collect();
    let remove_prop_set: HashSet<&str> = remove_prop_ids.iter().map(String::as_str).collect();

    for prop_id in &remove_prop_ids {
        if !existing_prop_ids.contains(prop_id.as_str()) {
            return Err(VaultError::NotFound(format!(
                "Prop not found on Lesson '{}': {prop_id}",
                args.lesson_id
            )));
        }
    }

    let mut rename_props: Vec<(String, String)> = Vec::with_capacity(args.rename_props.len());
    for entry in &args.rename_props {
        if !existing_prop_ids.contains(entry.prop_id.as_str()) {
            return Err(VaultError::NotFound(format!(
                "Prop not found on Lesson '{}': {}",
                args.lesson_id, entry.prop_id
            )));
        }
        if remove_prop_set.contains(entry.prop_id.as_str()) {
            return Err(VaultError::Validation(format!(
                "Cannot both rename and remove Prop '{}'.",
                entry.prop_id
            )));
        }
        let trimmed = entry.label.trim();
        if trimmed.is_empty() {
            return Err(VaultError::Validation(
                "Prop label cannot be empty.".to_string(),
            ));
        }
        rename_props.push((entry.prop_id.clone(), trimmed.to_string()));
    }

    let reorder_prop_ids = match args.reorder_prop_ids {
        Some(ids) => {
            let unique = dedup_strings(&ids);
            for prop_id in &unique {
                if !existing_prop_ids.contains(prop_id.as_str()) {
                    return Err(VaultError::NotFound(format!(
                        "Prop not found on Lesson '{}': {prop_id}",
                        args.lesson_id
                    )));
                }
                if remove_prop_set.contains(prop_id.as_str()) {
                    return Err(VaultError::Validation(format!(
                        "Cannot reorder Prop '{prop_id}' that is being removed."
                    )));
                }
            }
            Some(unique)
        }
        None => None,
    };

    let link_asset_ids = dedup_strings(&args.link_asset_ids);
    let unlink_asset_ids = dedup_strings(&args.unlink_asset_ids);
    let link_group_ids = dedup_strings(&args.link_group_ids);
    let unlink_group_ids = dedup_strings(&args.unlink_group_ids);

    validate_standalone_assets(vault, &link_asset_ids)?;
    for asset_id in &unlink_asset_ids {
        let _ = vault.get_asset(asset_id)?;
    }
    validate_groups_exist(vault, &link_group_ids)?;
    validate_groups_exist(vault, &unlink_group_ids)?;

    // Apply validated mutations
    if next_title.is_some() || args.aims_markdown.is_some() {
        vault.update_lesson(UpdateLessonInput {
            id: args.lesson_id.clone(),
            title: next_title,
            aims_markdown: args.aims_markdown,
        })?;
    }

    if let Some(theme_ids) = next_theme_ids {
        vault.set_lesson_themes(&args.lesson_id, &theme_ids)?;
    }

    if let Some(tag_names) = next_tag_names {
        let mut desired_lower: HashSet<String> = HashSet::with_capacity(tag_names.len());
        let mut unique_names: Vec<String> = Vec::with_capacity(tag_names.len());
        for name in tag_names {
            let key = name.to_lowercase();
            if desired_lower.insert(key) {
                unique_names.push(name);
            }
        }

        for name in &unique_names {
            vault.attach_tag_to_lesson(&args.lesson_id, name)?;
        }

        for existing_tag in &existing.summary.tags {
            if !desired_lower.contains(&existing_tag.name.to_lowercase()) {
                vault.detach_tag_from_lesson(&args.lesson_id, &existing_tag.id)?;
            }
        }
    }

    for (prop_id, label) in &rename_props {
        vault.update_prop(prop_id, label)?;
    }

    for prop_id in &remove_prop_ids {
        vault.delete_prop(prop_id)?;
    }

    for label in &add_props {
        vault.add_prop(&args.lesson_id, label)?;
    }

    if let Some(ordered_ids) = reorder_prop_ids {
        vault.reorder_props(&args.lesson_id, &ordered_ids)?;
    }

    for asset_id in &unlink_asset_ids {
        vault.unlink_asset_from_lesson(&args.lesson_id, asset_id)?;
    }

    for group_id in &unlink_group_ids {
        vault.unlink_asset_group_from_lesson(&args.lesson_id, group_id)?;
    }

    if !link_asset_ids.is_empty() {
        vault.link_assets_to_lesson(&args.lesson_id, &link_asset_ids)?;
    }

    if !link_group_ids.is_empty() {
        vault.link_asset_groups_to_lesson(&args.lesson_id, &link_group_ids)?;
    }

    vault.get_lesson(&args.lesson_id)
}

pub fn handle_update_lesson(vault: &mut Vault, arguments: Value) -> ToolCallResult {
    let args: UpdateLessonArgs = match serde_json::from_value(arguments) {
        Ok(args) => args,
        Err(err) => {
            return ToolCallResult::error(format!("Invalid update_lesson arguments: {err}"))
        }
    };

    match update_lesson_impl(vault, args) {
        Ok(lesson) => ToolCallResult::json(&lesson),
        Err(err) => ToolCallResult::error(err.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use serde_json::{json, Value};
    use tempfile::TempDir;

    use crate::mcp::McpServer;
    use crate::vault::{
        CreateAssetGroupInput, CreateLessonInput, CreateTextAssetInput, CreateThemeInput,
        ListLessonsInput, NavSelection, Vault,
    };

    fn run_session(vault: Vault, messages: &[Value]) -> (McpServer, Vec<Value>) {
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

        let responses = String::from_utf8(output)
            .expect("utf8 stdout")
            .lines()
            .filter(|line| !line.trim().is_empty())
            .map(|line| serde_json::from_str::<Value>(line).expect("parse response json"))
            .collect();

        (server, responses)
    }

    #[test]
    fn create_lesson_creates_full_lesson_with_props_tags_themes_and_links() {
        let temp = TempDir::new().expect("tempdir");
        let mut vault = Vault::create(&temp.path().join("LessonMcpVault")).expect("create vault");

        let weather = vault
            .create_theme(CreateThemeInput {
                name: "Weather & Seasons".to_string(),
                icon: "cloud".to_string(),
                color: "#38bdf8".to_string(),
            })
            .expect("create theme");

        let standalone_asset = vault
            .create_text_asset(CreateTextAssetInput {
                title: "Raindrop Chant".to_string(),
                notes_markdown: "Tap fingers like rain.".to_string(),
                theme_ids: Some(vec![weather.id.clone()]),
                tag_names: vec!["Songs".to_string()],
                lesson_id: None,
                group_id: None,
            })
            .expect("create standalone asset");

        let group_member = vault
            .create_text_asset(CreateTextAssetInput {
                title: "Cloud Template Notes".to_string(),
                notes_markdown: "Cut along dotted line.".to_string(),
                theme_ids: Some(vec![weather.id.clone()]),
                tag_names: vec![],
                lesson_id: None,
                group_id: None,
            })
            .expect("create group member");

        let group = vault
            .create_asset_group(CreateAssetGroupInput {
                title: Some("Weather Craft Kit".to_string()),
                asset_ids: vec![group_member.id.clone()],
                theme_ids: vec![weather.id.clone()],
                tag_names: vec!["Craft".to_string()],
            })
            .expect("create asset group");

        let (server, responses) = run_session(
            vault,
            &[
                json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list" }),
                json!({
                    "jsonrpc": "2.0",
                    "id": 2,
                    "method": "tools/call",
                    "params": {
                        "name": "create_lesson",
                        "arguments": {
                            "title": "Rainy Day Rhythm",
                            "aims_markdown": "- Explore rain sounds\n- Practice steady beat",
                            "theme_ids": [weather.id],
                            "tag_names": ["songs", "Circle Time"],
                            "props": ["Tambourine", "Rainstick", "Blue scarves"],
                            "asset_ids": [standalone_asset.id],
                            "group_ids": [group.id]
                        }
                    }
                }),
            ],
        );

        assert_eq!(responses.len(), 2);

        // Verify tools/list exposes create_lesson & update_lesson and omits delete_lesson
        let tools = responses[0]["result"]["tools"]
            .as_array()
            .expect("tools array");
        let create_tool = tools
            .iter()
            .find(|t| t["name"] == "create_lesson")
            .expect("create_lesson listed");
        assert_eq!(create_tool["annotations"]["readOnlyHint"], false);
        assert_eq!(create_tool["annotations"]["destructiveHint"], false);
        let update_tool = tools
            .iter()
            .find(|t| t["name"] == "update_lesson")
            .expect("update_lesson listed");
        assert_eq!(update_tool["annotations"]["readOnlyHint"], false);
        assert_eq!(update_tool["annotations"]["destructiveHint"], false);
        assert!(
            !tools.iter().any(|t| t["name"] == "delete_lesson"),
            "delete_lesson must not be exposed"
        );

        // Verify create_lesson response
        assert_eq!(responses[1]["result"]["isError"], false, "response: {}", responses[1]);
        let payload: Value = serde_json::from_str(
            responses[1]["result"]["content"][0]["text"]
                .as_str()
                .expect("text payload"),
        )
        .expect("json payload");

        let lesson_id = payload["id"].as_str().expect("lesson id");
        assert_eq!(payload["title"], "Rainy Day Rhythm");
        assert_eq!(
            payload["aimsMarkdown"],
            "- Explore rain sounds\n- Practice steady beat"
        );
        assert_eq!(payload["themeIds"], json!([weather.id]));

        // Tags: "songs" reused existing "Songs" case-insensitively, "Circle Time" created
        let tag_names: Vec<&str> = payload["tags"]
            .as_array()
            .expect("tags")
            .iter()
            .map(|t| t["name"].as_str().expect("tag name"))
            .collect();
        assert_eq!(tag_names, vec!["Circle Time", "Songs"]);

        let prop_labels: Vec<&str> = payload["props"]
            .as_array()
            .expect("props")
            .iter()
            .map(|p| p["label"].as_str().expect("prop label"))
            .collect();
        assert_eq!(prop_labels, vec!["Tambourine", "Rainstick", "Blue scarves"]);

        let asset_ids: Vec<&str> = payload["assets"]
            .as_array()
            .expect("assets")
            .iter()
            .map(|a| a["id"].as_str().expect("asset id"))
            .collect();
        assert_eq!(asset_ids, vec![standalone_asset.id.as_str()]);

        let group_ids: Vec<&str> = payload["assetGroups"]
            .as_array()
            .expect("assetGroups")
            .iter()
            .map(|g| g["id"].as_str().expect("group id"))
            .collect();
        assert_eq!(group_ids, vec![group.id.as_str()]);

        // Verify persisted state in Vault
        let persisted = server.vault().get_lesson(lesson_id).expect("persisted lesson");
        assert_eq!(persisted.summary.title, "Rainy Day Rhythm");
        assert_eq!(persisted.props.len(), 3);
        assert_eq!(persisted.assets.len(), 1);
        assert_eq!(persisted.asset_groups.len(), 1);

        let search_hits = server
            .vault()
            .list_lessons(ListLessonsInput {
                filter: NavSelection::All,
                tag_id: None,
                search_query: Some("Rainstick".to_string()),
            })
            .expect("search lessons");
        assert_eq!(search_hits.len(), 1);
        assert_eq!(search_hits[0].id, lesson_id);
    }

    #[test]
    fn create_lesson_rejects_unknown_ids_grouped_assets_and_blank_inputs_without_mutating_vault() {
        let temp = TempDir::new().expect("tempdir");
        let mut vault = Vault::create(&temp.path().join("CreateValidationVault")).expect("create vault");

        let theme = vault
            .create_theme(CreateThemeInput {
                name: "Music".to_string(),
                icon: "music".to_string(),
                color: "#8b5cf6".to_string(),
            })
            .expect("create theme");
        let grouped_member = vault
            .create_text_asset(CreateTextAssetInput {
                title: "Grouped Sheet".to_string(),
                notes_markdown: "Member of a group".to_string(),
                theme_ids: Some(vec![theme.id.clone()]),
                tag_names: vec![],
                lesson_id: None,
                group_id: None,
            })
            .expect("create asset");
        let _group = vault
            .create_asset_group(CreateAssetGroupInput {
                title: Some("Song Pack".to_string()),
                asset_ids: vec![grouped_member.id.clone()],
                theme_ids: vec![theme.id.clone()],
                tag_names: vec![],
            })
            .expect("create group");

        let (server, responses) = run_session(
            vault,
            &[
                // Unknown Theme ID
                json!({
                    "jsonrpc": "2.0",
                    "id": 1,
                    "method": "tools/call",
                    "params": {
                        "name": "create_lesson",
                        "arguments": {
                            "title": "Bad Theme Lesson",
                            "theme_ids": ["nonexistent-theme"]
                        }
                    }
                }),
                // Unknown Asset ID
                json!({
                    "jsonrpc": "2.0",
                    "id": 2,
                    "method": "tools/call",
                    "params": {
                        "name": "create_lesson",
                        "arguments": {
                            "title": "Bad Asset Lesson",
                            "asset_ids": ["nonexistent-asset"]
                        }
                    }
                }),
                // Unknown Asset Group ID
                json!({
                    "jsonrpc": "2.0",
                    "id": 3,
                    "method": "tools/call",
                    "params": {
                        "name": "create_lesson",
                        "arguments": {
                            "title": "Bad Group Lesson",
                            "group_ids": ["nonexistent-group"]
                        }
                    }
                }),
                // Grouped member Asset linked individually (ADR-0006)
                json!({
                    "jsonrpc": "2.0",
                    "id": 4,
                    "method": "tools/call",
                    "params": {
                        "name": "create_lesson",
                        "arguments": {
                            "title": "Grouped Asset Lesson",
                            "asset_ids": [grouped_member.id]
                        }
                    }
                }),
                // Blank title
                json!({
                    "jsonrpc": "2.0",
                    "id": 5,
                    "method": "tools/call",
                    "params": {
                        "name": "create_lesson",
                        "arguments": {
                            "title": "   "
                        }
                    }
                }),
                // Blank prop label
                json!({
                    "jsonrpc": "2.0",
                    "id": 6,
                    "method": "tools/call",
                    "params": {
                        "name": "create_lesson",
                        "arguments": {
                            "title": "Blank Prop Lesson",
                            "props": ["Tambourine", "   "]
                        }
                    }
                }),
            ],
        );

        assert_eq!(responses.len(), 6);
        for (idx, resp) in responses.iter().enumerate() {
            assert_eq!(
                resp["result"]["isError"], true,
                "expected isError=true for case {}",
                idx + 1
            );
        }
        assert!(
            responses[3]["result"]["content"][0]["text"]
                .as_str()
                .expect("err text")
                .contains("Asset Group"),
            "grouped asset rejection should mention Asset Group"
        );

        // No Themes or Lessons were created on any failed call
        assert_eq!(server.vault().list_themes().expect("themes").len(), 1);
        assert!(
            server
                .vault()
                .list_lessons(ListLessonsInput::default())
                .expect("lessons")
                .is_empty(),
            "failed create_lesson calls must not leave partial Lessons behind"
        );
    }

    #[test]
    fn update_lesson_partially_updates_fields_props_and_links() {
        let temp = TempDir::new().expect("tempdir");
        let mut vault = Vault::create(&temp.path().join("UpdateLessonVault")).expect("create vault");

        let weather = vault
            .create_theme(CreateThemeInput {
                name: "Weather & Seasons".to_string(),
                icon: "cloud".to_string(),
                color: "#38bdf8".to_string(),
            })
            .expect("create weather");
        let music = vault
            .create_theme(CreateThemeInput {
                name: "Music".to_string(),
                icon: "music".to_string(),
                color: "#8b5cf6".to_string(),
            })
            .expect("create music");

        let asset_a = vault
            .create_text_asset(CreateTextAssetInput {
                title: "Raindrop Chant".to_string(),
                notes_markdown: "Chant lyrics".to_string(),
                theme_ids: Some(vec![weather.id.clone()]),
                tag_names: vec!["Songs".to_string()],
                lesson_id: None,
                group_id: None,
            })
            .expect("create asset a");
        let asset_b = vault
            .create_text_asset(CreateTextAssetInput {
                title: "Thunder Drum Guide".to_string(),
                notes_markdown: "Drum cue".to_string(),
                theme_ids: Some(vec![music.id.clone()]),
                tag_names: vec![],
                lesson_id: None,
                group_id: None,
            })
            .expect("create asset b");

        let g1_member = vault
            .create_text_asset(CreateTextAssetInput {
                title: "Cloud Cutout".to_string(),
                notes_markdown: "Cutout".to_string(),
                theme_ids: Some(vec![weather.id.clone()]),
                tag_names: vec![],
                lesson_id: None,
                group_id: None,
            })
            .expect("create g1 member");
        let group_a = vault
            .create_asset_group(CreateAssetGroupInput {
                title: Some("Cloud Kit".to_string()),
                asset_ids: vec![g1_member.id.clone()],
                theme_ids: vec![weather.id.clone()],
                tag_names: vec![],
            })
            .expect("create group a");

        let g2_member = vault
            .create_text_asset(CreateTextAssetInput {
                title: "Rainbow Strips".to_string(),
                notes_markdown: "Strips".to_string(),
                theme_ids: Some(vec![weather.id.clone()]),
                tag_names: vec![],
                lesson_id: None,
                group_id: None,
            })
            .expect("create g2 member");
        let group_b = vault
            .create_asset_group(CreateAssetGroupInput {
                title: Some("Rainbow Kit".to_string()),
                asset_ids: vec![g2_member.id.clone()],
                theme_ids: vec![weather.id.clone()],
                tag_names: vec![],
            })
            .expect("create group b");

        // Create initial lesson via MCP
        let (mut server, create_resps) = run_session(
            vault,
            &[json!({
                "jsonrpc": "2.0",
                "id": 1,
                "method": "tools/call",
                "params": {
                    "name": "create_lesson",
                    "arguments": {
                        "title": "Rainy Day Rhythm",
                        "aims_markdown": "Initial aims",
                        "theme_ids": [weather.id],
                        "tag_names": ["Songs", "TemporaryTag"],
                        "props": ["Tambourine", "Rainstick", "Scarves"],
                        "asset_ids": [asset_a.id],
                        "group_ids": [group_a.id]
                    }
                }
            })],
        );

        let created: Value = serde_json::from_str(
            create_resps[0]["result"]["content"][0]["text"]
                .as_str()
                .expect("created text"),
        )
        .expect("created json");
        let lesson_id = created["id"].as_str().expect("lesson id").to_string();
        let props = created["props"].as_array().expect("props");
        let p_tambourine = props[0]["id"].as_str().expect("p0").to_string();
        let p_rainstick = props[1]["id"].as_str().expect("p1").to_string();
        let p_scarves = props[2]["id"].as_str().expect("p2").to_string();

        // Step 1: Partial update — only aims_markdown; everything else stays intact
        let step1_req = json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "tools/call",
            "params": {
                "name": "update_lesson",
                "arguments": {
                    "lesson_id": lesson_id,
                    "aims_markdown": "Updated aims with rhythm warm-up"
                }
            }
        });
        let step1_resp = server
            .handle_line(&step1_req.to_string())
            .expect("step1 response");
        let step1_val = serde_json::to_value(&step1_resp).expect("val");
        assert_eq!(step1_val["result"]["isError"], false, "step1: {step1_val}");
        let step1_lesson: Value = serde_json::from_str(
            step1_val["result"]["content"][0]["text"]
                .as_str()
                .expect("text"),
        )
        .expect("json");
        assert_eq!(step1_lesson["title"], "Rainy Day Rhythm");
        assert_eq!(
            step1_lesson["aimsMarkdown"],
            "Updated aims with rhythm warm-up"
        );
        assert_eq!(step1_lesson["themeIds"], json!([weather.id]));
        assert_eq!(step1_lesson["props"].as_array().unwrap().len(), 3);
        assert_eq!(step1_lesson["assets"].as_array().unwrap().len(), 1);
        assert_eq!(step1_lesson["assetGroups"].as_array().unwrap().len(), 1);

        // Step 2: Update title, themes, tags, props (rename, remove, add, reorder), and asset/group links
        let step2_req = json!({
            "jsonrpc": "2.0",
            "id": 3,
            "method": "tools/call",
            "params": {
                "name": "update_lesson",
                "arguments": {
                    "lesson_id": lesson_id,
                    "title": "Storm & Sunshine Rhythm",
                    "theme_ids": [weather.id, music.id],
                    "tag_names": ["songs", "Movement"],
                    "rename_props": [{ "prop_id": p_rainstick, "label": "Bamboo Rainstick" }],
                    "remove_prop_ids": [p_tambourine],
                    "add_props": ["Thunder Drum"],
                    "reorder_prop_ids": [p_scarves, p_rainstick],
                    "unlink_asset_ids": [asset_a.id],
                    "link_asset_ids": [asset_b.id],
                    "unlink_group_ids": [group_a.id],
                    "link_group_ids": [group_b.id]
                }
            }
        });
        let step2_resp = server
            .handle_line(&step2_req.to_string())
            .expect("step2 response");
        let step2_val = serde_json::to_value(&step2_resp).expect("val");
        assert_eq!(step2_val["result"]["isError"], false, "step2: {step2_val}");
        let updated: Value = serde_json::from_str(
            step2_val["result"]["content"][0]["text"]
                .as_str()
                .expect("text"),
        )
        .expect("json");

        assert_eq!(updated["title"], "Storm & Sunshine Rhythm");
        assert_eq!(updated["aimsMarkdown"], "Updated aims with rhythm warm-up");
        assert_eq!(updated["themeIds"], json!([weather.id, music.id]));

        let tag_names: Vec<&str> = updated["tags"]
            .as_array()
            .expect("tags")
            .iter()
            .map(|t| t["name"].as_str().expect("name"))
            .collect();
        assert_eq!(tag_names, vec!["Movement", "Songs"]);

        // Orphaned TemporaryTag should be pruned from Vault
        let all_tags: Vec<String> = server
            .vault()
            .list_tags()
            .expect("list tags")
            .into_iter()
            .map(|t| t.name)
            .collect();
        assert!(!all_tags.contains(&"TemporaryTag".to_string()));

        // Props: Tambourine removed, Scarves first, Bamboo Rainstick second, Thunder Drum appended last
        let prop_labels: Vec<&str> = updated["props"]
            .as_array()
            .expect("props")
            .iter()
            .map(|p| p["label"].as_str().expect("label"))
            .collect();
        assert_eq!(
            prop_labels,
            vec!["Scarves", "Bamboo Rainstick", "Thunder Drum"]
        );

        let linked_assets: Vec<&str> = updated["assets"]
            .as_array()
            .expect("assets")
            .iter()
            .map(|a| a["id"].as_str().expect("id"))
            .collect();
        assert_eq!(linked_assets, vec![asset_b.id.as_str()]);

        let linked_groups: Vec<&str> = updated["assetGroups"]
            .as_array()
            .expect("groups")
            .iter()
            .map(|g| g["id"].as_str().expect("id"))
            .collect();
        assert_eq!(linked_groups, vec![group_b.id.as_str()]);

        // Verify persisted state over MCP JSON-RPC via get_lesson and search_vault
        let get_req = json!({
            "jsonrpc": "2.0",
            "id": 4,
            "method": "tools/call",
            "params": {
                "name": "get_lesson",
                "arguments": { "lesson_id": lesson_id }
            }
        });
        let get_resp = server
            .handle_line(&get_req.to_string())
            .expect("get_lesson response");
        let get_val = serde_json::to_value(&get_resp).expect("get val");
        assert_eq!(get_val["result"]["isError"], false, "get_lesson: {get_val}");
        let fetched: Value = serde_json::from_str(
            get_val["result"]["content"][0]["text"]
                .as_str()
                .expect("get text"),
        )
        .expect("get json");
        assert_eq!(fetched["id"], lesson_id);
        assert_eq!(fetched["title"], "Storm & Sunshine Rhythm");
        assert_eq!(fetched["aimsMarkdown"], "Updated aims with rhythm warm-up");
        let fetched_props: Vec<&str> = fetched["props"]
            .as_array()
            .expect("fetched props")
            .iter()
            .map(|p| p["label"].as_str().expect("label"))
            .collect();
        assert_eq!(
            fetched_props,
            vec!["Scarves", "Bamboo Rainstick", "Thunder Drum"]
        );

        let search_req = json!({
            "jsonrpc": "2.0",
            "id": 5,
            "method": "tools/call",
            "params": {
                "name": "search_vault",
                "arguments": {
                    "query": "Bamboo Rainstick",
                    "entity_types": ["lessons"]
                }
            }
        });
        let search_resp = server
            .handle_line(&search_req.to_string())
            .expect("search_vault response");
        let search_val = serde_json::to_value(&search_resp).expect("search val");
        assert_eq!(
            search_val["result"]["isError"], false,
            "search_vault: {search_val}"
        );
        let search_json: Value = serde_json::from_str(
            search_val["result"]["content"][0]["text"]
                .as_str()
                .expect("search text"),
        )
        .expect("search json");
        let lesson_hits = search_json["lessons"]["items"]
            .as_array()
            .expect("lesson hits");
        assert_eq!(lesson_hits.len(), 1);
        assert_eq!(lesson_hits[0]["id"], lesson_id);
        assert_eq!(lesson_hits[0]["title"], "Storm & Sunshine Rhythm");
    }

    #[test]
    fn update_lesson_rejects_unknown_ids_grouped_assets_and_foreign_props_without_partial_mutation()
    {
        let temp = TempDir::new().expect("tempdir");
        let mut vault =
            Vault::create(&temp.path().join("UpdateValidationVault")).expect("create vault");

        let theme = vault
            .create_theme(CreateThemeInput {
                name: "Nature".to_string(),
                icon: "leaf".to_string(),
                color: "#22c55e".to_string(),
            })
            .expect("create theme");
        let grouped_member = vault
            .create_text_asset(CreateTextAssetInput {
                title: "Leaf Rubbing Guide".to_string(),
                notes_markdown: "Member asset".to_string(),
                theme_ids: Some(vec![theme.id.clone()]),
                tag_names: vec![],
                lesson_id: None,
                group_id: None,
            })
            .expect("create asset");
        let _group = vault
            .create_asset_group(CreateAssetGroupInput {
                title: Some("Leaf Craft Kit".to_string()),
                asset_ids: vec![grouped_member.id.clone()],
                theme_ids: vec![theme.id.clone()],
                tag_names: vec![],
            })
            .expect("create group");

        let lesson_a = vault
            .create_lesson(CreateLessonInput {
                title: "Forest Walk".to_string(),
                theme_ids: vec![theme.id.clone()],
            })
            .expect("create lesson a");
        let lesson_b = vault
            .create_lesson(CreateLessonInput {
                title: "Other Lesson".to_string(),
                theme_ids: vec![],
            })
            .expect("create lesson b");
        let prop_a = vault
            .add_prop(&lesson_a.summary.id, "Magnifying glass")
            .expect("add prop a");
        let prop_b = vault
            .add_prop(&lesson_b.summary.id, "Foreign prop")
            .expect("add prop b");

        let (server, responses) = run_session(
            vault,
            &[
                // Unknown Lesson ID
                json!({
                    "jsonrpc": "2.0",
                    "id": 1,
                    "method": "tools/call",
                    "params": {
                        "name": "update_lesson",
                        "arguments": {
                            "lesson_id": "nonexistent-lesson",
                            "title": "New Title"
                        }
                    }
                }),
                // Unknown Theme ID (with a valid title change that must NOT be applied)
                json!({
                    "jsonrpc": "2.0",
                    "id": 2,
                    "method": "tools/call",
                    "params": {
                        "name": "update_lesson",
                        "arguments": {
                            "lesson_id": lesson_a.summary.id,
                            "title": "Should Not Persist",
                            "theme_ids": ["nonexistent-theme"]
                        }
                    }
                }),
                // Unknown Asset ID
                json!({
                    "jsonrpc": "2.0",
                    "id": 3,
                    "method": "tools/call",
                    "params": {
                        "name": "update_lesson",
                        "arguments": {
                            "lesson_id": lesson_a.summary.id,
                            "link_asset_ids": ["nonexistent-asset"]
                        }
                    }
                }),
                // Unknown Asset Group ID
                json!({
                    "jsonrpc": "2.0",
                    "id": 4,
                    "method": "tools/call",
                    "params": {
                        "name": "update_lesson",
                        "arguments": {
                            "lesson_id": lesson_a.summary.id,
                            "link_group_ids": ["nonexistent-group"]
                        }
                    }
                }),
                // Linking a grouped member Asset individually (ADR-0006)
                json!({
                    "jsonrpc": "2.0",
                    "id": 5,
                    "method": "tools/call",
                    "params": {
                        "name": "update_lesson",
                        "arguments": {
                            "lesson_id": lesson_a.summary.id,
                            "title": "Should Not Persist Either",
                            "link_asset_ids": [grouped_member.id]
                        }
                    }
                }),
                // Foreign Prop ID in rename_props
                json!({
                    "jsonrpc": "2.0",
                    "id": 6,
                    "method": "tools/call",
                    "params": {
                        "name": "update_lesson",
                        "arguments": {
                            "lesson_id": lesson_a.summary.id,
                            "rename_props": [{ "prop_id": prop_b.id, "label": "Hijacked" }]
                        }
                    }
                }),
                // Foreign Prop ID in remove_prop_ids
                json!({
                    "jsonrpc": "2.0",
                    "id": 7,
                    "method": "tools/call",
                    "params": {
                        "name": "update_lesson",
                        "arguments": {
                            "lesson_id": lesson_a.summary.id,
                            "remove_prop_ids": [prop_b.id]
                        }
                    }
                }),
                // Foreign Prop ID in reorder_prop_ids
                json!({
                    "jsonrpc": "2.0",
                    "id": 8,
                    "method": "tools/call",
                    "params": {
                        "name": "update_lesson",
                        "arguments": {
                            "lesson_id": lesson_a.summary.id,
                            "reorder_prop_ids": [prop_b.id, prop_a.id]
                        }
                    }
                }),
                // Blank title
                json!({
                    "jsonrpc": "2.0",
                    "id": 9,
                    "method": "tools/call",
                    "params": {
                        "name": "update_lesson",
                        "arguments": {
                            "lesson_id": lesson_a.summary.id,
                            "title": "   "
                        }
                    }
                }),
            ],
        );

        assert_eq!(responses.len(), 9);
        for (idx, resp) in responses.iter().enumerate() {
            assert_eq!(
                resp["result"]["isError"], true,
                "expected isError=true for case {}",
                idx + 1
            );
        }
        assert!(
            responses[4]["result"]["content"][0]["text"]
                .as_str()
                .expect("err text")
                .contains("Asset Group"),
            "grouped asset rejection should mention Asset Group"
        );

        // Verify zero partial mutations on lesson_a or lesson_b
        let after_a = server
            .vault()
            .get_lesson(&lesson_a.summary.id)
            .expect("lesson a");
        assert_eq!(after_a.summary.title, "Forest Walk");
        assert_eq!(after_a.summary.theme_ids, vec![theme.id]);
        assert_eq!(after_a.props, vec![prop_a]);
        assert!(after_a.assets.is_empty());
        assert!(after_a.asset_groups.is_empty());

        let after_b = server
            .vault()
            .get_lesson(&lesson_b.summary.id)
            .expect("lesson b");
        assert_eq!(after_b.props, vec![prop_b]);
    }
}
