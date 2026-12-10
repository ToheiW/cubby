mod common;

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::Duration;

use chrono::{Duration as ChronoDuration, Local};
use lesson_vault_lib::mcp::McpServer;
use lesson_vault_lib::tauri_cmd::VaultDbWatcher;
use lesson_vault_lib::vault::{
    CreateCalendarTodoInput, NavSelection, SetCalendarTodoCompletedInput, Vault,
    VaultSnapshotInput,
};
use serde_json::{json, Value};
use tempfile::TempDir;

use common::parse_tool_ok;

fn send_request(server: &mut McpServer, request: &Value) -> Value {
    let line = serde_json::to_string(request).expect("serialize request");
    let response = server
        .handle_line(&line)
        .expect("JSON-RPC request must produce a response");
    serde_json::to_value(response).expect("serialize response")
}

fn call_tool(server: &mut McpServer, id: u64, name: &str, arguments: Value) -> Value {
    send_request(
        server,
        &json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": "tools/call",
            "params": { "name": name, "arguments": arguments }
        }),
    )
}

#[test]
fn mcp_calendar_event_crud_filtering_linked_counts_and_delete_modes() {
    let dir = TempDir::new().expect("tempdir");
    let vault = Vault::create(&dir.path().join("CalendarEventMcpVault")).expect("create vault");
    let mut server = McpServer::new(vault);

    // 1. Create single-day all-day event (defaults to color "sky" and endDate == startDate)
    let performance = parse_tool_ok(&call_tool(
        &mut server,
        1,
        "create_calendar_event",
        json!({
            "title": "  Christmas Performance  ",
            "startDate": "2026-12-18",
            "notes": "Main hall stage"
        }),
    ));
    let perf_id = performance["id"].as_str().expect("perf id").to_string();
    assert_eq!(performance["title"], "Christmas Performance");
    assert_eq!(performance["startDate"], "2026-12-18");
    assert_eq!(performance["endDate"], "2026-12-18");
    assert_eq!(performance["startTime"], Value::Null);
    assert_eq!(performance["endTime"], Value::Null);
    assert_eq!(performance["color"], "sky");
    assert_eq!(performance["notes"], "Main hall stage");

    // 2. Create multi-day timed event with explicit color
    let conferences = parse_tool_ok(&call_tool(
        &mut server,
        2,
        "create_calendar_event",
        json!({
            "title": "Parent-Teacher Conferences",
            "startDate": "2026-12-09",
            "endDate": "2026-12-10",
            "startTime": "15:00",
            "endTime": "18:00",
            "color": "amber",
            "notes": "Room 204 sign-in"
        }),
    ));
    let conf_id = conferences["id"].as_str().expect("conf id").to_string();
    assert_eq!(conferences["color"], "amber");
    assert_eq!(conferences["startTime"], "15:00");
    assert_eq!(conferences["endTime"], "18:00");

    // 3. Create out-of-range January event
    let new_term = parse_tool_ok(&call_tool(
        &mut server,
        3,
        "create_calendar_event",
        json!({
            "title": "New Term Assembly",
            "startDate": "2027-01-05",
            "color": "emerald"
        }),
    ));
    let term_id = new_term["id"].as_str().expect("term id").to_string();

    // Seed linked Todos (1 open, 1 completed on performance; 1 open on conferences)
    let open_todo = server
        .vault()
        .create_calendar_todo(CreateCalendarTodoInput {
            title: "Send costume note".to_string(),
            due_date: Some("2026-12-10".to_string()),
            event_id: Some(perf_id.clone()),
            ..Default::default()
        })
        .expect("create open todo");
    let done_todo = server
        .vault()
        .create_calendar_todo(CreateCalendarTodoInput {
            title: "Book audio mic".to_string(),
            event_id: Some(perf_id.clone()),
            ..Default::default()
        })
        .expect("create done todo");
    server
        .vault()
        .set_calendar_todo_completed(SetCalendarTodoCompletedInput {
            id: done_todo.id.clone(),
            completed: true,
        })
        .expect("complete todo");
    let conf_todo = server
        .vault()
        .create_calendar_todo(CreateCalendarTodoInput {
            title: "Print conference schedule".to_string(),
            due_date: Some("2026-12-08".to_string()),
            event_id: Some(conf_id.clone()),
            ..Default::default()
        })
        .expect("create conf todo");

    // 4. list_calendar_events with startDate/endDate range includes linkedTodoCounts (total + open)
    let dec_events = parse_tool_ok(&call_tool(
        &mut server,
        4,
        "list_calendar_events",
        json!({
            "startDate": "2026-12-01",
            "endDate": "2026-12-31"
        }),
    ));
    assert_eq!(dec_events["totalCount"], 2);
    let events_arr = dec_events["events"].as_array().expect("events array");
    assert_eq!(events_arr[0]["id"], conf_id);
    assert_eq!(events_arr[0]["linkedTodoCounts"], json!({ "total": 1, "open": 1 }));
    assert_eq!(events_arr[1]["id"], perf_id);
    assert_eq!(events_arr[1]["linkedTodoCounts"], json!({ "total": 2, "open": 1 }));

    // 5. list_calendar_events with query matches title or notes case-insensitively
    let queried = parse_tool_ok(&call_tool(
        &mut server,
        5,
        "list_calendar_events",
        json!({ "query": "room 204" }),
    ));
    assert_eq!(queried["totalCount"], 1);
    assert_eq!(queried["events"][0]["id"], conf_id);

    // 6. list_calendar_events with no filters returns all 3 events (including 0/0 counts)
    let all_events = parse_tool_ok(&call_tool(
        &mut server,
        6,
        "list_calendar_events",
        json!({}),
    ));
    assert_eq!(all_events["totalCount"], 3);
    let term_entry = all_events["events"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["id"] == term_id)
        .expect("term event");
    assert_eq!(term_entry["linkedTodoCounts"], json!({ "total": 0, "open": 0 }));

    // 7. update_calendar_event reschedules performance, updates color, and clears notes;
    //    explicit linked Todo dueDate must stay untouched!
    let updated_perf = parse_tool_ok(&call_tool(
        &mut server,
        7,
        "update_calendar_event",
        json!({
            "id": perf_id,
            "startDate": "2026-12-20",
            "endDate": "2026-12-20",
            "color": "rose",
            "clearNotes": true
        }),
    ));
    assert_eq!(updated_perf["startDate"], "2026-12-20");
    assert_eq!(updated_perf["endDate"], "2026-12-20");
    assert_eq!(updated_perf["color"], "rose");
    assert_eq!(updated_perf["notes"], Value::Null);
    let untouched_todo = server
        .vault()
        .get_calendar_todo(&open_todo.id)
        .expect("open todo still exists");
    assert_eq!(untouched_todo.due_date.as_deref(), Some("2026-12-10"));

    // Clear times back to all-day on conferences
    let cleared_conf = parse_tool_ok(&call_tool(
        &mut server,
        8,
        "update_calendar_event",
        json!({
            "id": conf_id,
            "clearStartTime": true,
            "clearEndTime": true
        }),
    ));
    assert_eq!(cleared_conf["startTime"], Value::Null);
    assert_eq!(cleared_conf["endTime"], Value::Null);

    // 8. delete_calendar_event defaults deleteLinkedTodos=false -> unlinks linked Todos
    let deleted_perf = parse_tool_ok(&call_tool(
        &mut server,
        9,
        "delete_calendar_event",
        json!({ "id": perf_id }),
    ));
    assert_eq!(deleted_perf["deletedEventId"], perf_id);
    assert_eq!(deleted_perf["deleteLinkedTodos"], false);
    assert_eq!(deleted_perf["unlinkedTodoCount"], 2);
    assert_eq!(deleted_perf["deletedLinkedTodoCount"], 0);

    let unlinked_open = server
        .vault()
        .get_calendar_todo(&open_todo.id)
        .expect("open todo preserved as standalone");
    assert_eq!(unlinked_open.event_id, None);
    assert_eq!(unlinked_open.due_date.as_deref(), Some("2026-12-10"));
    let unlinked_done = server
        .vault()
        .get_calendar_todo(&done_todo.id)
        .expect("done todo preserved as standalone");
    assert_eq!(unlinked_done.event_id, None);

    // 9. delete_calendar_event with deleteLinkedTodos=true removes linked Todos too
    let deleted_conf = parse_tool_ok(&call_tool(
        &mut server,
        10,
        "delete_calendar_event",
        json!({
            "id": conf_id,
            "deleteLinkedTodos": true
        }),
    ));
    assert_eq!(deleted_conf["deletedEventId"], conf_id);
    assert_eq!(deleted_conf["deleteLinkedTodos"], true);
    assert_eq!(deleted_conf["unlinkedTodoCount"], 0);
    assert_eq!(deleted_conf["deletedLinkedTodoCount"], 1);
    assert!(server.vault().get_calendar_todo(&conf_todo.id).is_err());
    // Standalone todos survive
    assert!(server.vault().get_calendar_todo(&open_todo.id).is_ok());
}

