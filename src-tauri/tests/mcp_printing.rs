mod common;

use std::collections::VecDeque;
use std::fs;
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use cubby_print::{
    ColorMode, DriverDialect, DuplexMode, LocalPrinterConfigStore, OfficeConvertRequest,
    OfficeConverterTool, OfficePdfCache, PaperSize, PaperSource, PrintError, PrintRuntime,
    PrinterConfig, ScalingMode,
};
use lesson_vault_lib::mcp::McpServer;
use lesson_vault_lib::vault::{
    AddTimetableSlotItemInput, AddTimetableUnscheduledItemInput, CreateAssetGroupInput,
    CreateLessonInput, CreatePrintProfileInput, CreateTextAssetInput, HideTimetableWeekRowInput,
    ImportFileAssetsInput, SetTimetableDayOffInput, TimetableItemKind,
    UpdateAssetPrintSettingsInput, Vault,
};
use serde_json::{json, Value};
use tempfile::TempDir;

use common::{parse_tool_ok, sample_three_row_template_input};

// ---------------------------------------------------------------------------
// Minimal IPP binary response builder for FakePrintRuntime
// ---------------------------------------------------------------------------

fn write_ipp_attr(buf: &mut Vec<u8>, tag: u8, name: &str, value: &[u8]) {
    buf.push(tag);
    buf.extend_from_slice(&(name.len() as u16).to_be_bytes());
    buf.extend_from_slice(name.as_bytes());
    buf.extend_from_slice(&(value.len() as u16).to_be_bytes());
    buf.extend_from_slice(value);
}

fn build_ipp_response(
    state: i32,
    accepting_jobs: bool,
    queued_jobs: i32,
    state_reasons: &[&str],
    alerts: &[&str],
    trays: &[&str],
    toner_levels: &[(&str, i32)],
) -> Vec<u8> {
    let mut buf = Vec::new();
    // IPP 2.0, status 0x0000 (successful-ok), request-id 1
    buf.extend_from_slice(&[0x02, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x01]);
    // Printer attributes group (0x04)
    buf.push(0x04);
    write_ipp_attr(&mut buf, 0x23, "printer-state", &state.to_be_bytes());
    write_ipp_attr(
        &mut buf,
        0x22,
        "printer-is-accepting-jobs",
        &[u8::from(accepting_jobs)],
    );
    write_ipp_attr(
        &mut buf,
        0x21,
        "queued-job-count",
        &queued_jobs.to_be_bytes(),
    );
    for (idx, reason) in state_reasons.iter().enumerate() {
        let name = if idx == 0 { "printer-state-reasons" } else { "" };
        write_ipp_attr(&mut buf, 0x44, name, reason.as_bytes());
    }
    for (idx, alert) in alerts.iter().enumerate() {
        let name = if idx == 0 {
            "printer-alert-description"
        } else {
            ""
        };
        write_ipp_attr(&mut buf, 0x41, name, alert.as_bytes());
    }
    for (idx, tray) in trays.iter().enumerate() {
        let name = if idx == 0 { "printer-input-tray" } else { "" };
        write_ipp_attr(&mut buf, 0x30, name, tray.as_bytes());
    }
    for (idx, (marker_name, _)) in toner_levels.iter().enumerate() {
        let name = if idx == 0 { "marker-names" } else { "" };
        write_ipp_attr(&mut buf, 0x42, name, marker_name.as_bytes());
    }
    for (idx, (_, level)) in toner_levels.iter().enumerate() {
        let name = if idx == 0 { "marker-levels" } else { "" };
        write_ipp_attr(&mut buf, 0x21, name, &level.to_be_bytes());
    }
    // End of attributes (0x03)
    buf.push(0x03);
    buf
}

fn idle_ipp_with_low_paper_warning() -> Vec<u8> {
    build_ipp_response(
        3, // Idle
        true,
        1,
        &["media-low-warning"],
        &["Low Paper Tray1"],
        &["type=sheetFeedAutoRemovableTray;maxcapacity=500;level=50;status=0;name=Tray1;"],
        &[("Black Toner", 72), ("Cyan Toner", 60)],
    )
}

fn stopped_ipp_response() -> Vec<u8> {
    build_ipp_response(
        5, // Stopped
        false,
        0,
        &["door-open-error"],
        &["Front Door Open"],
        &[],
        &[],
    )
}

// ---------------------------------------------------------------------------
// FakePrintRuntime
// ---------------------------------------------------------------------------

fn sample_c458_presets_plist() -> Vec<u8> {
    let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>com.apple.print.customPresetsList</key>
  <array>
    <dict>
      <key>PresetName</key>
      <string>School Computer</string>
      <key>com.apple.print.preset.settings</key>
      <dict>
        <key>KMAuthentication</key>
        <string>True</string>
        <key>UserType</key>
        <string>Private</string>
        <key>UserName</key>
        <string>teacher01</string>
        <key>UserKey</key>
        <string>ENCRYPTED_SECRET_KEY</string>
        <key>OutputMethod</key>
        <string>AuthPrint</string>
      </dict>
    </dict>
    <dict>
      <key>PresetName</key>
      <string>School Computer One Sided</string>
      <key>com.apple.print.preset.settings</key>
      <dict>
        <key>KMDuplex</key>
        <string>Single</string>
      </dict>
    </dict>
  </array>
</dict>
</plist>"#;
    xml.as_bytes().to_vec()
}

fn c458_with_auth() -> PrinterConfig {
    let mut p = PrinterConfig::default_c458();
    p.macos_preset_name = Some("School Computer".to_string());
    p
}

struct FakePrintRuntime {
    ipp_responses: Mutex<VecDeque<Result<Vec<u8>, String>>>,
    default_ipp: Mutex<Result<Vec<u8>, String>>,
    lp_responses: Mutex<VecDeque<Result<String, String>>>,
    submitted_jobs: Mutex<Vec<(String, Vec<String>, PathBuf)>>,
    preset_plist: Mutex<Option<Vec<u8>>>,
    office_pdf_pages: u32,
}

impl FakePrintRuntime {
    fn healthy() -> Self {
        Self {
            ipp_responses: Mutex::new(VecDeque::new()),
            default_ipp: Mutex::new(Ok(idle_ipp_with_low_paper_warning())),
            lp_responses: Mutex::new(VecDeque::new()),
            submitted_jobs: Mutex::new(Vec::new()),
            preset_plist: Mutex::new(Some(sample_c458_presets_plist())),
            office_pdf_pages: 2,
        }
    }

    fn set_default_ipp(&self, resp: Result<Vec<u8>, String>) {
        *self.default_ipp.lock().unwrap() = resp;
    }

    fn push_lp_ok(&self, stdout: &str) {
        self.lp_responses
            .lock()
            .unwrap()
            .push_back(Ok(stdout.to_string()));
    }

    fn push_lp_err(&self, err: &str) {
        self.lp_responses
            .lock()
            .unwrap()
            .push_back(Err(err.to_string()));
    }

    fn submitted_jobs(&self) -> Vec<(String, Vec<String>, PathBuf)> {
        self.submitted_jobs.lock().unwrap().clone()
    }
}

impl PrintRuntime for FakePrintRuntime {
    fn submit_cups_job(
        &self,
        queue: &str,
        args: &[String],
        file_path: &Path,
    ) -> Result<String, PrintError> {
        let mut jobs = self.submitted_jobs.lock().unwrap();
        let next_num = jobs.len() + 1;
        jobs.push((queue.to_string(), args.to_vec(), file_path.to_path_buf()));
        drop(jobs);

        match self.lp_responses.lock().unwrap().pop_front() {
            Some(Ok(out)) => Ok(out),
            Some(Err(err)) => Err(PrintError::Cups(err)),
            None => Ok(format!("request id is {queue}-{next_num} (1 file(s))\n")),
        }
    }

    fn list_cups_queues(&self) -> Result<Vec<String>, PrintError> {
        Ok(vec!["KONICA_MINOLTA_bizhub_C458".to_string()])
    }

    fn send_ipp_request(
        &self,
        _ipp_uri: &str,
        _body: &[u8],
        _timeout: Duration,
    ) -> Result<Vec<u8>, PrintError> {
        if let Some(queued) = self.ipp_responses.lock().unwrap().pop_front() {
            return queued.map_err(PrintError::Ipp);
        }
        self.default_ipp
            .lock()
            .unwrap()
            .clone()
            .map_err(PrintError::Ipp)
    }

    fn read_preset_plist(&self, _cups_queue: &str) -> Result<Option<Vec<u8>>, PrintError> {
        Ok(self.preset_plist.lock().unwrap().clone())
    }

    fn probe_office_converter(&self, tool: OfficeConverterTool) -> Option<PathBuf> {
        match tool {
            OfficeConverterTool::LibreOffice => Some(PathBuf::from("/usr/local/bin/soffice")),
            _ => None,
        }
    }

