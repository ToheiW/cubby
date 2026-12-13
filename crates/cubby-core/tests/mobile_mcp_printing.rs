use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use cubby_core::mcp::printing::{
    MobileBatchItemOutcome, MobileBatchItemStatus, MobilePrintBackend, MobilePrinterStatusReport,
    MobilePrinterSummary, MobileSubmitBatchRequest, MobileSubmitBatchResult,
};
use cubby_core::mcp::protocol::ToolContent;
use cubby_core::mcp::{McpMode, McpServer};
use cubby_core::vault::{
    ColorMode, CreateFileAssetFromBytesInput, CreatePrintProfileInput, DuplexMode, PaperSize,
    PaperSource, ScalingMode, Vault,
};
use serde_json::{json, Value};
use tempfile::TempDir;

const MINIMAL_PDF: &[u8] = b"%PDF-1.4\n1 0 obj\n<< /Type /Page >>\nendobj\n2 0 obj\n<< /Type /Page >>\nendobj\n%%EOF\n";

struct FakeMobilePrintBackend {
    printers: Mutex<Vec<MobilePrinterSummary>>,
    status_blocking_errors: Mutex<Vec<String>>,
    status_warnings: Mutex<Vec<String>>,
    cached_office_pdfs: Mutex<HashMap<String, PathBuf>>,
    fail_on_call_index: Mutex<Option<usize>>,
    submitted_requests: Mutex<Vec<MobileSubmitBatchRequest>>,
}

impl FakeMobilePrintBackend {
    fn ready_c458() -> Self {
        Self {
            printers: Mutex::new(vec![MobilePrinterSummary {
                id: "school-c458".to_string(),
                name: "KONICA MINOLTA bizhub C458".to_string(),
                host: "192.168.48.255".to_string(),
                raw_port: 9100,
                ipp_uri: Some("http://192.168.48.255:631/ipp".to_string()),
                is_default: true,
                max_copies_per_item: 50,
                max_total_sheets_per_batch: 200,
                requires_km_auth: true,
                auth_status: "ready".to_string(),
                auth_summary: "User Auth & ID&Print ready".to_string(),
                auth_ready: true,
            }]),
            status_blocking_errors: Mutex::new(Vec::new()),
            status_warnings: Mutex::new(vec!["Toner Filter Full".to_string()]),
            cached_office_pdfs: Mutex::new(HashMap::new()),
            fail_on_call_index: Mutex::new(None),
            submitted_requests: Mutex::new(Vec::new()),
        }
    }
}

impl MobilePrintBackend for FakeMobilePrintBackend {
    fn list_printers(&self) -> Result<Vec<MobilePrinterSummary>, String> {
        Ok(self.printers.lock().unwrap().clone())
    }

    fn query_printer_status(&self, printer_id: &str) -> Result<MobilePrinterStatusReport, String> {
        let printers = self.printers.lock().unwrap();
        let printer = printers
            .iter()
            .find(|p| p.id == printer_id)
            .cloned()
            .ok_or_else(|| format!("unknown printer {printer_id}"))?;
        let blocking = self.status_blocking_errors.lock().unwrap().clone();
        let warnings = self.status_warnings.lock().unwrap().clone();
        Ok(MobilePrinterStatusReport {
            printer,
            ipp_configured: true,
            reachable: blocking.is_empty(),
            state: if blocking.is_empty() {
                "idle".to_string()
            } else {
                "stopped".to_string()
            },
            accepting_jobs: blocking.is_empty(),
            queued_job_count: 0,
            state_reasons: Vec::new(),
            alert_descriptions: warnings.clone(),
            input_trays: vec![json!({ "name": "Tray 1", "level": 80 })],
            markers: vec![json!({ "name": "Black Toner", "level": 75 })],
            blocking_errors: blocking,
            warnings,
            fix_hints: Vec::new(),
        })
    }

    fn resolve_cached_office_pdf(&self, asset_id: &str) -> Result<Option<PathBuf>, String> {
        Ok(self
            .cached_office_pdfs
            .lock()
            .unwrap()
            .get(asset_id)
            .cloned())
    }

