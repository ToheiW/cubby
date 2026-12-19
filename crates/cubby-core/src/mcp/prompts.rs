use serde_json::Value;

use crate::mcp::protocol::{
    GetPromptResult, JsonRpcError, PromptArgument, PromptContent, PromptDefinition, PromptMessage,
};
use crate::vault::Vault;

pub const TRIAGE_INBOX_PROMPT: &str = "triage-inbox";
pub const SAVE_TO_VAULT_PROMPT: &str = "save-to-vault";
pub const PLAN_WEEK_PROMPT: &str = "plan-week";
pub const PRINT_BATCH_PROMPT: &str = "print-batch";
pub const TRIAGE_UNSORTED_NOTES_PROMPT: &str = "triage-unsorted-notes";
pub const DRAFT_MONTHLY_REPORT_PROMPT: &str = "draft-monthly-report";
pub const REFRESH_CLASS_PULSE_PROMPT: &str = "refresh-class-pulse";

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
        PromptDefinition {
            name: PLAN_WEEK_PROMPT.to_string(),
            description: "Plan a Timetable Week using existing Lessons, Assets, and Asset Groups in the Vault while respecting Days Off, hidden rows, and noPlanNeeded soft hints, consulting get_planning_insights (pinned Active Theme, Class Pulse, recent Lesson Reflections and Observations) as lightweight soft guidance, batch-scheduling Slots and the Unscheduled Tray, and concluding with the weekly Prop checklist and missing-file warnings.".to_string(),
            arguments: vec![
                PromptArgument {
                    name: "week_date".to_string(),
                    description: "Optional YYYY-MM-DD date within the target Timetable Week (normalized to Monday; defaults to the current week when omitted).".to_string(),
                    required: false,
                },
                PromptArgument {
                    name: "goal".to_string(),
                    description: "Optional Theme, topic, or teaching goal for the Timetable Week."
                        .to_string(),
                    required: false,
                },
            ],
        },
        PromptDefinition {
            name: PRINT_BATCH_PROMPT.to_string(),
            description: "Plan and physically print a Timetable day, a Timetable Week, specific Vault Assets, or local files via CUPS: check printer_status and list_print_profiles, build a read-only print plan first, review files/settings/sheet counts/warnings with the teacher, and only call submit_print_batch after explicit confirmation.".to_string(),
            arguments: vec![PromptArgument {
                name: "target".to_string(),
                description: "Optional description of what to print (e.g. a date like '2026-12-10', 'this week', an Asset title/ID, or local file paths).".to_string(),
                required: false,
            }],
        },
        PromptDefinition {
            name: TRIAGE_UNSORTED_NOTES_PROMPT.to_string(),
            description: "Triage waiting Classroom Unsorted Notes into structured Observations: inspect the Class roster and Learning Domains first, split multi-Student notes atomically with triage_unsorted_note without guessing ambiguous Student names, and ask for explicit confirmation before calling dismiss_unsorted_note.".to_string(),
            arguments: vec![
                PromptArgument {
                    name: "class_id".to_string(),
                    description: "Optional Class ID to triage (defaults to the active Class)."
                        .to_string(),
                    required: false,
                },
                PromptArgument {
                    name: "focus".to_string(),
                    description: "Optional subset or topic of Unsorted Notes to focus on."
                        .to_string(),
                    required: false,
                },
            ],
        },
        PromptDefinition {
            name: DRAFT_MONTHLY_REPORT_PROMPT.to_string(),
            description: "Draft a Student's Monthly Report narrative from collated Classroom Observations: read get_monthly_report, organize prose under the Class's Report Sections, avoid reusing Quotes already cited in earlier Monthly Reports, optionally maintain Collation Groups while respecting teacher unfold overrides, and never overwrite teacher_edited drafts without explicit confirmation.".to_string(),
            arguments: vec![
                PromptArgument {
                    name: "report_id".to_string(),
                    description: "Optional Monthly Report ID to draft.".to_string(),
                    required: false,
                },
                PromptArgument {
                    name: "student_name".to_string(),
                    description: "Optional Student name when report_id is not yet known."
                        .to_string(),
                    required: false,
                },
            ],
        },
        PromptDefinition {
            name: REFRESH_CLASS_PULSE_PROMPT.to_string(),
            description: "Refresh a Class's Class Pulse from recent Observations and Lesson Reflections: call get_planning_insights with mode 'refresh', draft 5–8 concise class-level bullets (no individual Student names) while preserving the pinned Active Theme, show the teacher a before/after diff, and only call update_class_teaching_pulse after approval (never overwriting a teacher-edited pulse without explicit confirmation).".to_string(),
            arguments: vec![PromptArgument {
                name: "class_id".to_string(),
                description: "Optional Class ID to refresh (defaults to the active Class)."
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
        PLAN_WEEK_PROMPT => {
            let week_date = optional_string_arg(&arguments, "week_date")?;
            let goal = optional_string_arg(&arguments, "goal")?;

            let mut context_lines = String::new();
            if let Some(date) = week_date {
                context_lines.push_str(&format!("\nTarget week date requested by the teacher: {date}"));
            }
            if let Some(goal_text) = goal {
                context_lines.push_str(&format!("\nWeekly Theme or teaching goal: {goal_text}"));
            }
            if !context_lines.is_empty() {
                context_lines.push('\n');
            }

            let text = format!(
                "Plan a Timetable Week in the Vault \"{vault_name}\" following these steps:\n\
{context_lines}\n\
1. Read `vault://overview` (or call `get_vault_overview`) to inspect existing Themes, Tags, and the lightweight Timetable summary (`currentWeekStartDate`, `plannedWeekCount`, `hasScheduleTemplate`), and inspect `vault://schedule-template` (or call `get_schedule_template`) when helpful.\n\
2. Call `get_timetable_week` for the target `week_date` (or omit `week_date` for the current week) to inspect the weekly grid: active weekdays with `dayName`/`date`, Days Off, hidden rows, existing placements, and each Slot's effective label and `effectiveNoPlanNeeded` soft hint.\n\
3. Call `list_timetable_weeks` to review recent planned Timetable Weeks (or check when specific Lessons, Assets, or Asset Groups were last scheduled) to keep continuity and avoid unintended repetition—or use `manage_timetable_week` (`copy_week`) if the teacher wants to reuse a prior week.\n\
4. Respect the week's schedule structure and soft-hint guardrails:\n\
   - Avoid scheduling new activities on Days Off, hidden rows, or Slots marked `noPlanNeeded` unless the teacher explicitly asks (if you intentionally write there, review the returned `warnings`).\n\
   - Use `manage_timetable_week` if the teacher asks to set a week note, mark or clear Days Off, toggle an extra day, tweak week-only rows, or sync with the Schedule Template.\n\
5. Call `get_planning_insights` (default `mode: \"delta\"`) for the target Class and use it only as lightweight, soft guidance: anchor the week on the pinned Active Theme (`activeTheme` / `themeFocusNote`) unless the teacher's goal says otherwise, and treat the Class Pulse, recent Lesson Reflections, and recent Observations as evolving soft hints, never rigid constraints or bans (toddlers change weekly and single off-days happen)—use them to gently calibrate pacing, prep, and scaffolding rather than refusing activity types. Keep any newly drafted reusable Lessons class-wide and free of individual Student names unless the teacher asks for individual differentiation. If `staleness.isStale` is true or there is no Class Pulse, offer (do not force) the `refresh-class-pulse` workflow.\n\
6. Search existing Lessons, Assets, and Asset Groups in the Vault first using `search_vault` (and `get_lesson` / `get_asset` for details, including each Lesson's `recentReflections`) before creating any new Lessons or Assets.\n\
7. Schedule items efficiently in a single atomic batch with `schedule_timetable_items` across target Slots and the Unscheduled Tray (using flexible weekday names or ISO 1–7 integers and explicit `week_row_id` values), and use `update_timetable_slot` for any Slot notes, label overrides, time overrides, or `noPlanNeeded` overrides.\n\
8. Finish by calling `get_timetable_week` with `include_prep_summary: true` (and `get_weekly_prep_checklist` if you want to focus on remaining Prep Steps) and present a concise summary of the planned Timetable Week, the weekly Prep Checklist readiness (remaining Print/Laminate/Cut/custom Prep Steps vs Already Made items), the weekly Prop checklist (`propsByLesson` and `deduplicatedProps`), any `missingAssets` warnings, excluded inactive items, and the Bundle size estimate. If the teacher wants to print the remaining printable Assets, plan first with `plan_timetable_week_print` or `plan_timetable_day_print` and only call `submit_print_batch` after explicit confirmation."
            );

            Ok(GetPromptResult {
                description: "Workflow prompt for planning a Timetable Week using existing Vault materials and producing a weekly Prop checklist.".to_string(),
                messages: vec![PromptMessage {
                    role: "user".to_string(),
                    content: PromptContent::Text { text },
                }],
            })
        }
        PRINT_BATCH_PROMPT => {
            let target = optional_string_arg(&arguments, "target")?;
            let target_line = target
                .map(|t| format!("\nPrint target requested by the teacher: {t}\n"))
                .unwrap_or_default();

            let text = format!(
                "Plan and submit a print batch for the Vault \"{vault_name}\" following these exact two-step safety rules:\n\
{target_line}\n\
1. Check printer readiness with `printer_status` and inspect saved Vault Print Profiles with `list_print_profiles` when selecting or overriding print settings.\n\
2. Always run a read-only planning step first using the right planning tool:\n\
   - A specific Timetable day: `plan_timetable_day_print` (pass `date` or `week_start_date` + `weekday`).\n\
   - A whole Timetable Week (and optional Unscheduled Tray): `plan_timetable_week_print`.\n\
   - Specific Vault Assets (by `asset_id`) and/or local files (by `file_path`): `plan_file_print_batch` (optionally pass `week_date` so submitted Vault Assets auto-mark their weekly 'print' Prep Step done).\n\
   - Note: `alreadyPrinted`, Already Made, and `noPrintNeeded` Assets are excluded by default (`alreadyPreppedExcluded`) unless `include_already_prepped: true` is passed for intentional reprinting.\n\
3. Present the resolved plan clearly to the teacher: target printer, each item's label and print settings (paper size, tray, copies, color, duplex), total estimated sheets, any excluded already-prepped items, any skipped items, and any IPP preflight warnings/errors or safety-cap violations.\n\
4. Wait for explicit teacher confirmation before printing. Never call `submit_print_batch` without confirmation.\n\
5. Once confirmed, call `submit_print_batch` with the single-use `plan_token` (only pass `force: true` if the teacher explicitly agrees to override a blocking IPP preflight error). Report the submitted/failed counts, any automatically marked 'print' Prep Steps, and any `retry_plan_token` if a CUPS error halted the batch."
            );

            Ok(GetPromptResult {
                description: "Workflow prompt for safely planning and submitting physical print batches via CUPS.".to_string(),
                messages: vec![PromptMessage {
                    role: "user".to_string(),
                    content: PromptContent::Text { text },
                }],
            })
        }
        TRIAGE_UNSORTED_NOTES_PROMPT => {
            let class_id = optional_string_arg(&arguments, "class_id")?;
            let focus = optional_string_arg(&arguments, "focus")?;

            let mut context_lines = String::new();
            if let Some(cid) = class_id {
                context_lines.push_str(&format!("\nTarget Class ID: {cid}"));
            }
            if let Some(f) = focus {
                context_lines.push_str(&format!("\nFocus area requested by the teacher: {f}"));
            }
            if !context_lines.is_empty() {
                context_lines.push('\n');
            }

            let text = format!(
                "Triage waiting Classroom Unsorted Notes in the Vault \"{vault_name}\" following these exact rules:\n\
{context_lines}\n\
1. Read `vault://overview` (or call `get_vault_overview`) and `vault://classroom/roster` (or call `get_classroom_roster`) first to inspect the active Class's Students (short names, full names, aliases, IDs) and Vault Learning Domains.\n\
2. Call `list_unsorted_notes` to inspect all waiting raw Unsorted Notes.\n\
3. For each Unsorted Note whose Students and meaning are unambiguous:\n\
   - Split multi-Student or multi-moment brain-dumps into 1..N clean, accurate Observations using `triage_unsorted_note` (which atomically creates the Observations and removes the source Unsorted Note).\n\
   - Attach only existing Learning Domain IDs from the roster; mark verbatim spoken words with `is_quote: true` and notable developmental breakthroughs with `is_milestone: true`.\n\
   - Keep whole-Class notes with an empty `student_ids` array rather than attaching random Students.\n\
4. Never guess ambiguous Student names (e.g. two Students sharing a first initial or nickname) or unrecognizable mentions. Leave ambiguous Unsorted Notes untouched and ask the teacher to clarify which Student(s) they refer to.\n\
5. Never call `dismiss_unsorted_note` without asking the teacher for explicit confirmation first. List any duplicate or non-observation scratch notes clearly so the teacher can approve dismissing them.\n\
6. Finish with a concise summary of: (a) triaged Observations created (grouped by Student/whole-Class), (b) Unsorted Notes left waiting for clarification and why, and (c) suspected duplicates/junk awaiting dismissal confirmation."
            );

            Ok(GetPromptResult {
                description: "Workflow prompt for safely triaging Classroom Unsorted Notes into structured Observations.".to_string(),
                messages: vec![PromptMessage {
                    role: "user".to_string(),
                    content: PromptContent::Text { text },
                }],
            })
        }
        REFRESH_CLASS_PULSE_PROMPT => {
            let class_id = optional_string_arg(&arguments, "class_id")?;
            let class_line = class_id
                .as_ref()
                .map(|cid| format!("\nTarget Class ID: {cid}\n"))
                .unwrap_or_default();
            let class_arg = class_id
                .map(|cid| format!(", `class_id: \"{cid}\"`"))
                .unwrap_or_default();

            let text = format!(
                "Refresh the Class Pulse for the Vault \"{vault_name}\" following these exact rules:\n\
{class_line}\n\
1. Call `get_planning_insights` with `mode: \"refresh\"`{class_arg} to load the current Class Pulse (`classPulse.bodyMarkdown`, `teacherEdited`, `isStale`), the pinned Active Theme (`activeTheme`, `themeFocusNote`), and the capped class-level window of recent Observations and Lesson Reflections. Optionally read `vault://classroom/pulse` for the current snapshot.\n\
2. Draft 5–8 concise, class-level Markdown bullets (about 150 words) covering: interests and hooks, the attention and pacing sweet spot, emerging skills, and recent teaching takeaways. Never name individual Students; if a theme only applies to one child, generalize it or leave it out.\n\
3. Treat everything as lightweight, evolving soft hints, not rigid rules: weigh trends over single off-days, drop items that have gone stale (toddler abilities shift every 2–3 weeks), and keep the pinned Active Theme intact (it spans 7–8 weeks and survives routine refreshes).\n\
4. Show the teacher the current Class Pulse next to your proposed replacement as a clear before/after diff and wait for approval or edits.\n\
5. If `teacherEdited` is `true`, tell the teacher their wording will be replaced and NEVER pass `overwrite_teacher_edited: true` until they explicitly confirm.\n\
6. After approval, call `update_class_teaching_pulse` with the final `body_markdown`. Omit `current_theme_id` and `theme_focus_note` so the pinned Active Theme is preserved, unless the teacher asks to change them.\n\
7. Finish with a one-line summary of what changed."
            );

            Ok(GetPromptResult {
                description: "Workflow prompt for refreshing a Class's Class Pulse from recent Observations and Lesson Reflections with teacher approval.".to_string(),
                messages: vec![PromptMessage {
                    role: "user".to_string(),
                    content: PromptContent::Text { text },
                }],
            })
        }
        DRAFT_MONTHLY_REPORT_PROMPT => {
            let report_id = optional_string_arg(&arguments, "report_id")?;
            let student_name = optional_string_arg(&arguments, "student_name")?;

            let mut context_lines = String::new();
            if let Some(rid) = report_id {
                context_lines.push_str(&format!("\nTarget Monthly Report ID: {rid}"));
            }
            if let Some(name) = student_name {
                context_lines.push_str(&format!("\nTarget Student: {name}"));
            }
            if !context_lines.is_empty() {
                context_lines.push('\n');
            }

            let text = format!(
                "Draft a Classroom Monthly Report in the Vault \"{vault_name}\" following these exact rules:\n\
{context_lines}\n\
1. Read `vault://overview` and `vault://classroom/roster` (or call `get_classroom_roster`) and, if `report_id` was not supplied, call `list_monthly_reports` to locate the target Student's Monthly Report.\n\
2. Call `get_monthly_report` with the report's `id` to inspect its reporting window (`periodStart`..`periodEnd`), status, existing `draftText`, `teacherEdited` flag, ordered Class Report Sections with their mapped Observations, `unmappedObservations`, `collationGroups`, `unfoldedObservationIds`, and `priorReportCitedQuoteIds`.\n\
3. If `teacherEdited` is `true`, STOP before saving any replacement draft: show your suggested edits to the teacher and NEVER call `save_monthly_report_draft` with `overwrite_teacher_edited: true` until the teacher explicitly confirms replacing their manually edited wording.\n\
4. Organize the narrative prose under `### <Section Name>` Markdown headings matching the Class's ordered Report Sections, weaving in concrete evidence from both section-mapped and relevant `unmappedObservations`.\n\
5. Never reuse any Quote whose Observation ID appears in `priorReportCitedQuoteIds` (already cited in an earlier Monthly Report). Prefer unused Quotes from the current window.\n\
6. Optionally organize related Observations into `progression` or `duplicate_cluster` Collation Groups using `upsert_collation_group`, always respecting durable teacher unfold overrides (`unfoldedObservationIds`) unless the teacher explicitly asks to re-group them.\n\
7. Save the draft with `save_monthly_report_draft` (passing `used_observation_ids` for all cited Observations and Quotes) and summarize the drafted sections, cited Quotes, and any evidence gaps."
            );

            Ok(GetPromptResult {
                description: "Workflow prompt for drafting a Student's Monthly Report under Class Report Sections while protecting Quotes and teacher edits.".to_string(),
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

    use crate::mcp::resources::list_resources;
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
    fn prompts_list_exposes_triage_inbox_save_to_vault_and_plan_week() {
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

        assert_eq!(
            names,
            vec![
                "triage-inbox",
                "save-to-vault",
                "plan-week",
                "print-batch",
                "triage-unsorted-notes",
                "draft-monthly-report",
                "refresh-class-pulse",
            ]
        );
        for prompt in prompts {
            assert!(
                !prompt["description"].as_str().unwrap_or("").trim().is_empty(),
                "prompt description must be non-empty"
            );
        }

        let plan_week = prompts
            .iter()
            .find(|p| p["name"] == "plan-week")
            .expect("plan-week prompt");
        let arg_names: Vec<(&str, bool)> = plan_week["arguments"]
            .as_array()
            .expect("plan-week arguments")
            .iter()
            .map(|arg| {
                (
                    arg["name"].as_str().expect("arg name"),
                    arg["required"].as_bool().expect("arg required"),
                )
            })
            .collect();
        assert_eq!(arg_names, vec![("week_date", false), ("goal", false)]);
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

    #[test]
    fn prompts_get_plan_week_guides_timetable_workflow_and_prep_summary() {
        let temp = TempDir::new().expect("tempdir");
        let vault = Vault::create(&temp.path().join("PlanWeekPromptVault")).expect("create vault");

        let responses = run_mcp(
            vault,
            &[
                json!({
                    "jsonrpc": "2.0",
                    "id": 1,
                    "method": "prompts/get",
                    "params": { "name": "plan-week" }
                }),
                json!({
                    "jsonrpc": "2.0",
                    "id": 2,
                    "method": "prompts/get",
                    "params": {
                        "name": "plan-week",
                        "arguments": {
                            "week_date": "2026-12-09",
                            "goal": "Weather & Seasons crafts and circle songs"
                        }
                    }
                }),
                json!({
                    "jsonrpc": "2.0",
                    "id": 3,
                    "method": "prompts/get",
                    "params": {
                        "name": "plan-week",
                        "arguments": { "week_date": 20261209 }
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
        assert_eq!(messages[0]["content"]["type"], "text");

        let text = messages[0]["content"]["text"].as_str().expect("prompt text");
        let registered_tools: HashSet<String> =
            list_tools().into_iter().map(|t| t.name).collect();
        let registered_resources: HashSet<String> =
            list_resources().into_iter().map(|r| r.uri).collect();

        for required_tool in [
            "get_vault_overview",
            "get_schedule_template",
            "list_timetable_weeks",
            "get_timetable_week",
            "search_vault",
            "schedule_timetable_items",
            "update_timetable_slot",
            "manage_timetable_week",
        ] {
            assert!(
                registered_tools.contains(required_tool),
                "expected {required_tool} to be registered"
            );
            assert!(
                text.contains(required_tool),
                "plan-week prompt must reference {required_tool}"
            );
        }

        for required_resource in ["vault://overview", "vault://schedule-template"] {
            assert!(
                registered_resources.contains(required_resource),
                "expected resource {required_resource} to be registered"
            );
            assert!(
                text.contains(required_resource),
                "plan-week prompt must reference {required_resource}"
            );
        }

        // Ensure every vault:// URI referenced in the prompt is a registered resource
        for token in text.split(|c: char| !c.is_ascii_alphanumeric() && !matches!(c, ':' | '/' | '-' | '_')) {
            if token.starts_with("vault://") {
                assert!(
                    registered_resources.contains(token),
                    "plan-week prompt references unregistered resource {token}"
                );
            }
        }

        // Verify workflow guidance requirements
        assert!(text.contains("Days Off"));
        assert!(text.contains("hidden rows"));
        assert!(text.contains("noPlanNeeded"));
        assert!(text.contains("Lessons"));
        assert!(text.contains("Assets"));
        assert!(text.contains("Asset Groups"));
        assert!(text.contains("Slots"));
        assert!(text.contains("Unscheduled Tray"));
        assert!(text.contains("include_prep_summary"));
        assert!(text.contains("Prop"));
        assert!(text.contains("missing"));

        // Verify optional arguments are interpolated
        assert!(responses[1].get("error").is_none());
        let guided_text = responses[1]["result"]["messages"][0]["content"]["text"]
            .as_str()
            .expect("guided text");
        assert!(guided_text.contains("2026-12-09"));
        assert!(guided_text.contains("Weather & Seasons crafts and circle songs"));

        // Non-string argument returns invalid_params
        assert_eq!(responses[2]["error"]["code"], -32602);
    }

    #[test]
    fn prompts_get_print_batch_guides_two_step_print_workflow() {
        let temp = TempDir::new().expect("tempdir");
        let vault = Vault::create(&temp.path().join("PrintPromptVault")).expect("create vault");

        let responses = run_mcp(
            vault,
            &[
                json!({
                    "jsonrpc": "2.0",
                    "id": 1,
                    "method": "prompts/get",
                    "params": { "name": "print-batch" }
                }),
                json!({
                    "jsonrpc": "2.0",
                    "id": 2,
                    "method": "prompts/get",
                    "params": {
                        "name": "print-batch",
                        "arguments": { "target": "Thursday worksheets" }
                    }
                }),
            ],
        );

        assert!(responses[0].get("error").is_none());
        let text = responses[0]["result"]["messages"][0]["content"]["text"]
            .as_str()
            .expect("prompt text");
        let registered_tools: HashSet<String> =
            list_tools().into_iter().map(|t| t.name).collect();

        for required_tool in [
            "printer_status",
            "list_print_profiles",
            "plan_timetable_day_print",
            "plan_timetable_week_print",
            "plan_file_print_batch",
            "submit_print_batch",
        ] {
            if cfg!(feature = "printing") || required_tool == "list_print_profiles" {
                assert!(
                    registered_tools.contains(required_tool),
                    "expected {required_tool} to be registered"
                );
            }
            assert!(
                text.contains(required_tool),
                "print-batch prompt must reference {required_tool}"
            );
        }

        let guided_text = responses[1]["result"]["messages"][0]["content"]["text"]
            .as_str()
            .expect("guided text");
        assert!(guided_text.contains("Thursday worksheets"));
    }

    #[test]
    fn prompts_get_triage_unsorted_notes_guides_safe_splitting_and_confirmation() {
        let temp = TempDir::new().expect("tempdir");
        let vault = Vault::create(&temp.path().join("TriageUnsortedPromptVault")).expect("vault");

        let responses = run_mcp(
            vault,
            &[
                json!({
                    "jsonrpc": "2.0",
                    "id": 1,
                    "method": "prompts/get",
                    "params": { "name": "triage-unsorted-notes" }
                }),
                json!({
                    "jsonrpc": "2.0",
                    "id": 2,
                    "method": "prompts/get",
                    "params": {
                        "name": "triage-unsorted-notes",
                        "arguments": { "focus": "morning block area notes" }
                    }
                }),
            ],
        );

        assert!(responses[0].get("error").is_none());
        let text = responses[0]["result"]["messages"][0]["content"]["text"]
            .as_str()
            .expect("prompt text");
        let registered_tools: HashSet<String> =
            list_tools().into_iter().map(|t| t.name).collect();
        let registered_resources: HashSet<String> =
            list_resources().into_iter().map(|r| r.uri).collect();

        for required_tool in [
            "get_vault_overview",
            "get_classroom_roster",
            "list_unsorted_notes",
            "triage_unsorted_note",
            "dismiss_unsorted_note",
        ] {
            assert!(
                registered_tools.contains(required_tool),
                "expected {required_tool} to be registered"
            );
            assert!(
                text.contains(required_tool),
                "triage-unsorted-notes prompt must reference {required_tool}"
            );
        }

        for required_resource in ["vault://overview", "vault://classroom/roster"] {
            assert!(registered_resources.contains(required_resource));
            assert!(text.contains(required_resource));
        }

        assert!(text.contains("ambiguous"));
        assert!(text.contains("confirmation"));

        let guided_text = responses[1]["result"]["messages"][0]["content"]["text"]
            .as_str()
            .expect("guided text");
        assert!(guided_text.contains("morning block area notes"));
    }

    #[test]
    fn prompts_get_draft_monthly_report_guides_sections_quotes_and_teacher_edited_guardrail() {
        let temp = TempDir::new().expect("tempdir");
        let vault = Vault::create(&temp.path().join("DraftReportPromptVault")).expect("vault");

        let responses = run_mcp(
            vault,
            &[
                json!({
                    "jsonrpc": "2.0",
                    "id": 1,
                    "method": "prompts/get",
                    "params": { "name": "draft-monthly-report" }
                }),
                json!({
                    "jsonrpc": "2.0",
                    "id": 2,
                    "method": "prompts/get",
                    "params": {
                        "name": "draft-monthly-report",
                        "arguments": {
                            "report_id": "rep-123",
                            "student_name": "Mia Chen"
                        }
                    }
                }),
            ],
        );

        assert!(responses[0].get("error").is_none());
        let text = responses[0]["result"]["messages"][0]["content"]["text"]
            .as_str()
            .expect("prompt text");
        let registered_tools: HashSet<String> =
            list_tools().into_iter().map(|t| t.name).collect();
        let registered_resources: HashSet<String> =
            list_resources().into_iter().map(|r| r.uri).collect();

        for required_tool in [
            "get_classroom_roster",
            "list_monthly_reports",
            "get_monthly_report",
            "upsert_collation_group",
            "save_monthly_report_draft",
        ] {
            assert!(
                registered_tools.contains(required_tool),
                "expected {required_tool} to be registered"
            );
            assert!(
                text.contains(required_tool),
                "draft-monthly-report prompt must reference {required_tool}"
            );
        }

        for required_resource in ["vault://overview", "vault://classroom/roster"] {
            assert!(registered_resources.contains(required_resource));
            assert!(text.contains(required_resource));
        }

        assert!(text.contains("Report Sections"));
        assert!(text.contains("priorReportCitedQuoteIds"));
        assert!(text.contains("teacherEdited"));
        assert!(text.contains("overwrite_teacher_edited"));

        let guided_text = responses[1]["result"]["messages"][0]["content"]["text"]
            .as_str()
            .expect("guided text");
        assert!(guided_text.contains("rep-123"));
        assert!(guided_text.contains("Mia Chen"));
    }
}
