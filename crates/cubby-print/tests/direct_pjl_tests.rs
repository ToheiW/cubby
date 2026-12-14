use cubby_print::{
    build_pjl_pdf_job_stream, evaluate_direct_preflight, extract_host_from_ipp_uri,
    inspect_km_pjl_auth, parse_km_pjl_auth_from_filter_output, query_direct_printer_status,
    submit_raw_tcp_job, ColorMode, DirectPrintTransport, DirectPrinterConfig, DriverDialect,
    DuplexMode, KmPjlAuthBlock, KmPjlAuthStatus, PaperSize, PaperSource, PrintError, PrintSettings,
    PrinterConfig, PrinterState, PrinterStatus, ProvisionedMobilePrinter, ScalingMode,
    TcpDirectPrintTransport, DEFAULT_DIRECT_TCP_TIMEOUT, DEFAULT_IPP_TIMEOUT, DEFAULT_RAW_TCP_PORT,
    PJL_UEL,
};
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::Mutex;
use std::thread;
use std::time::Duration;

const MINIMAL_PDF: &[u8] = b"%PDF-1.4\n1 0 obj\n<< /Type /Catalog >>\nendobj\n%%EOF\n";

fn c458_direct_printer() -> DirectPrinterConfig {
    DirectPrinterConfig {
        id: "school-c458".to_string(),
        name: "KONICA MINOLTA bizhub C458".to_string(),
        host: "192.168.48.255".to_string(),
        raw_port: DEFAULT_RAW_TCP_PORT,
        ipp_uri: Some("http://192.168.48.255:631/ipp".to_string()),
        driver_dialect: DriverDialect::KonicaMinoltaC458,
        is_default: true,
        max_copies_per_item: 50,
        max_total_sheets_per_batch: 200,
        requires_km_auth: true,
    }
}

fn generic_direct_printer() -> DirectPrinterConfig {
    DirectPrinterConfig {
        id: "office-laser".to_string(),
        name: "Office Laser".to_string(),
        host: "192.168.1.50".to_string(),
        raw_port: DEFAULT_RAW_TCP_PORT,
        ipp_uri: Some("http://192.168.1.50:631/ipp/print".to_string()),
        driver_dialect: DriverDialect::GenericCups,
        is_default: false,
        max_copies_per_item: 50,
        max_total_sheets_per_batch: 200,
        requires_km_auth: false,
    }
}

fn valid_km_auth_block() -> KmPjlAuthBlock {
    KmPjlAuthBlock::from_lines([
        "@PJL SET KMDRIVER = ON",
        "@PJL SET STRINGCODESET = UTF8",
        "@PJL SET KMCOETYPE = 2",
        "@PJL SET USERNAME = \"teacher\"",
        "@PJL SET BOXHOLDTYPE = PRIVATE",
        "@PJL SET KMUSERNAME = \"teacher01\"",
        "@PJL SET KMUSERKEY2 = \"TOP_SECRET_KM_KEY_99\"",
    ])
    .expect("valid KM auth block")
}

struct FakeTransport {
    sent_tcp: Mutex<Vec<(String, u16, Vec<u8>)>>,
    tcp_error: Option<String>,
    ipp_response: Result<Vec<u8>, String>,
}

impl FakeTransport {
    fn ok_with_ipp(ipp_bytes: Vec<u8>) -> Self {
        Self {
            sent_tcp: Mutex::new(Vec::new()),
            tcp_error: None,
            ipp_response: Ok(ipp_bytes),
        }
    }
}

impl DirectPrintTransport for FakeTransport {
    fn send_raw_tcp(
        &self,
        host: &str,
        port: u16,
        payload: &[u8],
        _timeout: Duration,
    ) -> Result<(), PrintError> {
        if let Some(ref msg) = self.tcp_error {
            return Err(PrintError::Io(std::io::Error::new(
                std::io::ErrorKind::ConnectionRefused,
                msg.clone(),
            )));
        }
        self.sent_tcp
            .lock()
            .unwrap()
            .push((host.to_string(), port, payload.to_vec()));
        Ok(())
    }