#[test]
fn mcp_calendar_todo_crud_filters_linking_and_completion_lifecycle() {
    let dir = TempDir::new().expect("tempdir");
    let vault = Vault::create(&dir.path().join("CalendarTodoMcpVault")).expect("create vault");
    let mut server = McpServer::new(vault);

    // Create an event to link Todos against
    let fair = parse_tool_ok(&call_tool(
        &mut server,
        1,
        "create_calendar_event",
        json!({
            "title": "Science Fair",
            "startDate": "2026-12-18",
            "color": "emerald"
        }),
    ));
    let fair_id = fair["id"].as_str().expect("fair id").to_string();

    // 1. Undated Todo linked to event stays undated (never auto-inherits event date)
    let tinsel = parse_tool_ok(&call_tool(
        &mut server,
        2,
        "create_calendar_todo",
        json!({
            "title": "  Find extension cords  ",
            "notes": "Check storage closet",
            "eventId": fair_id
        }),
    ));
    let tinsel_id = tinsel["id"].as_str().expect("tinsel id").to_string();
    assert_eq!(tinsel["title"], "Find extension cords");
    assert_eq!(tinsel["notes"], "Check storage closet");
    assert_eq!(tinsel["dueDate"], Value::Null);
    assert_eq!(tinsel["eventId"], fair_id);
    assert_eq!(tinsel["completedAt"], Value::Null);

    // 2. Dated linked Todos
    let boards = parse_tool_ok(&call_tool(
        &mut server,
        3,
        "create_calendar_todo",
        json!({
            "title": "Order display boards",
            "dueDate": "2026-12-05",
            "eventId": fair_id
        }),
    ));
    let boards_id = boards["id"].as_str().expect("boards id").to_string();

    let sheets = parse_tool_ok(&call_tool(
        &mut server,
        4,
        "create_calendar_todo",
        json!({
            "title": "Print judging sheets",
            "dueDate": "2026-12-16",
            "eventId": fair_id
        }),
    ));
    let sheets_id = sheets["id"].as_str().expect("sheets id").to_string();

    // 3. Standalone undated Todo
    let easel = parse_tool_ok(&call_tool(
        &mut server,
        5,
        "create_calendar_todo",
        json!({
            "title": "Fix broken easel"
        }),
    ));
    let easel_id = easel["id"].as_str().expect("easel id").to_string();
    assert_eq!(easel["eventId"], Value::Null);
    assert_eq!(easel["dueDate"], Value::Null);

    // 4. Mark boards completed via set_calendar_todo_completed
    let boards_done = parse_tool_ok(&call_tool(
        &mut server,
        6,
        "set_calendar_todo_completed",
        json!({
            "id": boards_id,
            "completed": true
        }),
    ));
    assert!(boards_done["completedAt"].as_str().is_some());

    // 5. list_calendar_todos filter combinations:
    // Default (includeCompleted=true) returns all 4
    let all_todos = parse_tool_ok(&call_tool(
        &mut server,
        7,
        "list_calendar_todos",
        json!({}),
    ));
    assert_eq!(all_todos["totalCount"], 4);

    // includeCompleted: false excludes completed boards
    let open_only = parse_tool_ok(&call_tool(
        &mut server,
        8,
        "list_calendar_todos",
        json!({ "includeCompleted": false }),
    ));
    assert_eq!(open_only["totalCount"], 3);
    assert!(open_only["todos"]
        .as_array()
        .unwrap()
        .iter()
        .all(|t| t["id"] != boards_id));

    // eventId filter + includeCompleted: false
    let fair_open = parse_tool_ok(&call_tool(
        &mut server,
        9,
        "list_calendar_todos",
        json!({
            "eventId": fair_id,
            "includeCompleted": false
        }),
    ));
    assert_eq!(fair_open["totalCount"], 2);

    // dueAfter + dueBefore filter
    let due_range = parse_tool_ok(&call_tool(
        &mut server,
        10,
        "list_calendar_todos",
        json!({
            "dueAfter": "2026-12-10",
            "dueBefore": "2026-12-20"
        }),
    ));
    assert_eq!(due_range["totalCount"], 1);
    assert_eq!(due_range["todos"][0]["id"], sheets_id);

    // undatedOnly filter + eventId filter
    let undated_for_fair = parse_tool_ok(&call_tool(
        &mut server,
        11,
        "list_calendar_todos",
        json!({
            "undatedOnly": true,
            "eventId": fair_id
        }),
    ));
    assert_eq!(undated_for_fair["totalCount"], 1);
    assert_eq!(undated_for_fair["todos"][0]["id"], tinsel_id);

    // query filter matches notes case-insensitively
    let queried = parse_tool_ok(&call_tool(
        &mut server,
        12,
        "list_calendar_todos",
        json!({ "query": "CLOSET" }),
    ));
    assert_eq!(queried["totalCount"], 1);
    assert_eq!(queried["todos"][0]["id"], tinsel_id);

    // 6. update_calendar_todo: set dueDate, link event, then clear fields cleanly
    let updated_easel = parse_tool_ok(&call_tool(
        &mut server,
        13,
        "update_calendar_todo",
        json!({
            "id": easel_id,
            "title": "Repair wooden easel",
            "notes": "Need wood glue",
            "dueDate": "2026-12-11",
            "eventId": fair_id
        }),
    ));
    assert_eq!(updated_easel["title"], "Repair wooden easel");
    assert_eq!(updated_easel["notes"], "Need wood glue");
    assert_eq!(updated_easel["dueDate"], "2026-12-11");
    assert_eq!(updated_easel["eventId"], fair_id);

    let cleared_easel = parse_tool_ok(&call_tool(
        &mut server,
        14,
        "update_calendar_todo",
        json!({
            "id": easel_id,
            "clearNotes": true,
            "clearDueDate": true,
            "clearEventId": true
        }),
    ));
    assert_eq!(cleared_easel["notes"], Value::Null);
    assert_eq!(cleared_easel["dueDate"], Value::Null);
    assert_eq!(cleared_easel["eventId"], Value::Null);

    // 7. Re-open boards via set_calendar_todo_completed(false)
    let reopened = parse_tool_ok(&call_tool(
        &mut server,
        15,
        "set_calendar_todo_completed",
        json!({
            "id": boards_id,
            "completed": false
        }),
    ));
    assert_eq!(reopened["completedAt"], Value::Null);

    // 8. Delete Todo via delete_calendar_todo
    let deleted = parse_tool_ok(&call_tool(
        &mut server,
        16,
        "delete_calendar_todo",
        json!({ "id": easel_id }),
    ));
    assert_eq!(deleted["deletedTodoId"], easel_id);

    let remaining = parse_tool_ok(&call_tool(
        &mut server,
        17,
        "list_calendar_todos",
        json!({}),
    ));
    assert_eq!(remaining["totalCount"], 3);
}

