use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use super::{resolve_target_class, structured_error_json};
use crate::mcp::protocol::{ToolAnnotations, ToolCallResult, ToolDefinition};
use crate::vault::{
    CreateObservationInput, CreateUnsortedNoteInput, ListObservationsFilter, Observation,
    TriageObservationDraft, UnsortedNoteSource, UpdateObservationInput, Vault, VaultError,
};

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct McpObservationView {
    pub(super) id: String,
    pub(super) class_id: String,
    pub(super) raw_text: String,
    pub(super) student_ids: Vec<String>,
    pub(super) student_names: Vec<String>,
    pub(super) domain_ids: Vec<String>,
    pub(super) domain_names: Vec<String>,
    pub(super) is_quote: bool,
    pub(super) is_milestone: bool,
    pub(super) starred: bool,
    pub(super) context_text: Option<String>,
    pub(super) observed_at: String,
    pub(super) created_at: String,
    pub(super) updated_at: String,
}

pub(super) fn hydrate_observation(
    obs: Observation,
    student_names: &HashMap<String, String>,
    domain_names: &HashMap<String, String>,
) -> McpObservationView {
    let resolved_students = obs
        .student_ids
        .iter()
        .map(|id| student_names.get(id).cloned().unwrap_or_else(|| id.clone()))
        .collect();
    let resolved_domains = obs
        .domain_ids
        .iter()
        .map(|id| domain_names.get(id).cloned().unwrap_or_else(|| id.clone()))
        .collect();
    McpObservationView {
        id: obs.id,
        class_id: obs.class_id,
        raw_text: obs.raw_text,
        student_ids: obs.student_ids,
        student_names: resolved_students,
        domain_ids: obs.domain_ids,
        domain_names: resolved_domains,
        is_quote: obs.is_quote,
        is_milestone: obs.is_milestone,
        starred: obs.starred,
        context_text: obs.context_text,
        observed_at: obs.observed_at,
        created_at: obs.created_at,
        updated_at: obs.updated_at,
    }
}

pub(super) fn build_name_maps(
    vault: &Vault,
    class_id: &str,
) -> Result<(HashMap<String, String>, HashMap<String, String>), VaultError> {
    let students = vault
        .list_students(class_id, true)?
        .into_iter()
        .map(|s| {
            let name = if s.short_name.trim().is_empty() {
                s.full_name
            } else {
                s.short_name
            };
            (s.id, name)
        })
        .collect();
    let domains = vault
        .list_learning_domains()?
        .into_iter()
        .map(|d| (d.id, d.name))
        .collect();
    Ok((students, domains))
}

