use cubby_print::{
    BatchItemStatus, ColorMode, DriverDialect, DuplexMode, LocalPrinterConfigStore,
    OfficeConvertRequest, OfficeConverterTool, OfficePdfCache, PaperSize, PaperSource, PrintError,
    PrintRuntime, PrintSettings, PrinterConfig, PrinterState, ScalingMode, SkippedItemKind,
};
use cubby_print_app::{
    bind_keys, normalize_marker_pct, ClosePanel, FileOpener, LocalPrintPresetStore, PrintAppDeps,
    PrintBatchApp, RefreshStatus, RemoveSelectedRow, SaveSetup, LOCAL_PRESETS_FILENAME,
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

    fn set_preset_plist(&self, plist: Option<Vec<u8>>) {
        self.state.lock().unwrap().preset_plist = plist;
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

fn build_ipp_response_with_marker_high_levels(
    printer_state: i32,
    accepting_jobs: bool,
    queued_jobs: i32,
    markers: &[(&str, i32, i32)],
) -> Vec<u8> {
    let mut buf = Vec::new();
    buf.extend_from_slice(&[0x01, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x01]);
    buf.push(0x01);
    push_ipp_attr(&mut buf, 0x47, "attributes-charset", b"utf-8");
    push_ipp_attr(&mut buf, 0x48, "attributes-natural-language", b"en");
    buf.push(0x04);
    push_ipp_attr(&mut buf, 0x23, "printer-state", &printer_state.to_be_bytes());
    push_ipp_attr(
        &mut buf,
        0x22,
        "printer-is-accepting-jobs",
        &[u8::from(accepting_jobs)],
    );
    push_ipp_attr(&mut buf, 0x21, "queued-job-count", &queued_jobs.to_be_bytes());
    push_ipp_attr(&mut buf, 0x44, "printer-state-reasons", b"none");
    for (idx, (mname, _, _)) in markers.iter().enumerate() {
        let name = if idx == 0 { "marker-names" } else { "" };
        push_ipp_attr(&mut buf, 0x42, name, mname.as_bytes());
    }
    for (idx, (_, level, _)) in markers.iter().enumerate() {
        let name = if idx == 0 { "marker-levels" } else { "" };
        push_ipp_attr(&mut buf, 0x21, name, &level.to_be_bytes());
    }
    for (idx, (_, _, high_level)) in markers.iter().enumerate() {
        let name = if idx == 0 { "marker-high-levels" } else { "" };
        push_ipp_attr(&mut buf, 0x21, name, &high_level.to_be_bytes());
    }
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
        run_io_async: false,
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

    // Defaults to Color (Grayscale unchecked)
    view.read_with(cx, |app, _| {
        assert_eq!(app.rows()[0].settings.color_mode, ColorMode::Color);
        assert!(!app.is_batch_grayscale());
    });

    // Toggle Paper Size (A4 -> A3), Tray (Auto -> Bypass), Copies (+1 -> 2), Grayscale (Color -> Grayscale),
    // Duplex (OneSided -> TwoSidedLongEdge), Scaling (Actual -> Fit)
    cx.update_window(handle, |_, window, cx| {
        window.click("row-0-paper", cx);
        window.click("row-0-tray", cx);
        window.click("row-0-copies-inc", cx);
        window.click("row-0-grayscale", cx);
        window.click("row-0-duplex", cx);
        window.click("row-0-scaling", cx);
    })
    .unwrap();

    view.read_with(cx, |app, _| {
        let s = &app.rows()[0].settings;
        assert_eq!(s.paper_size, PaperSize::A3);
        assert_eq!(s.paper_source, PaperSource::BypassTray);
        assert_eq!(s.copies, 2);
        assert_eq!(s.color_mode, ColorMode::Grayscale);
        assert!(app.is_batch_grayscale());
        assert_eq!(s.duplex_mode, DuplexMode::TwoSidedLongEdge);
        assert_eq!(s.scaling_mode, ScalingMode::FitToPage);
        // 4 pages duplex = 2 sheets/copy * 2 copies = 4 sheets
        assert_eq!(app.summary().total_estimated_sheets, 4);
    });

    // Uncheck batch Grayscale checkbox -> switches row back to Color
    cx.update_window(handle, |_, window, cx| {
        window.click("batch-grayscale-chk", cx);
    })
    .unwrap();
    view.read_with(cx, |app, _| {
        assert_eq!(app.rows()[0].settings.color_mode, ColorMode::Color);
        assert!(!app.is_batch_grayscale());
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

    // Click quick local preset chip 0 ("A4 Worksheet": A4, Auto, 20 copies, Color, 2-sided long)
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
        assert_eq!(s.color_mode, ColorMode::Color);
        assert_eq!(s.duplex_mode, DuplexMode::TwoSidedLongEdge);
        // 4 pages duplex = 2 sheets/copy * 20 copies = 40 sheets
        assert_eq!(app.summary().total_estimated_sheets, 40);
    });

    // Check batch Grayscale checkbox -> applies Grayscale to existing and newly added rows
    let extra_pdf = write_test_pdf(dir.path(), "extra.pdf", 2);
    cx.update_window(handle, |_, window, cx| {
        window.click("batch-grayscale-chk", cx);
        view.update(cx, |app, cx| {
            app.add_paths(&[extra_pdf], window, cx);
        });
        window.render_frame(cx);
    })
    .unwrap();
    view.read_with(cx, |app, _| {
        assert!(app.is_batch_grayscale());
        assert_eq!(app.rows()[0].settings.color_mode, ColorMode::Grayscale);
        assert_eq!(app.rows()[1].settings.color_mode, ColorMode::Grayscale);
    });

    // Uncheck batch Grayscale checkbox and remove extra row before testing Cardstock Bypass
    cx.update_window(handle, |_, window, cx| {
        window.click("batch-grayscale-chk", cx);
        view.update(cx, |app, cx| {
            app.remove_row(1, cx);
        });
        window.render_frame(cx);
    })
    .unwrap();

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
                    d.set_max_copies(60);
                    d.set_max_sheets(300);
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

    // Configure row 0 (poster.pdf) as A3, Bypass Tray, 2 copies (Color is already default)
    cx.update_window(handle, |_, window, cx| {
        window.click("row-0-paper", cx);
        window.click("row-0-tray", cx);
        window.click("row-0-copies-inc", cx);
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

#[gpui_kit::test]
fn invalid_page_range_blocks_print_and_safety_cap_override_works_without_jargon(
    cx: &mut TestAppContext,
) {
    let dir = TempDir::new().unwrap();
    let pdf = write_test_pdf(dir.path(), "handout.pdf", 2);

    let runtime = FakePrintRuntime::new_healthy();
    let opener = FakeFileOpener::default();
    let deps = make_test_deps(&dir, runtime.clone(), opener);

    let mut printer = PrinterConfig::default_c458();
    printer.macos_preset_name = Some("School Auth Preset".to_string());
    printer.max_copies_per_item = 5;
    printer.max_total_sheets_per_batch = 20;
    deps.printer_store.save(&[printer]).unwrap();

    cx.update(|cx| gpui_kit::init(cx));
    let (handle, view) = cx
        .update(|cx| {
            gpui_kit::open_window(test_window_options(), cx, move |window, cx| {
                cx.new(|cx| PrintBatchApp::new_with_deps(deps, vec![pdf], window, cx))
            })
        })
        .unwrap();

    // 1. Invalid page range surfaces footer warning and blocks submission
    cx.update_window(handle, |_, window, cx| {
        let row_id = view.read(cx).rows()[0].id.clone();
        view.update(cx, |app, cx| {
            app.set_row_page_range(&row_id, "5-2", cx);
        });
        window.render_frame(cx);
        assert!(window.try_find("footer-invalid-range-warning").is_some());
        window.click("print-batch-btn", cx);
    })
    .unwrap();
    assert_eq!(runtime.submissions().len(), 0);
    view.read_with(cx, |app, _| {
        assert!(app.has_invalid_page_ranges());
    });

    // 2. Fix page range, exceed per-file copy limit -> proactive warning + clean error + two-step override
    cx.update_window(handle, |_, window, cx| {
        let row_id = view.read(cx).rows()[0].id.clone();
        view.update(cx, |app, cx| {
            app.set_row_page_range(&row_id, "", cx);
            app.set_row_copies(0, 6, cx);
        });
        window.render_frame(cx);
        assert!(window.try_find("footer-safety-cap-warning").is_some());
        assert!(window.try_find("adjust-safety-limit-btn").is_some());
        window.click("print-batch-btn", cx);
        assert!(window.try_find("override-safety-cap-btn").is_some());
    })
    .unwrap();

    assert_eq!(runtime.submissions().len(), 0);
    view.read_with(cx, |app, _| {
        assert!(app.has_pending_safety_cap_override());
        let err = app.banner_error().expect("safety cap error shown");
        assert!(!err.contains("maxCopiesPerItem"));
        assert!(!err.contains("maxTotalSheetsPerBatch"));
    });

    // 3. Explicit override submits the batch
    cx.update_window(handle, |_, window, cx| {
        window.click("override-safety-cap-btn", cx);
    })
    .unwrap();
    assert_eq!(runtime.submissions().len(), 1);
    view.read_with(cx, |app, _| {
        assert!(!app.has_pending_safety_cap_override());
        assert_eq!(
            app.rows()[0].outcome.as_ref().unwrap().status,
            BatchItemStatus::Submitted
        );
    });
}

#[gpui_kit::test]
fn select_all_undo_remove_clear_submitted_and_clear_all_work(cx: &mut TestAppContext) {
    let dir = TempDir::new().unwrap();
    let pdf1 = write_test_pdf(dir.path(), "alpha.pdf", 1);
    let pdf2 = write_test_pdf(dir.path(), "beta.pdf", 2);

    let runtime = FakePrintRuntime::new_healthy();
    let opener = FakeFileOpener::default();
    let deps = make_test_deps(&dir, runtime.clone(), opener);
    let mut authed = PrinterConfig::default_c458();
    authed.macos_preset_name = Some("School Auth Preset".to_string());
    deps.printer_store.save(&[authed]).unwrap();

    cx.update(|cx| gpui_kit::init(cx));
    let (handle, view) = cx
        .update(|cx| {
            gpui_kit::open_window(test_window_options(), cx, move |window, cx| {
                cx.new(|cx| {
                    PrintBatchApp::new_with_deps(deps, vec![pdf1.clone(), pdf2.clone()], window, cx)
                })
            })
        })
        .unwrap();

    // Toggle Select All off then back on
    cx.update_window(handle, |_, window, cx| {
        window.click("select-all-chk", cx);
    })
    .unwrap();
    view.read_with(cx, |app, _| {
        assert_eq!(app.summary().included_files, 0);
    });

    cx.update_window(handle, |_, window, cx| {
        window.click("select-all-chk", cx);
    })
    .unwrap();
    view.read_with(cx, |app, _| {
        assert_eq!(app.summary().included_files, 2);
    });

    // Remove row 0, then Undo restores it at index 0
    cx.update_window(handle, |_, window, cx| {
        window.click("row-0-remove", cx);
        assert!(window.try_find("undo-remove-btn").is_some());
    })
    .unwrap();
    view.read_with(cx, |app, _| {
        assert_eq!(app.rows().len(), 1);
        assert_eq!(app.rows()[0].label, "beta.pdf");
        assert!(app.can_undo_remove());
    });

    cx.update_window(handle, |_, window, cx| {
        window.click("undo-remove-btn", cx);
    })
    .unwrap();
    view.read_with(cx, |app, _| {
        assert_eq!(app.rows().len(), 2);
        assert_eq!(app.rows()[0].label, "alpha.pdf");
        assert_eq!(app.rows()[1].label, "beta.pdf");
        assert!(!app.can_undo_remove());
    });

    // Print only row 0, then click Clear Submitted -> only row 1 remains
    cx.update_window(handle, |_, window, cx| {
        window.click("row-1-include", cx);
        window.click("print-batch-btn", cx);
        assert!(window.try_find("clear-submitted-btn").is_some());
        window.click("clear-submitted-btn", cx);
    })
    .unwrap();
    view.read_with(cx, |app, _| {
        assert_eq!(app.rows().len(), 1);
        assert_eq!(app.rows()[0].label, "beta.pdf");
    });

    // Click Clear All -> empty dropzone returns
    cx.update_window(handle, |_, window, cx| {
        window.click("clear-all-btn", cx);
        assert!(window.try_find("empty-dropzone").is_some());
    })
    .unwrap();
    view.read_with(cx, |app, _| {
        assert!(app.rows().is_empty());
    });
}

#[gpui_kit::test]
fn office_unknown_pages_profile_apply_to_all_and_grayscale_does_not_clobber_profile(
    cx: &mut TestAppContext,
) {
    let dir = TempDir::new().unwrap();
    let pdf = write_test_pdf(dir.path(), "sheet.pdf", 2);
    let docx = dir.path().join("lesson-notes.docx");
    fs::write(&docx, b"fake-docx").unwrap();

    let runtime = FakePrintRuntime::new_healthy();
    let opener = FakeFileOpener::default();
    let deps = make_test_deps(&dir, runtime, opener);

    cx.update(|cx| gpui_kit::init(cx));
    let (handle, view) = cx
        .update(|cx| {
            gpui_kit::open_window(test_window_options(), cx, move |window, cx| {
                cx.new(|cx| PrintBatchApp::new_with_deps(deps, vec![pdf, docx], window, cx))
            })
        })
        .unwrap();

    view.read_with(cx, |app, _| {
        assert!(app.rows()[0].page_count_known);
        assert!(!app.rows()[1].page_count_known);
        assert!(app.summary().has_unknown_office_pages);
    });

    // Check per-row Grayscale on row 0, then apply "A3 Poster" (Color) to All Checked:
    // the profile's own Color setting must be honored instead of clobbered by row grayscale!
    cx.update_window(handle, |_, window, cx| {
        window.click("row-0-grayscale", cx);
        window.click("profile-scope-all", cx);
        window.click("preset-chip-1", cx); // "A3 Poster" -> A3, Color, FitToPage
    })
    .unwrap();

    view.read_with(cx, |app, _| {
        assert!(app.apply_profile_to_all());
        for row in app.rows() {
            assert_eq!(row.settings.paper_size, PaperSize::A3);
            assert_eq!(row.settings.color_mode, ColorMode::Color);
            assert_eq!(row.settings.scaling_mode, ScalingMode::FitToPage);
        }
        assert_eq!(
            app.banner_message(),
            Some("Applied profile 'A3 Poster' to 2 files")
        );
    });

    // Empty table: applying a profile early-returns with no false-positive banner
    cx.update_window(handle, |_, window, cx| {
        window.click("clear-all-btn", cx);
        view.update(cx, |app, cx| {
            app.apply_local_preset(0, window, cx);
        });
    })
    .unwrap();
    view.read_with(cx, |app, _| {
        assert!(app.banner_message().is_none());
    });
}

#[gpui_kit::test]
async fn async_io_mode_refreshes_status_and_prints_off_ui_thread(cx: &mut TestAppContext) {
    let dir = TempDir::new().unwrap();
    let pdf = write_test_pdf(dir.path(), "async-job.pdf", 2);

    let runtime = FakePrintRuntime::new_healthy();
    let opener = FakeFileOpener::default();
    let mut deps = make_test_deps(&dir, runtime.clone(), opener);
    deps.run_io_async = true;
    let mut authed = PrinterConfig::default_c458();
    authed.macos_preset_name = Some("School Auth Preset".to_string());
    deps.printer_store.save(&[authed]).unwrap();

    cx.update(|cx| gpui_kit::init(cx));
    let (handle, view) = cx
        .update(|cx| {
            gpui_kit::open_window(test_window_options(), cx, move |window, cx| {
                cx.new(|cx| PrintBatchApp::new_with_deps(deps, vec![pdf], window, cx))
            })
        })
        .unwrap();

    // Background IPP refresh runs asynchronously and populates status once parked
    cx.run_until_parked();
    view.read_with(cx, |app, _| {
        assert!(!app.is_refreshing_status());
        assert!(app.printer_status().is_some());
    });

    // Trigger Print Batch asynchronously and wait for completion
    cx.update_window(handle, |_, window, cx| {
        window.click("print-batch-btn", cx);
    })
    .unwrap();
    cx.run_until_parked();

    assert_eq!(runtime.submissions().len(), 1);
    view.read_with(cx, |app, _| {
        assert!(!app.is_busy());
        assert_eq!(
            app.rows()[0].outcome.as_ref().unwrap().status,
            BatchItemStatus::Submitted
        );
    });
}

#[gpui_kit::test]
fn setup_invalid_numeric_fields_block_save_and_do_not_clobber_sibling_errors(
    cx: &mut TestAppContext,
) {
    let dir = TempDir::new().unwrap();
    let runtime = FakePrintRuntime::new_healthy();
    let opener = FakeFileOpener::default();
    let printer_store_path = dir.path().join("printers.json");
    let deps = make_test_deps(&dir, runtime, opener);

    let initial = PrinterConfig::default_c458();
    deps.printer_store.save(&[initial]).unwrap();

    cx.update(|cx| {
        gpui_kit::init(cx);
        bind_keys(cx);
    });
    let (handle, view) = cx
        .update(|cx| {
            gpui_kit::open_window(test_window_options(), cx, move |window, cx| {
                cx.new(|cx| PrintBatchApp::new_with_deps(deps, vec![], window, cx))
            })
        })
        .unwrap();

    // Open Setup -> dedicated scrollable view replaces print queue footer
    cx.update_window(handle, |_, window, cx| {
        window.click("toggle-setup-btn", cx);
        assert!(window.try_find("printer-setup-panel").is_some());
        assert!(window.try_find("print-batch-btn").is_none());
    })
    .unwrap();

    // Enter invalid raw values for both numeric fields while stale valid integers remain in draft
    cx.update_window(handle, |_, window, cx| {
        view.update(cx, |app, cx| {
            app.update_setup_draft(
                |d| {
                    d.max_copies_raw = "0".to_string();
                    d.max_sheets_raw = "oops".to_string();
                },
                window,
                cx,
            );
        });
        window.render_frame(cx);
        assert!(window.try_find("setup-error-max-copies").is_some());
        assert!(window.try_find("setup-error-max-sheets").is_some());
        assert!(window.try_find("setup-dirty-tag").is_some());
    })
    .unwrap();

    // Fix max_sheets ONLY -> max_copies error must NOT be clobbered
    cx.update_window(handle, |_, window, cx| {
        view.update(cx, |app, cx| {
            app.update_setup_draft(
                |d| {
                    d.max_sheets_raw = "300".to_string();
                },
                window,
                cx,
            );
        });
        window.render_frame(cx);
        assert!(window.try_find("setup-error-max-copies").is_some());
        assert!(window.try_find("setup-error-max-sheets").is_none());
    })
    .unwrap();

    // Save must be blocked (both button click and direct call must refuse to save stale numbers)
    cx.update_window(handle, |_, window, cx| {
        window.click("setup-save-btn", cx);
        view.update(cx, |app, cx| {
            assert!(app.save_setup_printer(cx).is_err());
        });
    })
    .unwrap();

    let on_disk_while_invalid = LocalPrinterConfigStore::new(printer_store_path.clone())
        .load()
        .unwrap();
    assert_eq!(on_disk_while_invalid[0].max_copies_per_item, 100);
    assert_eq!(on_disk_while_invalid[0].max_total_sheets_per_batch, 500);

    // Fix max_copies -> Save succeeds and clears dirty state + shows inline feedback
    cx.update_window(handle, |_, window, cx| {
        view.update(cx, |app, cx| {
            app.update_setup_draft(
                |d| {
                    d.max_copies_raw = "40".to_string();
                },
                window,
                cx,
            );
        });
        window.click("setup-save-btn", cx);
        assert!(window.try_find("setup-feedback-banner").is_some());
        assert!(window.try_find("setup-dirty-tag").is_none());
    })
    .unwrap();

    view.read_with(cx, |app, _| {
        assert!(!app.is_setup_draft_dirty());
        assert!(!app.setup_field_errors().has_any());
        assert_eq!(app.active_printer().max_copies_per_item, 40);
        assert_eq!(app.active_printer().max_total_sheets_per_batch, 300);
        assert!(matches!(app.setup_feedback(), Some(Ok(_))));
    });

    let saved = LocalPrinterConfigStore::new(printer_store_path)
        .load()
        .unwrap();
    assert_eq!(saved[0].max_copies_per_item, 40);
    assert_eq!(saved[0].max_total_sheets_per_batch, 300);
}

#[gpui_kit::test]
fn setup_delete_requires_two_step_confirmation_disabled_on_unsaved_draft_and_esc_cancels_first(
    cx: &mut TestAppContext,
) {
    let dir = TempDir::new().unwrap();
    let runtime = FakePrintRuntime::new_healthy();
    let opener = FakeFileOpener::default();
    let printer_store_path = dir.path().join("printers.json");
    let deps = make_test_deps(&dir, runtime, opener);

    let first = PrinterConfig {
        id: "first-printer".to_string(),
        name: "First C458".to_string(),
        macos_preset_name: Some("School Auth Preset".to_string()),
        is_default: true,
        ..PrinterConfig::default_c458()
    };
    let second = PrinterConfig {
        id: "second-printer".to_string(),
        name: "Second Laser".to_string(),
        cups_queue: "Home_LaserJet".to_string(),
        ipp_uri: None,
        macos_preset_name: None,
        driver_dialect: DriverDialect::GenericCups,
        is_default: false,
        max_copies_per_item: 50,
        max_total_sheets_per_batch: 200,
    };
    deps.printer_store.save(&[first, second]).unwrap();

    cx.update(|cx| {
        gpui_kit::init(cx);
        bind_keys(cx);
    });
    let (handle, view) = cx
        .update(|cx| {
            gpui_kit::open_window(test_window_options(), cx, move |window, cx| {
                cx.new(|cx| PrintBatchApp::new_with_deps(deps, vec![], window, cx))
            })
        })
        .unwrap();

    // Open Setup and start an unsaved "+ New Printer" draft -> Delete must be disabled / no-op
    cx.update_window(handle, |_, window, cx| {
        window.click("toggle-setup-btn", cx);
        window.click("setup-new-btn", cx);
        assert!(window.try_find("setup-dirty-tag").is_some());
        window.click("setup-delete-btn", cx);
        assert!(window.try_find("setup-delete-confirm-bar").is_none());
    })
    .unwrap();

    view.read_with(cx, |app, _| {
        assert!(!app.is_editing_saved_printer());
        assert!(!app.is_confirming_delete_printer());
        assert_eq!(app.printers().len(), 2);
    });

    // Click Cancel on the unsaved draft -> returns to active saved printer
    cx.update_window(handle, |_, window, cx| {
        window.click("setup-discard-btn", cx);
    })
    .unwrap();
    view.read_with(cx, |app, _| {
        assert!(app.is_editing_saved_printer());
        assert_eq!(app.setup_draft().id, "first-printer");
    });

    // Select second printer and click Delete once -> shows inline confirmation, does NOT delete yet
    cx.update_window(handle, |_, window, cx| {
        window.click("setup-select-printer-1", cx);
        window.click("setup-delete-btn", cx);
        assert!(window.try_find("setup-delete-confirm-bar").is_some());
    })
    .unwrap();
    view.read_with(cx, |app, _| {
        assert!(app.is_confirming_delete_printer());
        assert_eq!(app.printers().len(), 2);
    });

    // First Esc (ClosePanel) cancels delete confirmation ONLY, leaving Setup open
    cx.update_window(handle, |_, window, cx| {
        window.dispatch_action(Box::new(ClosePanel), cx);
    })
    .unwrap();
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("setup-delete-confirm-bar").is_none());
        assert!(window.try_find("printer-setup-panel").is_some());
    })
    .unwrap();
    view.read_with(cx, |app, _| {
        assert!(!app.is_confirming_delete_printer());
        assert!(app.is_printer_setup_open());
        assert_eq!(app.printers().len(), 2);
    });

    // Second Esc (ClosePanel) closes Printer Setup
    cx.update_window(handle, |_, window, cx| {
        window.dispatch_action(Box::new(ClosePanel), cx);
    })
    .unwrap();
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("printer-setup-panel").is_none());
    })
    .unwrap();
    view.read_with(cx, |app, _| {
        assert!(!app.is_printer_setup_open());
    });

    // Re-open Setup, select second printer, click Delete -> Confirm Delete
    cx.update_window(handle, |_, window, cx| {
        window.click("toggle-setup-btn", cx);
        window.click("setup-select-printer-1", cx);
        window.click("setup-delete-btn", cx);
        window.click("setup-confirm-delete-btn", cx);
        assert!(window.try_find("setup-delete-confirm-bar").is_none());
    })
    .unwrap();

    view.read_with(cx, |app, _| {
        assert_eq!(app.printers().len(), 1);
        assert_eq!(app.printers()[0].id, "first-printer");
        assert_eq!(app.active_printer().id, "first-printer");
    });

    let saved = LocalPrinterConfigStore::new(printer_store_path)
        .load()
        .unwrap();
    assert_eq!(saved.len(), 1);
    assert_eq!(saved[0].id, "first-printer");
}

