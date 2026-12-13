use serde::Deserialize;
use serde_json::{json, Value};

use crate::mcp::protocol::{ToolAnnotations, ToolCallResult, ToolDefinition};
use crate::vault::{CreateThemeInput, UpdateThemeInput, Vault};

#[derive(Debug, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
struct CreateThemeArgs {
    name: String,
    #[serde(default)]
    icon: Option<String>,
    #[serde(default)]
    color: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
struct UpdateThemeArgs {
    theme_id: String,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    icon: Option<String>,
    #[serde(default)]
    color: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
struct RenameTagArgs {
    tag_id: String,
    new_name: String,
}

pub fn tool_definitions() -> Vec<ToolDefinition> {
    vec![
        ToolDefinition {
            name: "create_theme".to_string(),
            description: "Explicitly create a new curriculum Theme in the Vault. Check existing Themes via get_vault_overview first to avoid duplicates; save and triage tools never create Themes implicitly.".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "name": {
                        "type": "string",
                        "description": "Display name of the new Theme (non-empty)."
                    },
                    "icon": {
                        "type": "string",
                        "description": "Optional icon identifier (defaults to 'folder')."
                    },
                    "color": {
                        "type": "string",
                        "description": "Optional color identifier (defaults to 'blue')."
                    }
                },
                "required": ["name"],
                "additionalProperties": false
            }),
            annotations: ToolAnnotations::write(),
        },
        ToolDefinition {
            name: "update_theme".to_string(),
            description: "Update an existing Theme's name, icon, or color. Omitted optional fields preserve their current values.".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "theme_id": {
                        "type": "string",
                        "description": "ID of the Theme to update."
                    },
                    "name": {
                        "type": "string",
                        "description": "Optional new Theme name."
                    },
                    "icon": {
                        "type": "string",
                        "description": "Optional new icon identifier."
                    },
                    "color": {
                        "type": "string",
                        "description": "Optional new color identifier."
                    }
                },
                "required": ["theme_id"],
                "additionalProperties": false
            }),
            annotations: ToolAnnotations::write(),
        },
        ToolDefinition {
            name: "rename_tag".to_string(),
            description: "Rename an existing Tag across the entire Vault (updating all Lessons, Assets, and Asset Groups that use it).".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "tag_id": {
                        "type": "string",
                        "description": "ID of the existing Tag to rename."
                    },
                    "new_name": {
                        "type": "string",
                        "description": "New non-empty Tag name (must not collide case-insensitively with another Tag)."
                    }
                },
                "required": ["tag_id", "new_name"],
                "additionalProperties": false
            }),
            annotations: ToolAnnotations::write(),
        },
    ]
}

pub fn call_tool(vault: &mut Vault, name: &str, arguments: Value) -> Option<ToolCallResult> {
    match name {
        "create_theme" => Some(handle_create_theme(vault, arguments)),
        "update_theme" => Some(handle_update_theme(vault, arguments)),
        "rename_tag" => Some(handle_rename_tag(vault, arguments)),
        _ => None,
    }
}

fn handle_create_theme(vault: &Vault, arguments: Value) -> ToolCallResult {
    let args: CreateThemeArgs = match serde_json::from_value(arguments) {
        Ok(args) => args,
        Err(err) => return ToolCallResult::error(format!("Invalid create_theme arguments: {err}")),
    };

    match vault.create_theme(CreateThemeInput {
        name: args.name,
        icon: args.icon.unwrap_or_default(),
        color: args.color.unwrap_or_default(),
    }) {
        Ok(theme) => ToolCallResult::json(&theme),
        Err(err) => ToolCallResult::error(err.to_string()),
    }
}

fn handle_update_theme(vault: &Vault, arguments: Value) -> ToolCallResult {
    let args: UpdateThemeArgs = match serde_json::from_value(arguments) {
        Ok(args) => args,
        Err(err) => return ToolCallResult::error(format!("Invalid update_theme arguments: {err}")),
    };

    let resolved_name = match args.name {
        Some(name) => name,
        None => {
            let themes = match vault.list_themes() {
                Ok(themes) => themes,
                Err(err) => return ToolCallResult::error(err.to_string()),
            };
            match themes.into_iter().find(|t| t.id == args.theme_id) {
                Some(existing) => existing.name,
                None => {
                    return ToolCallResult::error(format!("Theme not found: {}", args.theme_id));
                }
            }
        }
    };

    match vault.update_theme(UpdateThemeInput {
        id: args.theme_id,
        name: resolved_name,
        icon: args.icon,
        color: args.color,
    }) {
        Ok(theme) => ToolCallResult::json(&theme),
        Err(err) => ToolCallResult::error(err.to_string()),
    }
}

