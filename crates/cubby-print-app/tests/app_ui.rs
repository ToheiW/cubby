use cubby_print::{
    BatchItemStatus, ColorMode, DriverDialect, DuplexMode, LocalPrinterConfigStore,
    OfficeConvertRequest, OfficeConverterTool, OfficePdfCache, PaperSize, PaperSource, PrintError,
    PrintRuntime, PrintSettings, PrinterConfig, PrinterState, ScalingMode, SkippedItemKind,
};
use cubby_print_app::{
    FileOpener, LocalPrintPresetStore, PrintAppDeps, PrintBatchApp, LOCAL_PRESETS_FILENAME,
};
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{px, size, AppContext as _, Bounds, TestAppContext, WindowBounds, WindowOptions};
use std::collections::VecDeque;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tempfile::TempDir;

// -----------------------------------------------------------------------------
// Fake OS Seams (PrintRuntime + FileOpener)
// -----------------------------------------------------------------------------

#[derive(Debug, Clone)]
struct RecordedCupsSubmission {
    queue: String,
    args: Vec<String>,
    file_path: PathBuf,
}

#[derive(Default)]
struct FakePrintState {
    cups_queues: Vec<String>,
    preset_plist: Option<Vec<u8>>,
    ipp_response: Option<Result<Vec<u8>, String>>,
    cups_responses: VecDeque<Result<String, String>>,
    submissions: Vec<RecordedCupsSubmission>,
    office_convert_should_fail: bool,
}

#[derive(Clone, Default)]
struct FakePrintRuntime {
    state: Arc<Mutex<FakePrintState>>,
}

impl FakePrintRuntime {
    fn new_healthy() -> Self {
        let state = FakePrintState {
            cups_queues: vec![
                "KONICA_MINOLTA_bizhub_C458".to_string(),
                "Home_LaserJet".to_string(),
            ],
            preset_plist: Some(sample_km_preset_plist()),
            ipp_response: Some(Ok(build_ipp_response(
                3, // idle
                true,
                0,
                &["none"],
                &[],
                &["type=sheetFeedAutoRemovableTray;maxcapacity=500;level=400;status=0;name=Tray1"],
                &[("Cyan Toner", 80), ("Black Toner", 65)],
            ))),
            cups_responses: VecDeque::new(),
            submissions: Vec::new(),
            office_convert_should_fail: false,
        };
        Self {
            state: Arc::new(Mutex::new(state)),
        }
    }

    fn set_ipp_response(&self, resp: Result<Vec<u8>, String>) {
        self.state.lock().unwrap().ipp_response = Some(resp);
    }

    fn push_cups_response(&self, resp: Result<String, String>) {
        self.state.lock().unwrap().cups_responses.push_back(resp);
    }

    fn set_office_convert_fail(&self, should_fail: bool) {
        self.state.lock().unwrap().office_convert_should_fail = should_fail;
    }

    fn submissions(&self) -> Vec<RecordedCupsSubmission> {
        self.state.lock().unwrap().submissions.clone()
    }
}

impl PrintRuntime for FakePrintRuntime {
    fn submit_cups_job(
        &self,
        queue: &str,
        args: &[String],
        file_path: &Path,
    ) -> Result<String, PrintError> {
        let mut st = self.state.lock().unwrap();
        st.submissions.push(RecordedCupsSubmission {
            queue: queue.to_string(),
            args: args.to_vec(),
            file_path: file_path.to_path_buf(),
        });
        match st.cups_responses.pop_front() {
            Some(Ok(out)) => Ok(out),
            Some(Err(err)) => Err(PrintError::Cups(err)),
            None => {
                let job_num = st.submissions.len();
                Ok(format!("request id is {queue}-{job_num} (1 file(s))"))
            }
        }
    }

    fn list_cups_queues(&self) -> Result<Vec<String>, PrintError> {
        Ok(self.state.lock().unwrap().cups_queues.clone())
    }

    fn send_ipp_request(
        &self,
        _ipp_uri: &str,
        _body: &[u8],
        _timeout: Duration,
    ) -> Result<Vec<u8>, PrintError> {
        let st = self.state.lock().unwrap();
        match &st.ipp_response {
            Some(Ok(bytes)) => Ok(bytes.clone()),
            Some(Err(err)) => Err(PrintError::Ipp(err.clone())),
            None => Err(PrintError::Ipp("connection refused".to_string())),
        }
    }

    fn read_preset_plist(&self, _cups_queue: &str) -> Result<Option<Vec<u8>>, PrintError> {
        Ok(self.state.lock().unwrap().preset_plist.clone())
    }

    fn probe_office_converter(&self, tool: OfficeConverterTool) -> Option<PathBuf> {
        if tool == OfficeConverterTool::LibreOffice {
            Some(PathBuf::from("/usr/local/bin/soffice"))
        } else {
            None
        }
    }