#[gpui_kit::test]
fn setup_editing_non_default_secondary_printer_preserves_active_printer_and_syncs_normalized_fields(
    cx: &mut TestAppContext,
) {
    let dir = TempDir::new().unwrap();
    let runtime = FakePrintRuntime::new_healthy();
    let opener = FakeFileOpener::default();
    let deps = make_test_deps(&dir, runtime, opener);

    let first = PrinterConfig {
        id: "first-printer".to_string(),
        name: "First C458".to_string(),
        macos_preset_name: Some("School Auth Preset".to_string()),
        is_default: true,
        ..PrinterConfig::default_c458()
    };
    let second = PrinterConfig {
        id: "second-printer".to_string(),
        name: "Second Laser".to_string(),
        cups_queue: "Home_LaserJet".to_string(),
        ipp_uri: None,
        macos_preset_name: None,
        driver_dialect: DriverDialect::GenericCups,
        is_default: false,
        max_copies_per_item: 50,
        max_total_sheets_per_batch: 200,
    };
    deps.printer_store.save(&[first, second]).unwrap();

    cx.update(|cx| {
        gpui_kit::init(cx);
        bind_keys(cx);
    });
    let (handle, view) = cx
        .update(|cx| {
            gpui_kit::open_window(test_window_options(), cx, move |window, cx| {
                cx.new(|cx| PrintBatchApp::new_with_deps(deps, vec![], window, cx))
            })
        })
        .unwrap();

    // Open Setup, select secondary non-default printer, clear name (normalizes to queue name),
    // toggle dialect, and save via Cmd+S (SaveSetup)
    cx.update_window(handle, |_, window, cx| {
        window.click("toggle-setup-btn", cx);
        window.click("setup-select-printer-1", cx);
        view.update(cx, |app, cx| {
            app.update_setup_draft(
                |d| {
                    d.name = "   ".to_string();
                    d.set_max_copies(25);
                },
                window,
                cx,
            );
        });
        window.click("setup-dialect-btn", cx);
        window.dispatch_action(Box::new(SaveSetup), cx);
        window.render_frame(cx);
    })
    .unwrap();

    view.read_with(cx, |app, _| {
        // Active printer remains the default primary printer!
        assert_eq!(app.active_printer().id, "first-printer");
        // Normalized fields synced back to setup_draft cleanly (name defaulted to cups_queue)
        assert_eq!(app.setup_draft().id, "second-printer");
        assert_eq!(app.setup_draft().name, "Home_LaserJet");
        assert_eq!(
            app.setup_draft().driver_dialect,
            DriverDialect::KonicaMinoltaC458
        );
        assert_eq!(app.setup_draft().max_copies_per_item(), 25);
        assert_eq!(app.setup_draft().max_copies_raw, "25");
        assert!(!app.is_setup_draft_dirty());
        assert_eq!(
            app.setup_feedback(),
            Some(&Ok("Saved 'Home_LaserJet'".to_string()))
        );
    });

    // Make an edit, then Discard -> reverts back to saved values cleanly
    cx.update_window(handle, |_, window, cx| {
        view.update(cx, |app, cx| {
            app.update_setup_draft(|d| d.name = "Temporary Name".to_string(), window, cx);
        });
        window.render_frame(cx);
        assert!(window.try_find("setup-dirty-tag").is_some());
        window.click("setup-discard-btn", cx);
        assert!(window.try_find("setup-dirty-tag").is_none());
    })
    .unwrap();

    view.read_with(cx, |app, _| {
        assert_eq!(app.setup_draft().name, "Home_LaserJet");
        assert!(!app.is_setup_draft_dirty());
    });
}

