use cubby_print::{
    build_lp_args, encode_get_printer_attributes, extract_preset_auth_options, list_preset_names,
    parse_cups_job_id, prepare_batch, query_printer_status, submit_batch, validate_page_range,
    BatchItemInput, BatchItemStatus, ColorMode, DriverDialect, DuplexMode, LocalPrinterConfigStore,
    OfficeConvertRequest, OfficeConverterTool, PaperSize, PaperSource, PrepareBatchOptions,
    PresetAuthOptions, PrintError, PrintRuntime, PrintSettings, PrintSettingsPatch, PrinterConfig,
    PrinterState, ScalingMode, SubmitBatchOptions,
};
use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;
use tempfile::TempDir;

#[test]
fn canonical_print_types_serialize_camel_case_and_apply_patches() {
    let base = PrintSettings::default();
    assert_eq!(base.paper_size, PaperSize::A4);
    assert_eq!(base.paper_source, PaperSource::Auto);
    assert_eq!(base.copies, 1);
    assert_eq!(base.color_mode, ColorMode::Grayscale);
    assert_eq!(base.duplex_mode, DuplexMode::OneSided);
    assert_eq!(base.page_range, None);
    assert_eq!(base.scaling_mode, ScalingMode::ActualSize);
    assert!(base.collate);

    let patch = PrintSettingsPatch {
        paper_size: Some(PaperSize::A3),
        paper_source: Some(PaperSource::BypassTray),
        copies: Some(20),
        color_mode: Some(ColorMode::Color),
        duplex_mode: Some(DuplexMode::TwoSidedLongEdge),
        page_range: Some("1-3,5".to_string()),
        scaling_mode: Some(ScalingMode::FitToPage),
        collate: None,
    };

    let merged = patch.apply_to(&base);
    assert_eq!(merged.paper_size, PaperSize::A3);
    assert_eq!(merged.paper_source, PaperSource::BypassTray);
    assert_eq!(merged.copies, 20);
    assert_eq!(merged.color_mode, ColorMode::Color);
    assert_eq!(merged.duplex_mode, DuplexMode::TwoSidedLongEdge);
    assert_eq!(merged.page_range.as_deref(), Some("1-3,5"));
    assert_eq!(merged.scaling_mode, ScalingMode::FitToPage);
    assert!(merged.collate);

    let json = serde_json::to_value(&merged).expect("serialize PrintSettings");
    assert_eq!(json["paperSize"], "a3");
    assert_eq!(json["paperSource"], "bypassTray");
    assert_eq!(json["copies"], 20);
    assert_eq!(json["colorMode"], "color");
    assert_eq!(json["duplexMode"], "twoSidedLongEdge");
    assert_eq!(json["pageRange"], "1-3,5");
    assert_eq!(json["scalingMode"], "fitToPage");
    assert_eq!(json["collate"], true);
}

#[test]
fn multi_printer_config_persists_with_single_default_and_safety_caps() {
    let dir = TempDir::new().expect("tempdir");
    let config_path = dir.path().join("printers.json");
    let store = LocalPrinterConfigStore::new(&config_path);

    // Loading a non-existent file returns empty list without error.
    let initial = store.load().expect("load empty");
    assert!(initial.is_empty());

    let school = PrinterConfig::default_c458();
    assert_eq!(school.cups_queue, "KONICA_MINOLTA_bizhub_C458");
    assert_eq!(
        school.ipp_uri.as_deref(),
        Some("http://192.168.48.255:631/ipp")
    );
    assert_eq!(school.driver_dialect, DriverDialect::KonicaMinoltaC458);
    assert!(school.is_default);

    let home = PrinterConfig {
        id: "home-laser".to_string(),
        name: "Home Brother".to_string(),
        cups_queue: "Brother_HL_L2350DW".to_string(),
        ipp_uri: None,
        macos_preset_name: None,
        driver_dialect: DriverDialect::GenericCups,
        is_default: true, // setting a second default should demote earlier defaults
        max_copies_per_item: 50,
        max_total_sheets_per_batch: 200,
    };

    store.save(&[school.clone(), home.clone()]).expect("save");
    let loaded = store.load().expect("load saved");
    assert_eq!(loaded.len(), 2);

    let default_printers: Vec<_> = loaded.iter().filter(|p| p.is_default).collect();
    assert_eq!(default_printers.len(), 1);
    assert_eq!(default_printers[0].id, "home-laser");

    let resolved_default = store
        .default_printer()
        .expect("load default")
        .expect("has default");
    assert_eq!(resolved_default.cups_queue, "Brother_HL_L2350DW");
    assert_eq!(resolved_default.max_copies_per_item, 50);
    assert_eq!(resolved_default.max_total_sheets_per_batch, 200);
}