    fn run_office_converter(&self, request: &OfficeConvertRequest) -> Result<(), PrintError> {
        if self.state.lock().unwrap().office_convert_should_fail {
            return Err(PrintError::OfficeConversion(
                "password-protected Office document".to_string(),
            ));
        }
        fs::write(&request.output_pdf_path, b"%PDF-1.4\n/Type /Page\n")
            .map_err(PrintError::Io)
    }
}

#[derive(Clone, Default)]
struct FakeFileOpener {
    opened: Arc<Mutex<Vec<PathBuf>>>,
}

impl FakeFileOpener {
    fn opened_paths(&self) -> Vec<PathBuf> {
        self.opened.lock().unwrap().clone()
    }
}

impl FileOpener for FakeFileOpener {
    fn open_in_default_app(&self, path: &Path) -> Result<(), String> {
        self.opened.lock().unwrap().push(path.to_path_buf());
        Ok(())
    }
}

// -----------------------------------------------------------------------------
// IPP & Plist Test Builders
// -----------------------------------------------------------------------------

fn sample_km_preset_plist() -> Vec<u8> {
    let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>com.apple.print.customPresetsList</key>
  <array>
    <dict>
      <key>PresetName</key>
      <string>School Auth Preset</string>
      <key>com.apple.print.preset.settings</key>
      <dict>
        <key>KMAuthentication</key>
        <string>true</string>
        <key>UserName</key>
        <string>teacher01</string>
        <key>UserKey</key>
        <string>ENCRYPTED_HEX_TOKEN</string>
        <key>OutputMethod</key>
        <string>AuthPrint</string>
      </dict>
    </dict>
  </array>
</dict>
</plist>"#;
    xml.as_bytes().to_vec()
}

fn push_ipp_attr(buf: &mut Vec<u8>, tag: u8, name: &str, value: &[u8]) {
    buf.push(tag);
    buf.extend_from_slice(&(name.len() as u16).to_be_bytes());
    buf.extend_from_slice(name.as_bytes());
    buf.extend_from_slice(&(value.len() as u16).to_be_bytes());
    buf.extend_from_slice(value);
}

fn build_ipp_response(
    printer_state: i32,
    accepting_jobs: bool,
    queued_jobs: i32,
    state_reasons: &[&str],
    alerts: &[&str],
    trays: &[&str],
    markers: &[(&str, i32)],
) -> Vec<u8> {
    let mut buf = Vec::new();
    // IPP 1.1, status 0x0000 (successful-ok), request-id 1
    buf.extend_from_slice(&[0x01, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x01]);
    // Operation attributes tag
    buf.push(0x01);
    push_ipp_attr(&mut buf, 0x47, "attributes-charset", b"utf-8");
    push_ipp_attr(&mut buf, 0x48, "attributes-natural-language", b"en");
    // Printer attributes tag
    buf.push(0x04);
    push_ipp_attr(&mut buf, 0x23, "printer-state", &printer_state.to_be_bytes());
    push_ipp_attr(
        &mut buf,
        0x22,
        "printer-is-accepting-jobs",
        &[u8::from(accepting_jobs)],
    );
    push_ipp_attr(&mut buf, 0x21, "queued-job-count", &queued_jobs.to_be_bytes());

    for (idx, reason) in state_reasons.iter().enumerate() {
        let name = if idx == 0 { "printer-state-reasons" } else { "" };
        push_ipp_attr(&mut buf, 0x44, name, reason.as_bytes());
    }
    for (idx, alert) in alerts.iter().enumerate() {
        let name = if idx == 0 {
            "printer-alert-description"
        } else {
            ""
        };
        push_ipp_attr(&mut buf, 0x41, name, alert.as_bytes());
    }
    for (idx, tray) in trays.iter().enumerate() {
        let name = if idx == 0 { "printer-input-tray" } else { "" };
        push_ipp_attr(&mut buf, 0x30, name, tray.as_bytes());
    }
    for (idx, (mname, _)) in markers.iter().enumerate() {
        let name = if idx == 0 { "marker-names" } else { "" };
        push_ipp_attr(&mut buf, 0x42, name, mname.as_bytes());
    }
    for (idx, (_, level)) in markers.iter().enumerate() {
        let name = if idx == 0 { "marker-levels" } else { "" };
        push_ipp_attr(&mut buf, 0x21, name, &level.to_be_bytes());
    }

    // End of attributes tag
    buf.push(0x03);
    buf
}

fn write_test_pdf(dir: &Path, name: &str, pages: usize) -> PathBuf {
    let path = dir.join(name);
    let mut content = String::from("%PDF-1.4\n");
    for _ in 0..pages {
        content.push_str("/Type /Page\n");
    }
    fs::write(&path, content.as_bytes()).unwrap();
    path
}

fn test_window_options() -> WindowOptions {
    WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::new(
            gpui_kit::point(px(0.), px(0.)),
            size(px(1200.), px(900.)),
        ))),
        ..WindowOptions::default()
    }
}

