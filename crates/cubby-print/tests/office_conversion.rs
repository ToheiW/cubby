use cubby_print::{
    classify_input_path, is_office_path, is_pdf_path, prepare_batch, submit_batch, BatchItemInput,
    BatchItemStatus, DuplexMode, InputFileKind, OfficeConverterTool, OfficeDocumentKind,
    OfficePdfCache, PrepareBatchOptions, PrintError, PrintRuntime, PrintSettings, PrinterConfig,
    SkippedItemKind, SubmitBatchOptions,
};
use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;
use tempfile::TempDir;

#[derive(Default)]
struct FakeOfficeRuntime {
    probed_tools: HashMap<OfficeConverterTool, PathBuf>,
    convert_outcomes: Mutex<VecDeque<Result<Vec<u8>, String>>>,
    convert_calls: Mutex<Vec<cubby_print::OfficeConvertRequest>>,
    submitted_jobs: Mutex<Vec<(String, Vec<String>, PathBuf)>>,
}

impl FakeOfficeRuntime {
    fn with_tool(mut self, tool: OfficeConverterTool, path: impl Into<PathBuf>) -> Self {
        self.probed_tools.insert(tool, path.into());
        self
    }

    fn push_convert_pdf(&self, page_count: usize) {
        self.convert_outcomes
            .lock()
            .expect("lock")
            .push_back(Ok(dummy_pdf_bytes(page_count)));
    }

    fn push_convert_err(&self, msg: impl Into<String>) {
        self.convert_outcomes
            .lock()
            .expect("lock")
            .push_back(Err(msg.into()));
    }

    fn convert_calls(&self) -> Vec<cubby_print::OfficeConvertRequest> {
        self.convert_calls.lock().expect("lock").clone()
    }

    fn submitted_jobs(&self) -> Vec<(String, Vec<String>, PathBuf)> {
        self.submitted_jobs.lock().expect("lock").clone()
    }
}

impl PrintRuntime for FakeOfficeRuntime {
    fn submit_cups_job(
        &self,
        queue: &str,
        args: &[String],
        file_path: &Path,
    ) -> Result<String, PrintError> {
        self.submitted_jobs.lock().expect("lock").push((
            queue.to_string(),
            args.to_vec(),
            file_path.to_path_buf(),
        ));
        Ok(format!("request id is {queue}-1 (1 file(s))\n"))
    }

    fn list_cups_queues(&self) -> Result<Vec<String>, PrintError> {
        Ok(vec!["KONICA_MINOLTA_bizhub_C458".into()])
    }

    fn send_ipp_request(
        &self,
        _ipp_uri: &str,
        _body: &[u8],
        _timeout: Duration,
    ) -> Result<Vec<u8>, PrintError> {
        Err(PrintError::Ipp("not expected in skip_preflight tests".into()))
    }

    fn read_preset_plist(&self, _cups_queue: &str) -> Result<Option<Vec<u8>>, PrintError> {
        Ok(None)
    }

    fn probe_office_converter(&self, tool: OfficeConverterTool) -> Option<PathBuf> {
        self.probed_tools.get(&tool).cloned()
    }

    fn run_office_converter(
        &self,
        request: &cubby_print::OfficeConvertRequest,
    ) -> Result<(), PrintError> {
        self.convert_calls.lock().expect("lock").push(request.clone());
        let outcome = self
            .convert_outcomes
            .lock()
            .expect("lock")
            .pop_front()
            .unwrap_or_else(|| Ok(dummy_pdf_bytes(1)));
        match outcome {
            Ok(bytes) => {
                if let Some(parent) = request.output_pdf_path.parent() {
                    std::fs::create_dir_all(parent)?;
                }
                std::fs::write(&request.output_pdf_path, bytes)?;
                Ok(())
            }
            Err(msg) => Err(PrintError::OfficeConversion(msg)),
        }
    }
}