fn sample_c458_preset_plist_value() -> plist::Value {
    let mut settings = plist::Dictionary::new();
    // Konica Minolta auth & output options (should be extracted)
    settings.insert("KMAuthentication".into(), plist::Value::Boolean(true));
    settings.insert("UserType".into(), plist::Value::String("Private".into()));
    settings.insert("UserName".into(), plist::Value::String("teacher01".into()));
    settings.insert(
        "UserKey".into(),
        plist::Value::String("AES_ENCRYPTED_SECRET_USER_KEY".into()),
    );
    settings.insert("KMSection".into(), plist::Value::Boolean(true));
    settings.insert("SectionName".into(), plist::Value::String("English".into()));
    settings.insert(
        "SectionKey".into(),
        plist::Value::String("AES_ENCRYPTED_SECRET_SECTION_KEY".into()),
    );
    settings.insert("OutputMethod".into(), plist::Value::String("Off".into()));
    settings.insert(
        "CertServerType".into(),
        plist::Value::String("None".into()),
    );

    // Layout keys (must NOT be extracted as auth options so per-job settings always win)
    settings.insert("PageSize".into(), plist::Value::String("A4JIS".into()));
    settings.insert("KMInputSlot".into(), plist::Value::String("Tray1".into()));
    settings.insert(
        "SelectColor".into(),
        plist::Value::String("Grayscale".into()),
    );
    settings.insert("KMDuplex".into(), plist::Value::String("Double".into()));
    settings.insert("copies".into(), plist::Value::Integer(5.into()));

    let mut preset_entry = plist::Dictionary::new();
    preset_entry.insert(
        "PresetName".into(),
        plist::Value::String("School Auth".into()),
    );
    preset_entry.insert(
        "com.apple.print.preset.settings".into(),
        plist::Value::Dictionary(settings),
    );

    let mut second_preset = plist::Dictionary::new();
    second_preset.insert(
        "PresetName".into(),
        plist::Value::String("Poster Backup".into()),
    );
    second_preset.insert(
        "com.apple.print.preset.settings".into(),
        plist::Value::Dictionary(plist::Dictionary::new()),
    );

    let mut root = plist::Dictionary::new();
    root.insert(
        "com.apple.print.customPresetsList".into(),
        plist::Value::Array(vec![
            plist::Value::Dictionary(preset_entry),
            plist::Value::Dictionary(second_preset),
        ]),
    );
    plist::Value::Dictionary(root)
}

#[test]
fn preset_extraction_handles_xml_and_binary_plists_and_redacts_secrets() {
    let plist_val = sample_c458_preset_plist_value();

    let mut xml_bytes = Vec::new();
    plist::to_writer_xml(&mut xml_bytes, &plist_val).expect("write xml plist");

    let mut bin_bytes = Vec::new();
    plist::to_writer_binary(&mut bin_bytes, &plist_val).expect("write binary plist");

    for bytes in [&xml_bytes, &bin_bytes] {
        let names = list_preset_names(bytes).expect("list preset names");
        assert_eq!(names, vec!["School Auth", "Poster Backup"]);

        let auth = extract_preset_auth_options(bytes, "KONICA_MINOLTA_bizhub_C458", "School Auth")
            .expect("extract auth");

        let pairs = auth.cups_option_pairs();
        assert!(pairs.contains(&("KMAuthentication".into(), "true".into())));
        assert!(pairs.contains(&("UserType".into(), "Private".into())));
        assert!(pairs.contains(&("UserName".into(), "teacher01".into())));
        assert!(pairs.contains(&("UserKey".into(), "AES_ENCRYPTED_SECRET_USER_KEY".into())));
        assert!(pairs.contains(&("KMSection".into(), "true".into())));
        assert!(pairs.contains(&("SectionName".into(), "English".into())));
        assert!(pairs.contains(&(
            "SectionKey".into(),
            "AES_ENCRYPTED_SECRET_SECTION_KEY".into()
        )));
        assert!(pairs.contains(&("OutputMethod".into(), "Off".into())));
        assert!(pairs.contains(&("CertServerType".into(), "None".into())));

        // Layout keys must NOT leak from the preset.
        for forbidden in ["PageSize", "KMInputSlot", "SelectColor", "KMDuplex", "copies"] {
            assert!(
                !pairs.iter().any(|(k, _)| k == forbidden),
                "layout key {forbidden} should not be extracted from preset"
            );
        }

        // Debug representation must redact encrypted secret values.
        let debug_str = format!("{auth:?}");
        assert!(!debug_str.contains("AES_ENCRYPTED_SECRET_USER_KEY"));
        assert!(!debug_str.contains("AES_ENCRYPTED_SECRET_SECTION_KEY"));
        assert!(debug_str.contains("[REDACTED]"));

        // Unknown preset returns PresetNotFound.
        let err = extract_preset_auth_options(bytes, "KONICA_MINOLTA_bizhub_C458", "Missing")
            .expect_err("missing preset should fail");
        assert!(matches!(err, PrintError::PresetNotFound { .. }));
    }
}