#[test]
fn mcp_calendar_tools_enforce_vault_validation_and_strict_arguments() {
    let dir = TempDir::new().expect("tempdir");
    let vault = Vault::create(&dir.path().join("CalendarValidationVault")).expect("create vault");
    let mut server = McpServer::new(vault);

    // Seed one valid event and one valid todo for update validation checks
    let event = parse_tool_ok(&call_tool(
        &mut server,
        1,
        "create_calendar_event",
        json!({
            "title": "Winter Showcase",
            "startDate": "2026-12-18",
            "startTime": "14:00",
            "endTime": "16:00"
        }),
    ));
    let event_id = event["id"].as_str().expect("event id").to_string();

    let todo = parse_tool_ok(&call_tool(
        &mut server,
        2,
        "create_calendar_todo",
        json!({
            "title": "Confirm seating chart"
        }),
    ));
    let todo_id = todo["id"].as_str().expect("todo id").to_string();

    let invalid_cases: Vec<(&str, Value)> = vec![
        // Unknown fields rejected
        ("list_calendar_events", json!({ "unknownField": true })),
        ("list_calendar_todos", json!({ "unknownField": true })),
        // Invalid date formats & inverted ranges
        (
            "list_calendar_events",
            json!({ "startDate": "2026-12-20", "endDate": "2026-12-10" }),
        ),
        (
            "create_calendar_event",
            json!({ "title": "   ", "startDate": "2026-12-18" }),
        ),
        (
            "create_calendar_event",
            json!({ "title": "Bad Date", "startDate": "2026-02-30" }),
        ),
        (
            "create_calendar_event",
            json!({ "title": "Unpadded", "startDate": "2026-12-5" }),
        ),
        (
            "create_calendar_event",
            json!({ "title": "Inverted", "startDate": "2026-12-18", "endDate": "2026-12-17" }),
        ),
        // Invalid times
        (
            "create_calendar_event",
            json!({ "title": "End without start", "startDate": "2026-12-18", "endTime": "16:00" }),
        ),
        (
            "create_calendar_event",
            json!({ "title": "End before start", "startDate": "2026-12-18", "startTime": "16:00", "endTime": "15:00" }),
        ),
        (
            "create_calendar_event",
            json!({ "title": "Bad time", "startDate": "2026-12-18", "startTime": "25:00" }),
        ),
        // Invalid swatch color
        (
            "create_calendar_event",
            json!({ "title": "Bad color", "startDate": "2026-12-18", "color": "magenta" }),
        ),
        // Update event invariants: clearing startTime while endTime still exists, contradictory flags, missing ID
        (
            "update_calendar_event",
            json!({ "id": event_id, "clearStartTime": true }),
        ),
        (
            "update_calendar_event",
            json!({ "id": event_id, "startTime": "09:00", "clearStartTime": true }),
        ),
        (
            "update_calendar_event",
            json!({ "id": "missing-event", "title": "Nope" }),
        ),
        ("delete_calendar_event", json!({ "id": "missing-event" })),
        // Todo validation errors
        (
            "list_calendar_todos",
            json!({ "dueAfter": "2026-12-20", "dueBefore": "2026-12-10" }),
        ),
        (
            "list_calendar_todos",
            json!({ "undatedOnly": true, "dueBefore": "2026-12-20" }),
        ),
        (
            "list_calendar_todos",
            json!({ "undatedOnly": true, "dueAfter": "2026-12-01" }),
        ),
        ("create_calendar_todo", json!({ "title": "   " })),
        (
            "create_calendar_todo",
            json!({ "title": "Bad due", "dueDate": "2026-13-01" }),
        ),
        (
            "create_calendar_todo",
            json!({ "title": "Missing link", "eventId": "nonexistent-event" }),
        ),
        (
            "update_calendar_todo",
            json!({ "id": todo_id, "dueDate": "2026-12-10", "clearDueDate": true }),
        ),
        (
            "update_calendar_todo",
            json!({ "id": todo_id, "eventId": "nonexistent-event" }),
        ),
        (
            "update_calendar_todo",
            json!({ "id": "missing-todo", "title": "Nope" }),
        ),
        (
            "set_calendar_todo_completed",
            json!({ "id": "missing-todo", "completed": true }),
        ),
        ("delete_calendar_todo", json!({ "id": "missing-todo" })),
    ];

    for (idx, (tool, args)) in invalid_cases.into_iter().enumerate() {
        let resp = call_tool(&mut server, 100 + idx as u64, tool, args.clone());
        assert!(
            resp.get("error").is_none(),
            "tool {tool} validation error must return tool-level isError, not JSON-RPC error: {resp}"
        );
        assert_eq!(
            resp["result"]["isError"], true,
            "expected {tool} with args {args} to return isError: true, got {resp}"
        );
    }
}