fn make_test_deps(
    temp_dir: &TempDir,
    runtime: FakePrintRuntime,
    opener: FakeFileOpener,
) -> PrintAppDeps {
    let printer_store = LocalPrinterConfigStore::new(temp_dir.path().join("printers.json"));
    let preset_store = LocalPrintPresetStore::new(temp_dir.path().join(LOCAL_PRESETS_FILENAME));
    let office_cache = OfficePdfCache::new(temp_dir.path().join("office-cache"));
    PrintAppDeps {
        runtime: Arc::new(runtime),
        printer_store,
        preset_store,
        office_cache,
        file_opener: Arc::new(opener),
    }
}

// -----------------------------------------------------------------------------
// Headless GPUI UI Tests
// -----------------------------------------------------------------------------

#[gpui_kit::test]
fn adds_cli_and_dropped_files_reorders_removes_and_surfaces_skipped_with_open(
    cx: &mut TestAppContext,
) {
    let dir = TempDir::new().unwrap();
    let pdf1 = write_test_pdf(dir.path(), "worksheet.pdf", 2);
    let img = dir.path().join("poster.png");
    fs::write(&img, b"fake-png").unwrap();
    let audio = dir.path().join("song.mp3");
    fs::write(&audio, b"fake-mp3").unwrap();
    let missing = dir.path().join("missing.pdf");
    let pdf2 = write_test_pdf(dir.path(), "extra.pdf", 3);

    let runtime = FakePrintRuntime::new_healthy();
    let opener = FakeFileOpener::default();
    let deps = make_test_deps(&dir, runtime, opener.clone());

    let initial_paths = vec![pdf1.clone(), img.clone(), audio.clone(), missing.clone()];

    cx.update(|cx| gpui_kit::init(cx));
    let (handle, view) = cx
        .update(|cx| {
            gpui_kit::open_window(test_window_options(), cx, move |window, cx| {
                cx.new(|cx| PrintBatchApp::new_with_deps(deps, initial_paths, window, cx))
            })
        })
        .unwrap();

    // Verify CLI launch paths classified printable vs skipped
    view.read_with(cx, |app, _| {
        assert_eq!(app.rows().len(), 2);
        assert_eq!(app.rows()[0].label, "worksheet.pdf");
        assert_eq!(app.rows()[1].label, "poster.png");
        assert_eq!(app.rows()[1].settings.scaling_mode, ScalingMode::FitToPage);
        assert_eq!(app.skipped_items().len(), 2);
        assert_eq!(
            app.skipped_items()[0].kind,
            SkippedItemKind::UnsupportedFormat
        );
        assert!(app.skipped_items()[0].file_exists);
        assert_eq!(app.skipped_items()[1].kind, SkippedItemKind::MissingFile);
        assert!(!app.skipped_items()[1].file_exists);
        // worksheet (2p * 1) + poster (1p * 1) = 3 sheets
        assert_eq!(app.summary().included_files, 2);
        assert_eq!(app.summary().total_copies, 2);
        assert_eq!(app.summary().total_estimated_sheets, 3);
    });

    // Simulate Finder drag-and-drop adding extra.pdf
    cx.update_window(handle, |_, window, cx| {
        view.update(cx, |app, cx| {
            app.add_paths(&[pdf2.clone()], window, cx);
        });
        window.render_frame(cx);
    })
    .unwrap();

    view.read_with(cx, |app, _| {
        assert_eq!(app.rows().len(), 3);
        assert_eq!(app.summary().total_estimated_sheets, 6);
    });

    // Click Move Up on row 1 (poster.png) -> becomes row 0
    cx.update_window(handle, |_, window, cx| {
        window.click("row-1-up", cx);
    })
    .unwrap();

    view.read_with(cx, |app, _| {
        assert_eq!(app.rows()[0].label, "poster.png");
        assert_eq!(app.rows()[1].label, "worksheet.pdf");
    });

    // Click Remove on row 2 (extra.pdf)
    cx.update_window(handle, |_, window, cx| {
        window.click("row-2-remove", cx);
    })
    .unwrap();

    view.read_with(cx, |app, _| {
        assert_eq!(app.rows().len(), 2);
        assert_eq!(app.summary().total_estimated_sheets, 3);
    });

    // Click "Open in Default App" on existing skipped audio item
    cx.update_window(handle, |_, window, cx| {
        window.click("skipped-0-open", cx);
    })
    .unwrap();
    assert_eq!(opener.opened_paths(), vec![audio]);
}