#[test]
fn c458_ppd_mapping_emits_verified_flags_with_auth_before_layout() {
    let printer = PrinterConfig::default_c458();
    let auth = PresetAuthOptions::from_pairs([
        ("KMAuthentication", "true"),
        ("UserName", "teacher01"),
        ("UserKey", "ENCRYPTED"),
    ]);

    let settings = PrintSettings {
        paper_size: PaperSize::A3,
        paper_source: PaperSource::BypassTray,
        copies: 20,
        color_mode: ColorMode::Color,
        duplex_mode: DuplexMode::TwoSidedLongEdge,
        page_range: Some("1-3, 5".to_string()),
        scaling_mode: ScalingMode::FitToPage,
        collate: true,
    };

    let args = build_lp_args(&printer, &settings, Some(&auth)).expect("build lp args");

    // Auth options must appear before layout options.
    let auth_idx = args
        .iter()
        .position(|a| a == "KMAuthentication=true")
        .expect("has KMAuthentication");
    let page_size_idx = args
        .iter()
        .position(|a| a == "PageSize=A3JIS")
        .expect("has PageSize=A3JIS");
    assert!(auth_idx < page_size_idx);

    assert!(args.windows(2).any(|w| w == ["-n", "20"]));
    assert!(args.windows(2).any(|w| w == ["-o", "PageSize=A3JIS"]));
    assert!(args
        .windows(2)
        .any(|w| w == ["-o", "KMInputSlot=BypassTray"]));
    assert!(args.windows(2).any(|w| w == ["-o", "SelectColor=Color"]));
    assert!(args.windows(2).any(|w| w == ["-o", "ColorModel=CMYK"]));
    assert!(args.windows(2).any(|w| w == ["-o", "KMDuplex=Double"]));
    assert!(args
        .windows(2)
        .any(|w| w == ["-o", "Binding=LeftBinding"]));
    assert!(args.windows(2).any(|w| w == ["-o", "KMCollate=True"]));
    assert!(args.windows(2).any(|w| w == ["-o", "Offset=True"]));
    assert!(args.windows(2).any(|w| w == ["-o", "page-ranges=1-3,5"]));
    assert!(args.windows(2).any(|w| w == ["-o", "fit-to-page"]));

    // Single copy, one-sided, grayscale, A4, Auto tray, Actual size:
    let single = PrintSettings::default();
    let single_args = build_lp_args(&printer, &single, None).expect("build single args");
    assert!(single_args.windows(2).any(|w| w == ["-n", "1"]));
    assert!(single_args
        .windows(2)
        .any(|w| w == ["-o", "PageSize=A4JIS"]));
    assert!(single_args
        .windows(2)
        .any(|w| w == ["-o", "KMInputSlot=Auto"]));
    assert!(single_args
        .windows(2)
        .any(|w| w == ["-o", "SelectColor=Grayscale"]));
    assert!(single_args
        .windows(2)
        .any(|w| w == ["-o", "ColorModel=Gray"]));
    assert!(single_args
        .windows(2)
        .any(|w| w == ["-o", "KMDuplex=Single"]));
    assert!(single_args.windows(2).any(|w| w == ["-o", "Offset=False"]));
    assert!(!single_args.iter().any(|a| a == "fit-to-page"));

    // Two-sided short edge uses TopBinding:
    let short_edge = PrintSettings {
        duplex_mode: DuplexMode::TwoSidedShortEdge,
        ..PrintSettings::default()
    };
    let short_args = build_lp_args(&printer, &short_edge, None).expect("short edge args");
    assert!(short_args
        .windows(2)
        .any(|w| w == ["-o", "KMDuplex=Double"]));
    assert!(short_args
        .windows(2)
        .any(|w| w == ["-o", "Binding=TopBinding"]));
}

#[test]
fn generic_cups_dialect_and_page_range_validation_work() {
    let generic = PrinterConfig {
        driver_dialect: DriverDialect::GenericCups,
        ..PrinterConfig::default_c458()
    };
    let settings = PrintSettings {
        paper_size: PaperSize::A4,
        paper_source: PaperSource::BypassTray,
        copies: 2,
        color_mode: ColorMode::Grayscale,
        duplex_mode: DuplexMode::TwoSidedLongEdge,
        page_range: None,
        scaling_mode: ScalingMode::ActualSize,
        collate: true,
    };
    let args = build_lp_args(&generic, &settings, None).expect("generic args");
    assert!(args
        .windows(2)
        .any(|w| w == ["-o", "media=iso_a4_210x297mm"]));
    assert!(args.windows(2).any(|w| w == ["-o", "InputSlot=Manual"]));
    assert!(args
        .windows(2)
        .any(|w| w == ["-o", "print-color-mode=monochrome"]));
    assert!(args
        .windows(2)
        .any(|w| w == ["-o", "sides=two-sided-long-edge"]));

    // Page range syntax validation
    assert!(validate_page_range("1-3, 5, 8-10").is_ok());
    assert!(validate_page_range("0").is_err());
    assert!(validate_page_range("5-2").is_err());
    assert!(validate_page_range("1-a").is_err());
    assert!(validate_page_range("1,,3").is_err());
    assert!(validate_page_range("").is_err());

    // Copies validation
    let bad_copies = PrintSettings {
        copies: 0,
        ..PrintSettings::default()
    };
    assert!(matches!(
        build_lp_args(&generic, &bad_copies, None),
        Err(PrintError::InvalidCopies(0))
    ));
    let too_many_copies = PrintSettings {
        copies: 1000,
        ..PrintSettings::default()
    };
    assert!(matches!(
        build_lp_args(&generic, &too_many_copies, None),
        Err(PrintError::InvalidCopies(1000))
    ));

    // CUPS job ID parsing
    assert_eq!(
        parse_cups_job_id("request id is KONICA_MINOLTA_bizhub_C458-42 (1 file(s))\n"),
        Some("KONICA_MINOLTA_bizhub_C458-42".to_string())
    );
}