    fn send_ipp_http(
        &self,
        _ipp_uri: &str,
        _body: &[u8],
        _timeout: Duration,
    ) -> Result<Vec<u8>, PrintError> {
        match &self.ipp_response {
            Ok(bytes) => Ok(bytes.clone()),
            Err(msg) => Err(PrintError::Ipp(msg.clone())),
        }
    }
}

/// Builds a synthetic IPP 2.0 `Get-Printer-Attributes` response binary payload.
fn build_ipp_response(
    status_code: u16,
    state: i32,
    accepting_jobs: bool,
    reasons: &[&str],
    alerts: &[&str],
) -> Vec<u8> {
    let mut buf = Vec::new();
    buf.extend_from_slice(&[0x02, 0x00]); // IPP 2.0
    buf.extend_from_slice(&status_code.to_be_bytes());
    buf.extend_from_slice(&1i32.to_be_bytes()); // request-id
    buf.push(0x04); // printer-attributes-tag

    // printer-state (enum 0x23)
    push_ipp_attr(&mut buf, 0x23, "printer-state", &state.to_be_bytes());
    // printer-is-accepting-jobs (bool 0x22)
    push_ipp_attr(
        &mut buf,
        0x22,
        "printer-is-accepting-jobs",
        &[u8::from(accepting_jobs)],
    );
    // queued-job-count (int 0x21)
    push_ipp_attr(&mut buf, 0x21, "queued-job-count", &2i32.to_be_bytes());

    for (idx, r) in reasons.iter().enumerate() {
        let name = if idx == 0 {
            "printer-state-reasons"
        } else {
            ""
        };
        push_ipp_attr(&mut buf, 0x44, name, r.as_bytes());
    }
    for (idx, a) in alerts.iter().enumerate() {
        let name = if idx == 0 {
            "printer-alert-description"
        } else {
            ""
        };
        push_ipp_attr(&mut buf, 0x41, name, a.as_bytes());
    }

    // marker-names / levels
    push_ipp_attr(&mut buf, 0x42, "marker-names", b"Black Toner");
    push_ipp_attr(&mut buf, 0x21, "marker-levels", &85i32.to_be_bytes());
    // tray
    push_ipp_attr(
        &mut buf,
        0x30,
        "printer-input-tray",
        b"name=Tray 1;level=50;maxcapacity=500;status=0",
    );

    buf.push(0x03); // end-of-attributes
    buf
}

fn push_ipp_attr(buf: &mut Vec<u8>, tag: u8, name: &str, value: &[u8]) {
    buf.push(tag);
    buf.extend_from_slice(&(name.len() as u16).to_be_bytes());
    buf.extend_from_slice(name.as_bytes());
    buf.extend_from_slice(&(value.len() as u16).to_be_bytes());
    buf.extend_from_slice(value);
}

#[test]
fn provisioned_mobile_printer_serializes_camel_case_with_default_raw_port() {
    let json_in = r#"{
        "id": "school-c458",
        "name": "KONICA MINOLTA bizhub C458",
        "host": "192.168.48.255",
        "ippUri": "http://192.168.48.255:631/ipp",
        "driverDialect": "konicaMinoltaC458",
        "isDefault": true,
        "requiresKmAuth": true
    }"#;

    let printer: ProvisionedMobilePrinter = serde_json::from_str(json_in).expect("deserialize");
    assert_eq!(printer.raw_port, 9100);
    assert_eq!(printer.max_copies_per_item, 100);
    assert_eq!(printer.max_total_sheets_per_batch, 500);
    assert!(printer.needs_km_auth());
    assert_eq!(
        extract_host_from_ipp_uri("http://192.168.48.255:631/ipp").as_deref(),
        Some("192.168.48.255")
    );

    let serialized = serde_json::to_value(&printer).expect("serialize");
    assert_eq!(serialized["rawPort"], 9100);
    assert_eq!(serialized["driverDialect"], "konicaMinoltaC458");
    assert_eq!(serialized["requiresKmAuth"], true);
}