fn dummy_pdf_bytes(page_count: usize) -> Vec<u8> {
    let mut content = String::from("%PDF-1.4\n");
    for i in 0..page_count {
        content.push_str(&format!("{i} 0 obj << /Type /Page >> endobj\n"));
    }
    content.push_str("%%EOF\n");
    content.into_bytes()
}

#[test]
fn classifies_office_pdf_image_and_skips_unsupported_or_missing_files() {
    assert!(is_pdf_path(Path::new("worksheet.PDF")));
    assert!(!is_pdf_path(Path::new("worksheet.docx")));

    for (name, expected) in [
        ("a.docx", OfficeDocumentKind::Word),
        ("b.DOC", OfficeDocumentKind::Word),
        ("c.pptx", OfficeDocumentKind::PowerPoint),
        ("d.PPT", OfficeDocumentKind::PowerPoint),
        ("e.xlsx", OfficeDocumentKind::Excel),
        ("f.Xls", OfficeDocumentKind::Excel),
    ] {
        assert!(is_office_path(Path::new(name)), "expected office: {name}");
        assert_eq!(
            classify_input_path(Path::new(name)),
            InputFileKind::Office(expected)
        );
    }

    assert_eq!(classify_input_path(Path::new("scan.pdf")), InputFileKind::Pdf);
    assert_eq!(
        classify_input_path(Path::new("photo.PNG")),
        InputFileKind::Image
    );
    assert_eq!(
        classify_input_path(Path::new("song.mp3")),
        InputFileKind::Unsupported
    );
    assert_eq!(
        classify_input_path(Path::new("archive.bin")),
        InputFileKind::Unsupported
    );

    let dir = TempDir::new().expect("tempdir");
    let pdf_path = dir.path().join("lesson.pdf");
    std::fs::write(&pdf_path, dummy_pdf_bytes(2)).expect("write pdf");
    let img_path = dir.path().join("poster.png");
    std::fs::write(&img_path, b"\x89PNG\r\n\x1a\nfake").expect("write png");
    let audio_path = dir.path().join("song.mp3");
    std::fs::write(&audio_path, b"ID3fake").expect("write mp3");
    let missing_path = dir.path().join("missing.pdf");

    let mut printer = PrinterConfig::default_c458();
    printer.ipp_uri = None;

    let runtime = FakeOfficeRuntime::default();
    let plan = prepare_batch(
        &runtime,
        &printer,
        &[
            BatchItemInput {
                id: "pdf-1".into(),
                label: "Lesson PDF".into(),
                file_path: pdf_path.to_string_lossy().into_owned(),
                settings: PrintSettings::default(),
            },
            BatchItemInput {
                id: "img-1".into(),
                label: "Poster Image".into(),
                file_path: img_path.to_string_lossy().into_owned(),
                settings: PrintSettings::default(),
            },
            BatchItemInput {
                id: "audio-1".into(),
                label: "Class Song".into(),
                file_path: audio_path.to_string_lossy().into_owned(),
                settings: PrintSettings::default(),
            },
            BatchItemInput {
                id: "missing-1".into(),
                label: "Deleted Worksheet".into(),
                file_path: missing_path.to_string_lossy().into_owned(),
                settings: PrintSettings::default(),
            },
        ],
        &PrepareBatchOptions::default(),
    )
    .expect("prepare_batch should classify unsupported/missing as skipped");

    assert_eq!(plan.items.len(), 2);
    assert_eq!(plan.items[0].id, "pdf-1");
    assert_eq!(plan.items[1].id, "img-1");

    assert_eq!(plan.skipped_items.len(), 2);
    assert_eq!(plan.skipped_items[0].id, "audio-1");
    assert_eq!(
        plan.skipped_items[0].kind,
        SkippedItemKind::UnsupportedFormat
    );
    assert!(plan.skipped_items[0].file_exists);
    assert!(!plan.skipped_items[0].reason.is_empty());

    assert_eq!(plan.skipped_items[1].id, "missing-1");
    assert_eq!(plan.skipped_items[1].kind, SkippedItemKind::MissingFile);
    assert!(!plan.skipped_items[1].file_exists);
    assert!(!plan.skipped_items[1].reason.is_empty());

    assert!(runtime.submitted_jobs().is_empty());
}