#[derive(Default)]
struct FakePrintRuntime {
    queues: Vec<String>,
    preset_plists: HashMap<String, Vec<u8>>,
    ipp_responses: Mutex<VecDeque<Result<Vec<u8>, String>>>,
    lp_responses: Mutex<VecDeque<Result<String, String>>>,
    submitted_jobs: Mutex<Vec<(String, Vec<String>, PathBuf)>>,
}

impl FakePrintRuntime {
    fn push_ipp_ok(&self, bytes: Vec<u8>) {
        self.ipp_responses.lock().unwrap().push_back(Ok(bytes));
    }

    fn push_ipp_err(&self, msg: &str) {
        self.ipp_responses
            .lock()
            .unwrap()
            .push_back(Err(msg.to_string()));
    }

    #[allow(dead_code)]
    fn push_lp_ok(&self, stdout: &str) {
        self.lp_responses
            .lock()
            .unwrap()
            .push_back(Ok(stdout.to_string()));
    }

    #[allow(dead_code)]
    fn push_lp_err(&self, msg: &str) {
        self.lp_responses
            .lock()
            .unwrap()
            .push_back(Err(msg.to_string()));
    }

    #[allow(dead_code)]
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
        self.submitted_jobs.lock().unwrap().push((
            queue.to_string(),
            args.to_vec(),
            file_path.to_path_buf(),
        ));
        match self.lp_responses.lock().unwrap().pop_front() {
            Some(Ok(out)) => Ok(out),
            Some(Err(err)) => Err(PrintError::Cups(err)),
            None => Ok(format!("request id is {queue}-1 (1 file(s))\n")),
        }
    }

    fn list_cups_queues(&self) -> Result<Vec<String>, PrintError> {
        Ok(self.queues.clone())
    }

    fn send_ipp_request(
        &self,
        _ipp_uri: &str,
        _body: &[u8],
        _timeout: Duration,
    ) -> Result<Vec<u8>, PrintError> {
        match self.ipp_responses.lock().unwrap().pop_front() {
            Some(Ok(bytes)) => Ok(bytes),
            Some(Err(err)) => Err(PrintError::Ipp(err)),
            None => Err(PrintError::Ipp("no mock IPP response queued".to_string())),
        }
    }

    fn read_preset_plist(&self, cups_queue: &str) -> Result<Option<Vec<u8>>, PrintError> {
        Ok(self.preset_plists.get(cups_queue).cloned())
    }

    fn probe_office_converter(&self, _tool: OfficeConverterTool) -> Option<PathBuf> {
        None
    }

    fn run_office_converter(&self, _request: &OfficeConvertRequest) -> Result<(), PrintError> {
        Err(PrintError::OfficeConversion(
            "not configured in fake runtime".to_string(),
        ))
    }
}

/// Helper to build a synthetic binary IPP `Get-Printer-Attributes` response.
struct IppResponseBuilder {
    buf: Vec<u8>,
}

impl IppResponseBuilder {
    fn new_ok(request_id: i32) -> Self {
        let mut buf = Vec::new();
        buf.extend_from_slice(&[0x02, 0x00]); // IPP 2.0
        buf.extend_from_slice(&0x0000u16.to_be_bytes()); // successful-ok
        buf.extend_from_slice(&request_id.to_be_bytes());
        buf.push(0x04); // printer-attributes-tag
        Self { buf }
    }

    fn push_attr(&mut self, tag: u8, name: &str, value: &[u8]) {
        self.buf.push(tag);
        self.buf
            .extend_from_slice(&(name.len() as u16).to_be_bytes());
        self.buf.extend_from_slice(name.as_bytes());
        self.buf
            .extend_from_slice(&(value.len() as u16).to_be_bytes());
        self.buf.extend_from_slice(value);
    }

    fn integer(&mut self, name: &str, val: i32) -> &mut Self {
        self.push_attr(0x21, name, &val.to_be_bytes());
        self
    }

    fn boolean(&mut self, name: &str, val: bool) -> &mut Self {
        self.push_attr(0x22, name, &[u8::from(val)]);
        self
    }

    fn enum_val(&mut self, name: &str, val: i32) -> &mut Self {
        self.push_attr(0x23, name, &val.to_be_bytes());
        self
    }

    fn strings(&mut self, tag: u8, name: &str, values: &[&str]) -> &mut Self {
        for (i, val) in values.iter().enumerate() {
            let attr_name = if i == 0 { name } else { "" };
            self.push_attr(tag, attr_name, val.as_bytes());
        }
        self
    }

    fn integers(&mut self, name: &str, values: &[i32]) -> &mut Self {
        for (i, val) in values.iter().enumerate() {
            let attr_name = if i == 0 { name } else { "" };
            self.push_attr(0x21, attr_name, &val.to_be_bytes());
        }
        self
    }

    fn finish(mut self) -> Vec<u8> {
        self.buf.push(0x03); // end-of-attributes-tag
        self.buf
    }
}

