use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::mcp::protocol::{ToolAnnotations, ToolCallResult, ToolDefinition};
use crate::vault::{FileInboxItemsInput, Vault};

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct FileInboxItemsArgs {
    relative_paths: Vec<String>,
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    notes_markdown: Option<String>,
    #[serde(default)]
    theme_ids: Option<Vec<String>>,
    #[serde(default)]
    tag_names: Option<Vec<String>>,
    #[serde(default)]
    lesson_id: Option<String>,
    #[serde(default)]
    group_id: Option<String>,
    #[serde(default)]
    create_group_title: Option<String>,
    #[serde(default)]
    allow_unassigned: Option<bool>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct TrashInboxItemsArgs {
    relative_paths: Vec<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct TrashInboxItemsResponse {
    trashed_count: usize,
}

pub fn tool_definitions() -> Vec<ToolDefinition> {
    vec![
        ToolDefinition {
            name: "file_inbox_items".to_string(),
            description: "Atomically promote one or more validated Inbox items from vault/inbox/ into organized Vault Assets under assets/<asset_id>/<filename>, pruning now-empty parent subfolders inside vault/inbox/. Requires at least one existing Theme ID, Tag name, Lesson ID, or Asset Group unless allow_unassigned is true. Only existing Theme IDs are accepted (never creates Themes implicitly); Tags reuse existing Tags case-insensitively and create new ones when needed. Use create_group_title to bundle related files into a new Asset Group or group_id to append to an existing Asset Group (the Asset Group owns Themes and Tags per ADR-0006).".to_string(),
            input_schema: json!({
                "type": "object",
                "required": ["relative_paths"],
                "properties": {
                    "relative_paths": {
                        "type": "array",
                        "items": { "type": "string" },
                        "minItems": 1,
                        "description": "One or more Inbox item relative paths inside vault/inbox/ (e.g. 'Teachers/Weather/cloud.pdf')."
                    },
                    "title": {
                        "type": ["string", "null"],
                        "description": "Optional custom Asset title (applied when filing a single Inbox item)."
                    },
                    "notes_markdown": {
                        "type": ["string", "null"],
                        "description": "Optional Markdown notes for the Asset (applied when filing a single Inbox item)."
                    },
                    "theme_ids": {
                        "type": ["array", "null"],
                        "items": { "type": "string" },
                        "description": "Existing Theme IDs to assign (unknown Theme IDs are rejected)."
                    },
                    "tag_names": {
                        "type": ["array", "null"],
                        "items": { "type": "string" },
                        "description": "Tag names to attach (reuses existing Tags case-insensitively, creates new ones as needed)."
                    },
                    "lesson_id": {
                        "type": ["string", "null"],
                        "description": "Optional existing Lesson ID to link the filed Asset(s) or Asset Group to."
                    },
                    "group_id": {
                        "type": ["string", "null"],
                        "description": "Optional existing Asset Group ID to append the filed Asset(s) to. Mutually exclusive with create_group_title."
                    },
                    "create_group_title": {
                        "type": ["string", "null"],
                        "description": "Optional title for a new Asset Group bundling the filed Asset(s). Mutually exclusive with group_id."
                    },
                    "allow_unassigned": {
                        "type": ["boolean", "null"],
                        "description": "Set true to explicitly file into Unassigned without any Theme, Tag, Lesson, or Asset Group."
                    }
                },
                "additionalProperties": false
            }),
            annotations: ToolAnnotations::write(),
        },
        ToolDefinition {
            name: "trash_inbox_items".to_string(),
            description: "Move one or more validated Inbox items inside vault/inbox/ to macOS Trash (recoverable) and prune now-empty parent subfolders while preserving vault/inbox/. Strictly rejects any path outside vault/inbox/. Confirm with the user before trashing suspected duplicates or junk.".to_string(),
            input_schema: json!({
                "type": "object",
                "required": ["relative_paths"],
                "properties": {
                    "relative_paths": {
                        "type": "array",
                        "items": { "type": "string" },
                        "minItems": 1,
                        "description": "One or more Inbox item relative paths inside vault/inbox/ to move to macOS Trash."
                    }
                },
                "additionalProperties": false
            }),
            annotations: ToolAnnotations::destructive(),
        },
    ]
}

pub fn try_call_tool(
    vault: &mut Vault,
    name: &str,
    arguments: &Value,
) -> Option<ToolCallResult> {
    match name {
        "file_inbox_items" => Some(handle_file_inbox_items(vault, arguments)),
        "trash_inbox_items" => Some(handle_trash_inbox_items(vault, arguments)),
        _ => None,
    }
}

fn handle_trash_inbox_items(vault: &Vault, arguments: &Value) -> ToolCallResult {
    let args: TrashInboxItemsArgs = match serde_json::from_value(arguments.clone()) {
        Ok(args) => args,
        Err(err) => {
            return ToolCallResult::error(format!(
                "Invalid arguments for trash_inbox_items: {err}"
            ));
        }
    };

    if args.relative_paths.is_empty() {
        return ToolCallResult::error("Select at least one Inbox item to trash.");
    }

    match vault.trash_inbox_items(&args.relative_paths) {
        Ok(trashed_count) => ToolCallResult::json(&TrashInboxItemsResponse { trashed_count }),
        Err(err) => ToolCallResult::error(err.to_string()),
    }
}

fn handle_file_inbox_items(vault: &mut Vault, arguments: &Value) -> ToolCallResult {
    let args: FileInboxItemsArgs = match serde_json::from_value(arguments.clone()) {
        Ok(args) => args,
        Err(err) => {
            return ToolCallResult::error(format!(
                "Invalid arguments for file_inbox_items: {err}"
            ));
        }
    };

    let input = FileInboxItemsInput {
        relative_paths: args.relative_paths,
        title: args.title,
        notes_markdown: args.notes_markdown,
        theme_ids: args.theme_ids.unwrap_or_default(),
        tag_names: args.tag_names.unwrap_or_default(),
        lesson_id: args.lesson_id,
        group_id: args.group_id,
        create_group_title: args.create_group_title,
        allow_unassigned: args.allow_unassigned.unwrap_or(false),
    };

    match vault.file_inbox_items(input) {
        Ok(result) => ToolCallResult::json(&result),
        Err(err) => ToolCallResult::error(err.to_string()),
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
    fn lists_triage_tools_with_annotations_and_files_single_inbox_item_with_lesson_link_and_pruning()
    {
        let temp = TempDir::new().expect("tempdir");
        let fake_trash = Arc::new(FakeTrashAdapter::new());
        let mut vault = Vault::create(&temp.path().join("TriageVault"))
            .expect("create vault")
            .with_trash_adapter(fake_trash);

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

        let nested_dir = vault.inbox_dir().join("Teachers/Weather/Crafts");
        fs::create_dir_all(&nested_dir).expect("create nested");
        let source_file = nested_dir.join("cloud-cutout.pdf");
        fs::write(&source_file, b"%PDF-1.4 cloud cutout").expect("write inbox pdf");

        let (server, responses) = run_session(
            vault,
            &[
                json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list" }),
                json!({
                    "jsonrpc": "2.0",
                    "id": 2,
                    "method": "tools/call",
                    "params": {
                        "name": "file_inbox_items",
                        "arguments": {
                            "relative_paths": ["Teachers/Weather/Crafts/cloud-cutout.pdf"],
                            "title": "Cloud Cutout Template",
                            "notes_markdown": "Print on blue cardstock.",
                            "theme_ids": [theme.id],
                            "tag_names": ["Craft", "Worksheet"],
                            "lesson_id": lesson.summary.id
                        }
                    }
                }),
            ],
        );

        assert_eq!(responses.len(), 2);

        // Verify tools/list exposes both tools with required MCP annotations
        let tools = responses[0]["result"]["tools"]
            .as_array()
            .expect("tools array");
        let file_tool = tools
            .iter()
            .find(|t| t["name"] == "file_inbox_items")
            .expect("file_inbox_items tool listed");
        assert_eq!(file_tool["annotations"]["readOnlyHint"], false);
        assert_eq!(file_tool["annotations"]["destructiveHint"], false);

        let trash_tool = tools
            .iter()
            .find(|t| t["name"] == "trash_inbox_items")
            .expect("trash_inbox_items tool listed");
        assert_eq!(trash_tool["annotations"]["readOnlyHint"], false);
        assert_eq!(trash_tool["annotations"]["destructiveHint"], true);

        // Verify file_inbox_items result
        assert_eq!(responses[1]["result"]["isError"], false);
        let payload_text = responses[1]["result"]["content"][0]["text"]
            .as_str()
            .expect("result text");
        let payload: Value = serde_json::from_str(payload_text).expect("valid json");
        let assets = payload["assets"].as_array().expect("assets array");
        assert_eq!(assets.len(), 1);
        assert!(payload["createdGroup"].is_null());

        let asset = &assets[0];
        let asset_id = asset["id"].as_str().expect("asset id");
        assert_eq!(asset["title"], "Cloud Cutout Template");
        assert_eq!(asset["notesMarkdown"], "Print on blue cardstock.");
        assert_eq!(asset["filename"], "cloud-cutout.pdf");
        assert_eq!(
            asset["relativePath"],
            format!("assets/{asset_id}/cloud-cutout.pdf")
        );
        assert_eq!(asset["themeIds"], json!([theme.id]));
        assert_eq!(asset["lessonIds"], json!([lesson.summary.id]));
        let tag_names: Vec<&str> = asset["tags"]
            .as_array()
            .expect("tags")
            .iter()
            .map(|t| t["name"].as_str().expect("tag name"))
            .collect();
        assert_eq!(tag_names, vec!["Craft", "Worksheet"]);

        // Verify file relocated on disk, empty parent subfolders pruned, vault/inbox/ preserved
        let vault = server.vault();
        let moved_path = vault.root().join(format!("assets/{asset_id}/cloud-cutout.pdf"));
        assert_eq!(fs::read(&moved_path).expect("read moved"), b"%PDF-1.4 cloud cutout");
        assert!(!source_file.exists());
        assert!(!vault.inbox_dir().join("Teachers").exists());
        assert!(vault.inbox_dir().is_dir());
        assert!(vault.scan_inbox().expect("scan inbox").is_empty());
    }

    #[test]
    fn files_batch_into_new_and_existing_asset_groups_and_supports_allow_unassigned() {
        let temp = TempDir::new().expect("tempdir");
        let mut vault = Vault::create(&temp.path().join("BatchGroupVault")).expect("create vault");

        let weather = vault
            .create_theme(CreateThemeInput {
                name: "Weather & Seasons".to_string(),
                icon: "cloud".to_string(),
                color: "#38bdf8".to_string(),
            })
            .expect("create weather theme");
        let autumn = vault
            .create_theme(CreateThemeInput {
                name: "Autumn".to_string(),
                icon: "leaf".to_string(),
                color: "#f59e0b".to_string(),
            })
            .expect("create autumn theme");
        let lesson = vault
            .create_lesson(CreateLessonInput {
                title: "Stormy Craft".to_string(),
                theme_ids: vec![weather.id.clone()],
            })
            .expect("create lesson");

        let batch_dir = vault.inbox_dir().join("Incoming/WeatherKit");
        fs::create_dir_all(&batch_dir).expect("create batch dir");
        fs::write(batch_dir.join("part-1.pdf"), b"%PDF-1.4 part 1").expect("write part 1");
        fs::write(batch_dir.join("part-2.png"), b"png-part-2").expect("write part 2");
        fs::write(batch_dir.join("part-3.png"), b"png-part-3").expect("write part 3");
        fs::write(vault.inbox_dir().join("loose-note.txt"), b"loose text").expect("write loose");

        // 1. Batch file two items into a new Asset Group linked to the Lesson
        let (mut server, responses) = run_session(
            vault,
            &[json!({
                "jsonrpc": "2.0",
                "id": 1,
                "method": "tools/call",
                "params": {
                    "name": "file_inbox_items",
                    "arguments": {
                        "relative_paths": [
                            "Incoming/WeatherKit/part-1.pdf",
                            "Incoming/WeatherKit/part-2.png"
                        ],
                        "theme_ids": [weather.id],
                        "tag_names": ["Craft"],
                        "lesson_id": lesson.summary.id,
                        "create_group_title": "Weather Craft Kit"
                    }
                }
            })],
        );

        assert_eq!(responses[0]["result"]["isError"], false);
        let first_payload: Value = serde_json::from_str(
            responses[0]["result"]["content"][0]["text"]
                .as_str()
                .expect("text"),
        )
        .expect("json");
        let created_group = &first_payload["createdGroup"];
        let group_id = created_group["id"].as_str().expect("group id").to_string();
        assert_eq!(created_group["title"], "Weather Craft Kit");
        assert_eq!(created_group["themeIds"], json!([weather.id]));
        assert_eq!(created_group["lessonIds"], json!([lesson.summary.id]));
        let group_tag_names: Vec<&str> = created_group["tags"]
            .as_array()
            .expect("group tags")
            .iter()
            .map(|t| t["name"].as_str().expect("tag"))
            .collect();
        assert_eq!(group_tag_names, vec!["Craft"]);

        let batch_assets = first_payload["assets"].as_array().expect("batch assets");
        assert_eq!(batch_assets.len(), 2);
        for asset in batch_assets {
            assert_eq!(asset["groupId"], group_id);
            // ADR-0006: grouped members do not carry member-level Themes/Tags
            assert_eq!(asset["themeIds"], json!([]));
            assert_eq!(asset["tags"], json!([]));
        }

        // 2. Append a third item to the existing Asset Group and file a loose item with allow_unassigned
        let mut follow_up_input = String::new();
        for msg in [
            json!({
                "jsonrpc": "2.0",
                "id": 2,
                "method": "tools/call",
                "params": {
                    "name": "file_inbox_items",
                    "arguments": {
                        "relative_paths": ["Incoming/WeatherKit/part-3.png"],
                        "theme_ids": [autumn.id],
                        "tag_names": ["IgnoredMemberTag"],
                        "group_id": group_id
                    }
                }
            }),
            json!({
                "jsonrpc": "2.0",
                "id": 3,
                "method": "tools/call",
                "params": {
                    "name": "file_inbox_items",
                    "arguments": {
                        "relative_paths": ["loose-note.txt"],
                        "allow_unassigned": true
                    }
                }
            }),
        ] {
            follow_up_input.push_str(&serde_json::to_string(&msg).expect("serialize"));
            follow_up_input.push('\n');
        }
        let mut follow_up_output = Vec::new();
        server
            .serve(Cursor::new(follow_up_input.as_bytes()), &mut follow_up_output)
            .expect("serve follow-up");
        let follow_up_responses: Vec<Value> = String::from_utf8(follow_up_output)
            .expect("utf8")
            .lines()
            .filter(|l| !l.trim().is_empty())
            .map(|l| serde_json::from_str(l).expect("json"))
            .collect();

        assert_eq!(follow_up_responses.len(), 2);
        assert_eq!(follow_up_responses[0]["result"]["isError"], false);
        let append_payload: Value = serde_json::from_str(
            follow_up_responses[0]["result"]["content"][0]["text"]
                .as_str()
                .expect("text"),
        )
        .expect("json");
        assert!(append_payload["createdGroup"].is_null());
        assert_eq!(append_payload["assets"][0]["groupId"], group_id);
        assert_eq!(append_payload["assets"][0]["themeIds"], json!([]));
        assert_eq!(append_payload["assets"][0]["tags"], json!([]));

        let reloaded_group = server
            .vault()
            .get_asset_group(&group_id)
            .expect("reload group");
        assert_eq!(reloaded_group.assets.len(), 3);
        assert_eq!(reloaded_group.theme_ids, vec![weather.id]);
        assert_eq!(
            reloaded_group
                .tags
                .iter()
                .map(|t| t.name.as_str())
                .collect::<Vec<_>>(),
            vec!["Craft"]
        );

        assert_eq!(follow_up_responses[1]["result"]["isError"], false);
        let unassigned_payload: Value = serde_json::from_str(
            follow_up_responses[1]["result"]["content"][0]["text"]
                .as_str()
                .expect("text"),
        )
        .expect("json");
        assert_eq!(unassigned_payload["assets"][0]["title"], "loose-note");
        assert_eq!(unassigned_payload["assets"][0]["themeIds"], json!([]));
        assert_eq!(unassigned_payload["assets"][0]["tags"], json!([]));

        // Empty Incoming/WeatherKit/ pruned, vault/inbox/ preserved
        assert!(!server.vault().inbox_dir().join("Incoming").exists());
        assert!(server.vault().inbox_dir().is_dir());
        assert!(server.vault().scan_inbox().expect("scan").is_empty());
    }

    #[test]
    fn file_inbox_items_rejects_invalid_inputs_and_rolls_back_on_sqlite_error() {
        let temp = TempDir::new().expect("tempdir");
        let vault = Vault::create(&temp.path().join("ValidationVault")).expect("create vault");

        let sub = vault.inbox_dir().join("Pending");
        fs::create_dir_all(&sub).expect("create pending");
        let pending_file = sub.join("worksheet.pdf");
        fs::write(&pending_file, b"%PDF-1.4 worksheet").expect("write worksheet");

        let (mut server, responses) = run_session(
            vault,
            &[
                // 1. Empty classification when allow_unassigned is omitted/false
                json!({
                    "jsonrpc": "2.0",
                    "id": 1,
                    "method": "tools/call",
                    "params": {
                        "name": "file_inbox_items",
                        "arguments": {
                            "relative_paths": ["Pending/worksheet.pdf"]
                        }
                    }
                }),
                // 2. Unknown Theme ID (must not create a Theme)
                json!({
                    "jsonrpc": "2.0",
                    "id": 2,
                    "method": "tools/call",
                    "params": {
                        "name": "file_inbox_items",
                        "arguments": {
                            "relative_paths": ["Pending/worksheet.pdf"],
                            "theme_ids": ["nonexistent-theme-id"]
                        }
                    }
                }),
                // 3. Unknown Lesson ID
                json!({
                    "jsonrpc": "2.0",
                    "id": 3,
                    "method": "tools/call",
                    "params": {
                        "name": "file_inbox_items",
                        "arguments": {
                            "relative_paths": ["Pending/worksheet.pdf"],
                            "lesson_id": "nonexistent-lesson-id"
                        }
                    }
                }),
                // 4. Unknown Asset Group ID
                json!({
                    "jsonrpc": "2.0",
                    "id": 4,
                    "method": "tools/call",
                    "params": {
                        "name": "file_inbox_items",
                        "arguments": {
                            "relative_paths": ["Pending/worksheet.pdf"],
                            "group_id": "nonexistent-group-id"
                        }
                    }
                }),
                // 5. Path traversal rejected
                json!({
                    "jsonrpc": "2.0",
                    "id": 5,
                    "method": "tools/call",
                    "params": {
                        "name": "file_inbox_items",
                        "arguments": {
                            "relative_paths": ["../vault.db"],
                            "allow_unassigned": true
                        }
                    }
                }),
                // 6. Missing file rejected
                json!({
                    "jsonrpc": "2.0",
                    "id": 6,
                    "method": "tools/call",
                    "params": {
                        "name": "file_inbox_items",
                        "arguments": {
                            "relative_paths": ["Pending/missing.pdf"],
                            "allow_unassigned": true
                        }
                    }
                }),
                // 7. Empty relative_paths rejected
                json!({
                    "jsonrpc": "2.0",
                    "id": 7,
                    "method": "tools/call",
                    "params": {
                        "name": "file_inbox_items",
                        "arguments": {
                            "relative_paths": [],
                            "allow_unassigned": true
                        }
                    }
                }),
            ],
        );

        assert_eq!(responses.len(), 7);
        for (idx, resp) in responses.iter().enumerate() {
            assert_eq!(
                resp["result"]["isError"], true,
                "case {} must return MCP isError=true, got: {resp}",
                idx + 1
            );
        }

        // File untouched in inbox and no Themes or Assets created
        assert!(pending_file.is_file());
        assert!(server.vault().list_themes().expect("themes").is_empty());

        // 8. Simulate SQLite error during INSERT into assets -> relocated file must roll back cleanly
        let ext_conn = rusqlite::Connection::open(server.vault().root().join("vault.db"))
            .expect("open vault.db");
        ext_conn
            .execute_batch(
                "CREATE TRIGGER fail_mcp_asset_insert BEFORE INSERT ON assets
                 BEGIN
                     SELECT RAISE(ABORT, 'simulated sqlite failure');
                 END;",
            )
            .expect("create trigger");
        drop(ext_conn);

        let rollback_resp = server
            .handle_line(
                &json!({
                    "jsonrpc": "2.0",
                    "id": 8,
                    "method": "tools/call",
                    "params": {
                        "name": "file_inbox_items",
                        "arguments": {
                            "relative_paths": ["Pending/worksheet.pdf"],
                            "allow_unassigned": true
                        }
                    }
                })
                .to_string(),
            )
            .expect("response");
        let rollback_val = serde_json::to_value(rollback_resp).expect("to value");
        assert_eq!(rollback_val["result"]["isError"], true);
        assert_eq!(
            fs::read(&pending_file).expect("restored file"),
            b"%PDF-1.4 worksheet"
        );
        let asset_dirs: Vec<_> = fs::read_dir(server.vault().root().join("assets"))
            .expect("read assets dir")
            .collect();
        assert!(
            asset_dirs.is_empty(),
            "rollback must not leave orphan asset directories"
        );
    }

    #[test]
    fn trash_inbox_items_moves_validated_files_to_trash_prunes_empty_subfolders_and_rejects_escapes()
    {
        let temp = TempDir::new().expect("tempdir");
        let fake_trash = Arc::new(FakeTrashAdapter::new());
        let vault = Vault::create(&temp.path().join("TrashMcpVault"))
            .expect("create vault")
            .with_trash_adapter(fake_trash.clone());

        let nested_a = vault.inbox_dir().join("Old/2023/Duplicates");
        fs::create_dir_all(&nested_a).expect("create nested a");
        let file_a = nested_a.join("dup-1.pdf");
        fs::write(&file_a, b"%PDF-1.4 dup 1").expect("write dup 1");
        let canon_a = fs::canonicalize(&file_a).expect("canon a");

        let file_b = vault.inbox_dir().join("junk-screenshot.png");
        fs::write(&file_b, b"png-junk").expect("write junk");
        let canon_b = fs::canonicalize(&file_b).expect("canon b");

        let keep_file = vault.inbox_dir().join("keep.txt");
        fs::write(&keep_file, b"keep me").expect("write keep");

        let outside_file = temp.path().join("outside.txt");
        fs::write(&outside_file, b"do not touch").expect("write outside");

        let (server, responses) = run_session(
            vault,
            &[
                // 1. Empty relative_paths rejected
                json!({
                    "jsonrpc": "2.0",
                    "id": 1,
                    "method": "tools/call",
                    "params": {
                        "name": "trash_inbox_items",
                        "arguments": { "relative_paths": [] }
                    }
                }),
                // 2. Path traversal outside vault/inbox/ rejected
                json!({
                    "jsonrpc": "2.0",
                    "id": 2,
                    "method": "tools/call",
                    "params": {
                        "name": "trash_inbox_items",
                        "arguments": { "relative_paths": ["../vault.db"] }
                    }
                }),
                // 3. Absolute path outside vault/inbox/ rejected
                json!({
                    "jsonrpc": "2.0",
                    "id": 3,
                    "method": "tools/call",
                    "params": {
                        "name": "trash_inbox_items",
                        "arguments": { "relative_paths": [outside_file.to_string_lossy()] }
                    }
                }),
                // 4. Missing file rejected (and must not trash valid sibling in same call)
                json!({
                    "jsonrpc": "2.0",
                    "id": 4,
                    "method": "tools/call",
                    "params": {
                        "name": "trash_inbox_items",
                        "arguments": { "relative_paths": ["Old/2023/Duplicates/dup-1.pdf", "missing.pdf"] }
                    }
                }),
                // 5. Valid batch trash succeeds, invokes TrashAdapter, prunes empty ancestors
                json!({
                    "jsonrpc": "2.0",
                    "id": 5,
                    "method": "tools/call",
                    "params": {
                        "name": "trash_inbox_items",
                        "arguments": {
                            "relative_paths": [
                                "Old/2023/Duplicates/dup-1.pdf",
                                "junk-screenshot.png"
                            ]
                        }
                    }
                }),
            ],
        );

        assert_eq!(responses.len(), 5);
        for idx in 0..4 {
            assert_eq!(
                responses[idx]["result"]["isError"], true,
                "invalid trash case {} must fail, got: {}",
                idx + 1,
                responses[idx]
            );
        }

        assert_eq!(responses[4]["result"]["isError"], false);
        let payload: Value = serde_json::from_str(
            responses[4]["result"]["content"][0]["text"]
                .as_str()
                .expect("text"),
        )
        .expect("json");
        assert_eq!(payload["trashedCount"], 2);

        // Verify FakeTrashAdapter received only the two validated inbox files
        assert_eq!(fake_trash.trashed_paths(), vec![canon_a, canon_b]);
        assert!(!file_a.exists());
        assert!(!file_b.exists());
        assert!(!server.vault().inbox_dir().join("Old").exists());
        assert!(server.vault().inbox_dir().is_dir());
        assert!(keep_file.is_file());
        assert!(outside_file.is_file());
    }

    #[test]
    fn file_inbox_items_rejects_unknown_theme_id_even_when_group_id_is_provided() {
        let temp = TempDir::new().expect("tempdir");
        let mut vault = Vault::create(&temp.path().join("GroupThemeCheckVault")).expect("create");
        let group = vault
            .create_asset_group(crate::vault::CreateAssetGroupInput {
                title: Some("Existing Pack".to_string()),
                ..Default::default()
            })
            .expect("create asset group");
        let inbox_file = vault.inbox_dir().join("sheet.pdf");
        fs::write(&inbox_file, b"%PDF-1.4 sheet").expect("write inbox file");

        let (server, responses) = run_session(
            vault,
            &[json!({
                "jsonrpc": "2.0",
                "id": 1,
                "method": "tools/call",
                "params": {
                    "name": "file_inbox_items",
                    "arguments": {
                        "relative_paths": ["sheet.pdf"],
                        "group_id": group.id,
                        "theme_ids": ["nonexistent-theme-id"]
                    }
                }
            })],
        );

        assert_eq!(responses[0]["result"]["isError"], true);
        assert!(inbox_file.is_file(), "inbox file must remain untouched");
        assert!(
            server
                .vault()
                .list_assets(crate::vault::ListAssetsInput::default())
                .expect("list assets")
                .is_empty(),
            "no asset should be created"
        );
    }
}