    fn run_office_converter(&self, request: &OfficeConvertRequest) -> Result<(), PrintError> {
        let mut pdf = String::from("%PDF-1.4\n");
        for _ in 0..self.office_pdf_pages {
            pdf.push_str("1 0 obj << /Type /Page >> endobj\n");
        }
        fs::write(&request.output_pdf_path, pdf.as_bytes()).map_err(PrintError::Io)
    }
}

fn send_request(server: &mut McpServer, message: &Value) -> Value {
    let mut input = serde_json::to_string(message).expect("serialize");
    input.push('\n');
    let mut output = Vec::new();
    server
        .serve(Cursor::new(input.as_bytes()), &mut output)
        .expect("serve stdio");
    let text = String::from_utf8(output).expect("utf8");
    serde_json::from_str(text.trim()).expect("valid json response")
}

fn setup_server_with_printers(
    vault: Vault,
    dir: &TempDir,
    runtime: Arc<FakePrintRuntime>,
    printers: &[PrinterConfig],
) -> McpServer {
    let store = LocalPrinterConfigStore::new(dir.path().join("printers.json"));
    store.save(printers).expect("save printers");
    let cache = OfficePdfCache::new(dir.path().join("office-pdf-cache"));
    McpServer::new(vault)
        .with_print_runtime(runtime)
        .with_printer_config_store(store)
        .with_office_pdf_cache(cache)
        .with_plan_token_dir(dir.path().join("plan-tokens"))
}

fn make_two_page_pdf(path: &Path) {
    fs::write(
        path,
        b"%PDF-1.4\n1 0 obj << /Type /Page >> endobj\n2 0 obj << /Type /Page >> endobj\n",
    )
    .expect("write pdf");
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[test]
fn exposes_five_printing_tools_with_strict_schemas_annotations_and_instructions() {
    let dir = TempDir::new().expect("tempdir");
    let vault = Vault::create(&dir.path().join("SchemaVault")).expect("create vault");
    let runtime = Arc::new(FakePrintRuntime::healthy());
    let mut server = setup_server_with_printers(vault, &dir, runtime, &[PrinterConfig::default_c458()]);

    let init_resp = send_request(
        &mut server,
        &json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": {
                "protocolVersion": "2025-03-26",
                "capabilities": {},
                "clientInfo": { "name": "test-client", "version": "1.0.0" }
            }
        }),
    );
    let instructions = init_resp["result"]["instructions"]
        .as_str()
        .expect("instructions");
    assert!(instructions.contains("printer_status"));
    assert!(instructions.contains("plan_timetable_day_print"));
    assert!(instructions.contains("plan_timetable_week_print"));
    assert!(instructions.contains("plan_file_print_batch"));
    assert!(instructions.contains("submit_print_batch"));

    let list_resp = send_request(
        &mut server,
        &json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list" }),
    );
    let tools = list_resp["result"]["tools"].as_array().expect("tools array");

    for read_only_name in [
        "printer_status",
        "list_print_profiles",
        "plan_timetable_day_print",
        "plan_timetable_week_print",
        "plan_file_print_batch",
    ] {
        let tool = tools
            .iter()
            .find(|t| t["name"] == read_only_name)
            .unwrap_or_else(|| panic!("missing tool {read_only_name}"));
        assert_eq!(tool["annotations"]["readOnlyHint"], true);
        assert_eq!(tool["annotations"]["destructiveHint"], false);
        assert_eq!(tool["inputSchema"]["additionalProperties"], false);
    }

    let submit_tool = tools
        .iter()
        .find(|t| t["name"] == "submit_print_batch")
        .expect("submit_print_batch listed");
    assert_eq!(submit_tool["annotations"]["readOnlyHint"], false);
    assert_eq!(submit_tool["annotations"]["destructiveHint"], false);
    assert_eq!(submit_tool["annotations"]["openWorldHint"], true);
    assert_eq!(submit_tool["inputSchema"]["additionalProperties"], false);

    // Unknown field returns structured isError: true without dropping stdio connection
    let bad_resp = send_request(
        &mut server,
        &json!({
            "jsonrpc": "2.0",
            "id": 3,
            "method": "tools/call",
            "params": {
                "name": "printer_status",
                "arguments": { "unexpected_field": true }
            }
        }),
    );
    assert_eq!(bad_resp["result"]["isError"], true);

    let ping_resp = send_request(
        &mut server,
        &json!({ "jsonrpc": "2.0", "id": 4, "method": "ping" }),
    );
    assert_eq!(ping_resp["result"], json!({}));
}

#[test]
fn printer_status_and_list_print_profiles_return_live_telemetry_and_vault_profiles() {
    let dir = TempDir::new().expect("tempdir");
    let vault = Vault::create(&dir.path().join("StatusVault")).expect("create vault");

    vault
        .create_print_profile(CreatePrintProfileInput {
            name: "Class Worksheet".to_string(),
            paper_size: PaperSize::A4,
            paper_source: PaperSource::Auto,
            copies: 20,
            color_mode: ColorMode::Grayscale,
            duplex_mode: DuplexMode::TwoSidedLongEdge,
            scaling_mode: ScalingMode::ActualSize,
        })
        .expect("create worksheet profile");
    vault
        .create_print_profile(CreatePrintProfileInput {
            name: "A3 Poster".to_string(),
            paper_size: PaperSize::A3,
            paper_source: PaperSource::Auto,
            copies: 1,
            color_mode: ColorMode::Color,
            duplex_mode: DuplexMode::OneSided,
            scaling_mode: ScalingMode::FitToPage,
        })
        .expect("create poster profile");

    let home_printer = PrinterConfig {
        id: "home-laser".to_string(),
        name: "Home Brother".to_string(),
        cups_queue: "Brother_HL".to_string(),
        ipp_uri: None,
        macos_preset_name: None,
        driver_dialect: DriverDialect::GenericCups,
        is_default: false,
        max_copies_per_item: 50,
        max_total_sheets_per_batch: 200,
    };
    let school_printer = c458_with_auth();

    let runtime = Arc::new(FakePrintRuntime::healthy());
    let mut server = setup_server_with_printers(
        vault,
        &dir,
        runtime.clone(),
        &[school_printer, home_printer],
    );

    // Default printer status (live IPP with non-blocking low paper warning)
    let status_resp = send_request(
        &mut server,
        &json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "tools/call",
            "params": { "name": "printer_status", "arguments": {} }
        }),
    );
    let status_payload = parse_tool_ok(&status_resp);
    assert_eq!(status_payload["printer"]["id"], "school-c458");
    assert_eq!(status_payload["ippConfigured"], true);
    assert_eq!(status_payload["preflightBlocked"], false);
    assert_eq!(status_payload["hasWarnings"], true);
    assert_eq!(status_payload["status"]["state"], "idle");
    assert_eq!(status_payload["status"]["queuedJobCount"], 1);
    assert_eq!(
        status_payload["status"]["warnings"],
        json!(["Low Paper Tray1", "media-low-warning"])
    );
    assert_eq!(status_payload["status"]["inputTrays"][0]["name"], "Tray1");
    assert_eq!(status_payload["status"]["markers"][0]["name"], "Black Toner");

    // Named secondary printer without IPP URI
    let home_resp = send_request(
        &mut server,
        &json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "tools/call",
            "params": { "name": "printer_status", "arguments": { "printer": "Home Brother" } }
        }),
    );
    let home_payload = parse_tool_ok(&home_resp);
    assert_eq!(home_payload["printer"]["id"], "home-laser");
    assert_eq!(home_payload["ippConfigured"], false);
    assert_eq!(home_payload["preflightBlocked"], false);

    // List Vault Print Profiles
    let profiles_resp = send_request(
        &mut server,
        &json!({
            "jsonrpc": "2.0",
            "id": 3,
            "method": "tools/call",
            "params": { "name": "list_print_profiles", "arguments": {} }
        }),
    );
    let profiles_payload = parse_tool_ok(&profiles_resp);
    assert_eq!(profiles_payload["totalCount"], 2);
    let names: Vec<&str> = profiles_payload["profiles"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, vec!["A3 Poster", "Class Worksheet"]);
}

