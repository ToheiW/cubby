//! CLI verification probe for KONICA MINOLTA bizhub C458 on school Wi-Fi.
//!
//! Run with:
//! ```bash
//! cargo run -p cubby-print --example probe_c458
//! ```
//!
//! Pass `--print <path-to-1-page.pdf> [--preset "<Preset Name>"]` to submit a 1-page physical test print.

use cubby_print::{
    list_macos_presets, load_preset_auth_options, prepare_batch, query_printer_status,
    submit_batch, BatchItemInput, MacOsPrintRuntime, PrepareBatchOptions, PrintRuntime,
    PrintSettings, PrinterConfig, SubmitBatchOptions, DEFAULT_IPP_TIMEOUT,
};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let runtime = MacOsPrintRuntime::new();
    let mut printer = PrinterConfig::default_c458();

    let mut print_pdf: Option<String> = None;
    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--queue" if i + 1 < args.len() => {
                printer.cups_queue = args[i + 1].clone();
                i += 2;
            }
            "--ipp" if i + 1 < args.len() => {
                printer.ipp_uri = Some(args[i + 1].clone());
                i += 2;
            }
            "--preset" if i + 1 < args.len() => {
                printer.macos_preset_name = Some(args[i + 1].clone());
                i += 2;
            }
            "--print" if i + 1 < args.len() => {
                print_pdf = Some(args[i + 1].clone());
                i += 2;
            }
            _ => i += 1,
        }
    }

    println!("CUPS queues: {:?}", runtime.list_cups_queues());
    match list_macos_presets(&runtime, &printer.cups_queue) {
        Ok(presets) => {
            println!("Saved macOS presets for {}: {presets:?}", printer.cups_queue);
            for preset in &presets {
                if let Ok(auth) = load_preset_auth_options(&runtime, &printer.cups_queue, preset) {
                    println!("  [{preset}] auth keys (redacted): {:?}", auth.redacted_pairs());
                }
            }
        }
        Err(err) => println!("Failed to read presets: {err}"),
    }

    match query_printer_status(&runtime, &printer, DEFAULT_IPP_TIMEOUT) {
        Ok(status) => println!(
            "IPP Status:\n{}",
            serde_json::to_string_pretty(&status).unwrap()
        ),
        Err(err) => println!("IPP Status error: {err}"),
    }

    if let Some(pdf_path) = print_pdf {
        println!("\nPreparing 1-page physical test print of {pdf_path}...");
        let plan = prepare_batch(
            &runtime,
            &printer,
            &[BatchItemInput {
                id: "probe-1".into(),
                label: "C458 Probe".into(),
                file_path: pdf_path,
                settings: PrintSettings {
                    copies: 1,
                    page_range: Some("1".into()),
                    ..PrintSettings::default()
                },
            }],
            &PrepareBatchOptions::default(),
        )
        .expect("prepare_batch failed");

        let report = submit_batch(&runtime, &plan, &SubmitBatchOptions::default())
            .expect("submit_batch failed");
        println!(
            "Submit Report:\n{}",
            serde_json::to_string_pretty(&report).unwrap()
        );
    }
}