#[gpui_kit::test]
fn toggles_per_file_settings_including_a3_bypass_tray_and_applies_local_preset_chips(
    cx: &mut TestAppContext,
) {
    let dir = TempDir::new().unwrap();
    let pdf = write_test_pdf(dir.path(), "craft.pdf", 4);

    let runtime = FakePrintRuntime::new_healthy();
    let opener = FakeFileOpener::default();
    let preset_store_path = dir.path().join(LOCAL_PRESETS_FILENAME);
    let deps = make_test_deps(&dir, runtime, opener);

    cx.update(|cx| gpui_kit::init(cx));
    let (handle, view) = cx
        .update(|cx| {
            gpui_kit::open_window(test_window_options(), cx, move |window, cx| {
                cx.new(|cx| PrintBatchApp::new_with_deps(deps, vec![pdf], window, cx))
            })
        })
        .unwrap();

    // Toggle Paper Size (A4 -> A3), Tray (Auto -> Bypass), Copies (+1 -> 2), Color (Gray -> Color),
    // Duplex (OneSided -> TwoSidedLongEdge), Scaling (Actual -> Fit)
    cx.update_window(handle, |_, window, cx| {
        window.click("row-0-paper", cx);
        window.click("row-0-tray", cx);
        window.click("row-0-copies-inc", cx);
        window.click("row-0-color", cx);
        window.click("row-0-duplex", cx);
        window.click("row-0-scaling", cx);
    })
    .unwrap();

    view.read_with(cx, |app, _| {
        let s = &app.rows()[0].settings;
        assert_eq!(s.paper_size, PaperSize::A3);
        assert_eq!(s.paper_source, PaperSource::BypassTray);
        assert_eq!(s.copies, 2);
        assert_eq!(s.color_mode, ColorMode::Color);
        assert_eq!(s.duplex_mode, DuplexMode::TwoSidedLongEdge);
        assert_eq!(s.scaling_mode, ScalingMode::FitToPage);
        // 4 pages duplex = 2 sheets/copy * 2 copies = 4 sheets
        assert_eq!(app.summary().total_estimated_sheets, 4);
    });

    // Page range validation (valid & invalid)
    cx.update_window(handle, |_, window, cx| {
        let row_id = view.read(cx).rows()[0].id.clone();
        view.update(cx, |app, cx| {
            app.set_row_page_range(&row_id, "1-2", cx);
        });
        window.render_frame(cx);
    })
    .unwrap();
    view.read_with(cx, |app, _| {
        assert!(app.rows()[0].page_range_error.is_none());
        // 2 pages duplex = 1 sheet/copy * 2 copies = 2 sheets
        assert_eq!(app.summary().total_estimated_sheets, 2);
    });

    cx.update_window(handle, |_, window, cx| {
        let row_id = view.read(cx).rows()[0].id.clone();
        view.update(cx, |app, cx| {
            app.set_row_page_range(&row_id, "4-1", cx);
        });
        window.render_frame(cx);
    })
    .unwrap();
    view.read_with(cx, |app, _| {
        assert!(app.rows()[0].page_range_error.is_some());
    });

    // Click quick local preset chip 0 ("A4 Worksheet": A4, Auto, 20 copies, Grayscale, 2-sided long)
    cx.update_window(handle, |_, window, cx| {
        let row_id = view.read(cx).rows()[0].id.clone();
        view.update(cx, |app, cx| {
            app.set_row_page_range(&row_id, "", cx);
        });
        window.click("preset-chip-0", cx);
    })
    .unwrap();

    view.read_with(cx, |app, _| {
        let s = &app.rows()[0].settings;
        assert_eq!(s.paper_size, PaperSize::A4);
        assert_eq!(s.paper_source, PaperSource::Auto);
        assert_eq!(s.copies, 20);
        assert_eq!(s.color_mode, ColorMode::Grayscale);
        assert_eq!(s.duplex_mode, DuplexMode::TwoSidedLongEdge);
        // 4 pages duplex = 2 sheets/copy * 20 copies = 40 sheets
        assert_eq!(app.summary().total_estimated_sheets, 40);
    });

    // Click preset chip 2 ("Cardstock Bypass")
    cx.update_window(handle, |_, window, cx| {
        window.click("preset-chip-2", cx);
    })
    .unwrap();

    view.read_with(cx, |app, _| {
        assert_eq!(app.rows()[0].settings.paper_source, PaperSource::BypassTray);
        assert_eq!(app.rows()[0].settings.color_mode, ColorMode::Color);
    });

    // Persist a custom local preset independently of any Vault
    cx.update_window(handle, |_, _, cx| {
        view.update(cx, |app, cx| {
            app.save_local_preset(
                "Science Lab".to_string(),
                PrintSettings {
                    paper_size: PaperSize::A3,
                    copies: 5,
                    ..PrintSettings::default()
                },
                cx,
            )
            .unwrap();
        });
    })
    .unwrap();

    let reloaded = LocalPrintPresetStore::new(preset_store_path)
        .load_or_default()
        .unwrap();
    assert!(reloaded
        .iter()
        .any(|p| p.name == "Science Lab" && p.settings.paper_size == PaperSize::A3));
}