#[test]
fn km_pjl_auth_block_redacts_secrets_and_rejects_injection_or_layout_keys() {
    let block = valid_km_auth_block();
    let debug_str = format!("{block:?}");
    assert!(
        !debug_str.contains("TOP_SECRET_KM_KEY_99"),
        "Debug output leaked secret: {debug_str}"
    );
    assert!(debug_str.contains("[REDACTED]"));
    assert!(debug_str.contains("teacher01"));

    // Reject embedded CRLF / ESC injection.
    assert!(KmPjlAuthBlock::from_lines([
        "@PJL SET KMUSERNAME = \"u\"\r\n@PJL ENTER LANGUAGE = POSTSCRIPT"
    ])
    .is_err());
    assert!(KmPjlAuthBlock::from_lines(["\x1b%-12345X@PJL SET KMDRIVER = ON"]).is_err());

    // Reject layout directives in auth block.
    assert!(KmPjlAuthBlock::from_lines(["@PJL SET COPIES = 99"]).is_err());
    assert!(KmPjlAuthBlock::from_lines(["@PJL SET DUPLEX = ON"]).is_err());
    assert!(KmPjlAuthBlock::from_lines(["@PJL SET JOBNAME = \"foo\""]).is_err());
}

#[test]
fn inspect_km_pjl_auth_fails_loudly_on_missing_header_only_or_incomplete_auth() {
    let km = c458_direct_printer();
    let generic = generic_direct_printer();

    assert_eq!(
        inspect_km_pjl_auth(&generic, None).status,
        KmPjlAuthStatus::NotRequired
    );

    // Missing auth on KM printer -> hard block.
    let missing = inspect_km_pjl_auth(&km, None);
    assert_eq!(missing.status, KmPjlAuthStatus::MissingAuth);
    assert!(missing.is_hard_block());

    // Empty block -> hard block.
    let empty = inspect_km_pjl_auth(&km, Some(&KmPjlAuthBlock::empty()));
    assert_eq!(empty.status, KmPjlAuthStatus::MissingAuth);
    assert!(empty.is_hard_block());

    // Header-only block (no credentials) -> hard block.
    let header_only = KmPjlAuthBlock::from_lines([
        "@PJL SET KMDRIVER = ON",
        "@PJL SET STRINGCODESET = UTF8",
        "@PJL SET KMCOETYPE = 2",
        "@PJL SET USERNAME = \"teacher\"",
    ])
    .unwrap();
    let header_res = inspect_km_pjl_auth(&km, Some(&header_only));
    assert_eq!(header_res.status, KmPjlAuthStatus::MissingAuth);
    assert!(header_res.is_hard_block());

    // Private auth missing KMUSERKEY2 -> hard block.
    let no_key = KmPjlAuthBlock::from_lines([
        "@PJL SET BOXHOLDTYPE = PRIVATE",
        "@PJL SET KMUSERNAME = \"teacher01\"",
    ])
    .unwrap();
    let no_key_res = inspect_km_pjl_auth(&km, Some(&no_key));
    assert_eq!(no_key_res.status, KmPjlAuthStatus::IncompleteCredentials);
    assert!(no_key_res.is_hard_block());

    // Private auth with empty KMUSERKEY2 -> hard block.
    let empty_key = KmPjlAuthBlock::from_lines([
        "@PJL SET BOXHOLDTYPE = PRIVATE",
        "@PJL SET KMUSERNAME = \"teacher01\"",
        "@PJL SET KMUSERKEY2 = \"\"",
    ])
    .unwrap();
    let empty_key_res = inspect_km_pjl_auth(&km, Some(&empty_key));
    assert_eq!(empty_key_res.status, KmPjlAuthStatus::IncompleteCredentials);
    assert!(empty_key_res.is_hard_block());

    // Valid complete private auth -> Ready.
    let valid = inspect_km_pjl_auth(&km, Some(&valid_km_auth_block()));
    assert_eq!(valid.status, KmPjlAuthStatus::Ready);
    assert!(valid.is_ready());
    assert!(valid.has_user_auth);
}