#[gpui_kit::test]
async fn setup_async_ipp_test_runs_off_ui_thread_and_renders_result(cx: &mut TestAppContext) {
    let dir = TempDir::new().unwrap();
    let runtime = FakePrintRuntime::new_healthy();
    let opener = FakeFileOpener::default();
    let mut deps = make_test_deps(&dir, runtime, opener);
    deps.run_io_async = true;

    cx.update(|cx| {
        gpui_kit::init(cx);
        bind_keys(cx);
    });
    let (handle, view) = cx
        .update(|cx| {
            gpui_kit::open_window(test_window_options(), cx, move |window, cx| {
                cx.new(|cx| PrintBatchApp::new_with_deps(deps, vec![], window, cx))
            })
        })
        .unwrap();

    cx.run_until_parked();

    cx.update_window(handle, |_, window, cx| {
        window.click("toggle-setup-btn", cx);
        window.click("setup-test-btn", cx);
    })
    .unwrap();

    cx.run_until_parked();

    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("setup-test-result").is_some());
    })
    .unwrap();

    view.read_with(cx, |app, _| {
        assert!(!app.is_testing_setup_ipp());
        assert!(matches!(app.setup_test_status(), Some(Ok(st)) if st.reachable));
    });
}

#[gpui_kit::test]
fn invalid_copies_input_sets_error_and_blocks_print_without_printing_stale_copies(
    cx: &mut TestAppContext,
) {
    let dir = TempDir::new().unwrap();
    let pdf = write_test_pdf(dir.path(), "quiz.pdf", 2);

    let runtime = FakePrintRuntime::new_healthy();
    let opener = FakeFileOpener::default();
    let deps = make_test_deps(&dir, runtime.clone(), opener);
    let mut authed = PrinterConfig::default_c458();
    authed.macos_preset_name = Some("School Auth Preset".to_string());
    deps.printer_store.save(&[authed]).unwrap();

    cx.update(|cx| gpui_kit::init(cx));
    let (handle, view) = cx
        .update(|cx| {
            gpui_kit::open_window(test_window_options(), cx, move |window, cx| {
                cx.new(|cx| PrintBatchApp::new_with_deps(deps, vec![pdf], window, cx))
            })
        })
        .unwrap();

    // Set a valid copy count (5), then enter invalid raw input ("0" and "abc"):
    // must record copies_error, render inline + footer warnings, and refuse to print stale 5 copies!
    cx.update_window(handle, |_, window, cx| {
        let row_id = view.read(cx).rows()[0].id.clone();
        view.update(cx, |app, cx| {
            app.set_row_copies(0, 5, cx);
            app.set_row_copies_raw(&row_id, "0", cx);
        });
        window.render_frame(cx);
        assert!(window.try_find("row-0-copies-error").is_some());
        assert!(window.try_find("footer-invalid-copies-warning").is_some());
        window.click("print-batch-btn", cx);
        view.update(cx, |app, cx| {
            app.print_batch(false, cx);
        });
    })
    .unwrap();

    assert_eq!(runtime.submissions().len(), 0);
    view.read_with(cx, |app, _| {
        assert!(app.has_invalid_copies());
        assert!(app.rows()[0].copies_error.is_some());
        assert_eq!(app.rows()[0].copies_raw, "0");
    });

    // Fix copies to valid "3" -> clears error and prints 3 copies
    cx.update_window(handle, |_, window, cx| {
        let row_id = view.read(cx).rows()[0].id.clone();
        view.update(cx, |app, cx| {
            app.set_row_copies_raw(&row_id, "3", cx);
        });
        window.render_frame(cx);
        assert!(window.try_find("row-0-copies-error").is_none());
        assert!(window.try_find("footer-invalid-copies-warning").is_none());
        window.click("print-batch-btn", cx);
    })
    .unwrap();

    let subs = runtime.submissions();
    assert_eq!(subs.len(), 1);
    assert!(subs[0].args.windows(2).any(|w| w == ["-n", "3"]));
}