#[test]
fn plan_timetable_day_print_matches_cubby_rules_and_submit_consumes_single_use_token() {
    let dir = TempDir::new().expect("tempdir");
    let mut vault = Vault::create(&dir.path().join("TimetablePrintVault")).expect("create vault");
    vault
        .save_schedule_template(sample_three_row_template_input())
        .expect("save template");

    let pdf_path = dir.path().join("worksheet.pdf");
    let docx_path = dir.path().join("story.docx");
    let img_path = dir.path().join("poster.png");
    let audio_path = dir.path().join("song.mp3");
    let unsched_path = dir.path().join("unscheduled.pdf");
    let hidden_path = dir.path().join("hidden.pdf");
    make_two_page_pdf(&pdf_path);
    fs::write(&docx_path, b"fake-docx").unwrap();
    fs::write(&img_path, b"fake-png").unwrap();
    fs::write(&audio_path, b"fake-mp3").unwrap();
    make_two_page_pdf(&unsched_path);
    make_two_page_pdf(&hidden_path);

    let imported = vault
        .import_file_assets(ImportFileAssetsInput {
            source_paths: vec![
                pdf_path.to_string_lossy().into_owned(),
                docx_path.to_string_lossy().into_owned(),
                img_path.to_string_lossy().into_owned(),
                audio_path.to_string_lossy().into_owned(),
                unsched_path.to_string_lossy().into_owned(),
                hidden_path.to_string_lossy().into_owned(),
            ],
            ..Default::default()
        })
        .expect("import");
    let a_pdf = &imported.assets[0];
    let a_docx = &imported.assets[1];
    let a_img = &imported.assets[2];
    let a_audio = &imported.assets[3];
    let a_unsched = &imported.assets[4];
    let a_hidden = &imported.assets[5];

    let a_text = vault
        .create_text_asset(CreateTextAssetInput {
            title: "Morning Song".to_string(),
            notes_markdown: "Lyrics".to_string(),
            theme_ids: None,
            tag_names: vec![],
            lesson_id: None,
            group_id: None,
        })
        .expect("text asset");

    let worksheet_profile = vault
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
    vault
        .update_asset_print_settings(UpdateAssetPrintSettingsInput {
            asset_id: a_pdf.id.clone(),
            print_profile_id: Some(worksheet_profile.id.clone()),
            print_overrides: None,
        })
        .expect("link profile");

    let group = vault
        .create_asset_group(CreateAssetGroupInput {
            title: "Story Kit".to_string().into(),
            theme_ids: vec![],
            tag_names: vec![],
            asset_ids: vec![a_docx.id.clone(), a_audio.id.clone()],
        })
        .expect("group");

    let lesson = vault
        .create_lesson(CreateLessonInput {
            title: "Weather Circle".to_string(),
            theme_ids: vec![],
        })
        .expect("lesson");
    vault
        .link_assets_to_lesson(&lesson.summary.id, &[a_pdf.id.clone(), a_text.id.clone()])
        .unwrap();
    vault
        .link_asset_groups_to_lesson(&lesson.summary.id, &[group.id.clone()])
        .unwrap();

    let week_start = "2026-03-09"; // Mon
    let week = vault.get_timetable_week(week_start).unwrap();
    let row0 = week.rows[0].id.clone();
    let row1 = week.rows[1].id.clone();
    let row2 = week.rows[2].id.clone();

    // Schedule on Wednesday (weekday = 3, date = 2026-03-11):
    vault
        .add_timetable_slot_item(AddTimetableSlotItemInput {
            week_start_date: week_start.to_string(),
            week_row_id: row0,
            weekday: 3,
            item_kind: TimetableItemKind::Lesson,
            item_id: lesson.summary.id.clone(),
            target_index: None,
        })
        .unwrap();
    // Row 1: duplicate a_pdf + a_img
    for id in [&a_pdf.id, &a_img.id] {
        vault
            .add_timetable_slot_item(AddTimetableSlotItemInput {
                week_start_date: week_start.to_string(),
                week_row_id: row1.clone(),
                weekday: 3,
                item_kind: TimetableItemKind::Asset,
                item_id: id.clone(),
                target_index: None,
            })
            .unwrap();
    }
    // Row 2 hidden
    vault
        .add_timetable_slot_item(AddTimetableSlotItemInput {
            week_start_date: week_start.to_string(),
            week_row_id: row2.clone(),
            weekday: 3,
            item_kind: TimetableItemKind::Asset,
            item_id: a_hidden.id.clone(),
            target_index: None,
        })
        .unwrap();
    vault
        .hide_timetable_week_row(HideTimetableWeekRowInput {
            week_start_date: week_start.to_string(),
            row_id: row2,
        })
        .unwrap();
    // Unscheduled tray (must be excluded)
    vault
        .add_timetable_unscheduled_item(AddTimetableUnscheduledItemInput {
            week_start_date: week_start.to_string(),
            item_kind: TimetableItemKind::Asset,
            item_id: a_unsched.id.clone(),
            target_index: None,
        })
        .unwrap();

    // Mark Thursday as Day Off to test Day Off handling too
    vault
        .set_timetable_day_off(SetTimetableDayOffInput {
            week_start_date: week_start.to_string(),
            weekday: 4,
            is_day_off: true,
            reason: Some("Holiday".to_string()),
        })
        .unwrap();

    let runtime = Arc::new(FakePrintRuntime::healthy());
    let mut server =
        setup_server_with_printers(vault, &dir, runtime.clone(), &[c458_with_auth()]);

    // Plan Wednesday with an override on a_pdf (BypassTray) and excluding a_img
    let plan_resp = send_request(
        &mut server,
        &json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "tools/call",
            "params": {
                "name": "plan_timetable_day_print",
                "arguments": {
                    "date": "2026-03-11",
                    "exclude_asset_ids": [a_img.id],
                    "asset_overrides": [
                        {
                            "asset_id": a_pdf.id,
                            "settings": { "paper_source": "bypassTray" }
                        }
                    ]
                }
            }
        }),
    );
    let plan = parse_tool_ok(&plan_resp);
    assert_eq!(plan["date"], "2026-03-11");
    assert_eq!(plan["dayName"], "Wednesday");
    assert_eq!(plan["isDayOff"], false);
    assert_eq!(plan["preflightBlocked"], false);
    assert_eq!(plan["safetyCapExceeded"], false);

    let items = plan["items"].as_array().expect("items");
    assert_eq!(items.len(), 2, "a_pdf (deduped) + a_docx (converted); a_img excluded");
    assert_eq!(items[0]["assetId"], a_pdf.id);
    assert_eq!(items[0]["slotContexts"].as_array().unwrap().len(), 2);
    assert_eq!(items[0]["settings"]["copies"], 10);
    assert_eq!(items[0]["settings"]["paperSource"], "bypassTray");
    assert_eq!(items[0]["settings"]["duplexMode"], "twoSidedLongEdge");
    // 2 pages duplex = 1 sheet * 10 copies = 10 sheets
    assert_eq!(items[0]["estimatedSheets"], 10);

    assert_eq!(items[1]["assetId"], a_docx.id);
    // Converted from docx -> cached pdf (2 pages one-sided * 1 copy = 2 sheets)
    assert!(items[1]["printablePath"].as_str().unwrap().ends_with(".pdf"));
    assert_eq!(items[1]["estimatedSheets"], 2);
    assert_eq!(plan["totalEstimatedSheets"], 12);

    // Skipped items: text + audio (unscheduled & hidden excluded completely)
    let skipped = plan["skippedItems"].as_array().expect("skippedItems");
    assert_eq!(skipped.len(), 2);

    let token = plan["planToken"].as_str().expect("plan_token").to_string();

    // Submit using the valid plan_token
    let submit_resp = send_request(
        &mut server,
        &json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "tools/call",
            "params": {
                "name": "submit_print_batch",
                "arguments": { "plan_token": token }
            }
        }),
    );
    let submitted = parse_tool_ok(&submit_resp);
    assert_eq!(submitted["haltedOnError"], false);
    assert_eq!(submitted["submittedCount"], 2);
    assert_eq!(submitted["failedCount"], 0);
    assert_eq!(submitted["unsentCount"], 0);
    assert!(submitted.get("retryPlanToken").is_none());
    assert_eq!(runtime.submitted_jobs().len(), 2);

    // Reusing the same token must be rejected (single-use) without invoking lp again
    let replay_resp = send_request(
        &mut server,
        &json!({
            "jsonrpc": "2.0",
            "id": 3,
            "method": "tools/call",
            "params": {
                "name": "submit_print_batch",
                "arguments": { "plan_token": token }
            }
        }),
    );
    assert_eq!(replay_resp["result"]["isError"], true);
    assert!(replay_resp["result"]["content"][0]["text"]
        .as_str()
        .unwrap()
        .contains("already been consumed"));
    assert_eq!(runtime.submitted_jobs().len(), 2);

    // Day Off via week_start_date + weekday returns empty batch with no token
    let day_off_resp = send_request(
        &mut server,
        &json!({
            "jsonrpc": "2.0",
            "id": 4,
            "method": "tools/call",
            "params": {
                "name": "plan_timetable_day_print",
                "arguments": {
                    "week_start_date": "2026-03-09",
                    "weekday": "thursday"
                }
            }
        }),
    );
    let day_off = parse_tool_ok(&day_off_resp);
    assert_eq!(day_off["isDayOff"], true);
    assert_eq!(day_off["dayOffReason"], "Holiday");
    assert_eq!(day_off["items"].as_array().unwrap().len(), 0);
    assert!(day_off.get("planToken").is_none());
}