#[test]
fn build_pjl_pdf_job_stream_emits_exact_framing_auth_and_layout_directives() {
    let km = c458_direct_printer();
    let auth = valid_km_auth_block();
    let settings = PrintSettings {
        paper_size: PaperSize::A3,
        paper_source: PaperSource::BypassTray,
        copies: 5,
        color_mode: ColorMode::Grayscale,
        duplex_mode: DuplexMode::TwoSidedShortEdge,
        page_range: Some("1-2".to_string()),
        scaling_mode: ScalingMode::ActualSize,
        collate: true,
    };

    let stream = build_pjl_pdf_job_stream(
        &km,
        &settings,
        "Weather \"Worksheet\"\r\nMonday",
        Some(&auth),
        MINIMAL_PDF,
    )
    .expect("build stream");

    assert!(stream.starts_with(PJL_UEL));
    assert!(stream.ends_with(PJL_UEL));

    let text = String::from_utf8_lossy(&stream);
    assert!(text.contains("@PJL JOB NAME=\"Weather WorksheetMonday\"\r\n"));
    assert!(text.contains("@PJL SET BOXHOLDTYPE = PRIVATE\r\n"));
    assert!(text.contains("@PJL SET KMUSERNAME = \"teacher01\"\r\n"));
    assert!(text.contains("@PJL SET KMUSERKEY2 = \"TOP_SECRET_KM_KEY_99\"\r\n"));
    assert!(text.contains("@PJL SET QTY = 5\r\n"));
    assert!(!text.contains("@PJL SET COPIES"));
    assert!(text.contains("@PJL SET PAPER = A3\r\n"));
    assert!(text.contains("@PJL SET MEDIASOURCE = MANUALFEED\r\n"));
    assert!(text.contains("@PJL SET MANUALFEED = ON\r\n"));
    assert!(text.contains("@PJL SET PLANESINUSE = 1\r\n"));
    assert!(text.contains("@PJL SET RENDERMODE = GRAYSCALE\r\n"));
    assert!(text.contains("@PJL SET DUPLEX = ON\r\n"));
    assert!(text.contains("@PJL SET BINDING = SHORTEDGE\r\n"));
    assert!(text.contains("@PJL SET JOBOFFSET = ON\r\n"));
    assert!(text.contains("@PJL ENTER LANGUAGE = PDF\r\n%PDF-1.4"));
    assert!(text.contains("\r\n\x1b%-12345X@PJL EOJ\r\n\x1b%-12345X"));

    // Uncollated jobs emit COPIES only (never QTY) and disable JOBOFFSET.
    let uncollated_settings = PrintSettings {
        collate: false,
        ..settings.clone()
    };
    let uncollated_stream =
        build_pjl_pdf_job_stream(&km, &uncollated_settings, "Uncollated", Some(&auth), MINIMAL_PDF)
            .expect("build uncollated stream");
    let uncollated_text = String::from_utf8_lossy(&uncollated_stream);
    assert!(uncollated_text.contains("@PJL SET COPIES = 5\r\n"));
    assert!(!uncollated_text.contains("@PJL SET QTY"));
    assert!(uncollated_text.contains("@PJL SET JOBOFFSET = OFF\r\n"));

    // Unauthenticated KM build MUST fail loudly.
    let err = build_pjl_pdf_job_stream(&km, &settings, "Test", None, MINIMAL_PDF).unwrap_err();
    assert!(matches!(err, PrintError::PresetAuthInvalid { .. }));

    // Non-PDF bytes MUST fail loudly.
    let err =
        build_pjl_pdf_job_stream(&km, &settings, "Test", Some(&auth), b"not a pdf").unwrap_err();
    assert!(matches!(err, PrintError::InvalidConfig(_)));
}