#[gpui_kit::test]
fn displays_live_ipp_telemetry_idle_warnings_and_blocking_states(cx: &mut TestAppContext) {
    let dir = TempDir::new().unwrap();
    let runtime = FakePrintRuntime::new_healthy();
    let opener = FakeFileOpener::default();
    let deps = make_test_deps(&dir, runtime.clone(), opener);

    cx.update(|cx| gpui_kit::init(cx));
    let (handle, view) = cx
        .update(|cx| {
            gpui_kit::open_window(test_window_options(), cx, move |window, cx| {
                cx.new(|cx| PrintBatchApp::new_with_deps(deps, vec![], window, cx))
            })
        })
        .unwrap();

    // Initially healthy idle with trays & toners
    view.read_with(cx, |app, _| {
        let st = app.printer_status().expect("IPP telemetry loaded");
        assert!(st.reachable);
        assert_eq!(st.state, PrinterState::Idle);
        assert!(!st.is_blocked());
        assert!(st.warnings.is_empty());
        assert_eq!(st.input_trays.len(), 1);
        assert_eq!(st.markers.len(), 2);
    });

    // Switch to non-blocking warning (Low Paper Tray1) and click Refresh
    runtime.set_ipp_response(Ok(build_ipp_response(
        3, // idle
        true,
        2,
        &["media-low-warning"],
        &["Low Paper Tray1", "Toner Filter Full"],
        &["type=sheetFeedAutoRemovableTray;maxcapacity=500;level=50;status=0;name=Tray1"],
        &[("Yellow Toner", 5)],
    )));
    cx.update_window(handle, |_, window, cx| {
        window.click("refresh-ipp-btn", cx);
        assert!(window.try_find("ipp-warning-banner").is_some());
        assert!(window.try_find("ipp-blocking-banner").is_none());
    })
    .unwrap();

    view.read_with(cx, |app, _| {
        let st = app.printer_status().unwrap();
        assert!(!st.is_blocked());
        assert!(!st.warnings.is_empty());
        assert_eq!(st.queued_job_count, 2);
    });

    // Switch to stopped printer (blocking error) and click Refresh
    runtime.set_ipp_response(Ok(build_ipp_response(
        5, // stopped
        false,
        0,
        &["media-empty-error"],
        &["Paper Jam"],
        &[],
        &[],
    )));
    cx.update_window(handle, |_, window, cx| {
        window.click("refresh-ipp-btn", cx);
        assert!(window.try_find("ipp-blocking-banner").is_some());
    })
    .unwrap();

    view.read_with(cx, |app, _| {
        let st = app.printer_status().unwrap();
        assert!(st.is_blocked());
        assert_eq!(st.state, PrinterState::Stopped);
    });
}

#[gpui_kit::test]
fn printer_setup_panel_discovers_queues_and_presets_tests_ipp_and_persists_config(
    cx: &mut TestAppContext,
) {
    let dir = TempDir::new().unwrap();
    let runtime = FakePrintRuntime::new_healthy();
    let opener = FakeFileOpener::default();
    let printer_store_path = dir.path().join("printers.json");
    let deps = make_test_deps(&dir, runtime, opener);

    cx.update(|cx| gpui_kit::init(cx));
    let (handle, view) = cx
        .update(|cx| {
            gpui_kit::open_window(test_window_options(), cx, move |window, cx| {
                cx.new(|cx| PrintBatchApp::new_with_deps(deps, vec![], window, cx))
            })
        })
        .unwrap();

    // Open Printer Setup panel via header button
    cx.update_window(handle, |_, window, cx| {
        window.click("toggle-setup-btn", cx);
        assert!(window.try_find("printer-setup-panel").is_some());
    })
    .unwrap();

    view.read_with(cx, |app, _| {
        assert!(app.is_printer_setup_open());
        assert_eq!(
            app.discovered_queues(),
            &[
                "KONICA_MINOLTA_bizhub_C458".to_string(),
                "Home_LaserJet".to_string()
            ]
        );
        assert_eq!(
            app.discovered_presets(),
            &["School Auth Preset".to_string()]
        );
    });

    // Click "+ New Printer", pick queue chip 0 + preset chip 0, set IPP URI + safety caps, test & save
    cx.update_window(handle, |_, window, cx| {
        window.click("setup-new-btn", cx);
        window.click("setup-queue-chip-0", cx);
        window.click("setup-preset-chip-0", cx);
        view.update(cx, |app, cx| {
            app.update_setup_draft(
                |d| {
                    d.name = "Staff Room C458".to_string();
                    d.ipp_uri = "http://192.168.48.255:631/ipp".to_string();
                    d.driver_dialect = DriverDialect::KonicaMinoltaC458;
                    d.max_copies_per_item = 60;
                    d.max_total_sheets_per_batch = 300;
                    d.is_default = true;
                },
                window,
                cx,
            );
        });
        window.click("setup-test-btn", cx);
        window.click("setup-save-btn", cx);
    })
    .unwrap();

    view.read_with(cx, |app, _| {
        let test_res = app.setup_test_status().expect("test connection ran");
        assert!(test_res.is_ok());
        assert_eq!(app.active_printer().name, "Staff Room C458");
        assert_eq!(
            app.active_printer().macos_preset_name.as_deref(),
            Some("School Auth Preset")
        );
    });

    // Verify persisted to shared LocalPrinterConfigStore on disk
    let saved = LocalPrinterConfigStore::new(printer_store_path)
        .load()
        .unwrap();
    let staff_c458 = saved
        .iter()
        .find(|p| p.name == "Staff Room C458")
        .expect("saved printer exists on disk");
    assert!(staff_c458.is_default);
    assert_eq!(staff_c458.cups_queue, "KONICA_MINOLTA_bizhub_C458");
    assert_eq!(
        staff_c458.macos_preset_name.as_deref(),
        Some("School Auth Preset")
    );
    assert_eq!(staff_c458.max_copies_per_item, 60);
    assert_eq!(staff_c458.max_total_sheets_per_batch, 300);
}

