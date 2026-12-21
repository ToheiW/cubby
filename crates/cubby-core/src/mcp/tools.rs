use serde_json::Value;

#[cfg(feature = "printing")]
use crate::mcp::printing::PrintingContext;
use crate::mcp::printing::mobile::{
    call_mobile_tool, MobilePrintingContext, EMBEDDED_MOBILE_DIRECT_PRINTING_TOOL_NAMES,
};
use crate::mcp::protocol::{ToolCallResult, ToolDefinition};
use crate::mcp::{
    assets, calendar, classroom, inbox_triage, inspect, lessons, overview, planning, prep, printing,
    search, taxonomy, timetable, McpMode,
};
use crate::quicklook::{NoopQuickLookThumbnailer, QuickLookThumbnailer};
use crate::vault::Vault;

/// Tools that depend on macOS local disk paths or local CUPS printing and are excluded
/// when running in [`McpMode::EmbeddedMobile`] without a mobile print backend attached.
pub const DESKTOP_ONLY_TOOL_NAMES: &[&str] = &[
    "import_files_to_vault",
    "add_to_inbox",
    "replace_asset_file",
    "printer_status",
    "plan_timetable_day_print",
    "plan_timetable_week_print",
    "plan_file_print_batch",
    "submit_print_batch",
];

/// Tools that ALWAYS depend on macOS local disk paths and are NEVER exposed in
/// [`McpMode::EmbeddedMobile`], even when a [`crate::mcp::printing::MobilePrintBackend`] is attached.
pub const STRICTLY_DESKTOP_ONLY_TOOL_NAMES: &[&str] = &[
    "import_files_to_vault",
    "add_to_inbox",
    "replace_asset_file",
    "plan_file_print_batch",
];

pub fn is_tool_enabled_for_mode(name: &str, mode: McpMode) -> bool {
    is_tool_enabled_for_mode_with_mobile(name, mode, false)
}

pub fn is_tool_enabled_for_mode_with_mobile(
    name: &str,
    mode: McpMode,
    has_mobile_printing: bool,
) -> bool {
    match mode {
        McpMode::EmbeddedMobile => {
            if STRICTLY_DESKTOP_ONLY_TOOL_NAMES.contains(&name) {
                return false;
            }
            if has_mobile_printing {
                true
            } else {
                !DESKTOP_ONLY_TOOL_NAMES.contains(&name) && name != "plan_asset_print_batch"
            }
        }
        McpMode::LocalDesktop => {
            if name == "plan_asset_print_batch" {
                return false;
            }
            #[cfg(not(feature = "printing"))]
            if printing::CUPS_PRINTING_TOOL_NAMES.contains(&name) {
                return false;
            }
            true
        }
    }
}

pub fn list_tools() -> Vec<ToolDefinition> {
    list_tools_for_mode(McpMode::LocalDesktop)
}

pub fn list_tools_for_mode(mode: McpMode) -> Vec<ToolDefinition> {
    list_tools_for_mode_with_mobile(mode, false)
}

pub fn list_tools_for_mode_with_mobile(
    mode: McpMode,
    has_mobile_printing: bool,
) -> Vec<ToolDefinition> {
    let mut tools = vec![
        overview::overview_tool_definition_for_mode_and_mobile(mode, has_mobile_printing),
        inspect::inspect_item_tool_definition(),
    ];
    tools.extend(search::tool_definitions());
    tools.extend(inbox_triage::tool_definitions());
    tools.extend(lessons::tool_definitions());
    tools.extend(taxonomy::tool_definitions());
    tools.extend(assets::tool_definitions_for_mode(mode));
    tools.extend(timetable::tool_definitions());
    tools.extend(prep::tool_definitions_for_mode(mode));
    tools.extend(calendar::tool_definitions());
    tools.extend(classroom::tool_definitions());
    tools.extend(planning::tool_definitions());
    tools.extend(printing::tool_definitions_for_mode_and_mobile(
        mode,
        has_mobile_printing,
    ));
    tools.retain(|tool| is_tool_enabled_for_mode_with_mobile(&tool.name, mode, has_mobile_printing));
    tools
}

pub fn call_tool(vault: &mut Vault, name: &str, arguments: Value) -> ToolCallResult {
    call_tool_with_thumbnailer(vault, &NoopQuickLookThumbnailer, name, arguments)
}

pub fn call_tool_with_thumbnailer(
    vault: &mut Vault,
    thumbnailer: &dyn QuickLookThumbnailer,
    name: &str,
    arguments: Value,
) -> ToolCallResult {
    #[cfg(feature = "printing")]
    {
        let mut printing_ctx = PrintingContext::default();
        call_tool_with_context_for_mode(
            vault,
            thumbnailer,
            &mut printing_ctx,
            McpMode::LocalDesktop,
            name,
            arguments,
        )
    }
    #[cfg(not(feature = "printing"))]
    {
        call_tool_without_printing(
            vault,
            thumbnailer,
            None,
            McpMode::LocalDesktop,
            name,
            arguments,
        )
    }
}

#[cfg(feature = "printing")]
pub fn call_tool_with_context(
    vault: &mut Vault,
    thumbnailer: &dyn QuickLookThumbnailer,
    printing_ctx: &mut PrintingContext,
    name: &str,
    arguments: Value,
) -> ToolCallResult {
    call_tool_with_context_for_mode(
        vault,
        thumbnailer,
        printing_ctx,
        McpMode::LocalDesktop,
        name,
        arguments,
    )
}