#[test]
fn submit_raw_tcp_job_and_query_direct_printer_status_with_fake_transport() {
    let km = c458_direct_printer();
    let auth = valid_km_auth_block();
    let ipp_bytes = build_ipp_response(
        0x0000,
        3, // idle
        true,
        &["media-low-warning", "toner-low-warning"],
        &["Toner Filter Full"],
    );
    let transport = FakeTransport::ok_with_ipp(ipp_bytes);

    let status = query_direct_printer_status(&transport, &km, DEFAULT_IPP_TIMEOUT)
        .expect("query status");
    assert!(status.reachable);
    assert_eq!(status.state, PrinterState::Idle);
    assert!(status.accepting_jobs);
    assert!(!status.is_blocked());
    assert!(status.warnings.iter().any(|w| w.contains("Toner Filter Full")));
    assert!(status.warnings.iter().any(|w| w.contains("media-low-warning")));
    assert_eq!(status.markers.len(), 1);
    assert_eq!(status.input_trays.len(), 1);

    let submission = submit_raw_tcp_job(
        &transport,
        &km,
        &PrintSettings::default(),
        "Phonics Cards",
        Some(&auth),
        MINIMAL_PDF,
        DEFAULT_DIRECT_TCP_TIMEOUT,
    )
    .expect("submit tcp job");
    assert!(submission.job_id.starts_with("tcp9100-"));
    assert!(submission.bytes_sent > MINIMAL_PDF.len());

    let sent = transport.sent_tcp.lock().unwrap();
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].0, "192.168.48.255");
    assert_eq!(sent[0].1, 9100);
}

#[test]
fn evaluate_direct_preflight_enforces_hard_blocks_vs_overrideable_vs_warnings() {
    let km = c458_direct_printer();
    let auth = valid_km_auth_block();

    // 1. Missing KM auth is a HARD BLOCK (cannot be overridden even with force=true).
    let no_auth = evaluate_direct_preflight(
        &km,
        None,
        None,
        &[("Sheet.pdf".into(), PrintSettings::default(), 2)],
    );
    assert!(!no_auth.can_submit(false));
    assert!(!no_auth.can_submit(true));
    assert!(!no_auth.hard_blocks.is_empty());

    // 2. Safety cap exceeded is a HARD BLOCK (cannot be overridden even with force=true).
    let mut big = PrintSettings::default();
    big.copies = 60; // > max_copies_per_item (50)
    let over_cap = evaluate_direct_preflight(&km, Some(&auth), None, &[("Big.pdf".into(), big, 60)]);
    assert!(!over_cap.can_submit(false));
    assert!(!over_cap.can_submit(true));

    // 3. Invalid page range is a HARD BLOCK (cannot be overridden even with force=true).
    let mut bad_range = PrintSettings::default();
    bad_range.page_range = Some("5-2".to_string());
    let range_res =
        evaluate_direct_preflight(&km, Some(&auth), None, &[("Bad.pdf".into(), bad_range, 2)]);
    assert!(!range_res.can_submit(false));
    assert!(!range_res.can_submit(true));

    // 4. Unreachable / stopped printer is overrideable ONLY with force=true.
    let stopped_status = PrinterStatus {
        printer_name: km.name.clone(),
        ipp_uri: km.ipp_uri.clone(),
        reachable: true,
        state: PrinterState::Stopped,
        state_reasons: vec!["media-empty-error".into()],
        alert_descriptions: vec![],
        accepting_jobs: false,
        queued_job_count: 0,
        input_trays: vec![],
        markers: vec![],
        blocking_errors: vec![
            "Printer is stopped".into(),
            "Printer is not accepting jobs".into(),
        ],
        warnings: vec!["Low toner".into()],
    };
    let stopped_res = evaluate_direct_preflight(
        &km,
        Some(&auth),
        Some(&stopped_status),
        &[("Ok.pdf".into(), PrintSettings::default(), 2)],
    );
    assert!(stopped_res.hard_blocks.is_empty());
    assert!(!stopped_res.can_submit(false));
    assert!(stopped_res.can_submit(true));
    assert_eq!(stopped_res.warnings, vec!["Low toner"]);

    // 5. Warnings only -> allowed without force.
    let warn_status = PrinterStatus {
        printer_name: km.name.clone(),
        ipp_uri: km.ipp_uri.clone(),
        reachable: true,
        state: PrinterState::Idle,
        state_reasons: vec!["toner-low-warning".into()],
        alert_descriptions: vec!["Toner Filter Full".into()],
        accepting_jobs: true,
        queued_job_count: 0,
        input_trays: vec![],
        markers: vec![],
        blocking_errors: vec![],
        warnings: vec!["Toner Filter Full".into(), "toner-low-warning".into()],
    };
    let warn_res = evaluate_direct_preflight(
        &km,
        Some(&auth),
        Some(&warn_status),
        &[("Ok.pdf".into(), PrintSettings::default(), 2)],
    );
    assert!(warn_res.can_submit(false));
    assert_eq!(warn_res.warnings.len(), 2);
}