#[test]
fn libreoffice_is_preferred_when_available_and_iwork_fallback_maps_by_extension() {
    let vault_dir = TempDir::new().expect("vault dir");
    let cache_dir = TempDir::new().expect("cache dir");

    let docx = vault_dir.path().join("worksheet.docx");
    let doc = vault_dir.path().join("legacy.DOC");
    let pptx = vault_dir.path().join("slides.pptx");
    let ppt = vault_dir.path().join("old.PPT");
    let xlsx = vault_dir.path().join("grades.xlsx");
    let xls = vault_dir.path().join("budget.xls");
    for f in [&docx, &doc, &pptx, &ppt, &xlsx, &xls] {
        std::fs::write(f, b"office-bytes").expect("write office file");
    }

    let mut printer = PrinterConfig::default_c458();
    printer.ipp_uri = None;

    // 1. LibreOffice + Pages both installed => LibreOffice wins on first try.
    let lo_runtime = FakeOfficeRuntime::default()
        .with_tool(
            OfficeConverterTool::LibreOffice,
            "/Applications/LibreOffice.app/Contents/MacOS/soffice",
        )
        .with_tool(OfficeConverterTool::ApplePages, "/Applications/Pages.app");
    lo_runtime.push_convert_pdf(3);

    let plan = prepare_batch(
        &lo_runtime,
        &printer,
        &[BatchItemInput {
            id: "w1".into(),
            label: "Worksheet".into(),
            file_path: docx.to_string_lossy().into_owned(),
            settings: PrintSettings::default(),
        }],
        &PrepareBatchOptions {
            office_cache: Some(OfficePdfCache::new(cache_dir.path())),
            ..PrepareBatchOptions::default()
        },
    )
    .expect("prepare with LibreOffice");

    assert_eq!(plan.items.len(), 1);
    assert!(plan.skipped_items.is_empty());
    let calls = lo_runtime.convert_calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].tool, OfficeConverterTool::LibreOffice);
    assert_eq!(
        calls[0].tool_path.as_deref(),
        Some(Path::new(
            "/Applications/LibreOffice.app/Contents/MacOS/soffice"
        ))
    );
    // Converted PDF must live inside cache_dir, never inside vault_dir.
    let printable = Path::new(&plan.items[0].printable_path);
    assert!(printable.starts_with(cache_dir.path()));
    assert!(!printable.starts_with(vault_dir.path()));
    assert!(printable.is_file());

    // 2. LibreOffice absent => automatic iWork fallback by extension.
    let cache_dir_2 = TempDir::new().expect("cache dir 2");
    let iwork_runtime = FakeOfficeRuntime::default()
        .with_tool(OfficeConverterTool::ApplePages, "/Applications/Pages.app")
        .with_tool(
            OfficeConverterTool::AppleKeynote,
            "/Applications/Keynote.app",
        )
        .with_tool(
            OfficeConverterTool::AppleNumbers,
            "/Applications/Numbers.app",
        );
    for _ in 0..6 {
        iwork_runtime.push_convert_pdf(2);
    }

    let iwork_inputs: Vec<BatchItemInput> = [&docx, &doc, &pptx, &ppt, &xlsx, &xls]
        .iter()
        .enumerate()
        .map(|(i, p)| BatchItemInput {
            id: format!("o-{i}"),
            label: format!("Office {i}"),
            file_path: p.to_string_lossy().into_owned(),
            settings: PrintSettings::default(),
        })
        .collect();

    let plan2 = prepare_batch(
        &iwork_runtime,
        &printer,
        &iwork_inputs,
        &PrepareBatchOptions {
            office_cache: Some(OfficePdfCache::new(cache_dir_2.path())),
            ..PrepareBatchOptions::default()
        },
    )
    .expect("prepare with iWork fallback");

    assert_eq!(plan2.items.len(), 6);
    assert!(plan2.skipped_items.is_empty());
    let tools_used: Vec<OfficeConverterTool> = iwork_runtime
        .convert_calls()
        .into_iter()
        .map(|c| c.tool)
        .collect();
    assert_eq!(
        tools_used,
        vec![
            OfficeConverterTool::ApplePages,
            OfficeConverterTool::ApplePages,
            OfficeConverterTool::AppleKeynote,
            OfficeConverterTool::AppleKeynote,
            OfficeConverterTool::AppleNumbers,
            OfficeConverterTool::AppleNumbers,
        ]
    );

    // 3. LibreOffice installed but fails => automatically falls back to AppleKeynote for .pptx.
    let cache_dir_3 = TempDir::new().expect("cache dir 3");
    let fallback_runtime = FakeOfficeRuntime::default()
        .with_tool(OfficeConverterTool::LibreOffice, "/usr/local/bin/soffice")
        .with_tool(
            OfficeConverterTool::AppleKeynote,
            "/Applications/Keynote.app",
        );
    fallback_runtime.push_convert_err("soffice crashed on pptx");
    fallback_runtime.push_convert_pdf(5);

    let plan3 = prepare_batch(
        &fallback_runtime,
        &printer,
        &[BatchItemInput {
            id: "s1".into(),
            label: "Slides".into(),
            file_path: pptx.to_string_lossy().into_owned(),
            settings: PrintSettings::default(),
        }],
        &PrepareBatchOptions {
            office_cache: Some(OfficePdfCache::new(cache_dir_3.path())),
            ..PrepareBatchOptions::default()
        },
    )
    .expect("prepare should succeed via Keynote fallback");

    assert_eq!(plan3.items.len(), 1);
    assert!(plan3.skipped_items.is_empty());
    let calls3: Vec<OfficeConverterTool> = fallback_runtime
        .convert_calls()
        .into_iter()
        .map(|c| c.tool)
        .collect();
    assert_eq!(
        calls3,
        vec![
            OfficeConverterTool::LibreOffice,
            OfficeConverterTool::AppleKeynote,
        ]
    );
}