#[gpui_kit::test]
fn two_phase_submit_blocks_on_preflight_allows_override_surfaces_office_failure_and_retries_remaining(
    cx: &mut TestAppContext,
) {
    let dir = TempDir::new().unwrap();
    let pdf1 = write_test_pdf(dir.path(), "poster.pdf", 1);
    let pdf2 = write_test_pdf(dir.path(), "worksheet.pdf", 2);
    let pdf3 = write_test_pdf(dir.path(), "handout.pdf", 1);
    let bad_docx = dir.path().join("locked.docx");
    fs::write(&bad_docx, b"fake-docx").unwrap();

    let runtime = FakePrintRuntime::new_healthy();
    // Printer is stopped -> preflight should block by default
    runtime.set_ipp_response(Ok(build_ipp_response(
        5, // stopped
        false,
        0,
        &["media-empty-error"],
        &["Tray 1 Empty"],
        &[],
        &[],
    )));
    runtime.set_office_convert_fail(true);

    let opener = FakeFileOpener::default();
    let deps = make_test_deps(&dir, runtime.clone(), opener);

    // Pre-save a C458 printer with the macOS Auth Preset configured
    let mut c458 = PrinterConfig::default_c458();
    c458.macos_preset_name = Some("School Auth Preset".to_string());
    deps.printer_store.save(&[c458]).unwrap();

    let initial_paths = vec![pdf1.clone(), bad_docx.clone(), pdf2.clone(), pdf3.clone()];
    cx.update(|cx| gpui_kit::init(cx));
    let (handle, view) = cx
        .update(|cx| {
            gpui_kit::open_window(test_window_options(), cx, move |window, cx| {
                cx.new(|cx| PrintBatchApp::new_with_deps(deps, initial_paths, window, cx))
            })
        })
        .unwrap();

    // Configure row 0 (poster.pdf) as A3, Bypass Tray, 2 copies, Color
    cx.update_window(handle, |_, window, cx| {
        window.click("row-0-paper", cx);
        window.click("row-0-tray", cx);
        window.click("row-0-copies-inc", cx);
        window.click("row-0-color", cx);
    })
    .unwrap();

    // Click Print Batch -> Phase 1 converts/validates:
    // - locked.docx fails Office conversion and moves to Skipped / Print manually
    // - IPP preflight is blocked -> NO lp calls, override button appears
    cx.update_window(handle, |_, window, cx| {
        window.click("print-batch-btn", cx);
        assert!(window.try_find("override-preflight-btn").is_some());
    })
    .unwrap();

    assert_eq!(runtime.submissions().len(), 0);
    view.read_with(cx, |app, _| {
        assert!(app.has_pending_preflight_override());
        assert_eq!(app.rows().len(), 3); // pdf1, pdf2, pdf3 remain
        assert_eq!(app.skipped_items().len(), 1);
        assert_eq!(
            app.skipped_items()[0].kind,
            SkippedItemKind::ConversionFailed
        );
        assert_eq!(app.skipped_items()[0].label, "locked.docx");
    });

    // Queue CUPS responses: file 1 succeeds, file 2 fails -> file 3 must remain Unsent
    runtime.push_cups_response(Ok(
        "request id is KONICA_MINOLTA_bizhub_C458-101 (1 file(s))".to_string(),
    ));
    runtime.push_cups_response(Err("CUPS connection reset".to_string()));

    // Explicitly override preflight
    cx.update_window(handle, |_, window, cx| {
        window.click("override-preflight-btn", cx);
        assert!(window.try_find("retry-remaining-btn").is_some());
    })
    .unwrap();

    let first_pass = runtime.submissions();
    assert_eq!(first_pass.len(), 2, "must halt after first lp error");
    assert_eq!(first_pass[0].queue, "KONICA_MINOLTA_bizhub_C458");
    // Verify file 1 C458 PPD args + macOS preset auth extraction
    let poster_args = &first_pass[0].args;
    assert!(poster_args.iter().any(|a| a == "KMAuthentication=true"));
    assert!(poster_args.iter().any(|a| a == "PageSize=A3JIS"));
    assert!(poster_args.iter().any(|a| a == "KMInputSlot=BypassTray"));
    assert!(poster_args.iter().any(|a| a == "SelectColor=Color"));
    assert!(poster_args.iter().any(|a| a == "KMCollate=True"));
    assert!(poster_args.iter().any(|a| a == "Offset=True"));
    assert!(poster_args.windows(2).any(|w| w == ["-n", "2"]));

    view.read_with(cx, |app, _| {
        assert!(app.has_retry_remaining());
        let report = app.last_report().unwrap();
        assert!(report.halted_on_error);
        assert_eq!(app.rows()[0].outcome.as_ref().unwrap().status, BatchItemStatus::Submitted);
        assert_eq!(
            app.rows()[0].outcome.as_ref().unwrap().cups_job_id.as_deref(),
            Some("KONICA_MINOLTA_bizhub_C458-101")
        );
        assert_eq!(app.rows()[1].outcome.as_ref().unwrap().status, BatchItemStatus::Failed);
        assert_eq!(app.rows()[2].outcome.as_ref().unwrap().status, BatchItemStatus::Unsent);
    });

    // Now queue succeeding responses for the remaining 2 items and click "Retry Remaining"
    runtime.push_cups_response(Ok(
        "request id is KONICA_MINOLTA_bizhub_C458-102 (1 file(s))".to_string(),
    ));
    runtime.push_cups_response(Ok(
        "request id is KONICA_MINOLTA_bizhub_C458-103 (1 file(s))".to_string(),
    ));

    cx.update_window(handle, |_, window, cx| {
        window.click("retry-remaining-btn", cx);
        assert!(window.try_find("retry-remaining-btn").is_none());
    })
    .unwrap();

    let all_submissions = runtime.submissions();
    assert_eq!(
        all_submissions.len(),
        4,
        "retry must submit only the 2 remaining items without duplicating poster.pdf"
    );
    assert_eq!(all_submissions[2].file_path, pdf2);
    assert_eq!(all_submissions[3].file_path, pdf3);

    view.read_with(cx, |app, _| {
        assert!(!app.has_retry_remaining());
        assert_eq!(
            app.rows()[0].outcome.as_ref().unwrap().cups_job_id.as_deref(),
            Some("KONICA_MINOLTA_bizhub_C458-101")
        );
        assert_eq!(
            app.rows()[1].outcome.as_ref().unwrap().cups_job_id.as_deref(),
            Some("KONICA_MINOLTA_bizhub_C458-102")
        );
        assert_eq!(
            app.rows()[2].outcome.as_ref().unwrap().cups_job_id.as_deref(),
            Some("KONICA_MINOLTA_bizhub_C458-103")
        );
    });
}