#[test]
fn tcp_direct_print_transport_round_trips_raw_9100_and_ipp_over_loopback() {
    // 1. Raw TCP 9100 loopback test
    let raw_listener = TcpListener::bind("127.0.0.1:0").expect("bind raw");
    let raw_port = raw_listener.local_addr().unwrap().port();
    let raw_handle = thread::spawn(move || {
        let (mut stream, _) = raw_listener.accept().unwrap();
        let mut received = Vec::new();
        stream.read_to_end(&mut received).unwrap();
        received
    });

    let mut printer = generic_direct_printer();
    printer.host = "127.0.0.1".to_string();
    printer.raw_port = raw_port;

    let transport = TcpDirectPrintTransport::new();
    let sub = match submit_raw_tcp_job(
        &transport,
        &printer,
        &PrintSettings::default(),
        "Loopback Test",
        None,
        MINIMAL_PDF,
        Duration::from_secs(3),
    ) {
        Ok(sub) => sub,
        Err(PrintError::Io(ref err)) if err.kind() == std::io::ErrorKind::PermissionDenied => {
            // Sandboxed test environments disallow loopback TCP connects.
            return;
        }
        Err(err) => panic!("loopback raw submit: {err:?}"),
    };

    let received = raw_handle.join().unwrap();
    assert_eq!(received.len(), sub.bytes_sent);
    assert!(received.starts_with(PJL_UEL));
    assert!(received.ends_with(PJL_UEL));

    // 2. IPP HTTP-over-TCP loopback test
    let ipp_listener = TcpListener::bind("127.0.0.1:0").expect("bind ipp");
    let ipp_port = ipp_listener.local_addr().unwrap().port();
    let ipp_payload = build_ipp_response(0x0000, 3, true, &[], &["Low Paper"]);
    let ipp_payload_clone = ipp_payload.clone();
    let ipp_handle = thread::spawn(move || {
        let (mut stream, _) = ipp_listener.accept().unwrap();
        let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
        let mut req = Vec::new();
        let mut chunk = [0u8; 4096];
        let mut expected_total: Option<usize> = None;
        loop {
            match stream.read(&mut chunk) {
                Ok(0) => break,
                Ok(n) => {
                    req.extend_from_slice(&chunk[..n]);
                    if expected_total.is_none() {
                        if let Some(pos) = req.windows(4).position(|w| w == b"\r\n\r\n") {
                            let headers = String::from_utf8_lossy(&req[..pos]);
                            let content_len = headers
                                .lines()
                                .find_map(|l| {
                                    let (k, v) = l.split_once(':')?;
                                    if k.eq_ignore_ascii_case("content-length") {
                                        v.trim().parse::<usize>().ok()
                                    } else {
                                        None
                                    }
                                })
                                .unwrap_or(0);
                            expected_total = Some(pos + 4 + content_len);
                        }
                    }
                    if let Some(total) = expected_total {
                        if req.len() >= total {
                            break;
                        }
                    }
                }
                Err(_) => break,
            }
        }
        let resp_head = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/ipp\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            ipp_payload_clone.len()
        );
        stream.write_all(resp_head.as_bytes()).unwrap();
        stream.write_all(&ipp_payload_clone).unwrap();
        stream.flush().unwrap();
        let _ = stream.shutdown(std::net::Shutdown::Write);
    });

    printer.ipp_uri = Some(format!("http://127.0.0.1:{ipp_port}/ipp"));
    let status = query_direct_printer_status(&transport, &printer, Duration::from_secs(3))
        .expect("loopback ipp status");
    ipp_handle.join().unwrap();

    assert!(status.reachable);
    assert_eq!(status.state, PrinterState::Idle);
    assert_eq!(status.warnings, vec!["Low Paper"]);
}