#[test]
fn conversion_failure_or_missing_converters_skips_item_cleanly_before_cups_submit() {
    let dir = TempDir::new().expect("dir");
    let cache_dir = TempDir::new().expect("cache");
    let ok_pdf = dir.path().join("good.pdf");
    std::fs::write(&ok_pdf, dummy_pdf_bytes(2)).expect("write pdf");
    let locked_docx = dir.path().join("locked.docx");
    std::fs::write(&locked_docx, b"encrypted-docx").expect("write docx");

    let mut printer = PrinterConfig::default_c458();
    printer.ipp_uri = None;

    // Case A: neither converter installed.
    let no_tools = FakeOfficeRuntime::default();
    let plan_no_tools = prepare_batch(
        &no_tools,
        &printer,
        &[
            BatchItemInput {
                id: "pdf-1".into(),
                label: "Good PDF".into(),
                file_path: ok_pdf.to_string_lossy().into_owned(),
                settings: PrintSettings::default(),
            },
            BatchItemInput {
                id: "doc-1".into(),
                label: "Locked Doc".into(),
                file_path: locked_docx.to_string_lossy().into_owned(),
                settings: PrintSettings::default(),
            },
        ],
        &PrepareBatchOptions {
            office_cache: Some(OfficePdfCache::new(cache_dir.path())),
            ..PrepareBatchOptions::default()
        },
    )
    .expect("prepare should classify unconvertible doc as skipped");

    assert_eq!(plan_no_tools.items.len(), 1);
    assert_eq!(plan_no_tools.items[0].id, "pdf-1");
    assert_eq!(plan_no_tools.skipped_items.len(), 1);
    assert_eq!(plan_no_tools.skipped_items[0].id, "doc-1");
    assert_eq!(
        plan_no_tools.skipped_items[0].kind,
        SkippedItemKind::ConversionFailed
    );
    assert!(plan_no_tools.skipped_items[0].file_exists);
    assert!(plan_no_tools.skipped_items[0]
        .reason
        .to_lowercase()
        .contains("libreoffice"));
    assert!(no_tools.submitted_jobs().is_empty());

    // Case B: both LibreOffice and Pages installed, both fail (e.g. password-protected doc).
    let failing = FakeOfficeRuntime::default()
        .with_tool(OfficeConverterTool::LibreOffice, "/usr/local/bin/soffice")
        .with_tool(OfficeConverterTool::ApplePages, "/Applications/Pages.app");
    failing.push_convert_err("password required");
    failing.push_convert_err("Pages cannot open encrypted file");

    let plan_both_fail = prepare_batch(
        &failing,
        &printer,
        &[BatchItemInput {
            id: "doc-1".into(),
            label: "Locked Doc".into(),
            file_path: locked_docx.to_string_lossy().into_owned(),
            settings: PrintSettings::default(),
        }],
        &PrepareBatchOptions {
            office_cache: Some(OfficePdfCache::new(cache_dir.path())),
            ..PrepareBatchOptions::default()
        },
    )
    .expect("prepare should classify failed conversion as skipped");

    assert!(plan_both_fail.items.is_empty());
    assert_eq!(plan_both_fail.skipped_items.len(), 1);
    assert_eq!(
        plan_both_fail.skipped_items[0].kind,
        SkippedItemKind::ConversionFailed
    );
    assert!(plan_both_fail.skipped_items[0]
        .reason
        .contains("password required"));
    assert!(plan_both_fail.skipped_items[0]
        .reason
        .contains("Pages cannot open encrypted file"));
    assert!(failing.submitted_jobs().is_empty());
}

