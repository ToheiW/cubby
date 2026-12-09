//! Live verification probe for the school KONICA MINOLTA bizhub C458 on school Wi-Fi.
//!
//! These tests are marked `#[ignore]` so they never run in CI or offline unit test runs.
//!
//! ### Usage on school Wi-Fi
//!
//! 1. Inspect installed CUPS queues, saved macOS Print Preset keys (with secrets redacted),
//!    verified Bypass Tray PPD args, and live IPP telemetry:
//!    ```bash
//!    cargo test -p cubby-print --test live_c458_probe live_probe_c458_status_and_presets -- --ignored --nocapture
//!    ```
//!
//! 2. Send a real 1-page grayscale A4 physical test print using your saved macOS Print Preset:
//!    ```bash
//!    CUBBY_PRINT_PRESET="Your Preset Name" \
//!    CUBBY_PRINT_TEST_PDF="/path/to/1-page-test.pdf" \
//!    cargo test -p cubby-print --test live_c458_probe live_probe_c458_single_page_print -- --ignored --nocapture
//!    ```

use cubby_print::{
    build_lp_args, list_macos_presets, load_preset_auth_options, prepare_batch,
    query_printer_status, submit_batch, BatchItemInput, MacOsPrintRuntime, PaperSource,
    PrepareBatchOptions, PrintRuntime, PrintSettings, PrinterConfig, SubmitBatchOptions,
    DEFAULT_IPP_TIMEOUT,
};

#[test]
#[ignore = "requires macOS CUPS queue and live school Wi-Fi access to KONICA_MINOLTA_bizhub_C458"]
fn live_probe_c458_status_and_presets() {
    let runtime = MacOsPrintRuntime::new();
    let printer = PrinterConfig::default_c458();

    println!("=== 1. CUPS Queues ===");
    match runtime.list_cups_queues() {
        Ok(queues) => println!("Discovered queues: {queues:?}"),
        Err(err) => println!("lpstat error: {err}"),
    }

    println!("\n=== 2. Saved macOS Print Presets for {} ===", printer.cups_queue);
    match list_macos_presets(&runtime, &printer.cups_queue) {
        Ok(names) => {
            println!("Saved presets: {names:?}");
            for name in &names {
                match load_preset_auth_options(&runtime, &printer.cups_queue, name) {
                    Ok(auth) => {
                        println!("  Preset '{name}' redacted auth options: {:?}", auth.redacted_pairs());
                    }
                    Err(err) => println!("  Preset '{name}' extraction error: {err}"),
                }
            }
        }
        Err(err) => println!("Preset plist read error: {err}"),
    }

    println!("\n=== 3. Verified C458 Bypass Tray lp Arguments ===");
    let bypass_settings = PrintSettings {
        paper_source: PaperSource::BypassTray,
        ..PrintSettings::default()
    };
    let bypass_args = build_lp_args(&printer, &bypass_settings, None).expect("build bypass args");
    println!("Bypass Tray lp args: {bypass_args:?}");
    assert!(bypass_args.windows(2).any(|w| w == ["-o", "KMInputSlot=BypassTray"]));

    println!("\n=== 4. Live IPP Preflight Telemetry ===");
    let status = query_printer_status(&runtime, &printer, DEFAULT_IPP_TIMEOUT)
        .expect("query_printer_status");
    println!(
        "{}",
        serde_json::to_string_pretty(&status).expect("format status json")
    );
}

#[test]
#[ignore = "physically prints 1 page on KONICA_MINOLTA_bizhub_C458 when CUBBY_PRINT_TEST_PDF is set"]
fn live_probe_c458_single_page_print() {
    let pdf_path = std::env::var("CUBBY_PRINT_TEST_PDF")
        .expect("set CUBBY_PRINT_TEST_PDF=/path/to/1-page.pdf to run physical print probe");
    let preset_name = std::env::var("CUBBY_PRINT_PRESET").ok();

    let runtime = MacOsPrintRuntime::new();
    let mut printer = PrinterConfig::default_c458();
    printer.macos_preset_name = preset_name;

    let plan = prepare_batch(
        &runtime,
        &printer,
        &[BatchItemInput {
            id: "live-probe-1".into(),
            label: "Live C458 1-Page Probe".into(),
            file_path: pdf_path,
            settings: PrintSettings {
                copies: 1,
                page_range: Some("1".into()),
                ..PrintSettings::default()
            },
        }],
        &PrepareBatchOptions::default(),
    )
    .expect("prepare live probe batch");

    println!(
        "Prepared live probe plan (sheets={}, preflight_blocked={})",
        plan.total_estimated_sheets, plan.preflight_blocked
    );
    let report = submit_batch(&runtime, &plan, &SubmitBatchOptions::default())
        .expect("submit live probe batch");
    println!(
        "{}",
        serde_json::to_string_pretty(&report).expect("format report json")
    );
    assert!(!report.halted_on_error);
}