#[test]
fn ipp_encoding_decoding_and_warning_vs_blocking_classification() {
    // 1. Request encoding sanity check
    let req = encode_get_printer_attributes("ipp://192.168.48.255/ipp", 7);
    assert_eq!(&req[0..2], &[0x02, 0x00]); // IPP 2.0
    assert_eq!(&req[2..4], &[0x00, 0x0B]); // Get-Printer-Attributes
    assert_eq!(*req.last().unwrap(), 0x03); // end-of-attributes-tag

    let printer = PrinterConfig::default_c458();
    let runtime = FakePrintRuntime::default();

    // 2. Idle printer with non-blocking low paper & toner warnings + trays + markers
    let mut b = IppResponseBuilder::new_ok(1);
    b.enum_val("printer-state", 3) // idle
        .boolean("printer-is-accepting-jobs", true)
        .integer("queued-job-count", 2)
        .strings(
            0x44,
            "printer-state-reasons",
            &["media-low-warning", "marker-supply-empty-error"],
        )
        .strings(
            0x41,
            "printer-alert-description",
            &["Low Paper Tray1", "Toner Empty Yellow", "Sleep"],
        )
        .strings(
            0x30,
            "printer-input-tray",
            &[
                "type=sheetFeedManual;dimunit=micrometers;maxcapacity=150;level=-2;status=0;name=Bypass Tray;",
                "type=sheetFeedAutoRemovableTray;maxcapacity=500;level=120;status=8;name=Tray 1;",
            ],
        )
        .strings(0x42, "marker-names", &["Cyan Toner", "Yellow Toner"])
        .strings(0x44, "marker-types", &["toner", "toner"])
        .strings(0x42, "marker-colors", &["#00FFFF", "#FFFF00"])
        .integers("marker-levels", &[65, 0])
        .integers("marker-low-levels", &[10, 10])
        .integers("marker-high-levels", &[100, 100]);
    runtime.push_ipp_ok(b.finish());

    let status = query_printer_status(&runtime, &printer, Duration::from_secs(2))
        .expect("query status with warnings");
    assert!(status.reachable);
    assert_eq!(status.state, PrinterState::Idle);
    assert!(status.accepting_jobs);
    assert_eq!(status.queued_job_count, 2);
    assert!(!status.is_blocked(), "warnings must not block printing");
    assert!(status.warnings.iter().any(|w| w.contains("Low Paper Tray1")));
    assert!(status
        .warnings
        .iter()
        .any(|w| w.contains("Toner Empty Yellow")));
    assert!(
        !status.warnings.iter().any(|w| w == "Sleep"),
        "benign Sleep alert should not be a warning"
    );

    assert_eq!(status.input_trays.len(), 2);
    assert_eq!(status.input_trays[0].name, "Bypass Tray");
    assert_eq!(status.input_trays[0].max_capacity, Some(150));
    assert_eq!(status.input_trays[1].name, "Tray 1");
    assert_eq!(status.input_trays[1].level, Some(120));

    assert_eq!(status.markers.len(), 2);
    assert_eq!(status.markers[0].name, "Cyan Toner");
    assert_eq!(status.markers[0].level, Some(65));
    assert_eq!(status.markers[1].name, "Yellow Toner");
    assert_eq!(status.markers[1].level, Some(0));

    // 3. Stopped printer => blocking error
    let mut stopped = IppResponseBuilder::new_ok(2);
    stopped
        .enum_val("printer-state", 5)
        .boolean("printer-is-accepting-jobs", true);
    runtime.push_ipp_ok(stopped.finish());
    let stopped_status = query_printer_status(&runtime, &printer, Duration::from_secs(2))
        .expect("stopped status");
    assert_eq!(stopped_status.state, PrinterState::Stopped);
    assert!(stopped_status.is_blocked());

    // 4. Not accepting jobs => blocking error
    let mut not_accepting = IppResponseBuilder::new_ok(3);
    not_accepting
        .enum_val("printer-state", 3)
        .boolean("printer-is-accepting-jobs", false);
    runtime.push_ipp_ok(not_accepting.finish());
    let na_status = query_printer_status(&runtime, &printer, Duration::from_secs(2))
        .expect("not accepting status");
    assert!(!na_status.accepting_jobs);
    assert!(na_status.is_blocked());

    // 5. Unreachable / timeout => reachable=false, blocking error
    runtime.push_ipp_err("connection timed out");
    let offline_status = query_printer_status(&runtime, &printer, Duration::from_secs(2))
        .expect("unreachable returns status with blocking error");
    assert!(!offline_status.reachable);
    assert_eq!(offline_status.state, PrinterState::Unknown);
    assert!(offline_status.is_blocked());
}

fn write_dummy_pdf(dir: &Path, name: &str, page_count: usize) -> PathBuf {
    let path = dir.join(name);
    let mut content = String::from("%PDF-1.4\n");
    for i in 0..page_count {
        content.push_str(&format!("{i} 0 obj << /Type /Page >> endobj\n"));
    }
    content.push_str("%%EOF\n");
    std::fs::write(&path, content).expect("write dummy pdf");
    path
}

fn idle_ipp_response() -> Vec<u8> {
    let mut b = IppResponseBuilder::new_ok(1);
    b.enum_val("printer-state", 3)
        .boolean("printer-is-accepting-jobs", true)
        .integer("queued-job-count", 0);
    b.finish()
}