fn handle_rename_tag(vault: &mut Vault, arguments: Value) -> ToolCallResult {
    let args: RenameTagArgs = match serde_json::from_value(arguments) {
        Ok(args) => args,
        Err(err) => return ToolCallResult::error(format!("Invalid rename_tag arguments: {err}")),
    };

    match vault.rename_tag(&args.tag_id, &args.new_name) {
        Ok(tag) => ToolCallResult::json(&tag),
        Err(err) => ToolCallResult::error(err.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use serde_json::{json, Value};
    use tempfile::TempDir;

    use crate::mcp::McpServer;
    use crate::vault::{CreateLessonInput, Vault};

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
    fn mcp_taxonomy_tools_create_update_themes_and_rename_tags_with_errors() {
        let dir = TempDir::new().expect("tempdir");
        let mut vault = Vault::create(&dir.path().join("TaxonomyMcpVault")).expect("create vault");
        let lesson = vault
            .create_lesson(CreateLessonInput {
                title: "Raindrop Song".to_string(),
                theme_ids: vec![],
            })
            .expect("create lesson");
        let l1 = vault
            .attach_tag_to_lesson(&lesson.summary.id, "songs")
            .expect("attach songs");
        let songs_id = l1.summary.tags[0].id.clone();
        vault
            .attach_tag_to_lesson(&lesson.summary.id, "Craft")
            .expect("attach craft");

        let mut server = McpServer::new(vault);

        // tools/list includes taxonomy write tools and excludes delete_theme
        let list_resp = call_mcp(&mut server, "tools/list", json!({}));
        let tools = list_resp["result"]["tools"].as_array().expect("tools array");
        for name in ["create_theme", "update_theme", "rename_tag"] {
            let def = tools
                .iter()
                .find(|t| t["name"] == name)
                .unwrap_or_else(|| panic!("missing tool {name}"));
            assert_eq!(def["annotations"]["readOnlyHint"], false);
            assert_eq!(def["annotations"]["destructiveHint"], false);
        }
        assert!(!tools.iter().any(|t| t["name"] == "delete_theme"));

        // create_theme
        let created_resp = call_mcp(
            &mut server,
            "tools/call",
            json!({
                "name": "create_theme",
                "arguments": {
                    "name": "Weather",
                    "icon": "sun",
                    "color": "sky"
                }
            }),
        );
        let created = parse_tool_json(&created_resp);
        let theme_id = created["id"].as_str().expect("theme id").to_string();
        assert_eq!(created["name"], "Weather");
        assert_eq!(created["icon"], "sun");
        assert_eq!(created["color"], "sky");

        // update_theme (partial color-only update preserves name and icon)
        let color_resp = call_mcp(
            &mut server,
            "tools/call",
            json!({
                "name": "update_theme",
                "arguments": {
                    "theme_id": theme_id,
                    "color": "teal"
                }
            }),
        );
        let color_updated = parse_tool_json(&color_resp);
        assert_eq!(color_updated["name"], "Weather");
        assert_eq!(color_updated["icon"], "sun");
        assert_eq!(color_updated["color"], "teal");

        // update_theme (name + icon)
        let renamed_theme_resp = call_mcp(
            &mut server,
            "tools/call",
            json!({
                "name": "update_theme",
                "arguments": {
                    "theme_id": theme_id,
                    "name": "Weather & Seasons",
                    "icon": "cloud-rain"
                }
            }),
        );
        let renamed_theme = parse_tool_json(&renamed_theme_resp);
        assert_eq!(renamed_theme["name"], "Weather & Seasons");
        assert_eq!(renamed_theme["icon"], "cloud-rain");
        assert_eq!(renamed_theme["color"], "teal");

        // update_theme unknown ID -> structured isError: true
        let missing_theme_resp = call_mcp(
            &mut server,
            "tools/call",
            json!({
                "name": "update_theme",
                "arguments": {
                    "theme_id": "missing-theme",
                    "name": "Nope"
                }
            }),
        );
        assert_eq!(missing_theme_resp["result"]["isError"], true);

        // rename_tag succeeds
        let rename_tag_resp = call_mcp(
            &mut server,
            "tools/call",
            json!({
                "name": "rename_tag",
                "arguments": {
                    "tag_id": songs_id,
                    "new_name": "Circle Songs"
                }
            }),
        );
        let renamed_tag = parse_tool_json(&rename_tag_resp);
        assert_eq!(renamed_tag["id"], songs_id);
        assert_eq!(renamed_tag["name"], "Circle Songs");

        // rename_tag collision with Craft -> isError: true
        let collision_resp = call_mcp(
            &mut server,
            "tools/call",
            json!({
                "name": "rename_tag",
                "arguments": {
                    "tag_id": songs_id,
                    "new_name": "craft"
                }
            }),
        );
        assert_eq!(collision_resp["result"]["isError"], true);
    }

    #[test]
    fn taxonomy_tools_reject_unknown_fields_and_update_theme_propagates_sqlite_errors() {
        let dir = TempDir::new().expect("temp dir");
        let vault = Vault::create(&dir.path().join("TaxonomyStrictVault")).expect("create vault");
        let mut server = McpServer::new(vault);

        // Undocumented `id` alias and unknown fields must be rejected
        for (tool, args) in [
            (
                "create_theme",
                json!({ "name": "Space", "extra": true }),
            ),
            (
                "update_theme",
                json!({ "id": "t1", "color": "blue" }),
            ),
            (
                "update_theme",
                json!({ "theme_id": "t1", "unknown_field": 123 }),
            ),
            (
                "rename_tag",
                json!({ "tag_id": "tag-1", "new_name": "New", "extra": "no" }),
            ),
            (
                "get_vault_overview",
                json!({ "unexpected": true }),
            ),
        ] {
            let resp = call_mcp(
                &mut server,
                "tools/call",
                json!({ "name": tool, "arguments": args }),
            );
            assert_eq!(
                resp["result"]["isError"], true,
                "expected {tool} with {args} to fail"
            );
        }

        // Dropping the themes table triggers a real SQLite error during update_theme's list_themes lookup
        let raw_conn =
            rusqlite::Connection::open(server.vault().root().join("vault.db")).expect("open db");
        raw_conn
            .execute_batch("PRAGMA foreign_keys = OFF; DROP TABLE themes;")
            .expect("drop themes table");

        let db_err_resp = call_mcp(
            &mut server,
            "tools/call",
            json!({
                "name": "update_theme",
                "arguments": {
                    "theme_id": "any-id",
                    "color": "red"
                }
            }),
        );
        assert_eq!(db_err_resp["result"]["isError"], true);
        let msg = db_err_resp["result"]["content"][0]["text"]
            .as_str()
            .expect("error text");
        assert!(
            !msg.contains("Theme not found"),
            "SQLite error must not be masked as Theme not found, got: {msg}"
        );
    }
}