#[test]
fn plan_file_print_batch_handles_arbitrary_files_vault_assets_profiles_and_skipped_items() {
    let dir = TempDir::new().expect("tempdir");
    let mut vault = Vault::create(&dir.path().join("FileBatchVault")).expect("create vault");

    let poster_profile = vault
        .create_print_profile(CreatePrintProfileInput {
            name: "A3 Poster".to_string(),
            paper_size: PaperSize::A3,
            paper_source: PaperSource::Auto,
            copies: 1,
            color_mode: ColorMode::Color,
            duplex_mode: DuplexMode::OneSided,
            scaling_mode: ScalingMode::FitToPage,
        })
        .expect("create profile");

    let vault_pdf = dir.path().join("vault_sheet.pdf");
    make_two_page_pdf(&vault_pdf);
    let imported = vault
        .import_file_assets(ImportFileAssetsInput {
            source_paths: vec![vault_pdf.to_string_lossy().into_owned()],
            ..Default::default()
        })
        .expect("import");
    let asset = &imported.assets[0];

    let adhoc_pdf = dir.path().join("downloads_flyer.pdf");
    make_two_page_pdf(&adhoc_pdf);
    let unsupported_file = dir.path().join("archive.zip");
    fs::write(&unsupported_file, b"zip").unwrap();

    let runtime = Arc::new(FakePrintRuntime::healthy());
    let mut server =
        setup_server_with_printers(vault, &dir, runtime.clone(), &[c458_with_auth()]);

    let plan_resp = send_request(
        &mut server,
        &json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "tools/call",
            "params": {
                "name": "plan_file_print_batch",
                "arguments": {
                    "items": [
                        {
                            "file_path": adhoc_pdf.to_string_lossy(),
                            "print_profile": "a3 poster",
                            "settings": { "copies": 3 }
                        },
                        {
                            "asset_id": asset.id,
                            "settings": {
                                "copies": 5,
                                "duplex_mode": "twoSidedLongEdge"
                            }
                        },
                        {
                            "file_path": unsupported_file.to_string_lossy()
                        }
                    ]
                }
            }
        }),
    );
    let plan = parse_tool_ok(&plan_resp);
    let items = plan["items"].as_array().expect("items");
    assert_eq!(items.len(), 2);
    assert_eq!(items[0]["settings"]["paperSize"], "a3");
    assert_eq!(items[0]["settings"]["colorMode"], "color");
    assert_eq!(items[0]["settings"]["copies"], 3);
    assert_eq!(items[0]["estimatedSheets"], 6); // 2 pages * 3 copies one-sided

    assert_eq!(items[1]["assetId"], asset.id);
    assert_eq!(items[1]["settings"]["copies"], 5);
    assert_eq!(items[1]["estimatedSheets"], 5); // 2 pages duplex = 1 sheet * 5 copies
    assert_eq!(plan["totalEstimatedSheets"], 11);

    let skipped = plan["skippedItems"].as_array().expect("skipped");
    assert_eq!(skipped.len(), 1);
    assert_eq!(skipped[0]["kind"], "unsupportedFormat");

    let _ = poster_profile; // profile resolved by case-insensitive name above

    let token = plan["planToken"].as_str().expect("token");
    let submit_resp = send_request(
        &mut server,
        &json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "tools/call",
            "params": {
                "name": "submit_print_batch",
                "arguments": { "plan_token": token }
            }
        }),
    );
    let submitted = parse_tool_ok(&submit_resp);
    assert_eq!(submitted["submittedCount"], 2);
    assert_eq!(runtime.submitted_jobs().len(), 2);
}

#[test]
fn rejects_unknown_and_expired_plan_tokens_and_enforces_safety_caps() {
    let dir = TempDir::new().expect("tempdir");
    let vault = Vault::create(&dir.path().join("SafetyVault")).expect("create vault");
    let pdf = dir.path().join("handout.pdf");
    make_two_page_pdf(&pdf);

    let mut strict_printer = PrinterConfig::default_c458();
    strict_printer.max_copies_per_item = 10;
    strict_printer.max_total_sheets_per_batch = 15;

    let runtime = Arc::new(FakePrintRuntime::healthy());

    // 1. Expired token test (TTL = 0)
    {
        let mut server = setup_server_with_printers(
            Vault::open(vault.root()).unwrap(),
            &dir,
            runtime.clone(),
            &[strict_printer.clone()],
        )
        .with_plan_token_ttl(Duration::ZERO);

        let plan_resp = send_request(
            &mut server,
            &json!({
                "jsonrpc": "2.0",
                "id": 1,
                "method": "tools/call",
                "params": {
                    "name": "plan_file_print_batch",
                    "arguments": {
                        "items": [{ "file_path": pdf.to_string_lossy() }]
                    }
                }
            }),
        );
        let plan = parse_tool_ok(&plan_resp);
        let expired_token = plan["planToken"].as_str().expect("token");

        let submit_expired = send_request(
            &mut server,
            &json!({
                "jsonrpc": "2.0",
                "id": 2,
                "method": "tools/call",
                "params": {
                    "name": "submit_print_batch",
                    "arguments": { "plan_token": expired_token }
                }
            }),
        );
        assert_eq!(submit_expired["result"]["isError"], true);
        assert!(submit_expired["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("expired"));

        let submit_unknown = send_request(
            &mut server,
            &json!({
                "jsonrpc": "2.0",
                "id": 3,
                "method": "tools/call",
                "params": {
                    "name": "submit_print_batch",
                    "arguments": { "plan_token": "print-plan-does-not-exist" }
                }
            }),
        );
        assert_eq!(submit_unknown["result"]["isError"], true);
        assert!(submit_unknown["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("Unknown plan_token"));
    }

    // 2. Safety cap enforcement (both per-item copies and per-batch sheets)
    let mut server =
        setup_server_with_printers(vault, &dir, runtime.clone(), &[strict_printer]);

    let cap_plan_resp = send_request(
        &mut server,
        &json!({
            "jsonrpc": "2.0",
            "id": 4,
            "method": "tools/call",
            "params": {
                "name": "plan_file_print_batch",
                "arguments": {
                    "items": [{
                        "file_path": pdf.to_string_lossy(),
                        "settings": { "copies": 12 }
                    }]
                }
            }
        }),
    );
    let cap_plan = parse_tool_ok(&cap_plan_resp);
    assert_eq!(cap_plan["safetyCapExceeded"], true);
    assert_eq!(cap_plan["safetyCapViolations"].as_array().unwrap().len(), 2);
    let cap_token = cap_plan["planToken"].as_str().expect("token");

    // Rejected even with force: true
    let cap_submit = send_request(
        &mut server,
        &json!({
            "jsonrpc": "2.0",
            "id": 5,
            "method": "tools/call",
            "params": {
                "name": "submit_print_batch",
                "arguments": { "plan_token": cap_token, "force": true }
            }
        }),
    );
    assert_eq!(cap_submit["result"]["isError"], true);
    assert!(cap_submit["result"]["content"][0]["text"]
        .as_str()
        .unwrap()
        .contains("Safety cap exceeded"));
    assert!(runtime.submitted_jobs().is_empty());
}

#[test]
fn blocks_submission_on_ipp_preflight_error_unless_force_true() {
    let dir = TempDir::new().expect("tempdir");
    let vault = Vault::create(&dir.path().join("PreflightVault")).expect("create vault");
    let pdf = dir.path().join("poster.pdf");
    make_two_page_pdf(&pdf);

    let runtime = Arc::new(FakePrintRuntime::healthy());
    runtime.set_default_ipp(Ok(stopped_ipp_response()));

    let mut server =
        setup_server_with_printers(vault, &dir, runtime.clone(), &[PrinterConfig::default_c458()]);

    let plan_resp = send_request(
        &mut server,
        &json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "tools/call",
            "params": {
                "name": "plan_file_print_batch",
                "arguments": {
                    "items": [{ "file_path": pdf.to_string_lossy() }]
                }
            }
        }),
    );
    let plan = parse_tool_ok(&plan_resp);
    assert_eq!(plan["preflightBlocked"], true);
    let token = plan["planToken"].as_str().expect("token").to_string();

    // Without force=true -> refused, 0 jobs submitted
    let blocked_submit = send_request(
        &mut server,
        &json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "tools/call",
            "params": {
                "name": "submit_print_batch",
                "arguments": { "plan_token": token }
            }
        }),
    );
    assert_eq!(blocked_submit["result"]["isError"], true);
    assert!(blocked_submit["result"]["content"][0]["text"]
        .as_str()
        .unwrap()
        .contains("preflight blocked"));
    assert!(runtime.submitted_jobs().is_empty());

    // With force=true -> overrides preflight and spools job
    let forced_submit = send_request(
        &mut server,
        &json!({
            "jsonrpc": "2.0",
            "id": 3,
            "method": "tools/call",
            "params": {
                "name": "submit_print_batch",
                "arguments": { "plan_token": token, "force": true }
            }
        }),
    );
    let forced = parse_tool_ok(&forced_submit);
    assert_eq!(forced["submittedCount"], 1);
    assert_eq!(runtime.submitted_jobs().len(), 1);
}