#[test]
fn parse_km_pjl_auth_from_filter_output_strips_layout_and_stops_at_enter_language() {
    let sample = concat!(
        "\x1b%-12345X@PJL JOB\r\n",
        "@PJL SET KMDRIVER = ON\r\n",
        "@PJL SET STRINGCODESET = UTF8\r\n",
        "@PJL SET KMCOETYPE = 2 \r\n",
        "@PJL SET JOBNAME = \"CubbyAuthProbe\"\r\n",
        "@PJL SET USERNAME = \"teacher\"\r\n",
        "@PJL SET BOXHOLDTYPE = PRIVATE\r\n",
        "@PJL SET KMUSERNAME = \"teacher01\"\r\n",
        "@PJL SET KMUSERKEY2 = \"ENC_KEY_XYZ\"\r\n",
        "@PJL SET PLANESINUSE = 3\r\n",
        "@PJL ENTER LANGUAGE = POSTSCRIPT\r\n",
        "@PJL SET KMUSERKEY2 = \"SHOULD_BE_IGNORED\"\r\n",
    );

    let block = parse_km_pjl_auth_from_filter_output(sample.as_bytes()).expect("parse");
    let keys = block.detected_keys();
    assert!(keys.contains(&"KMDRIVER".to_string()));
    assert!(keys.contains(&"BOXHOLDTYPE".to_string()));
    assert!(keys.contains(&"KMUSERNAME".to_string()));
    assert!(keys.contains(&"KMUSERKEY2".to_string()));
    assert!(!keys.contains(&"JOBNAME".to_string()));
    assert!(!keys.contains(&"PLANESINUSE".to_string()));
    assert!(!block
        .lines()
        .iter()
        .any(|l| l.contains("SHOULD_BE_IGNORED")));
}

#[cfg(target_os = "macos")]
mod macos_extraction_tests {
    use super::*;
    use cubby_print::{
        extract_km_pjl_auth_from_macos_preset, MacOsPrintRuntime, OfficeConvertRequest,
        OfficeConverterTool, PrintRuntime, KM_FILTER_PATH,
    };
    use std::path::{Path, PathBuf};

    struct FakeFilterRuntime {
        plist_bytes: Option<Vec<u8>>,
        filter_stdout: Vec<u8>,
    }

    impl PrintRuntime for FakeFilterRuntime {
        fn submit_cups_job(
            &self,
            _queue: &str,
            _args: &[String],
            _file_path: &Path,
        ) -> Result<String, PrintError> {
            unreachable!("extract_km_pjl_auth_from_macos_preset must never call lp")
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
            unreachable!()
        }

        fn read_preset_plist(&self, _cups_queue: &str) -> Result<Option<Vec<u8>>, PrintError> {
            Ok(self.plist_bytes.clone())
        }

        fn probe_office_converter(&self, _tool: OfficeConverterTool) -> Option<PathBuf> {
            None
        }

        fn run_office_converter(&self, _request: &OfficeConvertRequest) -> Result<(), PrintError> {
            unreachable!()
        }

        fn run_km_pjl_filter(
            &self,
            _cups_queue: &str,
            _options: &[(String, String)],
            _login_name: Option<&str>,
        ) -> Result<Vec<u8>, PrintError> {
            Ok(self.filter_stdout.clone())
        }
    }

    fn sample_valid_preset_plist() -> Vec<u8> {
        let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>com.apple.print.customPresetsList</key>
  <array>
    <dict>
      <key>PresetName</key>
      <string>School C458 Auth</string>
      <key>com.apple.print.preset.settings</key>
      <dict>
        <key>KMAuthentication</key>
        <true/>
        <key>UserType</key>
        <string>Private</string>
        <key>UserName</key>
        <string>encoded_user</string>
        <key>UserKey</key>
        <string>encoded_key</string>
        <key>OutputMethod</key>
        <string>AuthPrint</string>
      </dict>
    </dict>
  </array>
</dict>
</plist>"#;
        xml.as_bytes().to_vec()
    }

