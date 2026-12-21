use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::io::Cursor;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::Duration;

use lesson_vault_lib::mcp::McpServer;
use lesson_vault_lib::tauri_cmd::VaultDbWatcher;
use lesson_vault_lib::vault::trash::FakeTrashAdapter;
use lesson_vault_lib::vault::{
    CreateFileAssetFromBytesInput, CreateLessonInput, CreateTextAssetInput, CreateThemeInput,
    SaveScheduleTemplateInput, ScheduleTemplateRowInput, ScheduleTemplateSlotInput, Vault,
};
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
    let init_instructions = responses[0]["result"]["instructions"]
        .as_str()
        .expect("initialize instructions");
    assert!(
        init_instructions.contains("Timetable"),
        "initialize instructions must cover Timetable workflows"
    );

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
        ("get_weekly_prep_checklist", (true, false)),
        ("list_calendar_events", (true, false)),
        ("list_calendar_todos", (true, false)),
        ("printer_status", (true, false)),
        ("list_print_profiles", (true, false)),
        ("plan_timetable_day_print", (true, false)),
        ("plan_timetable_week_print", (true, false)),
        ("plan_file_print_batch", (true, false)),
        ("get_classroom_roster", (true, false)),
        ("get_coverage_radar", (true, false)),
        ("list_observations", (true, false)),
        ("list_unsorted_notes", (true, false)),
        ("list_monthly_reports", (true, false)),
        ("get_monthly_report", (true, false)),
        ("list_photo_activities", (true, false)),
        ("get_semester_photo_report_summary", (true, false)),
        ("list_lesson_reflections", (true, false)),
        ("get_planning_insights", (true, false)),
        // Non-destructive write tools
        ("create_theme", (false, false)),
        ("update_theme", (false, false)),
        ("rename_tag", (false, false)),
        ("import_files_to_vault", (false, false)),
        ("add_to_inbox", (false, false)),
        ("create_text_asset", (false, false)),
        ("save_generated_file_asset", (false, false)),
        ("replace_asset_file", (false, false)),
        ("update_asset", (false, false)),
        ("manage_asset_group", (false, false)),
        ("create_lesson", (false, false)),
        ("update_lesson", (false, false)),
        ("file_inbox_items", (false, false)),
        ("schedule_timetable_items", (false, false)),
        ("update_timetable_slot", (false, false)),
        ("manage_timetable_week", (false, false)),
        ("set_weekly_prep_step", (false, false)),
        ("update_weekly_prep_steps", (false, false)),
        ("update_asset_prep_config", (false, false)),
        ("create_calendar_event", (false, false)),
        ("update_calendar_event", (false, false)),
        ("create_calendar_todo", (false, false)),
        ("update_calendar_todo", (false, false)),
        ("set_calendar_todo_completed", (false, false)),
        ("submit_print_batch", (false, false)),
        ("create_observation", (false, false)),
        ("update_observation", (false, false)),
        ("capture_unsorted_note", (false, false)),
        ("triage_unsorted_note", (false, false)),
        ("upsert_collation_group", (false, false)),
        ("save_monthly_report_draft", (false, false)),
        ("add_lesson_reflection", (false, false)),
        ("update_lesson_reflection", (false, false)),
        ("update_class_teaching_pulse", (false, false)),
        // Destructive tools (macOS Trash on vault/inbox/, Calendar Event/Todo, Observation, Unsorted Note, and Lesson Reflection deletion)
        ("trash_inbox_items", (false, true)),
        ("delete_calendar_event", (false, true)),
        ("delete_calendar_todo", (false, true)),
        ("delete_observation", (false, true)),
        ("dismiss_unsorted_note", (false, true)),
        ("delete_lesson_reflection", (false, true)),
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
        assert!(
            tool["inputSchema"]["properties"].is_object(),
            "tool {name} inputSchema must declare a properties object"
        );
        assert_eq!(
            tool["inputSchema"]["additionalProperties"], false,
            "tool {name} inputSchema must forbid additionalProperties"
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
    let destructive_set: HashSet<&str> = destructive_tools.iter().map(String::as_str).collect();
    assert_eq!(
        destructive_set,
        HashSet::from([
            "trash_inbox_items",
            "delete_calendar_event",
            "delete_calendar_todo",
            "delete_observation",
            "dismiss_unsorted_note",
            "delete_lesson_reflection",
        ]),
        "only audited deletion tools may carry destructiveHint: true"
    );

    // Explicitly verify Phase 3 Photo Coverage MCP tools are strictly read-only and non-biometric
    for photo_coverage_tool in ["list_photo_activities", "get_semester_photo_report_summary"] {
        assert!(
            seen.contains(photo_coverage_tool),
            "expected Photo Coverage tool '{photo_coverage_tool}' to be registered"
        );
        assert_eq!(
            expected[photo_coverage_tool],
            (true, false),
            "Photo Coverage tool '{photo_coverage_tool}' must be strictly read-only and non-destructive"
        );
    }
    for name in &seen {
        let lower = name.to_lowercase();
        assert!(
            !lower.contains("face")
                && !lower.contains("biometric")
                && !lower.contains("enrol")
                && !lower.contains("photo_tag")
                && !lower.contains("photo_activity_create")
                && !lower.contains("delete_photo"),
            "MCP surface must never expose biometric or Photo Coverage mutation tools: found '{name}'"
        );
    }

    // Explicitly verify all 6 Timetable tools are registered with destructiveHint: false
    for timetable_tool in [
        "get_schedule_template",
        "list_timetable_weeks",
        "get_timetable_week",
        "schedule_timetable_items",
        "update_timetable_slot",
        "manage_timetable_week",
    ] {
        assert!(
            seen.contains(timetable_tool),
            "expected Timetable tool '{timetable_tool}' to be registered"
        );
        assert_eq!(
            expected[timetable_tool].1, false,
            "Timetable tool '{timetable_tool}' must have destructiveHint: false"
        );
    }

    // Explicitly verify forbidden permanent-delete, multi-vault, global template write,
    // and Bundle disk-export tools are absent and rejected if invoked directly.
    let forbidden = [
        "delete_asset",
        "delete_asset_group",
        "delete_lesson",
        "delete_theme",
        "trash_original_files",
        "switch_vault",
        "create_vault",
        "save_schedule_template",
        "export_timetable_week_bundle_to_dir",
        "export_bundle",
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

fn collect_strict_schema_violations(schema: &Value, path: &str, out: &mut Vec<String>) {
    match schema {
        Value::Object(map) => {
            for forbidden in ["oneOf", "anyOf", "const"] {
                if map.contains_key(forbidden) {
                    out.push(format!("{path}: forbidden keyword '{forbidden}'"));
                }
            }
            if let Some(type_val) = map.get("type") {
                if type_val.is_array() {
                    out.push(format!("{path}: array 'type' declaration {type_val}"));
                }
            }
            for (key, value) in map {
                collect_strict_schema_violations(value, &format!("{path}.{key}"), out);
            }
        }
        Value::Array(items) => {
            for (idx, item) in items.iter().enumerate() {
                collect_strict_schema_violations(item, &format!("{path}[{idx}]"), out);
            }
        }
        _ => {}
    }
}

#[test]
fn all_mcp_tool_schemas_are_strict_client_compatible() {
    let temp = TempDir::new().expect("tempdir");
    let vault = Vault::create(&temp.path().join("SchemaLintVault")).expect("create vault");
    let mut server = McpServer::new(vault);

    let list_res = send_request(&mut server, json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list" }));
    let tools = list_res["result"]["tools"].as_array().expect("tools array");

    let mut violations = Vec::new();
    for tool in tools {
        let name = tool["name"].as_str().expect("tool name");
        collect_strict_schema_violations(&tool["inputSchema"], name, &mut violations);
    }

    assert!(
        violations.is_empty(),
        "MCP tool schemas must avoid oneOf, anyOf, const, and array type declarations for strict clients (e.g. Gemini):\n{}",
        violations.join("\n")
    );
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

#[test]
fn mcp_e2e_timetable_planning_workflow_and_live_db_watcher_coexistence() {
    let temp = TempDir::new().expect("tempdir");
    let vault_root = temp.path().join("TimetableCoexistVault");

    // Seed a Vault with a Schedule Template, Theme, Lessons (with Props + file Assets,
    // including one missing backing file), and a standalone text Asset.
    let (
        circle_row_id,
        ib_row_id,
        lesson_a_id,
        lesson_b_id,
        lesson_c_id,
        missing_asset_id,
        asset_chant_id,
    ) = {
        let mut seed_vault = Vault::create(&vault_root).expect("create vault");
        let template = seed_vault
            .save_schedule_template(SaveScheduleTemplateInput {
                active_weekdays: vec![1, 2, 3, 4, 5],
                rows: vec![
                    ScheduleTemplateRowInput {
                        id: None,
                        start_time: "08:30".to_string(),
                        end_time: Some("09:00".to_string()),
                        default_label: Some("Circle Time".to_string()),
                        slots: vec![],
                    },
                    ScheduleTemplateRowInput {
                        id: None,
                        start_time: "10:30".to_string(),
                        end_time: Some("11:15".to_string()),
                        default_label: Some("IB".to_string()),
                        slots: vec![ScheduleTemplateSlotInput {
                            weekday: 2,
                            label_override: Some("P.E.".to_string()),
                            no_plan_needed: true,
                        }],
                    },
                ],
            })
            .expect("save schedule template");

        let weather_theme = seed_vault
            .create_theme(CreateThemeInput {
                name: "Weather & Seasons".to_string(),
                icon: "cloud".to_string(),
                color: "#38bdf8".to_string(),
            })
            .expect("create theme");

        // Lesson A (active Monday): Tambourine + Blue Scarves + present file Asset
        let lesson_a = seed_vault
            .create_lesson(CreateLessonInput {
                title: "Raindrop Rhythm".to_string(),
                theme_ids: vec![weather_theme.id.clone()],
            })
            .expect("create lesson A");
        seed_vault
            .add_prop(&lesson_a.summary.id, "Tambourine")
            .expect("add prop A1");
        seed_vault
            .add_prop(&lesson_a.summary.id, "Blue Scarves")
            .expect("add prop A2");
        seed_vault
            .create_file_asset_from_bytes(CreateFileAssetFromBytesInput {
                filename: "raindrop-lyrics.txt".to_string(),
                bytes: b"Drip drop goes the raindrop song!".to_vec(),
                title: Some("Raindrop Lyrics".to_string()),
                notes_markdown: String::new(),
                theme_ids: vec![weather_theme.id.clone()],
                tag_names: vec!["Songs".to_string()],
                lesson_id: Some(lesson_a.summary.id.clone()),
                group_id: None,
            })
            .expect("create present file asset");

        // Lesson B (will be placed on Wednesday, then excluded when Wednesday becomes a Day Off)
        let lesson_b = seed_vault
            .create_lesson(CreateLessonInput {
                title: "Storm Orchestra".to_string(),
                theme_ids: vec![weather_theme.id.clone()],
            })
            .expect("create lesson B");
        seed_vault
            .add_prop(&lesson_b.summary.id, "Rain Sticks")
            .expect("add prop B1");

        // Lesson C (active in Unscheduled Tray): lowercase "tambourine" (dedups with A) + missing backing file
        let lesson_c = seed_vault
            .create_lesson(CreateLessonInput {
                title: "Rainbow Collage".to_string(),
                theme_ids: vec![weather_theme.id.clone()],
            })
            .expect("create lesson C");
        seed_vault
            .add_prop(&lesson_c.summary.id, "tambourine")
            .expect("add prop C1");
        seed_vault
            .add_prop(&lesson_c.summary.id, "Cotton Balls")
            .expect("add prop C2");
        let missing_file_asset = seed_vault
            .create_file_asset_from_bytes(CreateFileAssetFromBytesInput {
                filename: "rainbow-cutout.txt".to_string(),
                bytes: b"Rainbow collage template".to_vec(),
                title: Some("Rainbow Cutout Template".to_string()),
                notes_markdown: String::new(),
                theme_ids: vec![weather_theme.id.clone()],
                tag_names: vec!["Craft".to_string()],
                lesson_id: Some(lesson_c.summary.id.clone()),
                group_id: None,
            })
            .expect("create file asset to remove");
        let missing_path = seed_vault
            .root()
            .join(missing_file_asset.relative_path.as_deref().expect("rel path"));
        fs::remove_file(&missing_path).expect("remove backing file for missingAssets check");

        let asset_chant = seed_vault
            .create_text_asset(CreateTextAssetInput {
                title: "Cloud Stretch Warmup".to_string(),
                notes_markdown: "Reach high like fluffy clouds.".to_string(),
                theme_ids: Some(vec![weather_theme.id.clone()]),
                tag_names: vec!["Movement".to_string()],
                lesson_id: None,
                group_id: None,
            })
            .expect("create standalone text asset");

        (
            template.rows[0].id.clone(),
            template.rows[1].id.clone(),
            lesson_a.summary.id,
            lesson_b.summary.id,
            lesson_c.summary.id,
            missing_file_asset.id,
            asset_chant.id,
        )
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

    // Open a separate Vault handle for the MCP server.
    let mcp_vault = Vault::open(&vault_root).expect("open mcp vault handle");
    let mut server = McpServer::new(mcp_vault);

    // 1. Handshake + fetch plan-week prompt.
    let init = send_request(
        &mut server,
        json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": {
                "protocolVersion": "2025-03-26",
                "capabilities": {},
                "clientInfo": { "name": "timetable-e2e-client", "version": "1.0.0" }
            }
        }),
    );
    assert!(init["result"]["instructions"]
        .as_str()
        .expect("instructions")
        .contains("Timetable"));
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
            "params": {
                "name": "plan-week",
                "arguments": {
                    "week_date": "2026-12-09",
                    "goal": "Weather & Seasons"
                }
            }
        }),
    );
    assert!(prompt_resp.get("error").is_none());
    let prompt_text = prompt_resp["result"]["messages"][0]["content"]["text"]
        .as_str()
        .expect("plan-week prompt text");
    assert!(prompt_text.contains("2026-12-09"));
    assert!(prompt_text.contains("Weather & Seasons"));
    assert!(prompt_text.contains("include_prep_summary"));

    // 2. Inspect vault://overview and vault://schedule-template (plus get_schedule_template).
    let overview_res = send_request(
        &mut server,
        json!({
            "jsonrpc": "2.0",
            "id": 3,
            "method": "resources/read",
            "params": { "uri": "vault://overview" }
        }),
    );
    let overview: Value = serde_json::from_str(
        overview_res["result"]["contents"][0]["text"]
            .as_str()
            .expect("overview resource text"),
    )
    .expect("overview json");
    assert_eq!(overview["timetable"]["hasScheduleTemplate"], true);
    assert_eq!(overview["timetable"]["plannedWeekCount"], 0);

    let template_res = send_request(
        &mut server,
        json!({
            "jsonrpc": "2.0",
            "id": 4,
            "method": "resources/read",
            "params": { "uri": "vault://schedule-template" }
        }),
    );
    let template_resource: Value = serde_json::from_str(
        template_res["result"]["contents"][0]["text"]
            .as_str()
            .expect("schedule template resource text"),
    )
    .expect("schedule template json");
    let template_tool = parse_tool_json(&call_tool(
        &mut server,
        5,
        "get_schedule_template",
        json!({}),
    ));
    assert_eq!(template_resource, template_tool);
    assert_eq!(template_tool["rows"].as_array().expect("rows").len(), 2);

    // 3. Read untouched future week (mid-week Wednesday 2026-12-09 -> Monday 2026-12-07).
    let untouched_week = parse_tool_json(&call_tool(
        &mut server,
        6,
        "get_timetable_week",
        json!({ "week_date": "2026-12-09" }),
    ));
    assert_eq!(untouched_week["weekStartDate"], "2026-12-07");
    assert_eq!(untouched_week["isMaterialized"], false);
    assert_eq!(untouched_week["templateDiffers"], false);

    // 4. Batch-schedule Lessons & Assets across Slots (including a noPlanNeeded Slot) & Unscheduled Tray.
    let scheduled = parse_tool_json(&call_tool(
        &mut server,
        7,
        "schedule_timetable_items",
        json!({
            "week_date": "2026-12-09",
            "operations": [
                {
                    "action": "add",
                    "destination": "slot",
                    "week_row_id": circle_row_id,
                    "weekday": "monday",
                    "item_kind": "lesson",
                    "item_id": lesson_a_id
                },
                {
                    "action": "add",
                    "destination": "slot",
                    "week_row_id": circle_row_id,
                    "weekday": "wed",
                    "item_kind": "lesson",
                    "item_id": lesson_b_id
                },
                {
                    "action": "add",
                    "destination": "slot",
                    "week_row_id": ib_row_id,
                    "weekday": 2,
                    "item_kind": "asset",
                    "item_id": asset_chant_id
                },
                {
                    "action": "add",
                    "destination": "unscheduled",
                    "item_kind": "lesson",
                    "item_id": lesson_c_id
                }
            ]
        }),
    ));
    assert_eq!(scheduled["week"]["isMaterialized"], true);
    let warnings = scheduled["warnings"].as_array().expect("warnings array");
    assert!(
        warnings
            .iter()
            .any(|w| w["code"] == "no_plan_needed_slot" || w["code"] == "noPlanNeededSlot"),
        "expected soft warning when targeting Tuesday P.E. noPlanNeeded Slot, got: {warnings:?}"
    );

    // Verify live side-by-side coexistence: external Timetable MCP commit advances
    // PRAGMA data_version on Cubby's connection and triggers VaultDbWatcher.
    notify_rx
        .recv_timeout(Duration::from_secs(3))
        .expect("VaultDbWatcher must emit vault-changed after MCP Timetable write");
    assert!(notify_count.load(Ordering::SeqCst) >= 1);

    let updated_data_version = cubby_vault
        .lock()
        .expect("lock cubby vault")
        .data_version()
        .expect("read updated data_version");
    assert!(
        updated_data_version > initial_data_version,
        "expected PRAGMA data_version to advance after MCP Timetable write (before={initial_data_version}, after={updated_data_version})"
    );

    // 5. Add a Slot note on Monday Circle Time, set week note, and mark Wednesday as a Day Off.
    let slot_updated = parse_tool_json(&call_tool(
        &mut server,
        8,
        "update_timetable_slot",
        json!({
            "week_date": "2026-12-07",
            "updates": [
                {
                    "week_row_id": circle_row_id,
                    "weekday": "mon",
                    "freeform_note": "Bring tambourine and rain coats"
                }
            ]
        }),
    ));
    assert_eq!(
        slot_updated["week"]["rows"][0]["slots"][0]["freeformNote"],
        "Bring tambourine and rain coats"
    );

    let noted_week = parse_tool_json(&call_tool(
        &mut server,
        9,
        "manage_timetable_week",
        json!({
            "week_date": "2026-12-07",
            "action": "set_note",
            "note": "Weather & Seasons focus week"
        }),
    ));
    assert_eq!(noted_week["note"], "Weather & Seasons focus week");

    let day_off_week = parse_tool_json(&call_tool(
        &mut server,
        10,
        "manage_timetable_week",
        json!({
            "week_date": "2026-12-07",
            "action": "set_day_off",
            "weekday": "wednesday",
            "is_day_off": true,
            "reason": "School Holiday"
        }),
    ));
    assert_eq!(day_off_week["days"][2]["dayName"], "Wednesday");
    assert_eq!(day_off_week["days"][2]["isDayOff"], true);
    assert_eq!(day_off_week["days"][2]["dayOffReason"], "School Holiday");

    // 6. Verify list_timetable_weeks reports the materialized week.
    let weeks_list = parse_tool_json(&call_tool(
        &mut server,
        11,
        "list_timetable_weeks",
        json!({}),
    ));
    assert_eq!(weeks_list["totalCount"], 1);
    assert_eq!(weeks_list["weeks"][0]["weekStartDate"], "2026-12-07");
    assert_eq!(weeks_list["weeks"][0]["scheduledItemCount"], 3);
    assert_eq!(weeks_list["weeks"][0]["unscheduledItemCount"], 1);

    // 7. Inspect get_timetable_week with include_prep_summary: true.
    let final_week = parse_tool_json(&call_tool(
        &mut server,
        12,
        "get_timetable_week",
        json!({
            "week_date": "2026-12-09",
            "include_prep_summary": true
        }),
    ));
    let prep = &final_week["prepSummary"];
    assert_eq!(prep["excludedInactiveItemCount"], 1);

    let props_by_lesson = prep["propsByLesson"]
        .as_array()
        .expect("propsByLesson array");
    let lesson_titles: Vec<&str> = props_by_lesson
        .iter()
        .map(|entry| entry["lessonTitle"].as_str().expect("lessonTitle"))
        .collect();
    assert_eq!(lesson_titles, vec!["Raindrop Rhythm", "Rainbow Collage"]);

    let dedup_props = prep["deduplicatedProps"]
        .as_array()
        .expect("deduplicatedProps array");
    let tambourine_entry = dedup_props
        .iter()
        .find(|p| p["label"] == "Tambourine")
        .expect("case-insensitively deduplicated Tambourine prop");
    assert_eq!(
        tambourine_entry["lessonTitles"],
        json!(["Raindrop Rhythm", "Rainbow Collage"])
    );

    let missing_assets = prep["missingAssets"]
        .as_array()
        .expect("missingAssets array");
    assert_eq!(missing_assets.len(), 1);
    assert_eq!(missing_assets[0]["assetId"], missing_asset_id);
    assert_eq!(missing_assets[0]["lessonTitle"], "Rainbow Collage");
    assert_eq!(prep["bundleEstimate"]["assetCount"], 1);
    assert!(
        prep["bundleEstimate"]["totalBytes"]
            .as_u64()
            .expect("totalBytes")
            > 0
    );

    // 8. Verify Cubby's separate Vault handle observes the exact committed Timetable Week.
    let cubby_week = cubby_vault
        .lock()
        .expect("lock cubby vault")
        .get_timetable_week("2026-12-07")
        .expect("read timetable week from cubby handle");
    assert!(cubby_week.is_materialized);
    assert_eq!(
        cubby_week.note.as_deref(),
        Some("Weather & Seasons focus week")
    );
    assert!(cubby_week.days[2].is_day_off);
    assert_eq!(
        cubby_week.days[2].day_off_reason.as_deref(),
        Some("School Holiday")
    );
    assert_eq!(
        cubby_week.rows[0].slots[0].freeform_note.as_deref(),
        Some("Bring tambourine and rain coats")
    );
    assert_eq!(cubby_week.rows[0].slots[0].items.len(), 1);
    assert_eq!(cubby_week.unscheduled_items.len(), 1);

    watcher.stop();
}