#[gpui_kit::test]
fn save_setup_printer_can_promote_earlier_printer_back_to_default(cx: &mut TestAppContext) {
    let dir = TempDir::new().unwrap();
    let runtime = FakePrintRuntime::new_healthy();
    let opener = FakeFileOpener::default();
    let printer_store_path = dir.path().join("printers.json");
    let deps = make_test_deps(&dir, runtime, opener);

    let first = PrinterConfig {
        id: "first-printer".to_string(),
        name: "First C458".to_string(),
        is_default: false,
        ..PrinterConfig::default_c458()
    };
    let second = PrinterConfig {
        id: "second-printer".to_string(),
        name: "Second Laser".to_string(),
        cups_queue: "Home_LaserJet".to_string(),
        ipp_uri: None,
        macos_preset_name: None,
        driver_dialect: DriverDialect::GenericCups,
        is_default: true,
        max_copies_per_item: 50,
        max_total_sheets_per_batch: 200,
    };
    deps.printer_store.save(&[first.clone(), second]).unwrap();

    cx.update(|cx| gpui_kit::init(cx));
    let (handle, view) = cx
        .update(|cx| {
            gpui_kit::open_window(test_window_options(), cx, move |window, cx| {
                cx.new(|cx| PrintBatchApp::new_with_deps(deps, vec![], window, cx))
            })
        })
        .unwrap();

    // Load the earlier printer (index 0), mark it as default, and save.
    cx.update_window(handle, |_, window, cx| {
        view.update(cx, |app, cx| {
            app.load_printer_into_draft("first-printer", window, cx);
            app.update_setup_draft(|d| d.is_default = true, window, cx);
            app.save_setup_printer(cx).expect("save setup printer");
        });
    })
    .unwrap();

    let saved = LocalPrinterConfigStore::new(printer_store_path)
        .load()
        .unwrap();
    let default_printers: Vec<_> = saved.iter().filter(|p| p.is_default).collect();
    assert_eq!(default_printers.len(), 1);
    assert_eq!(default_printers[0].id, "first-printer");
}