#[test]
fn mid_batch_cups_error_halts_and_issues_retry_plan_token_for_failed_and_unsent_items_only() {
    let dir = TempDir::new().expect("tempdir");
    let vault = Vault::create(&dir.path().join("RetryVault")).expect("create vault");
    let f1 = dir.path().join("one.pdf");
    let f2 = dir.path().join("two.pdf");
    let f3 = dir.path().join("three.pdf");
    make_two_page_pdf(&f1);
    make_two_page_pdf(&f2);
    make_two_page_pdf(&f3);

    let runtime = Arc::new(FakePrintRuntime::healthy());
    // Item 1 succeeds, Item 2 fails -> Item 3 must be unsent
    runtime.push_lp_ok("request id is KONICA_MINOLTA_bizhub_C458-101 (1 file(s))\n");
    runtime.push_lp_err("lp: Destination unavailable");
    // Retry attempt: Item 2 and Item 3 both succeed
    runtime.push_lp_ok("request id is KONICA_MINOLTA_bizhub_C458-102 (1 file(s))\n");
    runtime.push_lp_ok("request id is KONICA_MINOLTA_bizhub_C458-103 (1 file(s))\n");

    let mut server =
        setup_server_with_printers(vault, &dir, runtime.clone(), &[c458_with_auth()]);

    let plan_resp = send_request(
        &mut server,
        &json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "tools/call",
            "params": {
                "name": "plan_file_print_batch",
                "arguments": {
                    "items": [
                        { "file_path": f1.to_string_lossy(), "label": "One" },
                        { "file_path": f2.to_string_lossy(), "label": "Two" },
                        { "file_path": f3.to_string_lossy(), "label": "Three" }
                    ]
                }
            }
        }),
    );
    let plan = parse_tool_ok(&plan_resp);
    let token = plan["planToken"].as_str().expect("plan token");

    let first_submit = parse_tool_ok(&send_request(
        &mut server,
        &json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "tools/call",
            "params": {
                "name": "submit_print_batch",
                "arguments": { "plan_token": token }
            }
        }),
    ));
    assert_eq!(first_submit["haltedOnError"], true);
    assert_eq!(first_submit["submittedCount"], 1);
    assert_eq!(first_submit["failedCount"], 1);
    assert_eq!(first_submit["unsentCount"], 1);
    assert_eq!(
        first_submit["outcomes"][0]["cupsJobId"],
        "KONICA_MINOLTA_bizhub_C458-101"
    );
    assert_eq!(first_submit["outcomes"][1]["status"], "failed");
    assert_eq!(first_submit["outcomes"][2]["status"], "unsent");

    let retry_token = first_submit["retryPlanToken"]
        .as_str()
        .expect("retry_plan_token")
        .to_string();
    assert_eq!(runtime.submitted_jobs().len(), 2, "item 3 was not attempted");

    // Submit retry_plan_token -> submits ONLY items 2 and 3
    let retry_submit = parse_tool_ok(&send_request(
        &mut server,
        &json!({
            "jsonrpc": "2.0",
            "id": 3,
            "method": "tools/call",
            "params": {
                "name": "submit_print_batch",
                "arguments": { "plan_token": retry_token }
            }
        }),
    ));
    assert_eq!(retry_submit["haltedOnError"], false);
    assert_eq!(retry_submit["submittedCount"], 2);
    assert_eq!(retry_submit["failedCount"], 0);
    assert_eq!(retry_submit["unsentCount"], 0);
    assert!(retry_submit.get("retryPlanToken").is_none());
    assert_eq!(
        retry_submit["outcomes"][0]["label"],
        "Two"
    );
    assert_eq!(
        retry_submit["outcomes"][0]["cupsJobId"],
        "KONICA_MINOLTA_bizhub_C458-102"
    );
    assert_eq!(
        retry_submit["outcomes"][1]["label"],
        "Three"
    );
    assert_eq!(
        retry_submit["outcomes"][1]["cupsJobId"],
        "KONICA_MINOLTA_bizhub_C458-103"
    );

    // Total lp calls across both runs: f1 (ok), f2 (fail), f2 (ok), f3 (ok) -> f1 was never duplicated!
    let submitted_paths: Vec<PathBuf> = runtime
        .submitted_jobs()
        .into_iter()
        .map(|(_, _, path)| path)
        .collect();
    assert_eq!(submitted_paths, vec![f1, f2.clone(), f2, f3]);

    // Consuming retry_token again is rejected
    let retry_replay = send_request(
        &mut server,
        &json!({
            "jsonrpc": "2.0",
            "id": 4,
            "method": "tools/call",
            "params": {
                "name": "submit_print_batch",
                "arguments": { "plan_token": retry_token }
            }
        }),
    );
    assert_eq!(retry_replay["result"]["isError"], true);
}

#[test]
fn plan_file_print_batch_rejects_relative_file_paths() {
    let dir = TempDir::new().expect("tempdir");
    let vault = Vault::create(&dir.path().join("RelPathVault")).expect("create vault");
    let runtime = Arc::new(FakePrintRuntime::healthy());
    let mut server =
        setup_server_with_printers(vault, &dir, runtime, &[PrinterConfig::default_c458()]);

    let resp = send_request(
        &mut server,
        &json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "tools/call",
            "params": {
                "name": "plan_file_print_batch",
                "arguments": {
                    "items": [{ "file_path": "../../secret.pdf" }]
                }
            }
        }),
    );
    assert_eq!(resp["result"]["isError"], true);
    assert!(resp["result"]["content"][0]["text"]
        .as_str()
        .unwrap()
        .contains("absolute path"));
}

#[test]
fn surfaces_auth_diagnostics_and_blocks_missing_or_broken_c458_presets_with_fix_hints() {
    let dir = TempDir::new().expect("tempdir");
    let vault = Vault::create(&dir.path().join("AuthPreflightVault")).expect("create vault");
    let pdf = dir.path().join("worksheet.pdf");
    make_two_page_pdf(&pdf);

    let runtime = Arc::new(FakePrintRuntime::healthy());

    let no_preset_c458 = PrinterConfig::default_c458();
    let mut broken_preset_c458 = PrinterConfig::default_c458();
    broken_preset_c458.id = "c458-broken".to_string();
    broken_preset_c458.name = "Broken Preset C458".to_string();
    broken_preset_c458.is_default = false;
    broken_preset_c458.macos_preset_name = Some("School Computer One Sided".to_string());

    let mut server = setup_server_with_printers(
        vault,
        &dir,
        runtime.clone(),
        &[no_preset_c458, broken_preset_c458],
    );

    // 1. printer_status reports authInspection + fixHints + preflightBlocked=true for C458 without preset
    let status_resp = send_request(
        &mut server,
        &json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "tools/call",
            "params": { "name": "printer_status", "arguments": {} }
        }),
    );
    let status = parse_tool_ok(&status_resp);
    assert_eq!(status["preflightBlocked"], true);
    assert_eq!(status["authInspection"]["status"], "missingPreset");
    assert!(status["fixHints"]
        .as_array()
        .unwrap()
        .iter()
        .any(|h| h.as_str().unwrap_or("").contains("School Computer")));
    // Never leaks encrypted key
    assert!(!status.to_string().contains("ENCRYPTED_SECRET_KEY"));

    // 2. plan_file_print_batch on C458 with broken layout-only preset hard-errors with fix hints
    let broken_plan_resp = send_request(
        &mut server,
        &json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "tools/call",
            "params": {
                "name": "plan_file_print_batch",
                "arguments": {
                    "printer": "c458-broken",
                    "items": [{ "file_path": pdf.to_string_lossy() }]
                }
            }
        }),
    );
    assert_eq!(broken_plan_resp["result"]["isError"], true);
    let broken_text = broken_plan_resp["result"]["content"][0]["text"]
        .as_str()
        .unwrap();
    assert!(broken_text.contains("School Computer One Sided"));
    assert!(broken_text.contains("How to fix:"));
    assert!(!broken_text.contains("ENCRYPTED_SECRET_KEY"));

    // 3. plan_file_print_batch on C458 with no preset returns preflightBlocked=true + fixHints
    let missing_plan_resp = send_request(
        &mut server,
        &json!({
            "jsonrpc": "2.0",
            "id": 3,
            "method": "tools/call",
            "params": {
                "name": "plan_file_print_batch",
                "arguments": {
                    "items": [{ "file_path": pdf.to_string_lossy() }]
                }
            }
        }),
    );
    let missing_plan = parse_tool_ok(&missing_plan_resp);
    assert_eq!(missing_plan["preflightBlocked"], true);
    assert_eq!(missing_plan["authInspection"]["status"], "missingPreset");
    assert!(!missing_plan["preflightFixHints"].as_array().unwrap().is_empty());

    let tok = missing_plan["planToken"].as_str().unwrap().to_string();
    let blocked_submit = send_request(
        &mut server,
        &json!({
            "jsonrpc": "2.0",
            "id": 4,
            "method": "tools/call",
            "params": {
                "name": "submit_print_batch",
                "arguments": { "plan_token": tok }
            }
        }),
    );
    assert_eq!(blocked_submit["result"]["isError"], true);
    assert!(blocked_submit["result"]["content"][0]["text"]
        .as_str()
        .unwrap()
        .contains("How to fix:"));
    assert!(runtime.submitted_jobs().is_empty());
}

