use serde_json::Value;

use crate::mcp::protocol::{
    GetPromptResult, JsonRpcError, PromptArgument, PromptContent, PromptDefinition, PromptMessage,
};
use crate::vault::Vault;

pub const TRIAGE_INBOX_PROMPT: &str = "triage-inbox";
pub const SAVE_TO_VAULT_PROMPT: &str = "save-to-vault";

pub fn list_prompts() -> Vec<PromptDefinition> {
    vec![
        PromptDefinition {
            name: TRIAGE_INBOX_PROMPT.to_string(),
            description: "Autonomously triage waiting Inbox files using the Vault's existing Themes and Tags: inspect ambiguous files before guessing, auto-file high-confidence items (grouping multi-part sets into an Asset Group), leave ambiguous/unmatched items in Inbox without inventing Themes, and ask before trashing suspected junk.".to_string(),
            arguments: vec![PromptArgument {
                name: "focus".to_string(),
                description: "Optional subfolder, topic, or subset of Inbox items to focus on."
                    .to_string(),
                required: false,
            }],
        },
        PromptDefinition {
            name: SAVE_TO_VAULT_PROMPT.to_string(),
            description: "Save a local file, AI-generated material, text-only Asset, or Lesson (with Props) into the Vault after inspecting existing Themes and Tags and choosing the right save tool.".to_string(),
            arguments: vec![PromptArgument {
                name: "item_description".to_string(),
                description: "Optional short description of what you want to save into the Vault."
                    .to_string(),
                required: false,
            }],
        },
    ]
}

fn optional_string_arg(arguments: &Option<Value>, key: &str) -> Result<Option<String>, JsonRpcError> {
    let Some(args) = arguments else {
        return Ok(None);
    };
    if args.is_null() {
        return Ok(None);
    }
    let Some(map) = args.as_object() else {
        return Err(JsonRpcError::invalid_params(
            "prompts/get 'arguments' must be a JSON object",
        ));
    };
    match map.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(value)) => {
            let trimmed = value.trim();
            if trimmed.is_empty() {
                Ok(None)
            } else {
                Ok(Some(trimmed.to_string()))
            }
        }
        Some(_) => Err(JsonRpcError::invalid_params(format!(
            "Prompt argument '{key}' must be a string"
        ))),
    }
}