#[gpui_kit::test]
async fn open_urls_delivers_on_cold_launch_warm_append_and_reopen(cx: &mut TestAppContext) {
    let dir = TempDir::new().unwrap();
    let initial_pdf = dir.path().join("Initial.pdf");
    let spaced_pdf = dir.path().join("Morning Worksheet #1.pdf");
    let unicode_png = dir.path().join("天气海报.png");
    let audio_mp3 = dir.path().join("song.mp3");
    let reopened_pdf = dir.path().join("Reopened.pdf");
    fs::write(&initial_pdf, b"%PDF-1.4\n/Type /Page\n%%EOF").unwrap();
    fs::write(&spaced_pdf, b"%PDF-1.4\n/Type /Page\n/Type /Page\n%%EOF").unwrap();
    fs::write(&unicode_png, b"fake png").unwrap();
    fs::write(&audio_mp3, b"fake mp3").unwrap();
    fs::write(&reopened_pdf, b"%PDF-1.4\n/Type /Page\n%%EOF").unwrap();

    // Verify CLI launch arg filtering drops macOS LaunchServices -psn_ flags.
    let cli_paths = cubby_print_app::parse_cli_paths([
        std::ffi::OsString::from("-psn_0_123456"),
        initial_pdf.as_os_str().to_os_string(),
    ]);
    assert_eq!(cli_paths, vec![initial_pdf.clone()]);

    let dir_str = dir.path().to_str().unwrap();
    let runtime = FakePrintRuntime::new_healthy();
    let opener = FakeFileOpener::default();
    let deps = make_test_deps(&dir, runtime, opener);

    let queue = cubby_print_app::OpenUrlQueue::new();
    // Simulate a cold-launch URL arriving before the window opens.
    queue.push_urls(&[format!("file://{dir_str}/Initial.pdf")]);

    cx.update(|cx| gpui_kit::init(cx));
    let active_window = std::rc::Rc::new(std::cell::RefCell::new(None));
    let deps_for_open = deps.clone();
    let (handle, view) = cx.update(|cx| {
        let initial_paths = queue.drain_now();
        gpui_kit::open_window(test_window_options(), cx, move |window, cx| {
            cx.new(|cx| PrintBatchApp::new_with_deps(deps_for_open, initial_paths, window, cx))
        })
        .unwrap()
    });
    *active_window.borrow_mut() = Some((handle, view.downgrade()));

    // Spawn the same async URL delivery loop used by main.rs.
    let queue_for_loop = queue.clone();
    let window_for_loop = active_window.clone();
    let deps_for_reopen = deps.clone();
    cx.spawn(async move |cx| loop {
        let paths = queue_for_loop.next_batch().await;
        let deps_clone = deps_for_reopen.clone();
        cx.update(|cx| {
            cubby_print_app::deliver_open_paths(&window_for_loop, paths, cx, move |paths, cx| {
                gpui_kit::open_window(test_window_options(), cx, move |window, cx| {
                    cx.new(|cx| PrintBatchApp::new_with_deps(deps_clone, paths, window, cx))
                })
                .unwrap()
            });
        });
    })
    .detach();

    // 1. Cold-launch path is present.
    view.read_with(cx, |app, _| {
        assert_eq!(app.rows().len(), 1);
        assert_eq!(app.rows()[0].file_path, initial_pdf);
    });

    // 2. Warm Dock-drop / Open With appends decoded paths to the existing non-empty window.
    let warm_urls = vec![
        format!("file://{dir_str}/Morning%20Worksheet%20%231.pdf"),
        format!("File://LocalHost{dir_str}/%E5%A4%A9%E6%B0%94%E6%B5%B7%E6%8A%A5.png"),
        format!("file://{dir_str}/song.mp3"),
        "https://example.com/not-a-file.pdf".to_string(),
        "file://myhostab天/etc/passwd".to_string(),
        format!("file://{dir_str}/bad%00name.pdf"),
    ];
    queue.push_urls(&warm_urls);
    cx.run_until_parked();

    view.read_with(cx, |app, _| {
        assert_eq!(app.rows().len(), 3);
        assert_eq!(app.rows()[0].file_path, initial_pdf);
        assert_eq!(app.rows()[1].file_path, spaced_pdf);
        assert_eq!(app.rows()[2].file_path, unicode_png);
        assert_eq!(app.skipped_items().len(), 1);
        assert_eq!(
            app.skipped_items()[0].source_path,
            audio_mp3.to_string_lossy()
        );
    });

    // 3. Closing the window and receiving a new Open With URL opens a fresh window with the file.
    cx.update_window(handle, |_, window, _| {
        window.remove_window();
    })
    .unwrap();
    cx.run_until_parked();

    queue.push_urls(&[format!("file://{dir_str}/Reopened.pdf")]);
    cx.run_until_parked();

    let (reopened_handle, reopened_weak) = active_window.borrow().clone().unwrap();
    assert_ne!(reopened_handle, handle);
    let reopened_view = reopened_weak.upgrade().expect("reopened view alive");
    reopened_view.read_with(cx, |app, _| {
        assert_eq!(app.rows().len(), 1);
        assert_eq!(app.rows()[0].file_path, reopened_pdf);
    });
}