    #[test]
    fn extract_km_pjl_auth_from_macos_preset_validates_and_extracts_via_runtime() {
        let mut printer = PrinterConfig::default_c458();
        printer.macos_preset_name = Some("School C458 Auth".to_string());

        let runtime = FakeFilterRuntime {
            plist_bytes: Some(sample_valid_preset_plist()),
            filter_stdout: concat!(
                "\x1b%-12345X@PJL JOB\n",
                "@PJL SET KMDRIVER = ON\n",
                "@PJL SET STRINGCODESET = UTF8\n",
                "@PJL SET KMCOETYPE = 2\n",
                "@PJL SET BOXHOLDTYPE = PRIVATE\n",
                "@PJL SET KMUSERNAME = \"teacher01\"\n",
                "@PJL SET KMUSERKEY2 = \"AES_KEY_123\"\n",
                "@PJL ENTER LANGUAGE = POSTSCRIPT\n",
            )
            .as_bytes()
            .to_vec(),
        };

        let block = extract_km_pjl_auth_from_macos_preset(&runtime, &printer)
            .expect("extract km pjl auth");
        assert!(block.detected_keys().contains(&"KMUSERKEY2".to_string()));
        assert!(!format!("{block:?}").contains("AES_KEY_123"));

        // If filter emits header-only PJL without auth, extraction MUST fail loudly.
        let broken_runtime = FakeFilterRuntime {
            plist_bytes: Some(sample_valid_preset_plist()),
            filter_stdout: b"@PJL SET KMDRIVER = ON\n@PJL ENTER LANGUAGE = POSTSCRIPT\n".to_vec(),
        };
        let err = extract_km_pjl_auth_from_macos_preset(&broken_runtime, &printer).unwrap_err();
        assert!(matches!(err, PrintError::PresetAuthInvalid { .. }));
    }

    #[test]
    fn real_km_filter_offline_probe_with_synthetic_dummy_options_if_installed() {
        let ppd = Path::new("/etc/cups/ppd/KONICA_MINOLTA_bizhub_C458.ppd");
        if !Path::new(KM_FILTER_PATH).is_file() || !ppd.is_file() {
            return;
        }
        let runtime = MacOsPrintRuntime::new();
        let dummy_options = vec![
            ("KMAuthentication".to_string(), "true".to_string()),
            ("UserType".to_string(), "Private".to_string()),
            // UserName is base64-encoded in macOS Print Presets (`JobTicketEncodeType`):
            // "dGVhY2hlcjAx" decodes cleanly to "teacher01".
            ("UserName".to_string(), "dGVhY2hlcjAx".to_string()),
            ("UserKey".to_string(), "SYNTHETIC_DUMMY_KEY".to_string()),
            ("OutputMethod".to_string(), "AuthPrint".to_string()),
            (
                "com.apple.print.DocumentTicket.PMSpoolFormat".to_string(),
                "application/pdf".to_string(),
            ),
            (
                "com.apple.print.JobInfo.PMJobName".to_string(),
                "CubbySyntheticTest".to_string(),
            ),
            (
                "jp.konicaminolta.printers.loginName".to_string(),
                "synthetic_login".to_string(),
            ),
        ];

        let stdout = runtime
            .run_km_pjl_filter(
                "KONICA_MINOLTA_bizhub_C458",
                &dummy_options,
                Some("synthetic_login"),
            )
            .expect("offline psToKMC759PS run");
        let block = parse_km_pjl_auth_from_filter_output(&stdout).expect("parse real filter output");
        let keys = block.detected_keys();
        assert!(keys.contains(&"KMDRIVER".to_string()));
        assert!(keys.contains(&"BOXHOLDTYPE".to_string()));
        assert!(keys.contains(&"KMUSERKEY2".to_string()));
    }
}