#[test]
fn cache_reuses_unchanged_pdf_invalidates_on_size_or_mtime_and_writes_atomically() {
    let vault_dir = TempDir::new().expect("vault dir");
    let cache_dir = TempDir::new().expect("cache dir");
    let docx = vault_dir.path().join("lesson_plan.docx");
    std::fs::write(&docx, b"version-1-docx").expect("write v1");

    let runtime = FakeOfficeRuntime::default().with_tool(
        OfficeConverterTool::LibreOffice,
        "/Applications/LibreOffice.app/Contents/MacOS/soffice",
    );
    runtime.push_convert_pdf(4);
    runtime.push_convert_pdf(6);
    runtime.push_convert_pdf(7);

    let cache = OfficePdfCache::new(cache_dir.path());

    // 1. First conversion is a cache miss and writes into cache_dir via temp+rename.
    let first = cache
        .get_or_convert(&runtime, &docx)
        .expect("first convert");
    assert!(!first.cache_hit);
    assert_eq!(first.converter_used, Some(OfficeConverterTool::LibreOffice));
    assert!(first.pdf_path.starts_with(cache_dir.path()));
    assert!(!first.pdf_path.starts_with(vault_dir.path()));
    assert!(first.pdf_path.is_file());
    assert_eq!(runtime.convert_calls().len(), 1);
    // Converter was given a hidden temp path, not the final target path (atomic temp+rename).
    let tmp_name = runtime.convert_calls()[0]
        .output_pdf_path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("")
        .to_string();
    assert!(
        tmp_name.starts_with(".tmp-"),
        "expected temp staging filename, got {tmp_name}"
    );
    // No leftover temp files remain in cache_dir.
    let cache_entries: Vec<String> = std::fs::read_dir(cache_dir.path())
        .expect("read cache dir")
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(cache_entries.len(), 1);
    assert!(!cache_entries[0].starts_with('.'));

    // 2. Re-printing the unchanged file is a cache hit with zero additional converter calls.
    let second = cache
        .get_or_convert(&runtime, &docx)
        .expect("second convert");
    assert!(second.cache_hit);
    assert_eq!(second.converter_used, None);
    assert_eq!(second.pdf_path, first.pdf_path);
    assert_eq!(runtime.convert_calls().len(), 1);

    // 3. Modifying file size invalidates cache and triggers a fresh conversion.
    std::fs::write(&docx, b"version-2-docx-with-more-bytes").expect("write v2");
    let third = cache
        .get_or_convert(&runtime, &docx)
        .expect("third convert");
    assert!(!third.cache_hit);
    assert_ne!(third.pdf_path, first.pdf_path);
    assert_eq!(runtime.convert_calls().len(), 2);

    // 4. Changing only modification timestamp (same byte size) also invalidates cache.
    let file = std::fs::OpenOptions::new()
        .write(true)
        .open(&docx)
        .expect("open docx");
    let bumped = std::time::SystemTime::now() + Duration::from_secs(120);
    file.set_modified(bumped).expect("bump mtime");
    drop(file);

    let fourth = cache
        .get_or_convert(&runtime, &docx)
        .expect("fourth convert");
    assert!(!fourth.cache_hit);
    assert_ne!(fourth.pdf_path, third.pdf_path);
    assert_eq!(runtime.convert_calls().len(), 3);
}