#[test]
fn mcp_vault_overview_includes_30_day_upcoming_calendar_events_and_todo_counts() {
    let dir = TempDir::new().expect("tempdir");
    let vault = Vault::create(&dir.path().join("CalendarOverviewVault")).expect("create vault");
    let mut server = McpServer::new(vault);

    let today = Local::now().date_naive();
    let fmt = |offset: i64| -> String {
        (today + ChronoDuration::days(offset))
            .format("%Y-%m-%d")
            .to_string()
    };

    // Past event (ended yesterday) -> must be excluded
    parse_tool_ok(&call_tool(
        &mut server,
        1,
        "create_calendar_event",
        json!({
            "title": "Past Assembly",
            "startDate": fmt(-3),
            "endDate": fmt(-1)
        }),
    ));

    // Ongoing multi-day event (started 2 days ago, ends tomorrow) -> included
    let ongoing = parse_tool_ok(&call_tool(
        &mut server,
        2,
        "create_calendar_event",
        json!({
            "title": "Spirit Week",
            "startDate": fmt(-2),
            "endDate": fmt(1),
            "color": "rose"
        }),
    ));
    let ongoing_id = ongoing["id"].as_str().expect("ongoing id").to_string();

    // Event today with time -> included
    let today_event = parse_tool_ok(&call_tool(
        &mut server,
        3,
        "create_calendar_event",
        json!({
            "title": "Staff Meeting",
            "startDate": fmt(0),
            "startTime": "15:30",
            "endTime": "16:30",
            "color": "sky"
        }),
    ));
    let today_event_id = today_event["id"].as_str().expect("today event id").to_string();

    // Event on day +30 boundary -> included
    let boundary_event = parse_tool_ok(&call_tool(
        &mut server,
        4,
        "create_calendar_event",
        json!({
            "title": "Month-End Showcase",
            "startDate": fmt(30),
            "color": "amber"
        }),
    ));
    let boundary_event_id = boundary_event["id"]
        .as_str()
        .expect("boundary id")
        .to_string();

    // Event on day +31 (outside 30-day window) -> excluded
    parse_tool_ok(&call_tool(
        &mut server,
        5,
        "create_calendar_event",
        json!({
            "title": "Far Future Field Trip",
            "startDate": fmt(31)
        }),
    ));

    // Todos:
    // 1. Overdue open (linked to ongoing)
    parse_tool_ok(&call_tool(
        &mut server,
        6,
        "create_calendar_todo",
        json!({
            "title": "Order spirit ribbons",
            "dueDate": fmt(-2),
            "eventId": ongoing_id
        }),
    ));
    // 2. Overdue completed (linked to ongoing) -> excluded from open/overdue/openLinkedTodoCount
    let done_overdue = parse_tool_ok(&call_tool(
        &mut server,
        7,
        "create_calendar_todo",
        json!({
            "title": "Send spirit flyer",
            "dueDate": fmt(-3),
            "eventId": ongoing_id
        }),
    ));
    parse_tool_ok(&call_tool(
        &mut server,
        8,
        "set_calendar_todo_completed",
        json!({
            "id": done_overdue["id"],
            "completed": true
        }),
    ));
    // 3. Due today open (linked to today_event)
    parse_tool_ok(&call_tool(
        &mut server,
        9,
        "create_calendar_todo",
        json!({
            "title": "Print agenda copies",
            "dueDate": fmt(0),
            "eventId": today_event_id
        }),
    ));
    // 4. Future dated open
    parse_tool_ok(&call_tool(
        &mut server,
        10,
        "create_calendar_todo",
        json!({
            "title": "Confirm gym booking",
            "dueDate": fmt(10),
            "eventId": boundary_event_id
        }),
    ));
    // 5. Undated open standalone
    parse_tool_ok(&call_tool(
        &mut server,
        11,
        "create_calendar_todo",
        json!({
            "title": "Fix art cart wheel"
        }),
    ));

    // Read both get_vault_overview tool and vault://overview resource
    let tool_overview = parse_tool_ok(&call_tool(
        &mut server,
        12,
        "get_vault_overview",
        json!({}),
    ));
    let resource_resp = send_request(
        &mut server,
        &json!({
            "jsonrpc": "2.0",
            "id": 13,
            "method": "resources/read",
            "params": { "uri": "vault://overview" }
        }),
    );
    let resource_overview: Value = serde_json::from_str(
        resource_resp["result"]["contents"][0]["text"]
            .as_str()
            .expect("overview resource text"),
    )
    .expect("valid overview resource json");

    assert_eq!(tool_overview, resource_overview);

    let cal = &tool_overview["calendar"];
    assert_eq!(cal["asOfDate"], fmt(0));
    assert_eq!(cal["windowEndDate"], fmt(30));
    assert_eq!(cal["upcomingEventCount"], 3);
    assert_eq!(cal["openTodoCount"], 4);
    assert_eq!(cal["overdueTodoCount"], 1);
    assert_eq!(cal["dueTodayTodoCount"], 1);

    let upcoming = cal["upcomingEvents"].as_array().expect("upcomingEvents array");
    let upcoming_ids: Vec<&str> = upcoming
        .iter()
        .map(|e| e["id"].as_str().expect("id"))
        .collect();
    assert_eq!(
        upcoming_ids,
        vec![
            ongoing_id.as_str(),
            today_event_id.as_str(),
            boundary_event_id.as_str(),
        ]
    );
    assert_eq!(upcoming[0]["openLinkedTodoCount"], 1);
    assert_eq!(upcoming[1]["startTime"], "15:30");
    assert_eq!(upcoming[1]["endTime"], "16:30");
    assert_eq!(upcoming[1]["openLinkedTodoCount"], 1);
    assert_eq!(upcoming[2]["openLinkedTodoCount"], 1);

    assert_eq!(
        tool_overview["calendarTools"],
        json!([
            "list_calendar_events",
            "create_calendar_event",
            "update_calendar_event",
            "delete_calendar_event",
            "list_calendar_todos",
            "create_calendar_todo",
            "update_calendar_todo",
            "set_calendar_todo_completed",
            "delete_calendar_todo"
        ])
    );
}

