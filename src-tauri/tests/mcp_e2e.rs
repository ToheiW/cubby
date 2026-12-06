use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::io::Cursor;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::Duration;

use lesson_vault_lib::mcp::McpServer;
use lesson_vault_lib::tauri_cmd::VaultDbWatcher;
use lesson_vault_lib::vault::trash::FakeTrashAdapter;
use lesson_vault_lib::vault::{CreateTextAssetInput, CreateThemeInput, Vault};
use serde_json::{json, Value};
use tempfile::TempDir;

fn send_request(server: &mut McpServer, request: Value) -> Value {
    let line = serde_json::to_string(&request).expect("serialize request");
    let response = server
        .handle_line(&line)
        .expect("JSON-RPC request must produce a response");
    serde_json::to_value(response).expect("serialize response")
}

fn call_tool(server: &mut McpServer, id: u64, name: &str, arguments: Value) -> Value {
    let response = send_request(
        server,
        json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": "tools/call",
            "params": {
                "name": name,
                "arguments": arguments
            }
        }),
    );
    assert!(
        response.get("error").is_none(),
        "unexpected JSON-RPC error calling {name}: {response}"
    );
    response["result"].clone()
}

fn parse_tool_json(result: &Value) -> Value {
    assert_eq!(
        result["isError"], false,
        "expected tool call success, got error: {result}"
    );
    let text = result["content"][0]["text"]
        .as_str()
        .expect("tool text content");
    serde_json::from_str(text).expect("valid JSON tool payload")
}

#[test]
fn mcp_tool_surface_safety_audit() {
    let temp = TempDir::new().expect("tempdir");
    let vault = Vault::create(&temp.path().join("AuditVault")).expect("create vault");

    let input = [
        json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": {
                "protocolVersion": "2025-03-26",
                "capabilities": {},
                "clientInfo": { "name": "audit-test", "version": "1.0.0" }
            }
        }),
        json!({
            "jsonrpc": "2.0",
            "method": "notifications/initialized"
        }),
        json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "tools/list"
        }),
    ]
    .iter()
    .map(|v| serde_json::to_string(v).expect("serialize"))
    .collect::<Vec<_>>()
    .join("\n")
        + "\n";

    let mut output = Vec::new();
    let mut server = McpServer::new(vault);
    server
        .serve(Cursor::new(input.as_bytes()), &mut output)
        .expect("serve stdio");

    let responses: Vec<Value> = String::from_utf8(output)
        .expect("utf8 stdout")
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| serde_json::from_str(l).expect("parse response"))
        .collect();

    assert_eq!(responses.len(), 2);
    let tools = responses[1]["result"]["tools"]
        .as_array()
        .expect("tools array");

    // Exhaustive expected safety classification: (readOnlyHint, destructiveHint)
    let expected: BTreeMap<&str, (bool, bool)> = BTreeMap::from([
        // Read-only tools
        ("get_vault_overview", (true, false)),
        ("search_vault", (true, false)),
        ("get_lesson", (true, false)),
        ("get_asset", (true, false)),
        ("list_inbox", (true, false)),
        ("inspect_item", (true, false)),
        ("get_schedule_template", (true, false)),
        ("list_timetable_weeks", (true, false)),
        ("get_timetable_week", (true, false)),
        // Non-destructive write tools
        ("create_theme", (false, false)),
        ("update_theme", (false, false)),
        ("rename_tag", (false, false)),
        ("import_files_to_vault", (false, false)),
        ("add_to_inbox", (false, false)),
        ("create_text_asset", (false, false)),
        ("save_generated_file_asset", (false, false)),
        ("update_asset", (false, false)),
        ("manage_asset_group", (false, false)),
        ("create_lesson", (false, false)),
        ("update_lesson", (false, false)),
        ("file_inbox_items", (false, false)),
        ("schedule_timetable_items", (false, false)),
        ("update_timetable_slot", (false, false)),
        ("manage_timetable_week", (false, false)),
        // Recoverable destructive tool (macOS Trash on vault/inbox/ only)
        ("trash_inbox_items", (false, true)),
    ]);

    let mut seen = HashSet::new();
    let mut destructive_tools = Vec::new();

    for tool in tools {
        let name = tool["name"].as_str().expect("tool name");
        assert!(seen.insert(name.to_string()), "duplicate tool name: {name}");
        assert!(
            !tool["description"].as_str().unwrap_or("").trim().is_empty(),
            "tool {name} must have a non-empty description"
        );
        assert_eq!(
            tool["inputSchema"]["type"], "object",
            "tool {name} inputSchema must be an object schema"
        );

        let read_only = tool["annotations"]["readOnlyHint"]
            .as_bool()
            .unwrap_or_else(|| panic!("tool {name} missing boolean readOnlyHint"));
        let destructive = tool["annotations"]["destructiveHint"]
            .as_bool()
            .unwrap_or_else(|| panic!("tool {name} missing boolean destructiveHint"));

        let &(expected_ro, expected_dest) = expected
            .get(name)
            .unwrap_or_else(|| panic!("unexpected/unaudited MCP tool registered: {name}"));

        assert_eq!(
            (read_only, destructive),
            (expected_ro, expected_dest),
            "annotation mismatch for tool {name}"
        );

        if destructive {
            destructive_tools.push(name.to_string());
        }
    }

    assert_eq!(
        seen.len(),
        expected.len(),
        "registered tool set must match expected audited tool set"
    );
    assert_eq!(
        destructive_tools,
        vec!["trash_inbox_items".to_string()],
        "only trash_inbox_items may carry destructiveHint: true"
    );

    // Explicitly verify forbidden permanent-delete and multi-vault tools are absent
    // and rejected if invoked directly.
    let forbidden = [
        "delete_asset",
        "delete_asset_group",
        "delete_lesson",
        "delete_theme",
        "trash_original_files",
        "switch_vault",
        "create_vault",
    ];

    for (idx, name) in forbidden.iter().enumerate() {
        assert!(
            !seen.contains(*name),
            "forbidden tool '{name}' must not be registered"
        );
        let call_res = call_tool(&mut server, 100 + idx as u64, name, json!({}));
        assert_eq!(
            call_res["isError"], true,
            "calling forbidden tool '{name}' must return isError: true"
        );
    }
}