#[cfg(feature = "printing")]
pub fn call_tool_with_context_for_mode(
    vault: &mut Vault,
    thumbnailer: &dyn QuickLookThumbnailer,
    printing_ctx: &mut PrintingContext,
    mode: McpMode,
    name: &str,
    arguments: Value,
) -> ToolCallResult {
    call_tool_with_context_and_mobile(
        vault,
        thumbnailer,
        printing_ctx,
        None,
        mode,
        name,
        arguments,
    )
}

#[cfg(feature = "printing")]
pub(crate) fn call_tool_with_context_and_mobile(
    vault: &mut Vault,
    thumbnailer: &dyn QuickLookThumbnailer,
    printing_ctx: &mut PrintingContext,
    mobile_printing: Option<&mut MobilePrintingContext>,
    mode: McpMode,
    name: &str,
    arguments: Value,
) -> ToolCallResult {
    let has_mobile_printing = mode == McpMode::EmbeddedMobile && mobile_printing.is_some();
    if !is_tool_enabled_for_mode_with_mobile(name, mode, has_mobile_printing) {
        return ToolCallResult::error(format!(
            "Tool '{name}' is not available in embedded mobile mode."
        ));
    }

    if mode == McpMode::EmbeddedMobile {
        if let Some(mobile_ctx) = mobile_printing {
            if EMBEDDED_MOBILE_DIRECT_PRINTING_TOOL_NAMES.contains(&name) {
                return call_mobile_tool(vault, mobile_ctx, name, arguments)
                    .unwrap_or_else(|| ToolCallResult::error(format!("Unknown tool: {name}")));
            }
        }
    }

    match name {
        "printer_status"
        | "plan_timetable_day_print"
        | "plan_timetable_week_print"
        | "plan_file_print_batch"
        | "submit_print_batch" => printing::call_tool(vault, printing_ctx, name, arguments)
            .unwrap_or_else(|| ToolCallResult::error(format!("Unknown tool: {name}"))),
        _ => dispatch_core_tool(vault, thumbnailer, mode, has_mobile_printing, name, arguments),
    }
}

#[cfg(not(feature = "printing"))]
pub(crate) fn call_tool_without_printing(
    vault: &mut Vault,
    thumbnailer: &dyn QuickLookThumbnailer,
    mobile_printing: Option<&mut MobilePrintingContext>,
    mode: McpMode,
    name: &str,
    arguments: Value,
) -> ToolCallResult {
    let has_mobile_printing = mode == McpMode::EmbeddedMobile && mobile_printing.is_some();
    if !is_tool_enabled_for_mode_with_mobile(name, mode, has_mobile_printing) {
        if mode == McpMode::EmbeddedMobile {
            return ToolCallResult::error(format!(
                "Tool '{name}' is not available in embedded mobile mode."
            ));
        }
        return ToolCallResult::error(format!(
            "Tool '{name}' is not available because desktop printing is disabled."
        ));
    }

    if mode == McpMode::EmbeddedMobile {
        if let Some(mobile_ctx) = mobile_printing {
            if EMBEDDED_MOBILE_DIRECT_PRINTING_TOOL_NAMES.contains(&name) {
                return call_mobile_tool(vault, mobile_ctx, name, arguments)
                    .unwrap_or_else(|| ToolCallResult::error(format!("Unknown tool: {name}")));
            }
        }
    }

    dispatch_core_tool(vault, thumbnailer, mode, has_mobile_printing, name, arguments)
}

fn dispatch_core_tool(
    vault: &mut Vault,
    thumbnailer: &dyn QuickLookThumbnailer,
    mode: McpMode,
    has_mobile_printing: bool,
    name: &str,
    arguments: Value,
) -> ToolCallResult {
    match name {
        "list_print_profiles" => printing::handle_list_print_profiles(vault, arguments),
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
        "get_classroom_roster"
        | "get_coverage_radar"
        | "list_observations"
        | "list_unsorted_notes"
        | "list_monthly_reports"
        | "get_monthly_report"
        | "list_photo_activities"
        | "get_semester_photo_report_summary"
        | "create_observation"
        | "update_observation"
        | "capture_unsorted_note"
        | "triage_unsorted_note"
        | "upsert_collation_group"
        | "save_monthly_report_draft"
        | "delete_observation"
        | "dismiss_unsorted_note" => classroom::call_tool(vault, name, arguments)
            .unwrap_or_else(|| ToolCallResult::error(format!("Unknown tool: {name}"))),
        "list_lesson_reflections"
        | "add_lesson_reflection"
        | "update_lesson_reflection"
        | "delete_lesson_reflection"
        | "get_planning_insights"
        | "update_class_teaching_pulse" => planning::call_tool(vault, name, arguments)
            .unwrap_or_else(|| ToolCallResult::error(format!("Unknown tool: {name}"))),
        "get_vault_overview" => overview::handle_get_vault_overview_for_mode_and_mobile(
            vault,
            mode,
            has_mobile_printing,
            arguments,
        ),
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
        | "replace_asset_file"
        | "create_text_asset"
        | "update_asset"
        | "manage_asset_group" => assets::call_tool_for_mode(vault, mode, name, arguments)
            .unwrap_or_else(|| ToolCallResult::error(format!("Unknown tool: {name}"))),
        "search_vault" | "get_lesson" | "get_asset" | "list_inbox" => {
            search::call_tool(vault, name, arguments)
                .unwrap_or_else(|| ToolCallResult::error(format!("Unknown tool: {name}")))
        }
        _ => timetable::call_tool(vault, name, arguments)
            .unwrap_or_else(|| ToolCallResult::error(format!("Unknown tool: {name}"))),
    }
}