    fn submit_batch(
        &self,
        request: &MobileSubmitBatchRequest,
    ) -> Result<MobileSubmitBatchResult, String> {
        self.submitted_requests
            .lock()
            .unwrap()
            .push(request.clone());
        let fail_idx = self.fail_on_call_index.lock().unwrap().take();

        let mut outcomes = Vec::new();
        let mut halted = false;
        for (idx, item) in request.items.iter().enumerate() {
            if halted {
                outcomes.push(MobileBatchItemOutcome {
                    id: item.id.clone(),
                    asset_id: item.asset_id.clone(),
                    label: item.label.clone(),
                    status: MobileBatchItemStatus::Unsent,
                    job_id: None,
                    error: None,
                });
                continue;
            }
            if fail_idx == Some(idx) {
                halted = true;
                outcomes.push(MobileBatchItemOutcome {
                    id: item.id.clone(),
                    asset_id: item.asset_id.clone(),
                    label: item.label.clone(),
                    status: MobileBatchItemStatus::Failed,
                    job_id: None,
                    error: Some("TCP 9100 connection reset".to_string()),
                });
            } else {
                outcomes.push(MobileBatchItemOutcome {
                    id: item.id.clone(),
                    asset_id: item.asset_id.clone(),
                    label: item.label.clone(),
                    status: MobileBatchItemStatus::Submitted,
                    job_id: Some(format!("tcp9100-{}", idx + 1)),
                    error: None,
                });
            }
        }

        Ok(MobileSubmitBatchResult {
            printer_id: request.printer.id.clone(),
            printer_name: request.printer.name.clone(),
            halted_on_error: halted,
            outcomes,
        })
    }
}

fn extract_json(result: &cubby_core::mcp::protocol::ToolCallResult) -> Value {
    assert!(!result.is_error, "expected success, got: {result:?}");
    match result.content.first() {
        Some(ToolContent::Text { text }) => serde_json::from_str(text).expect("valid JSON"),
        other => panic!("expected text content, got {other:?}"),
    }
}