#[test]
fn upfront_validation_and_safety_caps_prevent_partial_prints() {
    let dir = TempDir::new().expect("tempdir");
    let pdf1 = write_dummy_pdf(dir.path(), "worksheet.pdf", 4);
    let pdf2 = write_dummy_pdf(dir.path(), "poster.pdf", 2);

    let mut printer = PrinterConfig::default_c458();
    printer.max_copies_per_item = 25;
    printer.max_total_sheets_per_batch = 30;

    let runtime = FakePrintRuntime::default();

    // 1. Missing file on item 2 is classified as skipped upfront before any lp call.
    let plan_with_missing = prepare_batch(
        &runtime,
        &printer,
        &[
            BatchItemInput {
                id: "1".into(),
                label: "Worksheet".into(),
                file_path: pdf1.to_string_lossy().into_owned(),
                settings: PrintSettings::default(),
            },
            BatchItemInput {
                id: "2".into(),
                label: "Missing".into(),
                file_path: dir.path().join("nope.pdf").to_string_lossy().into_owned(),
                settings: PrintSettings::default(),
            },
        ],
        &PrepareBatchOptions {
            skip_preflight: true,
            ..PrepareBatchOptions::default()
        },
    )
    .expect("missing file should be classified as skipped during prepare");
    assert_eq!(plan_with_missing.items.len(), 1);
    assert_eq!(plan_with_missing.skipped_items.len(), 1);
    assert_eq!(plan_with_missing.skipped_items[0].id, "2");
    assert_eq!(
        plan_with_missing.skipped_items[0].kind,
        cubby_print::SkippedItemKind::MissingFile
    );
    assert!(!plan_with_missing.skipped_items[0].file_exists);
    assert!(runtime.submitted_jobs().is_empty());

    // 2. Invalid page range blocks prepare before any lp call.
    let err = prepare_batch(
        &runtime,
        &printer,
        &[BatchItemInput {
            id: "1".into(),
            label: "Worksheet".into(),
            file_path: pdf1.to_string_lossy().into_owned(),
            settings: PrintSettings {
                page_range: Some("5-2".into()),
                ..PrintSettings::default()
            },
        }],
        &PrepareBatchOptions::default(),
    )
    .expect_err("invalid page range should fail prepare");
    assert!(matches!(err, PrintError::InvalidPageRange(_, _)));

    // 3. Per-item copy cap enforced.
    let err = prepare_batch(
        &runtime,
        &printer,
        &[BatchItemInput {
            id: "1".into(),
            label: "Worksheet".into(),
            file_path: pdf1.to_string_lossy().into_owned(),
            settings: PrintSettings {
                copies: 26,
                ..PrintSettings::default()
            },
        }],
        &PrepareBatchOptions::default(),
    )
    .expect_err("copy cap should fail prepare");
    assert!(matches!(err, PrintError::SafetyCapExceeded(_)));

    // 4. Total sheet cap enforced (4 pages duplex = 2 sheets * 10 copies = 20; + 2 pages one-sided * 10 = 20 => 40 > 30).
    let err = prepare_batch(
        &runtime,
        &printer,
        &[
            BatchItemInput {
                id: "1".into(),
                label: "Worksheet".into(),
                file_path: pdf1.to_string_lossy().into_owned(),
                settings: PrintSettings {
                    copies: 10,
                    duplex_mode: DuplexMode::TwoSidedLongEdge,
                    ..PrintSettings::default()
                },
            },
            BatchItemInput {
                id: "2".into(),
                label: "Poster".into(),
                file_path: pdf2.to_string_lossy().into_owned(),
                settings: PrintSettings {
                    copies: 10,
                    duplex_mode: DuplexMode::OneSided,
                    ..PrintSettings::default()
                },
            },
        ],
        &PrepareBatchOptions::default(),
    )
    .expect_err("total sheet cap should fail prepare");
    assert!(matches!(err, PrintError::SafetyCapExceeded(_)));

    // 5. Blocked IPP preflight prevents submit unless explicitly overridden.
    runtime.push_ipp_err("host unreachable");
    let blocked_plan = prepare_batch(
        &runtime,
        &printer,
        &[BatchItemInput {
            id: "1".into(),
            label: "Worksheet".into(),
            file_path: pdf1.to_string_lossy().into_owned(),
            settings: PrintSettings::default(),
        }],
        &PrepareBatchOptions::default(),
    )
    .expect("prepare returns plan with preflight_blocked=true");
    assert!(blocked_plan.preflight_blocked);

    let err = submit_batch(&runtime, &blocked_plan, &SubmitBatchOptions::default())
        .expect_err("submit must refuse blocked preflight by default");
    assert!(matches!(err, PrintError::PreflightBlocked(_)));
    assert!(runtime.submitted_jobs().is_empty());

    // Explicit override allows submission even when preflight is blocked.
    runtime.push_lp_ok("request id is KONICA_MINOLTA_bizhub_C458-99 (1 file(s))\n");
    let report = submit_batch(
        &runtime,
        &blocked_plan,
        &SubmitBatchOptions {
            override_preflight: true,
        },
    )
    .expect("override_preflight submits");
    assert!(!report.halted_on_error);
    assert_eq!(report.outcomes[0].status, BatchItemStatus::Submitted);
    assert_eq!(
        report.outcomes[0].cups_job_id.as_deref(),
        Some("KONICA_MINOLTA_bizhub_C458-99")
    );
}