#[test]
fn mcp_calendar_writes_trigger_live_db_watcher_and_snapshot_refresh() {
    let dir = TempDir::new().expect("tempdir");
    let vault_root = dir.path().join("CalendarLiveSyncVault");
    Vault::create(&vault_root).expect("create vault");

    let cubby_vault = Arc::new(Mutex::new(
        Vault::open(&vault_root).expect("open cubby vault"),
    ));
    let initial_data_version = cubby_vault
        .lock()
        .expect("lock")
        .data_version()
        .expect("initial data_version");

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

    let mcp_vault = Vault::open(&vault_root).expect("open mcp vault");
    let mut server = McpServer::new(mcp_vault);

    let ev = parse_tool_ok(&call_tool(
        &mut server,
        1,
        "create_calendar_event",
        json!({
            "title": "Christmas Performance",
            "startDate": "2026-12-18",
            "color": "amber"
        }),
    ));
    let ev_id = ev["id"].as_str().expect("ev id").to_string();

    parse_tool_ok(&call_tool(
        &mut server,
        2,
        "create_calendar_todo",
        json!({
            "title": "Order stage tinsel",
            "eventId": ev_id
        }),
    ));

    notify_rx
        .recv_timeout(Duration::from_secs(3))
        .expect("VaultDbWatcher must fire refresh notification after MCP calendar write");
    assert!(notify_count.load(Ordering::SeqCst) >= 1);

    let cubby = cubby_vault.lock().expect("lock cubby");
    assert!(
        cubby.data_version().expect("data_version") > initial_data_version,
        "PRAGMA data_version must advance after MCP calendar writes"
    );
    let snapshot = cubby
        .get_vault_snapshot(VaultSnapshotInput {
            nav_selection: NavSelection::Calendar,
            ..Default::default()
        })
        .expect("snapshot");
    assert_eq!(snapshot.calendar_events.len(), 1);
    assert_eq!(snapshot.calendar_events[0].title, "Christmas Performance");
    assert_eq!(snapshot.calendar_todos.len(), 1);
    assert_eq!(snapshot.calendar_todos[0].title, "Order stage tinsel");

    watcher.stop();
}