#[gpui_kit::test]
fn apply_local_preset_to_all_checked_preserves_selected_row_id(cx: &mut TestAppContext) {
    let dir = TempDir::new().unwrap();
    let pdf1 = write_test_pdf(dir.path(), "first.pdf", 1);
    let pdf2 = write_test_pdf(dir.path(), "second.pdf", 1);
    let pdf3 = write_test_pdf(dir.path(), "third.pdf", 1);

    let runtime = FakePrintRuntime::new_healthy();
    let opener = FakeFileOpener::default();
    let deps = make_test_deps(&dir, runtime, opener);

    cx.update(|cx| gpui_kit::init(cx));
    let (handle, view) = cx
        .update(|cx| {
            gpui_kit::open_window(test_window_options(), cx, move |window, cx| {
                cx.new(|cx| PrintBatchApp::new_with_deps(deps, vec![pdf1, pdf2, pdf3], window, cx))
            })
        })
        .unwrap();

    let first_id = view.read_with(cx, |app, _| app.rows()[0].id.clone());
    view.read_with(cx, |app, _| {
        assert_eq!(app.selected_row_id(), Some(first_id.as_str()));
    });

    // Apply "A4 Worksheet" (20 copies, 2-sided long) to All Checked
    cx.update_window(handle, |_, window, cx| {
        window.click("profile-scope-all", cx);
        window.click("preset-chip-0", cx);
        window.render_frame(cx);
    })
    .unwrap();

    view.read_with(cx, |app, _| {
        assert_eq!(
            app.selected_row_id(),
            Some(first_id.as_str()),
            "applying a profile to All Checked must NOT jump selection to the last row"
        );
        for row in app.rows() {
            assert_eq!(row.settings.copies, 20);
            assert_eq!(row.copies_raw, "20");
            assert_eq!(row.settings.duplex_mode, DuplexMode::TwoSidedLongEdge);
        }
    });
}