pub(super) fn list_observations_tool_definition() -> ToolDefinition {
    ToolDefinition {
        name: "list_observations".to_string(),
        description: "List and filter Classroom Observations for a Class (defaults to the active Class) by student_id, whole_class_only, domain_id, date_from/date_to, quotes_only, milestones_only, starred_only, or text query.".to_string(),
        input_schema: json!({
            "type": "object",
            "properties": {
                "class_id": {
                    "type": "string",
                    "description": "Optional Class ID. Defaults to the active Class when omitted."
                },
                "student_id": {
                    "type": "string",
                    "description": "Optional Student ID to filter Observations involving that Student."
                },
                "whole_class_only": {
                    "type": "boolean",
                    "description": "When true, returns only whole-Class Observations with no linked Students. Defaults to false."
                },
                "domain_id": {
                    "type": "string",
                    "description": "Optional Learning Domain ID filter."
                },
                "date_from": {
                    "type": "string",
                    "description": "Optional inclusive start date (YYYY-MM-DD)."
                },
                "date_to": {
                    "type": "string",
                    "description": "Optional inclusive end date (YYYY-MM-DD)."
                },
                "quotes_only": {
                    "type": "boolean",
                    "description": "When true, returns only Quote Observations. Defaults to false."
                },
                "milestones_only": {
                    "type": "boolean",
                    "description": "When true, returns only Milestone Observations. Defaults to false."
                },
                "starred_only": {
                    "type": "boolean",
                    "description": "When true, returns only starred Observations. Defaults to false."
                },
                "query": {
                    "type": "string",
                    "description": "Optional case-insensitive search query matching Observation text or context."
                },
                "limit": {
                    "type": "integer",
                    "minimum": 1,
                    "maximum": 200,
                    "description": "Maximum number of Observations to return (default 50, max 200)."
                }
            },
            "additionalProperties": false
        }),
        annotations: ToolAnnotations::read_only(),
    }
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct ListObservationsArgs {
    #[serde(default)]
    class_id: Option<String>,
    #[serde(default)]
    student_id: Option<String>,
    #[serde(default)]
    whole_class_only: bool,
    #[serde(default)]
    domain_id: Option<String>,
    #[serde(default)]
    date_from: Option<String>,
    #[serde(default)]
    date_to: Option<String>,
    #[serde(default)]
    quotes_only: bool,
    #[serde(default)]
    milestones_only: bool,
    #[serde(default)]
    starred_only: bool,
    #[serde(default)]
    query: Option<String>,
    #[serde(default)]
    limit: Option<usize>,
}

pub(super) fn handle_list_observations(vault: &Vault, arguments: Value) -> ToolCallResult {
    let args: ListObservationsArgs = match serde_json::from_value(arguments) {
        Ok(args) => args,
        Err(err) => {
            return ToolCallResult::error(format!("Invalid list_observations arguments: {err}"));
        }
    };
    let class = match resolve_target_class(vault, args.class_id.as_deref()) {
        Ok(c) => c,
        Err(err) => return err,
    };
    let filter = ListObservationsFilter {
        class_id: class.id.clone(),
        student_id: args.student_id,
        whole_class_only: args.whole_class_only,
        domain_id: args.domain_id,
        date_from: args.date_from,
        date_to: args.date_to,
        quotes_only: args.quotes_only,
        milestones_only: args.milestones_only,
        starred_only: args.starred_only,
        search_query: args.query,
    };
    let all = match vault.list_observations(&filter) {
        Ok(obs) => obs,
        Err(err) => return ToolCallResult::error(format!("Failed to list observations: {err}")),
    };
    let (student_names, domain_names) = match build_name_maps(vault, &class.id) {
        Ok(maps) => maps,
        Err(err) => return ToolCallResult::error(format!("Failed to hydrate observations: {err}")),
    };

    let total_count = all.len();
    let limit = args.limit.unwrap_or(50).clamp(1, 200);
    let observations: Vec<McpObservationView> = all
        .into_iter()
        .take(limit)
        .map(|obs| hydrate_observation(obs, &student_names, &domain_names))
        .collect();

    ToolCallResult::json(&json!({
        "classId": class.id,
        "totalCount": total_count,
        "returnedCount": observations.len(),
        "observations": observations,
    }))
}

pub(super) fn list_unsorted_notes_tool_definition() -> ToolDefinition {
    ToolDefinition {
        name: "list_unsorted_notes".to_string(),
        description: "List waiting Unsorted Notes for a Class (defaults to the active Class) awaiting triage into Observations or dismissal.".to_string(),
        input_schema: json!({
            "type": "object",
            "properties": {
                "class_id": {
                    "type": "string",
                    "description": "Optional Class ID. Defaults to the active Class when omitted."
                }
            },
            "additionalProperties": false
        }),
        annotations: ToolAnnotations::read_only(),
    }
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct ListUnsortedNotesArgs {
    #[serde(default)]
    class_id: Option<String>,
}

pub(super) fn handle_list_unsorted_notes(vault: &Vault, arguments: Value) -> ToolCallResult {
    let args: ListUnsortedNotesArgs = match serde_json::from_value(arguments) {
        Ok(args) => args,
        Err(err) => {
            return ToolCallResult::error(format!("Invalid list_unsorted_notes arguments: {err}"));
        }
    };
    let class = match resolve_target_class(vault, args.class_id.as_deref()) {
        Ok(c) => c,
        Err(err) => return err,
    };
    match vault.list_unsorted_notes(&class.id) {
        Ok(notes) => ToolCallResult::json(&json!({
            "classId": class.id,
            "totalCount": notes.len(),
            "unsortedNotes": notes,
        })),
        Err(err) => ToolCallResult::error(format!("Failed to list unsorted notes: {err}")),
    }
}

pub(super) fn create_observation_tool_definition() -> ToolDefinition {
    ToolDefinition {
        name: "create_observation".to_string(),
        description: "Create a Classroom Observation using either structured fields (raw_text + optional student_ids/domain_ids) or quick_text containing @Student and #domain tokens parsed by Cubby's pure-Rust quick-capture parser. If quick_text contains any ambiguous @Student mention, unmatched @Student mention, or unknown #domain, refuses to create and returns a structured JSON error with candidates rather than guessing.".to_string(),
        input_schema: json!({
            "type": "object",
            "properties": {
                "class_id": {
                    "type": "string",
                    "description": "Optional Class ID. Defaults to the active Class when omitted."
                },
                "quick_text": {
                    "type": "string",
                    "description": "Optional @Student / #domain quick-capture text parsed against the Class roster and Vault Learning Domains."
                },
                "raw_text": {
                    "type": "string",
                    "description": "Observation prose text (required when quick_text is omitted)."
                },
                "student_ids": {
                    "type": "array",
                    "items": { "type": "string" },
                    "description": "Optional Student IDs to link (omit or leave empty for a whole-Class Observation when not using @mentions in quick_text)."
                },
                "domain_ids": {
                    "type": "array",
                    "items": { "type": "string" },
                    "description": "Optional Learning Domain IDs to link."
                },
                "is_quote": {
                    "type": "boolean",
                    "description": "Whether this Observation records a verbatim Student Quote. Defaults to false."
                },
                "is_milestone": {
                    "type": "boolean",
                    "description": "Whether this Observation marks a developmental Milestone. Defaults to false."
                },
                "starred": {
                    "type": "boolean",
                    "description": "Whether this Observation is starred. Defaults to false."
                },
                "context_text": {
                    "type": "string",
                    "description": "Optional activity/setting context (e.g. 'Block Area', 'Circle Time')."
                },
                "observed_at": {
                    "type": "string",
                    "description": "Optional ISO date (YYYY-MM-DD) or RFC 3339 timestamp. Defaults to now."
                }
            },
            "additionalProperties": false
        }),
        annotations: ToolAnnotations::write(),
    }
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct CreateObservationArgs {
    #[serde(default)]
    class_id: Option<String>,
    #[serde(default)]
    quick_text: Option<String>,
    #[serde(default)]
    raw_text: Option<String>,
    #[serde(default)]
    student_ids: Vec<String>,
    #[serde(default)]
    domain_ids: Vec<String>,
    #[serde(default)]
    is_quote: bool,
    #[serde(default)]
    is_milestone: bool,
    #[serde(default)]
    starred: bool,
    #[serde(default)]
    context_text: Option<String>,
    #[serde(default)]
    observed_at: Option<String>,
}

pub(super) fn handle_create_observation(vault: &mut Vault, arguments: Value) -> ToolCallResult {
    let args: CreateObservationArgs = match serde_json::from_value(arguments) {
        Ok(args) => args,
        Err(err) => {
            return ToolCallResult::error(format!("Invalid create_observation arguments: {err}"));
        }
    };
    let class = match resolve_target_class(vault, args.class_id.as_deref()) {
        Ok(c) => c,
        Err(err) => return err,
    };

    let mut student_ids = args.student_ids;
    let mut domain_ids = args.domain_ids;

    let final_raw_text = if let Some(quick_text) = args.quick_text.as_deref() {
        let trimmed = quick_text.trim();
        if trimmed.is_empty() {
            return ToolCallResult::error("quick_text cannot be empty.");
        }
        let parse = match vault.parse_quick_capture_for_class(&class.id, quick_text) {
            Ok(p) => p,
            Err(err) => {
                return ToolCallResult::error(format!("Failed to parse quick_text: {err}"));
            }
        };
        let domains = match vault.list_learning_domains() {
            Ok(d) => d,
            Err(err) => {
                return ToolCallResult::error(format!("Failed to load learning domains: {err}"));
            }
        };
        let domain_by_lower: HashMap<String, String> = domains
            .into_iter()
            .map(|d| (d.name.trim().to_lowercase(), d.id))
            .collect();

        let mut parsed_domain_ids = Vec::new();
        let mut unmatched_domain_names = Vec::new();
        for name in &parse.domain_names {
            if let Some(id) = domain_by_lower.get(&name.trim().to_lowercase()) {
                if !parsed_domain_ids.contains(id) {
                    parsed_domain_ids.push(id.clone());
                }
            } else {
                unmatched_domain_names.push(name.clone());
            }
        }

        if !parse.ambiguous_mentions.is_empty()
            || !parse.unmatched_mentions.is_empty()
            || !unmatched_domain_names.is_empty()
        {
            return structured_error_json(&json!({
                "error": "quick_capture_resolution_failed",
                "message": "Could not unambiguously resolve all @Student or #domain mentions in quick_text. Ask the teacher to clarify or pass explicit student_ids/domain_ids.",
                "ambiguousMentions": parse.ambiguous_mentions,
                "unmatchedMentions": parse.unmatched_mentions,
                "unmatchedDomainNames": unmatched_domain_names,
                "matchedStudentIds": parse.student_ids,
            }));
        }

        for sid in parse.student_ids {
            if !student_ids.contains(&sid) {
                student_ids.push(sid);
            }
        }
        for did in parsed_domain_ids {
            if !domain_ids.contains(&did) {
                domain_ids.push(did);
            }
        }

        if let Some(explicit_raw) = args.raw_text.as_deref().map(str::trim).filter(|s| !s.is_empty())
        {
            explicit_raw.to_string()
        } else if !parse.body.trim().is_empty() {
            parse.body
        } else {
            trimmed.to_string()
        }
    } else if let Some(raw_text) = args.raw_text {
        raw_text
    } else {
        return ToolCallResult::error(
            "create_observation requires either 'quick_text' or 'raw_text'.",
        );
    };

    let created = match vault.create_observation(CreateObservationInput {
        class_id: class.id.clone(),
        raw_text: final_raw_text,
        student_ids,
        domain_ids,
        is_quote: args.is_quote,
        is_milestone: args.is_milestone,
        starred: args.starred,
        context_text: args.context_text,
        observed_at: args.observed_at,
    }) {
        Ok(obs) => obs,
        Err(err) => return ToolCallResult::error(format!("Failed to create observation: {err}")),
    };

    let (student_names, domain_names) = match build_name_maps(vault, &class.id) {
        Ok(maps) => maps,
        Err(err) => return ToolCallResult::error(format!("Failed to hydrate observation: {err}")),
    };
    ToolCallResult::json(&hydrate_observation(created, &student_names, &domain_names))
}

pub(super) fn update_observation_tool_definition() -> ToolDefinition {
    ToolDefinition {
        name: "update_observation".to_string(),
        description: "Partially update an existing Classroom Observation. Omitted fields remain unchanged; pass clear_context_text=true to clear context_text.".to_string(),
        input_schema: json!({
            "type": "object",
            "properties": {
                "id": {
                    "type": "string",
                    "description": "ID of the Observation to update."
                },
                "raw_text": {
                    "type": "string",
                    "description": "Optional replacement Observation prose text."
                },
                "student_ids": {
                    "type": "array",
                    "items": { "type": "string" },
                    "description": "Optional full replacement list of linked Student IDs (empty array makes it a whole-Class Observation)."
                },
                "domain_ids": {
                    "type": "array",
                    "items": { "type": "string" },
                    "description": "Optional full replacement list of linked Learning Domain IDs."
                },
                "is_quote": {
                    "type": "boolean",
                    "description": "Optional new Quote flag."
                },
                "is_milestone": {
                    "type": "boolean",
                    "description": "Optional new Milestone flag."
                },
                "starred": {
                    "type": "boolean",
                    "description": "Optional new starred flag."
                },
                "context_text": {
                    "type": "string",
                    "description": "Optional replacement context text."
                },
                "clear_context_text": {
                    "type": "boolean",
                    "description": "When true, clears context_text. Defaults to false."
                },
                "observed_at": {
                    "type": "string",
                    "description": "Optional new ISO date (YYYY-MM-DD) or RFC 3339 timestamp."
                }
            },
            "required": ["id"],
            "additionalProperties": false
        }),
        annotations: ToolAnnotations::write(),
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct UpdateObservationArgs {
    id: String,
    #[serde(default)]
    raw_text: Option<String>,
    #[serde(default)]
    student_ids: Option<Vec<String>>,
    #[serde(default)]
    domain_ids: Option<Vec<String>>,
    #[serde(default)]
    is_quote: Option<bool>,
    #[serde(default)]
    is_milestone: Option<bool>,
    #[serde(default)]
    starred: Option<bool>,
    #[serde(default)]
    context_text: Option<String>,
    #[serde(default)]
    clear_context_text: bool,
    #[serde(default)]
    observed_at: Option<String>,
}

pub(super) fn handle_update_observation(vault: &mut Vault, arguments: Value) -> ToolCallResult {
    let args: UpdateObservationArgs = match serde_json::from_value(arguments) {
        Ok(args) => args,
        Err(err) => {
            return ToolCallResult::error(format!("Invalid update_observation arguments: {err}"));
        }
    };
    let updated = match vault.update_observation(UpdateObservationInput {
        id: args.id,
        raw_text: args.raw_text,
        student_ids: args.student_ids,
        domain_ids: args.domain_ids,
        is_quote: args.is_quote,
        is_milestone: args.is_milestone,
        starred: args.starred,
        context_text: args.context_text,
        clear_context_text: args.clear_context_text,
        observed_at: args.observed_at,
    }) {
        Ok(obs) => obs,
        Err(err) => return ToolCallResult::error(format!("Failed to update observation: {err}")),
    };
    let (student_names, domain_names) = match build_name_maps(vault, &updated.class_id) {
        Ok(maps) => maps,
        Err(err) => return ToolCallResult::error(format!("Failed to hydrate observation: {err}")),
    };
    ToolCallResult::json(&hydrate_observation(updated, &student_names, &domain_names))
}

pub(super) fn capture_unsorted_note_tool_definition() -> ToolDefinition {
    ToolDefinition {
        name: "capture_unsorted_note".to_string(),
        description: "Capture a raw, unattributed classroom note as an Unsorted Note (with source='mcp') for later triage into Observations.".to_string(),
        input_schema: json!({
            "type": "object",
            "properties": {
                "class_id": {
                    "type": "string",
                    "description": "Optional Class ID. Defaults to the active Class when omitted."
                },
                "raw_text": {
                    "type": "string",
                    "description": "Required non-empty raw classroom note text."
                },
                "captured_at": {
                    "type": "string",
                    "description": "Optional ISO date (YYYY-MM-DD) or RFC 3339 timestamp. Defaults to now."
                }
            },
            "required": ["raw_text"],
            "additionalProperties": false
        }),
        annotations: ToolAnnotations::write(),
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct CaptureUnsortedNoteArgs {
    #[serde(default)]
    class_id: Option<String>,
    raw_text: String,
    #[serde(default)]
    captured_at: Option<String>,
}

pub(super) fn handle_capture_unsorted_note(vault: &mut Vault, arguments: Value) -> ToolCallResult {
    let args: CaptureUnsortedNoteArgs = match serde_json::from_value(arguments) {
        Ok(args) => args,
        Err(err) => {
            return ToolCallResult::error(format!("Invalid capture_unsorted_note arguments: {err}"));
        }
    };
    let class = match resolve_target_class(vault, args.class_id.as_deref()) {
        Ok(c) => c,
        Err(err) => return err,
    };
    match vault.create_unsorted_note(CreateUnsortedNoteInput {
        class_id: class.id,
        raw_text: args.raw_text,
        source: UnsortedNoteSource::Mcp,
        captured_at: args.captured_at,
    }) {
        Ok(note) => ToolCallResult::json(&note),
        Err(err) => ToolCallResult::error(format!("Failed to capture unsorted note: {err}")),
    }
}

pub(super) fn triage_unsorted_note_tool_definition() -> ToolDefinition {
    ToolDefinition {
        name: "triage_unsorted_note".to_string(),
        description: "Atomically triage one Unsorted Note into 1..N structured Observations and remove the source Unsorted Note in a single transaction.".to_string(),
        input_schema: json!({
            "type": "object",
            "properties": {
                "note_id": {
                    "type": "string",
                    "description": "ID of the Unsorted Note to triage."
                },
                "observations": {
                    "type": "array",
                    "minItems": 1,
                    "description": "One or more structured Observation drafts to create from this Unsorted Note.",
                    "items": {
                        "type": "object",
                        "properties": {
                            "raw_text": { "type": "string" },
                            "student_ids": {
                                "type": "array",
                                "items": { "type": "string" }
                            },
                            "domain_ids": {
                                "type": "array",
                                "items": { "type": "string" }
                            },
                            "is_quote": { "type": "boolean" },
                            "is_milestone": { "type": "boolean" },
                            "starred": { "type": "boolean" },
                            "context_text": { "type": "string" },
                            "observed_at": { "type": "string" }
                        },
                        "required": ["raw_text"],
                        "additionalProperties": false
                    }
                }
            },
            "required": ["note_id", "observations"],
            "additionalProperties": false
        }),
        annotations: ToolAnnotations::write(),
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct TriageObservationDraftArg {
    raw_text: String,
    #[serde(default)]
    student_ids: Vec<String>,
    #[serde(default)]
    domain_ids: Vec<String>,
    #[serde(default)]
    is_quote: bool,
    #[serde(default)]
    is_milestone: bool,
    #[serde(default)]
    starred: bool,
    #[serde(default)]
    context_text: Option<String>,
    #[serde(default)]
    observed_at: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct TriageUnsortedNoteArgs {
    note_id: String,
    observations: Vec<TriageObservationDraftArg>,
}

pub(super) fn handle_triage_unsorted_note(vault: &mut Vault, arguments: Value) -> ToolCallResult {
    let args: TriageUnsortedNoteArgs = match serde_json::from_value(arguments) {
        Ok(args) => args,
        Err(err) => {
            return ToolCallResult::error(format!("Invalid triage_unsorted_note arguments: {err}"));
        }
    };
    let drafts: Vec<TriageObservationDraft> = args
        .observations
        .into_iter()
        .map(|draft| TriageObservationDraft {
            raw_text: draft.raw_text,
            student_ids: draft.student_ids,
            domain_ids: draft.domain_ids,
            is_quote: draft.is_quote,
            is_milestone: draft.is_milestone,
            starred: draft.starred,
            context_text: draft.context_text,
            observed_at: draft.observed_at,
        })
        .collect();

    let created = match vault.triage_unsorted_note(&args.note_id, drafts) {
        Ok(obs) => obs,
        Err(err) => return ToolCallResult::error(format!("Failed to triage unsorted note: {err}")),
    };
    let class_id = created
        .first()
        .map(|o| o.class_id.clone())
        .unwrap_or_default();
    let (student_names, domain_names) = if class_id.is_empty() {
        (HashMap::new(), HashMap::new())
    } else {
        match build_name_maps(vault, &class_id) {
            Ok(maps) => maps,
            Err(err) => {
                return ToolCallResult::error(format!("Failed to hydrate observations: {err}"));
            }
        }
    };
    let hydrated: Vec<McpObservationView> = created
        .into_iter()
        .map(|obs| hydrate_observation(obs, &student_names, &domain_names))
        .collect();

    ToolCallResult::json(&json!({
        "triagedNoteId": args.note_id,
        "createdCount": hydrated.len(),
        "observations": hydrated,
    }))
}

pub(super) fn delete_observation_tool_definition() -> ToolDefinition {
    ToolDefinition {
        name: "delete_observation".to_string(),
        description: "Permanently delete a Classroom Observation by ID. Ask for explicit teacher confirmation before calling.".to_string(),
        input_schema: json!({
            "type": "object",
            "properties": {
                "id": {
                    "type": "string",
                    "description": "ID of the Observation to delete."
                }
            },
            "required": ["id"],
            "additionalProperties": false
        }),
        annotations: ToolAnnotations::destructive(),
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct DeleteObservationArgs {
    id: String,
}

pub(super) fn handle_delete_observation(vault: &mut Vault, arguments: Value) -> ToolCallResult {
    let args: DeleteObservationArgs = match serde_json::from_value(arguments) {
        Ok(args) => args,
        Err(err) => {
            return ToolCallResult::error(format!("Invalid delete_observation arguments: {err}"));
        }
    };
    match vault.delete_observation(&args.id) {
        Ok(()) => ToolCallResult::json(&json!({
            "deleted": true,
            "id": args.id,
        })),
        Err(err) => ToolCallResult::error(format!("Failed to delete observation: {err}")),
    }
}

pub(super) fn dismiss_unsorted_note_tool_definition() -> ToolDefinition {
    ToolDefinition {
        name: "dismiss_unsorted_note".to_string(),
        description: "Permanently dismiss (delete) a waiting Unsorted Note by ID without converting it into an Observation. Ask for explicit teacher confirmation before calling.".to_string(),
        input_schema: json!({
            "type": "object",
            "properties": {
                "id": {
                    "type": "string",
                    "description": "ID of the Unsorted Note to dismiss."
                }
            },
            "required": ["id"],
            "additionalProperties": false
        }),
        annotations: ToolAnnotations::destructive(),
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct DismissUnsortedNoteArgs {
    id: String,
}

pub(super) fn handle_dismiss_unsorted_note(vault: &mut Vault, arguments: Value) -> ToolCallResult {
    let args: DismissUnsortedNoteArgs = match serde_json::from_value(arguments) {
        Ok(args) => args,
        Err(err) => {
            return ToolCallResult::error(format!("Invalid dismiss_unsorted_note arguments: {err}"));
        }
    };
    match vault.dismiss_unsorted_note(&args.id) {
        Ok(()) => ToolCallResult::json(&json!({
            "dismissed": true,
            "id": args.id,
        })),
        Err(err) => ToolCallResult::error(format!("Failed to dismiss unsorted note: {err}")),
    }
}