pub fn get_prompt(
    vault: &Vault,
    name: &str,
    arguments: Option<Value>,
) -> Result<GetPromptResult, JsonRpcError> {
    let vault_name = vault
        .info()
        .map(|info| info.name)
        .unwrap_or_else(|_| "active Vault".to_string());

    match name {
        TRIAGE_INBOX_PROMPT => {
            let focus = optional_string_arg(&arguments, "focus")?;
            let focus_line = focus
                .map(|f| format!("\nFocus area requested by the teacher: {f}\n"))
                .unwrap_or_default();

            let text = format!(
                "Triage the Inbox for the Vault \"{vault_name}\" following these exact rules:\n\
{focus_line}\n\
1. Read `vault://overview` (or call `get_vault_overview`) first to see all existing Themes (IDs and names) and Tags.\n\
2. Call `list_inbox` to inspect every waiting Inbox item (relative paths, subfolders, filenames, kinds, and sizes).\n\
3. Before guessing the topic of any ambiguous or vaguely named file (such as `IMG_4821.jpg`, `scan003.pdf`, or `handout.docx`), call `inspect_item` with its `relative_path` (set `include_preview: true` when visual inspection helps).\n\
4. Auto-file high-confidence items immediately with `file_inbox_items`:\n\
   - Use only existing Theme IDs returned by `get_vault_overview`.\n\
   - Reuse existing Tags case-insensitively first; introduce a new Tag only when genuinely helpful.\n\
   - Bundle obvious multi-part sets (such as a craft template, instructions, and example photo) into an Asset Group using `create_group_title` (or append to an existing group with `group_id`).\n\
5. Leave ambiguous or unmatched-topic items untouched in the Inbox. Never invent duplicate Themes or call `create_theme` speculatively during autonomous triage—if a new Theme seems warranted, leave those items in the Inbox and ask the teacher first.\n\
6. Never call `trash_inbox_items` without asking the teacher for explicit confirmation first. Clearly list any suspected duplicates or junk files so the teacher can approve moving them to macOS Trash.\n\
7. End with a concise summary of: (a) filed Assets and Asset Groups with their Themes and Tags, (b) items left in the Inbox and why, and (c) suspected junk awaiting confirmation."
            );

            Ok(GetPromptResult {
                description: "Workflow prompt for autonomously triaging the Vault Inbox."
                    .to_string(),
                messages: vec![PromptMessage {
                    role: "user".to_string(),
                    content: PromptContent::Text { text },
                }],
            })
        }
        SAVE_TO_VAULT_PROMPT => {
            let item_description = optional_string_arg(&arguments, "item_description")?;
            let item_line = item_description
                .map(|desc| format!("\nItem to save: {desc}\n"))
                .unwrap_or_default();

            let text = format!(
                "Save teaching material into the Vault \"{vault_name}\" following these steps:\n\
{item_line}\n\
1. Read `vault://overview` (or call `get_vault_overview`) first to inspect existing Themes and Tags. Call `search_vault` if helpful to avoid duplicates or find an existing Lesson or Asset Group to link to.\n\
2. Respect the Vault taxonomy: use only existing Theme IDs (never silently invent duplicate Themes; call `create_theme` only if the teacher explicitly asks for a new Theme), and reuse existing Tags case-insensitively before creating new Tags.\n\
3. Choose the right save tool for what is being saved:\n\
   - Local file(s) already on disk: use `import_files_to_vault` to copy them directly as organized Assets (with optional `create_group_title`, `group_id`, or `lesson_id`), or `add_to_inbox` to stage them in the Inbox for later review. Both are strictly copy-only.\n\
   - AI-generated file content (worksheet, HTML handout, SVG cutout, Markdown file, or binary bytes): use `save_generated_file_asset` with `filename` and `text_content` or `base64_content`.\n\
   - Text-only note, song lyrics, or activity idea: use `create_text_asset`.\n\
   - Full teaching plan with learning aims, Props, and linked Assets or Asset Groups: use `create_lesson` (or `update_lesson` to refine an existing Lesson). Use `manage_asset_group` or `update_asset` when grouping or organizing Assets.\n\
4. Summarize what was saved, including its title, entity type (Asset, Asset Group, Lesson, or Inbox intake), assigned Themes and Tags, and any Props or linked items."
            );

            Ok(GetPromptResult {
                description:
                    "Workflow prompt for saving files, generated materials, text Assets, or Lessons into the Vault."
                        .to_string(),
                messages: vec![PromptMessage {
                    role: "user".to_string(),
                    content: PromptContent::Text { text },
                }],
            })
        }
        _ => Err(JsonRpcError::invalid_params(format!(
            "Unknown prompt: {name}"
        ))),
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;
    use std::io::Cursor;

    use serde_json::{json, Value};
    use tempfile::TempDir;

    use crate::mcp::tools::list_tools;
    use crate::mcp::McpServer;
    use crate::vault::Vault;

    fn run_mcp(vault: Vault, requests: &[Value]) -> Vec<Value> {
        let mut input = String::new();
        for req in requests {
            input.push_str(&serde_json::to_string(req).expect("serialize request"));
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

    #[test]
    fn prompts_list_exposes_triage_inbox_and_save_to_vault() {
        let temp = TempDir::new().expect("tempdir");
        let vault = Vault::create(&temp.path().join("PromptVault")).expect("create vault");

        let responses = run_mcp(
            vault,
            &[json!({
                "jsonrpc": "2.0",
                "id": 1,
                "method": "prompts/list"
            })],
        );

        let prompts = responses[0]["result"]["prompts"]
            .as_array()
            .expect("prompts array");
        let names: Vec<&str> = prompts
            .iter()
            .map(|p| p["name"].as_str().expect("prompt name"))
            .collect();

        assert_eq!(names, vec!["triage-inbox", "save-to-vault"]);
        for prompt in prompts {
            assert!(
                !prompt["description"].as_str().unwrap_or("").trim().is_empty(),
                "prompt description must be non-empty"
            );
        }
    }

    #[test]
    fn prompts_get_triage_inbox_encodes_taxonomy_and_autonomy_rules() {
        let temp = TempDir::new().expect("tempdir");
        let vault = Vault::create(&temp.path().join("TriagePromptVault")).expect("create vault");

        let responses = run_mcp(
            vault,
            &[
                json!({
                    "jsonrpc": "2.0",
                    "id": 1,
                    "method": "prompts/get",
                    "params": { "name": "triage-inbox" }
                }),
                json!({
                    "jsonrpc": "2.0",
                    "id": 2,
                    "method": "prompts/get",
                    "params": {
                        "name": "triage-inbox",
                        "arguments": { "focus": "Weather subfolder" }
                    }
                }),
            ],
        );

        assert!(responses[0].get("error").is_none());
        let result = &responses[0]["result"];
        let messages = result["messages"].as_array().expect("messages array");
        assert!(!messages.is_empty());
        assert_eq!(messages[0]["role"], "user");
        assert_eq!(messages[0]["content"]["type"], "text");

        let text = messages[0]["content"]["text"].as_str().expect("prompt text");
        let registered_tools: HashSet<String> =
            list_tools().into_iter().map(|t| t.name).collect();

        for required_tool in [
            "get_vault_overview",
            "list_inbox",
            "inspect_item",
            "file_inbox_items",
            "trash_inbox_items",
            "create_theme",
        ] {
            assert!(
                registered_tools.contains(required_tool),
                "expected {required_tool} to be registered"
            );
            assert!(
                text.contains(required_tool),
                "triage-inbox prompt must reference {required_tool}"
            );
        }

        assert!(text.contains("vault://overview"));
        assert!(text.contains("create_group_title"));
        assert!(text.contains("Asset Group"));
        assert!(text.contains("Inbox"));
        assert!(text.contains("Theme"));

        let focused_text = responses[1]["result"]["messages"][0]["content"]["text"]
            .as_str()
            .expect("focused text");
        assert!(focused_text.contains("Weather subfolder"));
    }

    #[test]
    fn prompts_get_save_to_vault_guides_tool_selection_and_summary() {
        let temp = TempDir::new().expect("tempdir");
        let vault = Vault::create(&temp.path().join("SavePromptVault")).expect("create vault");

        let responses = run_mcp(
            vault,
            &[
                json!({
                    "jsonrpc": "2.0",
                    "id": 1,
                    "method": "prompts/get",
                    "params": { "name": "save-to-vault" }
                }),
                json!({
                    "jsonrpc": "2.0",
                    "id": 2,
                    "method": "prompts/get",
                    "params": {
                        "name": "save-to-vault",
                        "arguments": { "item_description": "Raindrop counting worksheet" }
                    }
                }),
            ],
        );

        assert!(responses[0].get("error").is_none());
        let messages = responses[0]["result"]["messages"]
            .as_array()
            .expect("messages array");
        assert!(!messages.is_empty());
        assert_eq!(messages[0]["role"], "user");

        let text = messages[0]["content"]["text"].as_str().expect("prompt text");
        let registered_tools: HashSet<String> =
            list_tools().into_iter().map(|t| t.name).collect();

        for required_tool in [
            "get_vault_overview",
            "import_files_to_vault",
            "add_to_inbox",
            "save_generated_file_asset",
            "create_text_asset",
            "create_lesson",
            "create_theme",
        ] {
            assert!(
                registered_tools.contains(required_tool),
                "expected {required_tool} to be registered"
            );
            assert!(
                text.contains(required_tool),
                "save-to-vault prompt must reference {required_tool}"
            );
        }

        assert!(text.contains("vault://overview"));
        assert!(text.contains("Props"));
        assert!(text.contains("Themes"));
        assert!(text.contains("Tags"));

        let guided_text = responses[1]["result"]["messages"][0]["content"]["text"]
            .as_str()
            .expect("guided text");
        assert!(guided_text.contains("Raindrop counting worksheet"));
    }
}