#[gpui_kit::test]
fn setup_editing_already_default_printer_preserves_active_printer_and_isolates_feedback_and_cancels_ipp_test(
    cx: &mut TestAppContext,
) {
    let dir = TempDir::new().unwrap();
    let runtime = FakePrintRuntime::new_healthy();
    let opener = FakeFileOpener::default();
    let deps = make_test_deps(&dir, runtime, opener);

    let first = PrinterConfig {
        id: "first-printer".to_string(),
        name: "First C458".to_string(),
        macos_preset_name: Some("School Auth Preset".to_string()),
        is_default: true,
        ..PrinterConfig::default_c458()
    };
    let second = PrinterConfig {
        id: "second-printer".to_string(),
        name: "Second Laser".to_string(),
        cups_queue: "Home_LaserJet".to_string(),
        ipp_uri: None,
        macos_preset_name: None,
        driver_dialect: DriverDialect::GenericCups,
        is_default: false,
        max_copies_per_item: 50,
        max_total_sheets_per_batch: 200,
    };
    deps.printer_store.save(&[first, second]).unwrap();

    cx.update(|cx| {
        gpui_kit::init(cx);
        bind_keys(cx);
    });
    let (handle, view) = cx
        .update(|cx| {
            gpui_kit::open_window(test_window_options(), cx, move |window, cx| {
                cx.new(|cx| PrintBatchApp::new_with_deps(deps, vec![], window, cx))
            })
        })
        .unwrap();

    // Switch active queue printer to non-default second-printer
    cx.update_window(handle, |_, window, cx| {
        window.click("printer-switch-1", cx);
    })
    .unwrap();
    view.read_with(cx, |app, _| {
        assert_eq!(app.active_printer().id, "second-printer");
    });

    // Open Setup, select first-printer (which is ALREADY default), test IPP, edit ipp_uri (cancels test),
    // rename it, and save -> active_printer_id must STAY second-printer, and feedback stays in setup_feedback!
    cx.update_window(handle, |_, window, cx| {
        window.click("toggle-setup-btn", cx);
        window.click("setup-select-printer-0", cx);
        window.click("setup-test-btn", cx);
        view.read_with(cx, |app, _| {
            assert!(app.setup_test_status().is_some());
        });
        view.update(cx, |app, cx| {
            app.update_setup_draft(
                |d| {
                    d.ipp_uri = "http://192.168.48.200:631/ipp".to_string();
                    d.name = "Staff Room C458 Updated".to_string();
                },
                window,
                cx,
            );
        });
        view.read_with(cx, |app, _| {
            assert!(
                app.setup_test_status().is_none(),
                "editing ipp_uri must cancel prior setup IPP test result"
            );
        });
        window.click("setup-save-btn", cx);
    })
    .unwrap();

    view.read_with(cx, |app, _| {
        assert_eq!(
            app.active_printer().id,
            "second-printer",
            "editing an already-default printer must not hijack active_printer_id"
        );
        assert!(matches!(app.setup_feedback(), Some(Ok(_))));
        assert!(
            app.banner_message().is_none() && app.banner_error().is_none(),
            "setup feedback must remain isolated from print queue banners"
        );
    });
}

