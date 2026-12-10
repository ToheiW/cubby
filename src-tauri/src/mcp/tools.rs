use serde_json::Value;

use crate::mcp::printing::PrintingContext;
use crate::mcp::protocol::{ToolCallResult, ToolDefinition};
use crate::mcp::{
    assets, calendar, inbox_triage, inspect, lessons, overview, prep, printing, search, taxonomy,
    timetable,
};
use crate::quicklook::{MacOsQuickLookThumbnailer, QuickLookThumbnailer};
use crate::vault::Vault;

pub fn list_tools() -> Vec<ToolDefinition> {
    let mut tools = vec![
        overview::overview_tool_definition(),
        inspect::inspect_item_tool_definition(),
    ];
    tools.extend(search::tool_definitions());
    tools.extend(inbox_triage::tool_definitions());
    tools.extend(lessons::tool_definitions());
    tools.extend(taxonomy::tool_definitions());
    tools.extend(assets::tool_definitions());
    tools.extend(timetable::tool_definitions());
    tools.extend(prep::tool_definitions());
    tools.extend(calendar::tool_definitions());
    tools.extend(printing::tool_definitions());
    tools
}

pub fn call_tool(vault: &mut Vault, name: &str, arguments: Value) -> ToolCallResult {
    call_tool_with_thumbnailer(vault, &MacOsQuickLookThumbnailer, name, arguments)
}

pub fn call_tool_with_thumbnailer(
    vault: &mut Vault,
    thumbnailer: &dyn QuickLookThumbnailer,
    name: &str,
    arguments: Value,
) -> ToolCallResult {
    let mut printing_ctx = PrintingContext::default();
    call_tool_with_context(vault, thumbnailer, &mut printing_ctx, name, arguments)
}

pub fn call_tool_with_context(
    vault: &mut Vault,
    thumbnailer: &dyn QuickLookThumbnailer,
    printing_ctx: &mut PrintingContext,
    name: &str,
    arguments: Value,
) -> ToolCallResult {
    match name {
        "printer_status"
        | "list_print_profiles"
        | "plan_timetable_day_print"
        | "plan_timetable_week_print"
        | "plan_file_print_batch"
        | "submit_print_batch" => printing::call_tool(vault, printing_ctx, name, arguments)
            .unwrap_or_else(|| ToolCallResult::error(format!("Unknown tool: {name}"))),
        "get_weekly_prep_checklist"
        | "set_weekly_prep_step"
        | "update_weekly_prep_steps"
        | "update_asset_prep_config" => prep::call_tool(vault, name, arguments)
            .unwrap_or_else(|| ToolCallResult::error(format!("Unknown tool: {name}"))),
        "list_calendar_events"
        | "create_calendar_event"
        | "update_calendar_event"
        | "delete_calendar_event"
        | "list_calendar_todos"
        | "create_calendar_todo"
        | "update_calendar_todo"
        | "set_calendar_todo_completed"
        | "delete_calendar_todo" => calendar::call_tool(vault, name, arguments)
            .unwrap_or_else(|| ToolCallResult::error(format!("Unknown tool: {name}"))),
        "get_vault_overview" => overview::handle_get_vault_overview(vault, arguments),
        "inspect_item" => inspect::handle_inspect_item(vault, thumbnailer, arguments),
        "file_inbox_items" | "trash_inbox_items" => {
            inbox_triage::try_call_tool(vault, name, &arguments)
                .unwrap_or_else(|| ToolCallResult::error(format!("Unknown tool: {name}")))
        }
        "create_lesson" => lessons::handle_create_lesson(vault, arguments),
        "update_lesson" => lessons::handle_update_lesson(vault, arguments),
        "create_theme" | "update_theme" | "rename_tag" => {
            taxonomy::call_tool(vault, name, arguments)
                .unwrap_or_else(|| ToolCallResult::error(format!("Unknown tool: {name}")))
        }
        "save_generated_file_asset"
        | "import_files_to_vault"
        | "add_to_inbox"
        | "create_text_asset"
        | "update_asset"
        | "manage_asset_group" => assets::call_tool(vault, name, arguments)
            .unwrap_or_else(|| ToolCallResult::error(format!("Unknown tool: {name}"))),
        "search_vault" | "get_lesson" | "get_asset" | "list_inbox" => {
            search::call_tool(vault, name, arguments)
                .unwrap_or_else(|| ToolCallResult::error(format!("Unknown tool: {name}")))
        }
        _ => timetable::call_tool(vault, name, arguments)
            .unwrap_or_else(|| ToolCallResult::error(format!("Unknown tool: {name}"))),
    }
}