#[test]
fn plan_timetable_day_print_filters_already_prepped_by_default_and_supports_override() {
    let dir = TempDir::new().expect("tempdir");
    let mut vault = Vault::create(&dir.path().join("PrepFilterVault")).expect("create vault");
    let template = vault
        .save_schedule_template(sample_three_row_template_input())
        .expect("save template");
    let row0_id = template.rows[0].id.clone();

    let p_needs = dir.path().join("needs-print.pdf");
    let p_printed = dir.path().join("already-printed.pdf");
    let p_made = dir.path().join("already-made.pdf");
    let p_no_prep = dir.path().join("slides-no-prep.pdf");
    for p in [&p_needs, &p_printed, &p_made, &p_no_prep] {
        make_two_page_pdf(p);
    }

    let imported = vault
        .import_file_assets(ImportFileAssetsInput {
            source_paths: vec![
                p_needs.to_string_lossy().into_owned(),
                p_printed.to_string_lossy().into_owned(),
                p_made.to_string_lossy().into_owned(),
                p_no_prep.to_string_lossy().into_owned(),
            ],
            theme_ids: vec![],
            tag_names: vec![],
            lesson_id: None,
            group_id: None,
            move_originals: false,
        })
        .expect("import");
    let needs_id = imported.assets[0].id.clone();
    let printed_id = imported.assets[1].id.clone();
    let made_id = imported.assets[2].id.clone();
    let no_prep_id = imported.assets[3].id.clone();

    let week_start = "2026-03-09";
    for aid in [&needs_id, &printed_id, &made_id, &no_prep_id] {
        vault
            .add_timetable_slot_item(AddTimetableSlotItemInput {
                week_start_date: week_start.to_string(),
                week_row_id: row0_id.clone(),
                weekday: 1,
                item_kind: TimetableItemKind::Asset,
                item_id: aid.clone(),
                target_index: None,
            })
            .expect("schedule");
    }

    let runtime = Arc::new(FakePrintRuntime::healthy());
    let mut server = setup_server_with_printers(vault, &dir, runtime, &[c458_with_auth()]);

    // Mark printed_id as printed for this week, made_id as Already Made, and no_prep_id as no_prep_needed
    parse_tool_ok(&send_request(
        &mut server,
        &json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "tools/call",
            "params": {
                "name": "set_weekly_prep_step",
                "arguments": {
                    "week_date": week_start,
                    "asset_id": printed_id,
                    "step_key": "print",
                    "done": true
                }
            }
        }),
    ));
    parse_tool_ok(&send_request(
        &mut server,
        &json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "tools/call",
            "params": {
                "name": "update_asset_prep_config",
                "arguments": { "asset_id": made_id, "already_made": true }
            }
        }),
    ));
    parse_tool_ok(&send_request(
        &mut server,
        &json!({
            "jsonrpc": "2.0",
            "id": 3,
            "method": "tools/call",
            "params": {
                "name": "update_asset_prep_config",
                "arguments": { "asset_id": no_prep_id, "no_prep_needed": true }
            }
        }),
    ));

    // Default plan_timetable_day_print excludes alreadyPrinted, alreadyMade, noPrintNeeded
    let default_plan = parse_tool_ok(&send_request(
        &mut server,
        &json!({
            "jsonrpc": "2.0",
            "id": 4,
            "method": "tools/call",
            "params": {
                "name": "plan_timetable_day_print",
                "arguments": { "date": "2026-03-09" }
            }
        }),
    ));
    let items = default_plan["items"].as_array().unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["assetId"], needs_id);
    assert_eq!(items[0]["prepPrintState"], "needsPrint");
    assert_eq!(items[0]["defaultChecked"], true);

    let excluded = default_plan["alreadyPreppedExcluded"].as_array().unwrap();
    assert_eq!(excluded.len(), 3);
    assert_eq!(excluded[0]["assetId"], printed_id);
    assert_eq!(excluded[0]["prepPrintState"], "alreadyPrinted");
    assert_eq!(excluded[0]["defaultChecked"], false);
    assert_eq!(excluded[1]["assetId"], made_id);
    assert_eq!(excluded[1]["prepPrintState"], "alreadyMade");
    assert_eq!(excluded[1]["defaultChecked"], false);
    assert_eq!(excluded[2]["assetId"], no_prep_id);
    assert_eq!(excluded[2]["prepPrintState"], "noPrintNeeded");
    assert_eq!(excluded[2]["defaultChecked"], false);

    // include_already_prepped: true includes all 4 with accurate annotations
    let full_plan = parse_tool_ok(&send_request(
        &mut server,
        &json!({
            "jsonrpc": "2.0",
            "id": 5,
            "method": "tools/call",
            "params": {
                "name": "plan_timetable_day_print",
                "arguments": {
                    "date": "2026-03-09",
                    "include_already_prepped": true
                }
            }
        }),
    ));
    assert_eq!(full_plan["items"].as_array().unwrap().len(), 4);
    assert!(full_plan.get("alreadyPreppedExcluded").is_none());
    assert_eq!(full_plan["items"][0]["prepPrintState"], "needsPrint");
    assert_eq!(full_plan["items"][0]["defaultChecked"], true);
    assert_eq!(full_plan["items"][1]["prepPrintState"], "alreadyPrinted");
    assert_eq!(full_plan["items"][1]["defaultChecked"], false);
    assert_eq!(full_plan["items"][2]["prepPrintState"], "alreadyMade");
    assert_eq!(full_plan["items"][2]["defaultChecked"], false);
    assert_eq!(full_plan["items"][3]["prepPrintState"], "noPrintNeeded");
    assert_eq!(full_plan["items"][3]["defaultChecked"], false);
}