#[gpui_kit::test]
async fn busy_submission_blocks_row_and_printer_mutations_and_async_setup_discovers_queues(
    cx: &mut TestAppContext,
) {
    let dir = TempDir::new().unwrap();
    let pdf1 = write_test_pdf(dir.path(), "a.pdf", 1);
    let pdf2 = write_test_pdf(dir.path(), "b.pdf", 1);
    let pdf3 = write_test_pdf(dir.path(), "c.pdf", 1);

    let runtime = FakePrintRuntime::new_healthy();
    let opener = FakeFileOpener::default();
    let mut deps = make_test_deps(&dir, runtime.clone(), opener);
    deps.run_io_async = true;

    let first = PrinterConfig {
        id: "first-printer".to_string(),
        name: "First C458".to_string(),
        macos_preset_name: Some("School Auth Preset".to_string()),
        is_default: true,
        ..PrinterConfig::default_c458()
    };
    let second = PrinterConfig {
        id: "second-printer".to_string(),
        name: "Second Laser".to_string(),
        cups_queue: "Home_LaserJet".to_string(),
        ipp_uri: None,
        macos_preset_name: None,
        driver_dialect: DriverDialect::GenericCups,
        is_default: false,
        max_copies_per_item: 50,
        max_total_sheets_per_batch: 200,
    };
    deps.printer_store.save(&[first, second]).unwrap();

    cx.update(|cx| {
        gpui_kit::init(cx);
        bind_keys(cx);
    });
    let (handle, view) = cx
        .update(|cx| {
            gpui_kit::open_window(test_window_options(), cx, move |window, cx| {
                cx.new(|cx| PrintBatchApp::new_with_deps(deps, vec![pdf1, pdf2], window, cx))
            })
        })
        .unwrap();

    // Let initial status refresh settle
    cx.run_until_parked();

    // Start async batch submission -> app enters busy state immediately before background finishes
    cx.update_window(handle, |_, window, cx| {
        window.click("print-batch-btn", cx);
        window.render_frame(cx);
    })
    .unwrap();

    view.read_with(cx, |app, _| {
        assert!(app.is_busy());
    });

    // Attempt mutating methods & keyboard actions while busy -> ALL must be ignored!
    cx.update_window(handle, |_, window, cx| {
        view.update(cx, |app, cx| {
            app.add_paths(&[pdf3.clone()], window, cx);
            app.remove_row(0, cx);
            app.move_row_down(0, cx);
            app.toggle_row_included(0, cx);
            app.set_all_rows_included(false, cx);
            app.clear_all_rows(cx);
            app.set_row_copies(0, 9, cx);
            app.set_batch_grayscale(true, cx);
            app.toggle_row_paper_size(0, cx);
            app.apply_local_preset(0, window, cx);
            app.switch_printer("second-printer", window, cx);
            app.toggle_printer_setup(window, cx);
        });
        window.dispatch_action(Box::new(RefreshStatus), cx);
        window.dispatch_action(Box::new(RemoveSelectedRow), cx);
    })
    .unwrap();

    view.read_with(cx, |app, _| {
        assert!(app.is_busy());
        assert_eq!(app.rows().len(), 2);
        assert_eq!(app.rows()[0].label, "a.pdf");
        assert!(app.rows()[0].included);
        assert_eq!(app.rows()[0].settings.copies, 1);
        assert_eq!(app.rows()[0].settings.color_mode, ColorMode::Color);
        assert_eq!(app.rows()[0].settings.paper_size, PaperSize::A4);
        assert_eq!(app.active_printer().id, "first-printer");
        assert!(!app.is_printer_setup_open());
    });

    // Complete background print
    cx.run_until_parked();
    assert_eq!(runtime.submissions().len(), 2);
    view.read_with(cx, |app, _| {
        assert!(!app.is_busy());
    });

    // Open Setup in async mode -> queues & presets discover asynchronously off the UI thread
    cx.update_window(handle, |_, window, cx| {
        window.click("toggle-setup-btn", cx);
    })
    .unwrap();
    cx.run_until_parked();

    view.read_with(cx, |app, _| {
        assert!(!app.is_discovering_setup());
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
}

#[gpui_kit::test]
fn save_profile_strips_page_range_unchecking_row_grayscale_clears_default_and_phase1_skip_updates_selection(
    cx: &mut TestAppContext,
) {
    let dir = TempDir::new().unwrap();
    let pdf1 = write_test_pdf(dir.path(), "one.pdf", 4);
    let pdf2 = write_test_pdf(dir.path(), "two.pdf", 2);
    let pdf3 = write_test_pdf(dir.path(), "three.pdf", 2);
    let bad_docx = dir.path().join("locked.docx");
    fs::write(&bad_docx, b"fake-docx").unwrap();

    let runtime = FakePrintRuntime::new_healthy();
    runtime.set_office_convert_fail(true);
    let opener = FakeFileOpener::default();
    let deps = make_test_deps(&dir, runtime, opener);

    cx.update(|cx| gpui_kit::init(cx));
    let (handle, view) = cx
        .update(|cx| {
            gpui_kit::open_window(test_window_options(), cx, move |window, cx| {
                cx.new(|cx| PrintBatchApp::new_with_deps(deps, vec![pdf1, pdf2], window, cx))
            })
        })
        .unwrap();

    // 1. Check batch Grayscale, then uncheck row 0 Grayscale -> clears default_grayscale so newly
    // dropped files arrive in Color (not silently Grayscale)
    cx.update_window(handle, |_, window, cx| {
        window.click("batch-grayscale-chk", cx);
        window.click("row-0-grayscale", cx);
        view.update(cx, |app, cx| {
            app.add_paths(&[pdf3], window, cx);
        });
        window.render_frame(cx);
    })
    .unwrap();

    view.read_with(cx, |app, _| {
        assert!(!app.is_batch_grayscale());
        assert!(!app.default_grayscale());
        assert_eq!(app.rows()[2].settings.color_mode, ColorMode::Color);
    });

    // 2. Set page range on row 0, then Save Profile -> saved profile must strip page_range
    cx.update_window(handle, |_, window, cx| {
        let row0_id = view.read(cx).rows()[0].id.clone();
        view.update(cx, |app, cx| {
            app.set_row_page_range(&row0_id, "1-2", cx);
        });
        window.click("save-profile-toggle-btn", cx);
        view.update(cx, |app, cx| {
            app.set_save_profile_input_text("No Range Profile", window, cx);
        });
        window.click("save-profile-confirm-btn", cx);
    })
    .unwrap();

    view.read_with(cx, |app, _| {
        let saved = app
            .local_presets()
            .iter()
            .find(|p| p.name == "No Range Profile")
            .expect("saved profile exists");
        assert_eq!(saved.settings.page_range, None);
    });

    // 3. Select a failing Office row, then run print_batch -> Phase 1 moves it to skipped_items
    // and updates selected_row_id to a remaining row instead of leaving a dangling ID!
    cx.update_window(handle, |_, window, cx| {
        view.update(cx, |app, cx| {
            app.add_paths(&[bad_docx], window, cx);
            let docx_id = app.rows().last().unwrap().id.clone();
            app.select_row(docx_id, cx);
        });
        window.click("print-batch-btn", cx);
    })
    .unwrap();

    view.read_with(cx, |app, _| {
        assert_eq!(app.skipped_items().len(), 1);
        let sel = app.selected_row_id().expect("selection moved to remaining row");
        assert!(
            app.rows().iter().any(|r| r.id == sel),
            "selected_row_id must point to an existing remaining row"
        );
    });
}

#[gpui_kit::test]
fn telemetry_normalizes_marker_percentage_against_high_level_1000(cx: &mut TestAppContext) {
    let dir = TempDir::new().unwrap();
    let runtime = FakePrintRuntime::new_healthy();
    // Cyan at 120/1000 = 12% (low toner < 15% -> auto-expands supplies details!),
    // Black at 650/1000 = 65%.
    runtime.set_ipp_response(Ok(build_ipp_response_with_marker_high_levels(
        3,
        true,
        0,
        &[("Cyan Toner", 120, 1000), ("Black Toner", 650, 1000)],
    )));
    let opener = FakeFileOpener::default();
    let deps = make_test_deps(&dir, runtime, opener);

    cx.update(|cx| gpui_kit::init(cx));
    let (handle, view) = cx
        .update(|cx| {
            gpui_kit::open_window(test_window_options(), cx, move |window, cx| {
                cx.new(|cx| PrintBatchApp::new_with_deps(deps, vec![], window, cx))
            })
        })
        .unwrap();

    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(
            window.try_find("ipp-supplies-details").is_some(),
            "120/1000 (12%) toner must trigger low-toner auto-expand even though raw level >= 15"
        );
        assert!(window.try_find("marker-label-0").is_some());
        assert!(window.try_find("marker-label-1").is_some());
    })
    .unwrap();

    view.read_with(cx, |app, _| {
        let st = app.printer_status().expect("status present");
        assert_eq!(normalize_marker_pct(&st.markers[0]), Some(12.0));
        assert_eq!(normalize_marker_pct(&st.markers[1]), Some(65.0));
    });
}