#[test]
fn mcp_e2e_inbox_triage_workflow_and_live_db_watcher_coexistence() {
    let temp = TempDir::new().expect("tempdir");
    let vault_root = temp.path().join("CoexistVault");

    // Seed the Vault with one existing Theme, one existing Tag, and realistic Inbox items.
    let weather_theme_id = {
        let mut seed_vault = Vault::create(&vault_root).expect("create vault");
        let theme = seed_vault
            .create_theme(CreateThemeInput {
                name: "Weather & Seasons".to_string(),
                icon: "cloud".to_string(),
                color: "#38bdf8".to_string(),
            })
            .expect("create theme");
        seed_vault
            .create_text_asset(CreateTextAssetInput {
                title: "Raindrop Chant".to_string(),
                notes_markdown: "Clap along with the rain.".to_string(),
                theme_ids: Some(vec![theme.id.clone()]),
                tag_names: vec!["Craft".to_string()],
                lesson_id: None,
                group_id: None,
            })
            .expect("create seed text asset");

        let inbox = seed_vault.inbox_dir();
        fs::create_dir_all(inbox.join("Weather")).expect("create Weather inbox subfolder");
        fs::create_dir_all(inbox.join("Junk")).expect("create Junk inbox subfolder");
        fs::write(
            inbox.join("Weather/scan_001.txt"),
            "Cloud Cutout Template — Part 1 for Weather & Seasons craft activity.",
        )
        .expect("write scan_001.txt");
        fs::write(
            inbox.join("Weather/instructions.txt"),
            "Step 1: Cut out the cloud. Step 2: Glue cotton balls.",
        )
        .expect("write instructions.txt");
        fs::write(
            inbox.join("mystery_handout.txt"),
            "Draft notes for next semester — topic still undecided.",
        )
        .expect("write mystery_handout.txt");
        fs::write(
            inbox.join("Junk/screenshot_dup.txt"),
            "accidental duplicate screenshot",
        )
        .expect("write screenshot_dup.txt");

        theme.id
    };

    // Simulate Cubby holding an open Vault connection + VaultDbWatcher on the same Vault.
    let cubby_vault = Arc::new(Mutex::new(
        Vault::open(&vault_root).expect("open cubby vault handle"),
    ));
    let initial_data_version = cubby_vault
        .lock()
        .expect("lock cubby vault")
        .data_version()
        .expect("read initial data_version");

    let (notify_tx, notify_rx) = mpsc::channel::<()>();
    let notify_count = Arc::new(AtomicUsize::new(0));
    let notify_count_cb = Arc::clone(&notify_count);
    let cubby_for_watcher = Arc::clone(&cubby_vault);

    let watcher = VaultDbWatcher::with_debounce(
        Duration::from_millis(40),
        Arc::new(move || {
            cubby_for_watcher
                .lock()
                .ok()
                .and_then(|v| v.data_version().ok())
        }),
        Arc::new(move || {
            notify_count_cb.fetch_add(1, Ordering::SeqCst);
            let _ = notify_tx.send(());
        }),
    );
    watcher
        .watch_vault(&vault_root)
        .expect("start VaultDbWatcher");

    // Open a separate Vault handle for the MCP server (with FakeTrashAdapter for recoverable trash).
    let fake_trash = Arc::new(FakeTrashAdapter::new());
    let mcp_vault = Vault::open(&vault_root)
        .expect("open mcp vault handle")
        .with_trash_adapter(fake_trash.clone());
    let mut server = McpServer::new(mcp_vault);

    // 1. Handshake + fetch triage-inbox prompt.
    let init = send_request(
        &mut server,
        json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": {
                "protocolVersion": "2025-03-26",
                "capabilities": {},
                "clientInfo": { "name": "e2e-client", "version": "1.0.0" }
            }
        }),
    );
    assert_eq!(init["result"]["serverInfo"]["name"], "lesson-vault-mcp");
    assert!(server
        .handle_line(
            &json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }).to_string()
        )
        .is_none());

    let prompt_resp = send_request(
        &mut server,
        json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "prompts/get",
            "params": { "name": "triage-inbox" }
        }),
    );
    assert!(prompt_resp.get("error").is_none());
    let prompt_text = prompt_resp["result"]["messages"][0]["content"]["text"]
        .as_str()
        .expect("triage prompt text");
    assert!(prompt_text.contains("get_vault_overview"));

    // 2. get_vault_overview: read existing taxonomy and counts.
    let overview = parse_tool_json(&call_tool(&mut server, 3, "get_vault_overview", json!({})));
    assert_eq!(overview["themeCount"], 1);
    assert_eq!(overview["assetCount"], 1);
    assert_eq!(overview["inboxCount"], 4);
    assert_eq!(overview["themes"][0]["id"], weather_theme_id);
    assert_eq!(overview["themes"][0]["name"], "Weather & Seasons");

    // 3. list_inbox: discover all 4 waiting Inbox items.
    let inbox_list = parse_tool_json(&call_tool(&mut server, 4, "list_inbox", json!({})));
    assert_eq!(inbox_list["totalCount"], 4);
    let listed_paths: HashSet<String> = inbox_list["items"]
        .as_array()
        .expect("items array")
        .iter()
        .map(|item| item["relativePath"].as_str().expect("relativePath").to_string())
        .collect();
    assert!(listed_paths.contains("Weather/scan_001.txt"));
    assert!(listed_paths.contains("Weather/instructions.txt"));
    assert!(listed_paths.contains("mystery_handout.txt"));
    assert!(listed_paths.contains("Junk/screenshot_dup.txt"));

    // 4. inspect_item: inspect the vaguely named Weather/scan_001.txt before classifying.
    let inspected = parse_tool_json(&call_tool(
        &mut server,
        5,
        "inspect_item",
        json!({ "relative_path": "Weather/scan_001.txt" }),
    ));
    assert_eq!(inspected["source"], "inbox");
    assert!(inspected["extractedText"]
        .as_str()
        .expect("extractedText")
        .contains("Cloud Cutout Template"));

    // 5. file_inbox_items: auto-file the 2-part Weather craft set into a new Asset Group.
    let filed = parse_tool_json(&call_tool(
        &mut server,
        6,
        "file_inbox_items",
        json!({
            "relative_paths": ["Weather/scan_001.txt", "Weather/instructions.txt"],
            "create_group_title": "Cloud Craft Kit",
            "theme_ids": [weather_theme_id],
            "tag_names": ["craft", "Printable"]
        }),
    ));
    let created_group = &filed["createdGroup"];
    let group_id = created_group["id"].as_str().expect("created group id");
    assert_eq!(created_group["title"], "Cloud Craft Kit");
    assert_eq!(
        created_group["assets"].as_array().expect("group assets").len(),
        2
    );
    assert_eq!(created_group["themeIds"], json!([weather_theme_id]));
    let group_tag_names: HashSet<&str> = created_group["tags"]
        .as_array()
        .expect("group tags")
        .iter()
        .map(|t| t["name"].as_str().expect("tag name"))
        .collect();
    assert_eq!(group_tag_names, HashSet::from(["Craft", "Printable"]));

    // Verify live side-by-side coexistence: MCP write advances PRAGMA data_version
    // on Cubby's connection and triggers VaultDbWatcher's debounced refresh callback.
    notify_rx
        .recv_timeout(Duration::from_secs(3))
        .expect("VaultDbWatcher must fire live GUI refresh notification after MCP write");
    assert!(notify_count.load(Ordering::SeqCst) >= 1);

    let updated_data_version = cubby_vault
        .lock()
        .expect("lock cubby vault")
        .data_version()
        .expect("read updated data_version");
    assert!(
        updated_data_version > initial_data_version,
        "expected PRAGMA data_version to advance after MCP write (before={initial_data_version}, after={updated_data_version})"
    );

    // 6. Leave mystery_handout.txt untouched in Inbox (ambiguous/unmatched topic),
    // and trash the confirmed junk file via trash_inbox_items.
    let trashed = parse_tool_json(&call_tool(
        &mut server,
        7,
        "trash_inbox_items",
        json!({ "relative_paths": ["Junk/screenshot_dup.txt"] }),
    ));
    assert_eq!(trashed["trashedCount"], 1);
    let trashed_paths = fake_trash.trashed_paths();
    assert_eq!(trashed_paths.len(), 1);
    assert!(trashed_paths[0].ends_with("screenshot_dup.txt"));

    // 7. Verify final Inbox, filesystem pruning, searchability, and Cubby visibility.
    let remaining_inbox = parse_tool_json(&call_tool(&mut server, 8, "list_inbox", json!({})));
    assert_eq!(remaining_inbox["totalCount"], 1);
    assert_eq!(
        remaining_inbox["items"][0]["relativePath"],
        "mystery_handout.txt"
    );
    assert!(vault_root.join("inbox/mystery_handout.txt").is_file());
    assert!(!vault_root.join("inbox/Weather").exists());
    assert!(!vault_root.join("inbox/Junk").exists());
    assert!(vault_root.join("inbox").is_dir());

    let search = parse_tool_json(&call_tool(
        &mut server,
        9,
        "search_vault",
        json!({ "query": "Cloud Craft" }),
    ));
    assert_eq!(search["assetGroups"]["totalCount"], 1);
    assert_eq!(search["assetGroups"]["items"][0]["id"], group_id);

    let group_detail = parse_tool_json(&call_tool(
        &mut server,
        10,
        "get_asset",
        json!({ "id": group_id }),
    ));
    assert_eq!(group_detail["entityType"], "asset_group");
    assert_eq!(group_detail["title"], "Cloud Craft Kit");
    assert_eq!(
        group_detail["assets"]
            .as_array()
            .expect("member assets")
            .len(),
        2
    );

    let final_overview = parse_tool_json(&call_tool(&mut server, 11, "get_vault_overview", json!({})));
    assert_eq!(final_overview["themeCount"], 1, "must not invent duplicate Themes");
    // 1 standalone seed text Asset + 1 Asset Group (2 grouped member Assets count as 1 unit per ADR-0006)
    assert_eq!(final_overview["assetCount"], 2);
    assert_eq!(final_overview["inboxCount"], 1);

    let cubby_info = cubby_vault
        .lock()
        .expect("lock cubby vault")
        .info()
        .expect("read cubby vault info");
    assert_eq!(cubby_info.theme_count, 1);
    assert_eq!(cubby_info.asset_count, 2);
    assert_eq!(cubby_info.inbox_count, 1);

    watcher.stop();
}