#[test]
fn cache_prunes_oldest_entries_under_bounded_entry_and_byte_limits() {
    let vault_dir = TempDir::new().expect("vault dir");
    let cache_dir = TempDir::new().expect("cache dir");

    let doc1 = vault_dir.path().join("a.docx");
    let doc2 = vault_dir.path().join("b.docx");
    let doc3 = vault_dir.path().join("c.docx");
    std::fs::write(&doc1, b"doc-a").expect("write a");
    std::fs::write(&doc2, b"doc-b").expect("write b");
    std::fs::write(&doc3, b"doc-c").expect("write c");

    let runtime = FakeOfficeRuntime::default().with_tool(
        OfficeConverterTool::LibreOffice,
        "/Applications/LibreOffice.app/Contents/MacOS/soffice",
    );
    runtime.push_convert_pdf(2);
    runtime.push_convert_pdf(2);
    runtime.push_convert_pdf(2);

    // Bound to max 2 entries.
    let cache = OfficePdfCache::with_limits(cache_dir.path(), 10 * 1024 * 1024, 2);

    let r1 = cache.get_or_convert(&runtime, &doc1).expect("c1");
    // Give r1 an explicitly older mtime so ordering is deterministic regardless of filesystem granularity.
    let older = std::time::SystemTime::now() - Duration::from_secs(60);
    std::fs::OpenOptions::new()
        .write(true)
        .open(&r1.pdf_path)
        .expect("open r1")
        .set_modified(older)
        .expect("set older mtime");

    let r2 = cache.get_or_convert(&runtime, &doc2).expect("c2");
    let middle = std::time::SystemTime::now() - Duration::from_secs(30);
    std::fs::OpenOptions::new()
        .write(true)
        .open(&r2.pdf_path)
        .expect("open r2")
        .set_modified(middle)
        .expect("set middle mtime");

    let r3 = cache.get_or_convert(&runtime, &doc3).expect("c3");

    // Oldest entry (r1) should be pruned; r2 and r3 remain.
    assert!(!r1.pdf_path.exists(), "oldest entry should be evicted");
    assert!(r2.pdf_path.exists(), "second entry should remain");
    assert!(r3.pdf_path.exists(), "newest entry should remain");

    // Now test byte-limit pruning: cap below combined size of 2 PDFs so only the newest survives.
    let single_size = std::fs::metadata(&r3.pdf_path).expect("meta").len();
    let tight_cache = OfficePdfCache::with_limits(cache_dir.path(), single_size + 5, 10);
    let doc4 = vault_dir.path().join("d.docx");
    std::fs::write(&doc4, b"doc-d").expect("write d");
    runtime.push_convert_pdf(2);

    let r4 = tight_cache.get_or_convert(&runtime, &doc4).expect("c4");
    assert!(r4.pdf_path.exists(), "protected newest entry must remain");
    let remaining_pdfs: Vec<_> = std::fs::read_dir(cache_dir.path())
        .expect("read cache dir")
        .flatten()
        .filter(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            !name.starts_with('.') && name.ends_with(".pdf")
        })
        .collect();
    assert_eq!(remaining_pdfs.len(), 1);
    assert_eq!(remaining_pdfs[0].path(), r4.pdf_path);
}