#[gpui_kit::test]
fn surfaces_c458_auth_preflight_banner_and_setup_diagnostics_with_fix_hints(
    cx: &mut TestAppContext,
) {
    let dir = TempDir::new().unwrap();
    let pdf = write_test_pdf(dir.path(), "worksheet.pdf", 2);

    let plist_xml = r#"<?xml version="1.0" encoding="UTF-8"?>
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
        <string>SECRET_AES_KEY</string>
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

    let runtime = FakePrintRuntime::new_healthy();
    runtime.set_preset_plist(Some(plist_xml.as_bytes().to_vec()));
    let opener = FakeFileOpener::default();
    let deps = make_test_deps(&dir, runtime.clone(), opener);

    // 1. Default C458 with NO preset -> shows auth-preflight-banner + blocks print until fixed/overridden
    cx.update(|cx| gpui_kit::init(cx));
    let (handle, view) = cx
        .update(|cx| {
            gpui_kit::open_window(test_window_options(), cx, move |window, cx| {
                cx.new(|cx| PrintBatchApp::new_with_deps(deps, vec![pdf], window, cx))
            })
        })
        .unwrap();

    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("auth-preflight-banner").is_some());
        assert!(window.try_find("open-setup-from-auth-banner-btn").is_some());
        window.click("print-batch-btn", cx);
        assert!(window.try_find("override-preflight-btn").is_some());
    })
    .unwrap();
    assert_eq!(runtime.submissions().len(), 0);

    // 2. Open Printer Setup via the banner button -> shows setup-auth-status-card + discovered preset auth info
    cx.update_window(handle, |_, window, cx| {
        window.click("open-setup-from-auth-banner-btn", cx);
        window.render_frame(cx);
        assert!(window.try_find("printer-setup-panel").is_some());
        assert!(window.try_find("setup-auth-status-card").is_some());
    })
    .unwrap();

    view.read_with(cx, |app, _| {
        assert_eq!(app.discovered_presets_info().len(), 2);
        assert_eq!(
            app.discovered_presets_info()[0].auth.status,
            cubby_print::PresetAuthStatus::Ready
        );
        assert_eq!(
            app.discovered_presets_info()[1].auth.status,
            cubby_print::PresetAuthStatus::NoAuthSettings
        );
    });

    // 3. Selecting broken "School Computer One Sided" and saving -> hard-blocks printing (no override button!)
    cx.update_window(handle, |_, window, cx| {
        view.update(cx, |app, cx| {
            app.select_draft_preset(Some("School Computer One Sided".to_string()), window, cx);
            app.save_setup_printer_in_window(window, cx).unwrap();
            app.toggle_printer_setup(window, cx);
        });
        window.render_frame(cx);
        assert!(window.try_find("auth-preflight-banner").is_some());
        window.click("print-batch-btn", cx);
        assert!(window.try_find("override-preflight-btn").is_none());
    })
    .unwrap();
    assert_eq!(runtime.submissions().len(), 0);
    view.read_with(cx, |app, _| {
        let err = app.banner_error().expect("broken preset error shown");
        assert!(err.contains("School Computer One Sided"));
        assert!(err.contains("How to fix:"));
        assert!(!err.contains("SECRET_AES_KEY"));
    });

    // 4. Switching to valid "School Computer" preset clears auth banner and prints cleanly!
    cx.update_window(handle, |_, window, cx| {
        view.update(cx, |app, cx| {
            app.toggle_printer_setup(window, cx);
            app.select_draft_preset(Some("School Computer".to_string()), window, cx);
            app.save_setup_printer_in_window(window, cx).unwrap();
            app.toggle_printer_setup(window, cx);
        });
        window.render_frame(cx);
        assert!(window.try_find("auth-preflight-banner").is_none());
        window.click("print-batch-btn", cx);
    })
    .unwrap();
    assert_eq!(runtime.submissions().len(), 1);
}