#[test]
fn plan_timetable_week_print_and_submit_auto_marks_printed_including_partial_halt_and_retry() {
    let dir = TempDir::new().expect("tempdir");
    let mut vault = Vault::create(&dir.path().join("WeekPrintSyncVault")).expect("create vault");
    let template = vault
        .save_schedule_template(sample_three_row_template_input())
        .expect("save template");
    let row0_id = template.rows[0].id.clone();

    let p_mon = dir.path().join("mon-sheet.pdf");
    let p_tue = dir.path().join("tue-flashcards.pdf");
    let p_unsched = dir.path().join("unsched-extra.pdf");
    let p_dayoff = dir.path().join("wed-dayoff.pdf");
    for p in [&p_mon, &p_tue, &p_unsched, &p_dayoff] {
        make_two_page_pdf(p);
    }

    let imported = vault
        .import_file_assets(ImportFileAssetsInput {
            source_paths: vec![
                p_mon.to_string_lossy().into_owned(),
                p_tue.to_string_lossy().into_owned(),
                p_unsched.to_string_lossy().into_owned(),
                p_dayoff.to_string_lossy().into_owned(),
            ],
            theme_ids: vec![],
            tag_names: vec![],
            lesson_id: None,
            group_id: None,
            move_originals: false,
        })
        .expect("import");
    let mon_id = imported.assets[0].id.clone();
    let tue_id = imported.assets[1].id.clone();
    let unsched_id = imported.assets[2].id.clone();
    let dayoff_id = imported.assets[3].id.clone();

    let week_start = "2026-03-09";
    vault
        .add_timetable_slot_item(AddTimetableSlotItemInput {
            week_start_date: week_start.to_string(),
            week_row_id: row0_id.clone(),
            weekday: 1,
            item_kind: TimetableItemKind::Asset,
            item_id: mon_id.clone(),
            target_index: None,
        })
        .expect("schedule mon");
    vault
        .add_timetable_slot_item(AddTimetableSlotItemInput {
            week_start_date: week_start.to_string(),
            week_row_id: row0_id.clone(),
            weekday: 2,
            item_kind: TimetableItemKind::Asset,
            item_id: tue_id.clone(),
            target_index: None,
        })
        .expect("schedule tue");
    vault
        .add_timetable_slot_item(AddTimetableSlotItemInput {
            week_start_date: week_start.to_string(),
            week_row_id: row0_id.clone(),
            weekday: 3,
            item_kind: TimetableItemKind::Asset,
            item_id: dayoff_id.clone(),
            target_index: None,
        })
        .expect("schedule wed");
    vault
        .set_timetable_day_off(SetTimetableDayOffInput {
            week_start_date: week_start.to_string(),
            weekday: 3,
            is_day_off: true,
            reason: Some("Field Trip".to_string()),
        })
        .expect("wed day off");
    vault
        .add_timetable_unscheduled_item(AddTimetableUnscheduledItemInput {
            week_start_date: week_start.to_string(),
            item_kind: TimetableItemKind::Asset,
            item_id: unsched_id.clone(),
            target_index: None,
        })
        .expect("add unscheduled");

    let runtime = Arc::new(FakePrintRuntime::healthy());
    // First item succeeds, second fails (halting batch before third), then retry succeeds for 2nd & 3rd
    runtime.push_lp_ok("request id is KONICA_MINOLTA_bizhub_C458-201 (1 file(s))");
    runtime.push_lp_err("lp: unable to connect to server");
    runtime.push_lp_ok("request id is KONICA_MINOLTA_bizhub_C458-202 (1 file(s))");
    runtime.push_lp_ok("request id is KONICA_MINOLTA_bizhub_C458-203 (1 file(s))");

    let mut server = setup_server_with_printers(vault, &dir, runtime.clone(), &[c458_with_auth()]);

    // Configure tue_id to also require laminate so we verify Print auto-marks without auto-flipping Already Made
    parse_tool_ok(&send_request(
        &mut server,
        &json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "tools/call",
            "params": {
                "name": "update_asset_prep_config",
                "arguments": {
                    "asset_id": tue_id,
                    "steps": ["print", "laminate"]
                }
            }
        }),
    ));

    // Plan week excluding unscheduled first -> only mon & tue (wed day off excluded)
    let sched_only_plan = parse_tool_ok(&send_request(
        &mut server,
        &json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "tools/call",
            "params": {
                "name": "plan_timetable_week_print",
                "arguments": {
                    "week_date": "2026-03-11",
                    "include_unscheduled": false
                }
            }
        }),
    ));
    assert_eq!(sched_only_plan["weekStartDate"], week_start);
    assert_eq!(sched_only_plan["items"].as_array().unwrap().len(), 2);

    // Plan week with default include_unscheduled: true -> mon, tue, unsched
    let week_plan = parse_tool_ok(&send_request(
        &mut server,
        &json!({
            "jsonrpc": "2.0",
            "id": 3,
            "method": "tools/call",
            "params": {
                "name": "plan_timetable_week_print",
                "arguments": { "week_date": week_start }
            }
        }),
    ));
    assert_eq!(week_plan["items"].as_array().unwrap().len(), 3);
    let plan_token = week_plan["planToken"].as_str().unwrap().to_string();

    // First submit: mon succeeds, tue fails, unsched unsent -> ONLY mon marked printed!
    let first_submit = parse_tool_ok(&send_request(
        &mut server,
        &json!({
            "jsonrpc": "2.0",
            "id": 4,
            "method": "tools/call",
            "params": {
                "name": "submit_print_batch",
                "arguments": { "plan_token": plan_token }
            }
        }),
    ));
    assert_eq!(first_submit["haltedOnError"], true);
    assert_eq!(first_submit["submittedCount"], 1);
    assert_eq!(first_submit["weekStartDate"], week_start);
    assert_eq!(first_submit["prepMarkedPrintedAssetIds"], json!([mon_id]));

    let mid_checklist = parse_tool_ok(&send_request(
        &mut server,
        &json!({
            "jsonrpc": "2.0",
            "id": 5,
            "method": "tools/call",
            "params": {
                "name": "get_weekly_prep_checklist",
                "arguments": { "week_date": week_start }
            }
        }),
    ));
    assert_eq!(mid_checklist["remainingPrintCount"], 2); // tue & unsched still need print

    // Retry submit with retryPlanToken -> tue & unsched marked printed, Already Made never auto-flipped!
    let retry_token = first_submit["retryPlanToken"].as_str().unwrap().to_string();
    let retry_submit = parse_tool_ok(&send_request(
        &mut server,
        &json!({
            "jsonrpc": "2.0",
            "id": 6,
            "method": "tools/call",
            "params": {
                "name": "submit_print_batch",
                "arguments": { "plan_token": retry_token }
            }
        }),
    ));
    assert_eq!(retry_submit["haltedOnError"], false);
    assert_eq!(retry_submit["submittedCount"], 2);
    assert_eq!(
        retry_submit["prepMarkedPrintedAssetIds"],
        json!([tue_id, unsched_id])
    );

    let final_checklist = parse_tool_ok(&send_request(
        &mut server,
        &json!({
            "jsonrpc": "2.0",
            "id": 7,
            "method": "tools/call",
            "params": {
                "name": "get_weekly_prep_checklist",
                "arguments": { "week_date": week_start }
            }
        }),
    ));
    assert_eq!(final_checklist["remainingPrintCount"], 0);
    assert_eq!(final_checklist["remainingOtherPrepCount"], 1); // laminate on tue_id
    let tue_item = final_checklist["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["assetId"] == tue_id)
        .unwrap();
    assert_eq!(tue_item["alreadyMade"], false);
    assert_eq!(tue_item["needsPrint"], false);

    // Subsequent plan_timetable_week_print now excludes all 3 as alreadyPrinted!
    let empty_plan = parse_tool_ok(&send_request(
        &mut server,
        &json!({
            "jsonrpc": "2.0",
            "id": 8,
            "method": "tools/call",
            "params": {
                "name": "plan_timetable_week_print",
                "arguments": { "week_date": week_start }
            }
        }),
    ));
    assert!(empty_plan["items"].as_array().unwrap().is_empty());
    assert!(empty_plan.get("planToken").is_none());
    assert_eq!(empty_plan["alreadyPreppedExcluded"].as_array().unwrap().len(), 3);
}

#[test]
fn plan_file_print_batch_with_week_date_syncs_print_prep_step_on_submit() {
    let dir = TempDir::new().expect("tempdir");
    let mut vault = Vault::create(&dir.path().join("FileWeekSyncVault")).expect("create vault");
    let template = vault
        .save_schedule_template(sample_three_row_template_input())
        .expect("save template");
    let row0_id = template.rows[0].id.clone();

    let p1 = dir.path().join("handout.pdf");
    make_two_page_pdf(&p1);
    let imported = vault
        .import_file_assets(ImportFileAssetsInput {
            source_paths: vec![p1.to_string_lossy().into_owned()],
            theme_ids: vec![],
            tag_names: vec![],
            lesson_id: None,
            group_id: None,
            move_originals: false,
        })
        .expect("import");
    let asset_id = imported.assets[0].id.clone();
    let week_start = "2026-03-09";
    vault
        .add_timetable_slot_item(AddTimetableSlotItemInput {
            week_start_date: week_start.to_string(),
            week_row_id: row0_id,
            weekday: 1,
            item_kind: TimetableItemKind::Asset,
            item_id: asset_id.clone(),
            target_index: None,
        })
        .expect("schedule");

    let runtime = Arc::new(FakePrintRuntime::healthy());
    runtime.push_lp_ok("request id is KONICA_MINOLTA_bizhub_C458-301 (1 file(s))");
    let mut server = setup_server_with_printers(vault, &dir, runtime, &[c458_with_auth()]);

    let plan = parse_tool_ok(&send_request(
        &mut server,
        &json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "tools/call",
            "params": {
                "name": "plan_file_print_batch",
                "arguments": {
                    "week_date": "2026-03-10",
                    "items": [{ "asset_id": asset_id }]
                }
            }
        }),
    ));
    assert_eq!(plan["weekStartDate"], week_start);
    assert_eq!(plan["items"][0]["prepPrintState"], "needsPrint");
    assert_eq!(plan["items"][0]["defaultChecked"], true);
    let tok = plan["planToken"].as_str().unwrap().to_string();

    let submit = parse_tool_ok(&send_request(
        &mut server,
        &json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "tools/call",
            "params": {
                "name": "submit_print_batch",
                "arguments": { "plan_token": tok }
            }
        }),
    ));
    assert_eq!(submit["submittedCount"], 1);
    assert_eq!(submit["weekStartDate"], week_start);
    assert_eq!(submit["prepMarkedPrintedAssetIds"], json!([asset_id]));

    let checklist = parse_tool_ok(&send_request(
        &mut server,
        &json!({
            "jsonrpc": "2.0",
            "id": 3,
            "method": "tools/call",
            "params": {
                "name": "get_weekly_prep_checklist",
                "arguments": { "week_date": week_start }
            }
        }),
    ));
    assert_eq!(checklist["isWeekReady"], true);
    assert_eq!(checklist["remainingPrintCount"], 0);
}