#[test]
fn mid_batch_halt_marks_remaining_unsent_and_retry_skips_succeeded_items() {
    let dir = TempDir::new().expect("tempdir");
    let pdf1 = write_dummy_pdf(dir.path(), "a.pdf", 2);
    let pdf2 = write_dummy_pdf(dir.path(), "b.pdf", 3);
    let pdf3 = write_dummy_pdf(dir.path(), "c.pdf", 1);

    let mut printer = PrinterConfig::default_c458();
    printer.macos_preset_name = Some("School Auth".to_string());

    let mut xml_bytes = Vec::new();
    plist::to_writer_xml(&mut xml_bytes, &sample_c458_preset_plist_value()).expect("xml");

    let mut runtime = FakePrintRuntime::default();
    runtime
        .preset_plists
        .insert(printer.cups_queue.clone(), xml_bytes);
    runtime.push_ipp_ok(idle_ipp_response());

    let plan = prepare_batch(
        &runtime,
        &printer,
        &[
            BatchItemInput {
                id: "item-1".into(),
                label: "Doc A".into(),
                file_path: pdf1.to_string_lossy().into_owned(),
                settings: PrintSettings {
                    paper_size: PaperSize::A3,
                    color_mode: ColorMode::Color,
                    ..PrintSettings::default()
                },
            },
            BatchItemInput {
                id: "item-2".into(),
                label: "Doc B".into(),
                file_path: pdf2.to_string_lossy().into_owned(),
                settings: PrintSettings {
                    copies: 5,
                    ..PrintSettings::default()
                },
            },
            BatchItemInput {
                id: "item-3".into(),
                label: "Doc C".into(),
                file_path: pdf3.to_string_lossy().into_owned(),
                settings: PrintSettings::default(),
            },
        ],
        &PrepareBatchOptions::default(),
    )
    .expect("prepare batch");

    assert!(!plan.preflight_blocked);
    assert_eq!(plan.items.len(), 3);
    // 2*1 + 3*5 + 1*1 = 18 sheets
    assert_eq!(plan.total_estimated_sheets, 18);

    // Item 1 succeeds, Item 2 fails -> Item 3 must NOT be sent.
    runtime.push_lp_ok("request id is KONICA_MINOLTA_bizhub_C458-101 (1 file(s))\n");
    runtime.push_lp_err("CUPS connection lost");

    let first_report = submit_batch(&runtime, &plan, &SubmitBatchOptions::default())
        .expect("submit returns report on mid-batch failure");
    assert!(first_report.halted_on_error);
    assert_eq!(first_report.outcomes.len(), 3);
    assert_eq!(first_report.outcomes[0].status, BatchItemStatus::Submitted);
    assert_eq!(
        first_report.outcomes[0].cups_job_id.as_deref(),
        Some("KONICA_MINOLTA_bizhub_C458-101")
    );
    assert_eq!(first_report.outcomes[1].status, BatchItemStatus::Failed);
    assert!(first_report.outcomes[1]
        .error
        .as_deref()
        .unwrap_or("")
        .contains("CUPS connection lost"));
    assert_eq!(first_report.outcomes[2].status, BatchItemStatus::Unsent);
    assert_eq!(runtime.submitted_jobs().len(), 2);

    // Verify preset auth was passed AND per-item A3/Color overrode preset layout.
    let first_args = &runtime.submitted_jobs()[0].1;
    assert!(first_args.iter().any(|a| a == "KMAuthentication=true"));
    assert!(first_args.iter().any(|a| a == "PageSize=A3JIS"));
    assert!(first_args.iter().any(|a| a == "SelectColor=Color"));

    // Build retry plan -> only item-2 and item-3.
    let retry = first_report
        .retry_plan(&plan)
        .expect("retry plan should exist");
    let retry_ids: Vec<&str> = retry.items.iter().map(|i| i.id.as_str()).collect();
    assert_eq!(retry_ids, vec!["item-2", "item-3"]);
    assert_eq!(retry.total_estimated_sheets, 16);

    // Retry remaining succeeds without duplicating item-1.
    runtime.push_lp_ok("request id is KONICA_MINOLTA_bizhub_C458-102 (1 file(s))\n");
    runtime.push_lp_ok("request id is KONICA_MINOLTA_bizhub_C458-103 (1 file(s))\n");

    let retry_report =
        submit_batch(&runtime, &retry, &SubmitBatchOptions::default()).expect("retry submit");
    assert!(!retry_report.halted_on_error);
    assert_eq!(retry_report.outcomes.len(), 2);
    assert_eq!(retry_report.outcomes[0].status, BatchItemStatus::Submitted);
    assert_eq!(
        retry_report.outcomes[0].cups_job_id.as_deref(),
        Some("KONICA_MINOLTA_bizhub_C458-102")
    );
    assert_eq!(retry_report.outcomes[1].status, BatchItemStatus::Submitted);
    assert_eq!(
        retry_report.outcomes[1].cups_job_id.as_deref(),
        Some("KONICA_MINOLTA_bizhub_C458-103")
    );
    assert!(retry_report.retry_plan(&retry).is_none());
    assert_eq!(runtime.submitted_jobs().len(), 4);
}