#[test]
fn converted_office_pdf_page_counts_feed_sheet_estimates_safety_caps_and_cups_submit() {
    let vault_dir = TempDir::new().expect("vault dir");
    let cache_dir = TempDir::new().expect("cache dir");
    let docx = vault_dir.path().join("workbook.docx");
    std::fs::write(&docx, b"6-page-workbook").expect("write docx");

    let runtime = FakeOfficeRuntime::default().with_tool(
        OfficeConverterTool::LibreOffice,
        "/Applications/LibreOffice.app/Contents/MacOS/soffice",
    );
    // Converted PDF has 6 pages.
    runtime.push_convert_pdf(6);

    let mut printer = PrinterConfig::default_c458();
    printer.driver_dialect = cubby_print::DriverDialect::GenericCups;
    printer.ipp_uri = None;
    printer.max_total_sheets_per_batch = 25;

    // 6 pages, page_range "1-5" => 5 selected pages; TwoSidedLongEdge => ceil(5/2) = 3 sheets/copy * 8 copies = 24 sheets (<= 25).
    let plan = prepare_batch(
        &runtime,
        &printer,
        &[BatchItemInput {
            id: "wb-1".into(),
            label: "Workbook".into(),
            file_path: docx.to_string_lossy().into_owned(),
            settings: PrintSettings {
                copies: 8,
                duplex_mode: DuplexMode::TwoSidedLongEdge,
                page_range: Some("1-5".into()),
                ..PrintSettings::default()
            },
        }],
        &PrepareBatchOptions {
            office_cache: Some(OfficePdfCache::new(cache_dir.path())),
            ..PrepareBatchOptions::default()
        },
    )
    .expect("prepare within sheet cap");

    assert_eq!(plan.items.len(), 1);
    assert_eq!(plan.items[0].estimated_pages, 5);
    assert_eq!(plan.items[0].estimated_sheets, 24);
    assert_eq!(plan.total_estimated_sheets, 24);
    assert_eq!(plan.items[0].source_path, docx.to_string_lossy());
    assert!(Path::new(&plan.items[0].printable_path).starts_with(cache_dir.path()));

    // Raising copies to 9 => 3 * 9 = 27 sheets > 25 => SafetyCapExceeded (and reuses cache!).
    let cap_err = prepare_batch(
        &runtime,
        &printer,
        &[BatchItemInput {
            id: "wb-1".into(),
            label: "Workbook".into(),
            file_path: docx.to_string_lossy().into_owned(),
            settings: PrintSettings {
                copies: 9,
                duplex_mode: DuplexMode::TwoSidedLongEdge,
                page_range: Some("1-5".into()),
                ..PrintSettings::default()
            },
        }],
        &PrepareBatchOptions {
            office_cache: Some(OfficePdfCache::new(cache_dir.path())),
            ..PrepareBatchOptions::default()
        },
    )
    .expect_err("27 sheets should exceed maxTotalSheetsPerBatch=25");
    assert!(matches!(cap_err, PrintError::SafetyCapExceeded(_)));
    // Cache hit during second prepare => still only 1 converter call.
    assert_eq!(runtime.convert_calls().len(), 1);

    // Submitting the valid plan sends the cached PDF path (not the .docx path) to CUPS lp.
    let report = submit_batch(&runtime, &plan, &SubmitBatchOptions::default())
        .expect("submit converted pdf");
    assert!(!report.halted_on_error);
    assert_eq!(report.outcomes[0].status, BatchItemStatus::Submitted);
    let jobs = runtime.submitted_jobs();
    assert_eq!(jobs.len(), 1);
    assert_eq!(jobs[0].2, PathBuf::from(&plan.items[0].printable_path));
    assert_ne!(jobs[0].2, docx);
}