#[test]
fn submit_print_batch_resolves_plan_token_across_separate_mcp_server_instances() {
    let dir = TempDir::new().expect("tempdir");
    let vault_path = dir.path().join("CrossProcessVault");
    Vault::create(&vault_path).expect("create vault");
    let pdf = dir.path().join("Feed_Santa_Cookies_Mat_A4.pdf");
    make_two_page_pdf(&pdf);

    let runtime = Arc::new(FakePrintRuntime::healthy());
    runtime.set_default_ipp(Ok(stopped_ipp_response()));
    let printers = [c458_with_auth()];

    // Process / MCP server instance 1 plans the batch and exits.
    let token = {
        let mut planner = setup_server_with_printers(
            Vault::open(&vault_path).expect("open vault"),
            &dir,
            runtime.clone(),
            &printers,
        );
        let plan = parse_tool_ok(&send_request(
            &mut planner,
            &json!({
                "jsonrpc": "2.0",
                "id": 1,
                "method": "tools/call",
                "params": {
                    "name": "plan_file_print_batch",
                    "arguments": {
                        "items": [{
                            "file_path": pdf.to_string_lossy(),
                            "settings": { "paper_size": "a3", "color_mode": "color" }
                        }]
                    }
                }
            }),
        ));
        assert_eq!(plan["preflightBlocked"], true);
        plan["planToken"]
            .as_str()
            .expect("plan_token")
            .to_string()
    };

    // Process / MCP server instance 2 tries without force -> blocked, token remains unconsumed.
    {
        let mut blocked_submitter = setup_server_with_printers(
            Vault::open(&vault_path).expect("open vault"),
            &dir,
            runtime.clone(),
            &printers,
        );
        let blocked_resp = send_request(
            &mut blocked_submitter,
            &json!({
                "jsonrpc": "2.0",
                "id": 2,
                "method": "tools/call",
                "params": {
                    "name": "submit_print_batch",
                    "arguments": { "plan_token": token }
                }
            }),
        );
        assert_eq!(blocked_resp["result"]["isError"], true);
        assert!(blocked_resp["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("preflight blocked"));
        assert!(runtime.submitted_jobs().is_empty());
    }

    // Process / MCP server instance 3 submits the same token with force=true -> succeeds.
    {
        let mut submitter = setup_server_with_printers(
            Vault::open(&vault_path).expect("open vault"),
            &dir,
            runtime.clone(),
            &printers,
        );
        let submit_resp = send_request(
            &mut submitter,
            &json!({
                "jsonrpc": "2.0",
                "id": 3,
                "method": "tools/call",
                "params": {
                    "name": "submit_print_batch",
                    "arguments": { "plan_token": token, "force": true }
                }
            }),
        );
        let submitted = parse_tool_ok(&submit_resp);
        assert_eq!(submitted["submittedCount"], 1);
        assert_eq!(runtime.submitted_jobs().len(), 1);
    }

    // Process / MCP server instance 4 replays the consumed token -> rejected as already consumed.
    {
        let mut replayer = setup_server_with_printers(
            Vault::open(&vault_path).expect("open vault"),
            &dir,
            runtime.clone(),
            &printers,
        );
        let replay_resp = send_request(
            &mut replayer,
            &json!({
                "jsonrpc": "2.0",
                "id": 4,
                "method": "tools/call",
                "params": {
                    "name": "submit_print_batch",
                    "arguments": { "plan_token": token, "force": true }
                }
            }),
        );
        assert_eq!(replay_resp["result"]["isError"], true);
        assert!(replay_resp["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("already been consumed"));
        assert_eq!(runtime.submitted_jobs().len(), 1);
    }
}

#[test]
fn retry_plan_token_and_vault_isolation_work_across_separate_mcp_server_instances() {
    let dir = TempDir::new().expect("tempdir");
    let vault_a_path = dir.path().join("VaultA");
    let vault_b_path = dir.path().join("VaultB");
    Vault::create(&vault_a_path).expect("create vault A");
    Vault::create(&vault_b_path).expect("create vault B");

    let f1 = dir.path().join("first.pdf");
    let f2 = dir.path().join("second.pdf");
    make_two_page_pdf(&f1);
    make_two_page_pdf(&f2);

    let runtime = Arc::new(FakePrintRuntime::healthy());
    runtime.push_lp_ok("request id is KONICA_MINOLTA_bizhub_C458-201 (1 file(s))\n");
    runtime.push_lp_err("lp: Transient copier error");
    runtime.push_lp_ok("request id is KONICA_MINOLTA_bizhub_C458-202 (1 file(s))\n");
    let printers = [c458_with_auth()];

    // Instance 1 (Vault A) creates a 2-file plan.
    let token = {
        let mut planner = setup_server_with_printers(
            Vault::open(&vault_a_path).unwrap(),
            &dir,
            runtime.clone(),
            &printers,
        );
        let plan = parse_tool_ok(&send_request(
            &mut planner,
            &json!({
                "jsonrpc": "2.0",
                "id": 1,
                "method": "tools/call",
                "params": {
                    "name": "plan_file_print_batch",
                    "arguments": {
                        "items": [
                            { "file_path": f1.to_string_lossy() },
                            { "file_path": f2.to_string_lossy() }
                        ]
                    }
                }
            }),
        ));
        plan["planToken"].as_str().unwrap().to_string()
    };

    // Instance 2 (Vault B, sharing the same plan-tokens directory) must be rejected without consuming token.
    {
        let mut wrong_vault = setup_server_with_printers(
            Vault::open(&vault_b_path).unwrap(),
            &dir,
            runtime.clone(),
            &printers,
        );
        let mismatch = send_request(
            &mut wrong_vault,
            &json!({
                "jsonrpc": "2.0",
                "id": 2,
                "method": "tools/call",
                "params": {
                    "name": "submit_print_batch",
                    "arguments": { "plan_token": token }
                }
            }),
        );
        assert_eq!(mismatch["result"]["isError"], true);
        assert!(mismatch["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("different Vault"));
        assert!(runtime.submitted_jobs().is_empty());

        // Path traversal tokens must be rejected cleanly as unknown.
        let traversal = send_request(
            &mut wrong_vault,
            &json!({
                "jsonrpc": "2.0",
                "id": 3,
                "method": "tools/call",
                "params": {
                    "name": "submit_print_batch",
                    "arguments": { "plan_token": "../printers" }
                }
            }),
        );
        assert_eq!(traversal["result"]["isError"], true);
        assert!(traversal["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("Unknown plan_token"));
    }

    // Instance 3 (Vault A) submits -> item 1 succeeds, item 2 fails -> returns persisted retry_plan_token.
    let retry_token = {
        let mut submitter = setup_server_with_printers(
            Vault::open(&vault_a_path).unwrap(),
            &dir,
            runtime.clone(),
            &printers,
        );
        let first_submit = parse_tool_ok(&send_request(
            &mut submitter,
            &json!({
                "jsonrpc": "2.0",
                "id": 4,
                "method": "tools/call",
                "params": {
                    "name": "submit_print_batch",
                    "arguments": { "plan_token": token }
                }
            }),
        ));
        assert_eq!(first_submit["haltedOnError"], true);
        assert_eq!(first_submit["submittedCount"], 1);
        assert_eq!(first_submit["failedCount"], 1);
        first_submit["retryPlanToken"]
            .as_str()
            .expect("retry_plan_token")
            .to_string()
    };

    // Instance 4 (Vault A) submits retry_plan_token -> only item 2 is submitted.
    {
        let mut retrier = setup_server_with_printers(
            Vault::open(&vault_a_path).unwrap(),
            &dir,
            runtime.clone(),
            &printers,
        );
        let retry_submit = parse_tool_ok(&send_request(
            &mut retrier,
            &json!({
                "jsonrpc": "2.0",
                "id": 5,
                "method": "tools/call",
                "params": {
                    "name": "submit_print_batch",
                    "arguments": { "plan_token": retry_token }
                }
            }),
        ));
        assert_eq!(retry_submit["haltedOnError"], false);
        assert_eq!(retry_submit["submittedCount"], 1);
        assert!(retry_submit.get("retryPlanToken").is_none());
    }
}

#[test]
fn concurrent_plan_token_consumption_allows_only_one_winner() {
    use cubby_print::BatchPlan;
    use lesson_vault_lib::mcp::printing::{PlanTokenError, PlanTokenStore};
    use std::sync::Barrier;

    let dir = TempDir::new().expect("tempdir");
    let token_dir = dir.path().join("concurrent-tokens");
    let mut issuer = PlanTokenStore::new_in_dir(&token_dir, Duration::from_secs(600));
    let plan = BatchPlan {
        printer: PrinterConfig::default_c458(),
        items: Vec::new(),
        skipped_items: Vec::new(),
        total_estimated_sheets: 0,
        printer_status: None,
        auth_inspection: None,
        cups_queue_state: None,
        preflight_blocked: false,
    };
    let (token, _) = issuer.issue(plan).expect("issue plan token");

    let threads = 6;
    let barrier = Arc::new(Barrier::new(threads));
    let mut handles = Vec::new();
    for _ in 0..threads {
        let b = barrier.clone();
        let td = token_dir.clone();
        let tok = token.clone();
        handles.push(std::thread::spawn(move || {
            let mut store = PlanTokenStore::new_in_dir(td, Duration::from_secs(600));
            b.wait();
            store.consume(&tok, None)
        }));
    }

    let mut ok_count = 0usize;
    let mut already_consumed_count = 0usize;
    for handle in handles {
        match handle.join().expect("thread join") {
            Ok(_) => ok_count += 1,
            Err(PlanTokenError::AlreadyConsumed) => already_consumed_count += 1,
            Err(other) => panic!("unexpected consume error: {other:?}"),
        }
    }

    assert_eq!(ok_count, 1, "exactly one caller must win single-use token");
    assert_eq!(already_consumed_count, threads - 1);
}