#[test]
fn review_regressions_queue_validation_ipp_uri_page_ranges_warnings_and_compressed_pdfs() {
    use cubby_print::{
        classify_printer_status, count_selected_pages, estimate_file_page_count_opt,
        list_macos_presets, validate_cups_queue, validate_ipp_uri, DecodedIppAttributes,
        PageRangeSegment,
    };

    // S1: validate_cups_queue enforced across queue validation, config save, preset lookup, prepare/submit
    for bad_queue in [
        "",
        "../Preferences",
        "foo/bar",
        "foo\\bar",
        "-leading-dash",
        ".leading-dot",
        "bad..queue",
        "has space",
        "has#hash",
        "has\nnewline",
    ] {
        assert!(
            validate_cups_queue(bad_queue).is_err(),
            "queue {bad_queue:?} must be rejected"
        );
    }
    assert!(validate_cups_queue("KONICA_MINOLTA_bizhub_C458").is_ok());

    let dir = TempDir::new().expect("tempdir");
    let store = LocalPrinterConfigStore::new(dir.path().join("printers.json"));
    let mut bad_printer = PrinterConfig::default_c458();
    bad_printer.cups_queue = "../../evil".to_string();
    assert!(matches!(
        store.save(&[bad_printer.clone()]),
        Err(PrintError::InvalidConfig(_))
    ));

    let runtime = FakePrintRuntime::default();
    assert!(matches!(
        list_macos_presets(&runtime, "../evil"),
        Err(PrintError::InvalidConfig(_))
    ));
    assert!(matches!(
        prepare_batch(&runtime, &bad_printer, &[], &PrepareBatchOptions::default()),
        Err(PrintError::InvalidConfig(_))
    ));

    // S2: validate_ipp_uri enforced on config save
    assert!(validate_ipp_uri("http://192.168.48.255:631/ipp").is_ok());
    assert!(validate_ipp_uri("http://192.168.1.1:631/ipp\r\nHost: evil").is_err());
    let mut bad_ipp_printer = PrinterConfig::default_c458();
    bad_ipp_printer.ipp_uri = Some("http://192.168.1.1:631/ipp\r\nInjected: 1".into());
    assert!(matches!(
        store.save(&[bad_ipp_printer]),
        Err(PrintError::InvalidConfig(_))
    ));

    // S4: O(k log k) interval merging + safe saturating PageRangeSegment::page_count
    assert_eq!(PageRangeSegment { start: 5, end: 2 }.page_count(), 0);
    assert_eq!(
        PageRangeSegment {
            start: 1,
            end: u32::MAX
        }
        .page_count(),
        u32::MAX
    );
    let huge = validate_page_range("1-999999999").expect("valid huge range");
    assert_eq!(count_selected_pages(&huge, None), 999_999_999);
    let overlapping = validate_page_range("1-3, 2-5, 6-8, 10").expect("overlapping");
    assert_eq!(count_selected_pages(&overlapping, None), 9);
    assert_eq!(count_selected_pages(&overlapping, Some(6)), 6);

    // F6: non-benign state_reasons preserved even when alert_descriptions is non-empty
    let decoded = DecodedIppAttributes {
        status_code: 0,
        state: PrinterState::Idle,
        state_reasons: vec![
            "media-low-warning".into(),
            "other-report".into(),
            "none".into(),
        ],
        alert_descriptions: vec!["Toner Low Cyan".into()],
        accepting_jobs: true,
        queued_job_count: 0,
        input_trays: vec![],
        markers: vec![],
    };
    let status = classify_printer_status("C458", None, decoded);
    assert!(status.warnings.iter().any(|w| w == "Toner Low Cyan"));
    assert!(status.warnings.iter().any(|w| w == "media-low-warning"));
    assert!(!status.warnings.iter().any(|w| w == "other-report"));

    // F9: compressed-object-stream PDF with /Count fallback and unknown-page-count non-clamping
    let count_pdf = dir.path().join("with-count.pdf");
    std::fs::write(&count_pdf, b"%PDF-1.5\n1 0 obj << /Type /Pages /Count 12 >> endobj\n%%EOF")
        .unwrap();
    assert_eq!(estimate_file_page_count_opt(&count_pdf), Some(12));

    let compressed_pdf = dir.path().join("compressed.pdf");
    std::fs::write(&compressed_pdf, b"%PDF-1.5\n1 0 obj << /Type /ObjStm >> endobj\n%%EOF")
        .unwrap();
    assert_eq!(estimate_file_page_count_opt(&compressed_pdf), None);

    let printer = PrinterConfig::default_c458();
    let plan = prepare_batch(
        &runtime,
        &printer,
        &[BatchItemInput {
            id: "c1".into(),
            label: "Compressed".into(),
            file_path: compressed_pdf.to_string_lossy().into_owned(),
            settings: PrintSettings {
                page_range: Some("1-20".into()),
                ..PrintSettings::default()
            },
        }],
        &PrepareBatchOptions {
            skip_preflight: true,
            ..PrepareBatchOptions::default()
        },
    )
    .expect("prepare compressed pdf with range");
    assert_eq!(plan.items[0].estimated_pages, 20);
    assert_eq!(plan.items[0].estimated_sheets, 20);
}