#[test]
fn embedded_mobile_with_backend_exposes_direct_print_tools_and_blocks_file_paths() {
    let dir = TempDir::new().expect("tempdir");
    let vault = Vault::create(&dir.path().join("MobilePrintVault")).expect("vault");
    let backend = Arc::new(FakeMobilePrintBackend::ready_c458());

    let mut server = McpServer::new_with_mode(vault, McpMode::EmbeddedMobile)
        .with_mobile_print_backend(backend);

    assert!(server.has_mobile_print_backend());
    assert!(server.tool_requires_confirmation("submit_print_batch"));
    assert!(!server.tool_requires_confirmation("plan_asset_print_batch"));

    let tools = server.list_tools();
    let names: HashSet<&str> = tools.iter().map(|t| t.name.as_str()).collect();

    for expected in [
        "printer_status",
        "list_print_profiles",
        "plan_timetable_day_print",
        "plan_timetable_week_print",
        "plan_asset_print_batch",
        "submit_print_batch",
    ] {
        assert!(names.contains(expected), "missing mobile print tool {expected}");
    }

    // Read-only hints match contract.
    for ro in [
        "printer_status",
        "list_print_profiles",
        "plan_timetable_day_print",
        "plan_timetable_week_print",
        "plan_asset_print_batch",
    ] {
        let def = tools.iter().find(|t| t.name == ro).unwrap();
        assert!(def.annotations.read_only_hint, "{ro} must be readOnlyHint=true");
    }

    // Desktop-only disk-path tools MUST remain excluded even with mobile print backend attached.
    for forbidden in [
        "import_files_to_vault",
        "add_to_inbox",
        "plan_file_print_batch",
    ] {
        assert!(
            !names.contains(forbidden),
            "forbidden desktop tool {forbidden} must not be exposed on mobile"
        );
        let res = server.call_tool(forbidden, json!({}));
        assert!(res.is_error);
    }

    // plan_asset_print_batch rejects arbitrary file_path fields.
    let bad = server.call_tool(
        "plan_asset_print_batch",
        json!({
            "items": [{ "asset_id": "a1", "file_path": "/etc/passwd" }]
        }),
    );
    assert!(bad.is_error);

    // Overview lists the mobile printing tools.
    let overview = extract_json(&server.call_tool("get_vault_overview", json!({})));
    let overview_tools: Vec<&str> = overview["printingTools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap())
        .collect();
    assert!(overview_tools.contains(&"plan_asset_print_batch"));
    assert!(overview_tools.contains(&"submit_print_batch"));
}

#[test]
fn mobile_plan_submit_retry_prep_completion_and_hard_blocks_work_end_to_end() {
    let dir = TempDir::new().expect("tempdir");
    let mut vault = Vault::create(&dir.path().join("MobileBatchVault")).expect("vault");

    let profile = vault
        .create_print_profile(CreatePrintProfileInput {
            name: "Class Worksheet".to_string(),
            paper_size: PaperSize::A4,
            paper_source: PaperSource::Auto,
            copies: 10,
            color_mode: ColorMode::Grayscale,
            duplex_mode: DuplexMode::TwoSidedLongEdge,
            scaling_mode: ScalingMode::ActualSize,
        })
        .expect("profile");

    let pdf1 = vault
        .create_file_asset_from_bytes(CreateFileAssetFromBytesInput {
            filename: "phonics-1.pdf".to_string(),
            bytes: MINIMAL_PDF.to_vec(),
            title: Some("Phonics Sheet 1".to_string()),
            notes_markdown: String::new(),
            theme_ids: Vec::new(),
            tag_names: Vec::new(),
            lesson_id: None,
            group_id: None,
        })
        .expect("pdf1");

    let pdf2 = vault
        .create_file_asset_from_bytes(CreateFileAssetFromBytesInput {
            filename: "phonics-2.pdf".to_string(),
            bytes: MINIMAL_PDF.to_vec(),
            title: Some("Phonics Sheet 2".to_string()),
            notes_markdown: String::new(),
            theme_ids: Vec::new(),
            tag_names: Vec::new(),
            lesson_id: None,
            group_id: None,
        })
        .expect("pdf2");

    let office = vault
        .create_file_asset_from_bytes(CreateFileAssetFromBytesInput {
            filename: "story.docx".to_string(),
            bytes: b"PK\x03\x04fake-docx".to_vec(),
            title: Some("Story Handout".to_string()),
            notes_markdown: String::new(),
            theme_ids: Vec::new(),
            tag_names: Vec::new(),
            lesson_id: None,
            group_id: None,
        })
        .expect("office");

    let backend = Arc::new(FakeMobilePrintBackend::ready_c458());
    let mut server = McpServer::new_with_mode(vault, McpMode::EmbeddedMobile)
        .with_mobile_print_backend(backend.clone())
        .with_mobile_plan_token_ttl(Duration::from_secs(600));

    // Add a Timetable row for 2026-12-14 and schedule pdf1 on Monday so we can test
    // plan_timetable_day_print and plan_timetable_week_print as well.
    let updated_week = extract_json(&server.call_tool(
        "manage_timetable_week",
        json!({
            "week_date": "2026-12-14",
            "action": "upsert_row",
            "start_time": "09:00",
            "end_time": "09:45",
            "default_label": "Circle Time"
        }),
    ));
    let row_id = updated_week["rows"][0]["id"]
        .as_str()
        .expect("row id")
        .to_string();
    let _ = extract_json(&server.call_tool(
        "schedule_timetable_items",
        json!({
            "week_date": "2026-12-14",
            "operations": [{
                "action": "add",
                "destination": "slot",
                "weekday": "monday",
                "week_row_id": row_id,
                "item_kind": "asset",
                "item_id": pdf1.id
            }]
        }),
    ));

    // Verify plan_timetable_day_print and plan_timetable_week_print resolve pdf1.
    let day_plan = extract_json(&server.call_tool(
        "plan_timetable_day_print",
        json!({ "date": "2026-12-14" }),
    ));
    assert_eq!(day_plan["items"].as_array().unwrap().len(), 1);
    assert_eq!(day_plan["items"][0]["assetId"], pdf1.id);

    let week_plan = extract_json(&server.call_tool(
        "plan_timetable_week_print",
        json!({ "week_date": "2026-12-14" }),
    ));
    assert_eq!(week_plan["items"].as_array().unwrap().len(), 1);

    // 1. update_asset sets print_profile_id + print_overrides and clears them cleanly.
    let updated = extract_json(&server.call_tool(
        "update_asset",
        json!({
            "asset_id": pdf1.id,
            "print_profile_id": "Class Worksheet",
            "print_overrides": { "copies": 12, "paper_size": "a3" }
        }),
    ));
    assert_eq!(updated["printProfileId"], profile.id);
    assert_eq!(updated["effectivePrintSettings"]["copies"], 12);
    assert_eq!(updated["effectivePrintSettings"]["paperSize"], "a3");

    // Clear overrides while keeping profile.
    let cleared_overrides = extract_json(&server.call_tool(
        "update_asset",
        json!({
            "asset_id": pdf1.id,
            "clear_print_overrides": true
        }),
    ));
    assert_eq!(cleared_overrides["printProfileId"], profile.id);
    assert_eq!(cleared_overrides["printOverrides"], Value::Null);
    assert_eq!(cleared_overrides["effectivePrintSettings"]["copies"], 10);

    // 2. printer_status surfaces non-blocking warnings without blocking.
    let status = extract_json(&server.call_tool("printer_status", json!({})));
    assert_eq!(status["preflightBlocked"], false);
    assert_eq!(status["hasWarnings"], true);

    // 3. plan_asset_print_batch with 2 PDFs + 1 uncached Office Asset + per-item overrides.
    let plan = extract_json(&server.call_tool(
        "plan_asset_print_batch",
        json!({
            "week_date": "2026-12-14",
            "items": [
                {
                    "asset_id": pdf1.id,
                    "copies": 4,
                    "color_mode": "grayscale",
                    "duplex_mode": "twoSidedLongEdge"
                },
                {
                    "asset_id": pdf2.id,
                    "print_profile": "Class Worksheet",
                    "copies": 2
                },
                {
                    "asset_id": office.id
                }
            ]
        }),
    ));
    assert_eq!(plan["items"].as_array().unwrap().len(), 2);
    assert_eq!(plan["skippedItems"].as_array().unwrap().len(), 1);
    assert_eq!(plan["skippedItems"][0]["kind"], "uncachedOfficeAsset");
    assert_eq!(plan["requiresConfirmation"], true);
    let token = plan["planToken"].as_str().unwrap().to_string();

    // 4. Mid-batch halt on item index 1 -> marks pdf1 printed, returns retry_plan_token for pdf2 only.
    *backend.fail_on_call_index.lock().unwrap() = Some(1);
    let submit1 = extract_json(&server.call_tool(
        "submit_print_batch",
        json!({ "plan_token": token }),
    ));
    assert_eq!(submit1["haltedOnError"], true);
    assert_eq!(submit1["submittedCount"], 1);
    assert_eq!(submit1["failedCount"], 1);
    let retry_token = submit1["retryPlanToken"].as_str().unwrap().to_string();

    // Re-using consumed token fails.
    let dup = server.call_tool("submit_print_batch", json!({ "plan_token": token }));
    assert!(dup.is_error);

    // Retry submits ONLY pdf2 (no duplicate of pdf1).
    let submit2 = extract_json(&server.call_tool(
        "submit_print_batch",
        json!({ "plan_token": retry_token }),
    ));
    assert_eq!(submit2["haltedOnError"], false);
    assert_eq!(submit2["submittedCount"], 1);
    assert_eq!(submit2["outcomes"][0]["assetId"], pdf2.id);

    // 5. Verify cached Office PDF works when present in cache.
    let cached_pdf_path = dir.path().join("story-cached.pdf");
    fs::write(&cached_pdf_path, MINIMAL_PDF).unwrap();
    backend
        .cached_office_pdfs
        .lock()
        .unwrap()
        .insert(office.id.clone(), cached_pdf_path);
    let office_plan = extract_json(&server.call_tool(
        "plan_asset_print_batch",
        json!({ "items": [{ "asset_id": office.id }] }),
    ));
    assert_eq!(office_plan["items"].as_array().unwrap().len(), 1);
    assert_eq!(office_plan["skippedItems"].as_array().unwrap().len(), 0);

    // 6. Hard block (missing KM auth) CANNOT be overridden even with force=true.
    backend.printers.lock().unwrap()[0].auth_ready = false;
    backend.printers.lock().unwrap()[0].auth_status = "missingPreset".to_string();
    backend.printers.lock().unwrap()[0].auth_summary = "KM auth missing".to_string();
    let blocked_plan = extract_json(&server.call_tool(
        "plan_asset_print_batch",
        json!({ "items": [{ "asset_id": pdf1.id }] }),
    ));
    assert_eq!(blocked_plan["preflightBlocked"], true);
    assert!(!blocked_plan["hardBlocks"].as_array().unwrap().is_empty());
    let blocked_token = blocked_plan["planToken"].as_str().unwrap().to_string();
    let forced = server.call_tool(
        "submit_print_batch",
        json!({ "plan_token": blocked_token, "force": true }),
    );
    assert!(
        forced.is_error,
        "missing KM auth hard block must NEVER be bypassed with force=true"
    );

    // 7. Transient IPP block CAN be overridden with force=true (once auth is ready).
    backend.printers.lock().unwrap()[0].auth_ready = true;
    backend.printers.lock().unwrap()[0].auth_status = "ready".to_string();
    backend
        .status_blocking_errors
        .lock()
        .unwrap()
        .push("Printer is stopped".to_string());
    let ipp_plan = extract_json(&server.call_tool(
        "plan_asset_print_batch",
        json!({ "items": [{ "asset_id": pdf1.id }] }),
    ));
    let ipp_token = ipp_plan["planToken"].as_str().unwrap().to_string();
    let blocked_no_force = server.call_tool(
        "submit_print_batch",
        json!({ "plan_token": ipp_token, "force": false }),
    );
    assert!(blocked_no_force.is_error);
    let forced_ok = extract_json(&server.call_tool(
        "submit_print_batch",
        json!({ "plan_token": ipp_token, "force": true }),
    ));
    assert_eq!(forced_ok["submittedCount"], 1);

    // 8. Live preflight re-check at submit_print_batch time: if the copier was healthy during
    //    planning, then goes stopped/unreachable before confirm (or before retry_plan_token),
    //    submit_print_batch MUST block without consuming the token until force=true.
    backend.status_blocking_errors.lock().unwrap().clear();
    let healthy_plan = extract_json(&server.call_tool(
        "plan_asset_print_batch",
        json!({ "items": [{ "asset_id": pdf1.id }, { "asset_id": pdf2.id }] }),
    ));
    assert_eq!(healthy_plan["preflightBlocked"], false);
    let healthy_token = healthy_plan["planToken"].as_str().unwrap().to_string();

    // Copier goes stopped AFTER planning.
    backend
        .status_blocking_errors
        .lock()
        .unwrap()
        .push("Printer is stopped".to_string());
    let late_block = server.call_tool(
        "submit_print_batch",
        json!({ "plan_token": healthy_token, "force": false }),
    );
    assert!(
        late_block.is_error,
        "copier going stopped after planning must block submit_print_batch without force"
    );

    // Token was NOT consumed on preflight block; force=true succeeds (and halt produces retry_plan_token).
    *backend.fail_on_call_index.lock().unwrap() = Some(1);
    let halted_with_force = extract_json(&server.call_tool(
        "submit_print_batch",
        json!({ "plan_token": healthy_token, "force": true }),
    ));
    assert_eq!(halted_with_force["haltedOnError"], true);
    let late_retry_token = halted_with_force["retryPlanToken"]
        .as_str()
        .unwrap()
        .to_string();

    // Retry token also re-runs live preflight (blocked while copier is still stopped).
    let retry_blocked = server.call_tool(
        "submit_print_batch",
        json!({ "plan_token": late_retry_token, "force": false }),
    );
    assert!(
        retry_blocked.is_error,
        "retry_plan_token must re-run live preflight and block while copier is stopped"
    );

    // Once copier recovers, retry succeeds without force.
    backend.status_blocking_errors.lock().unwrap().clear();
    let retry_recovered = extract_json(&server.call_tool(
        "submit_print_batch",
        json!({ "plan_token": late_retry_token, "force": false }),
    ));
    assert_eq!(retry_recovered["submittedCount"], 1);
}
