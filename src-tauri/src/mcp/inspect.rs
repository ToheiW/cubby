use std::fs;
use std::io::Read;
use std::path::{Component, Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::mcp::base64;
use crate::mcp::protocol::{ToolAnnotations, ToolCallResult, ToolContent, ToolDefinition};
use crate::quicklook::{
    downscale_image_jpeg_native, extract_pdf_text_native, QuickLookThumbnailer,
};
use crate::vault::{detect_mime_and_kind, AssetKind, Vault, VaultError, VAULT_ASSETS_DIRNAME};

pub const DEFAULT_MAX_CHARS: usize = 16_000;
const MAX_ALLOWED_CHARS: usize = 200_000;
const MAX_TEXT_READ_BYTES: u64 = 4 * 1024 * 1024;
const IMAGE_MAX_PIXEL_SIZE: u32 = 1280;
const IMAGE_MAX_RAW_BYTES: u64 = 1_048_576; // 1 MiB raw image budget
const PREVIEW_MAX_PIXEL_SIZE: u32 = 1280;
const PREVIEW_FALLBACK_PIXEL_SIZES: &[u32] = &[800, 512];
const SPARSE_TEXT_THRESHOLD: usize = 40;
const MAX_XML_ENTRY_BYTES: u64 = 16 * 1024 * 1024;
const MAX_TOTAL_XML_BYTES: u64 = 16 * 1024 * 1024;
const MAX_OOXML_PARTS: usize = 200;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct InspectItemArgs {
    relative_path: Option<String>,
    asset_id: Option<String>,
    #[serde(default)]
    include_preview: bool,
    max_chars: Option<usize>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct InspectItemPayload {
    source: &'static str,
    relative_path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    asset_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    subfolder: Option<String>,
    filename: String,
    absolute_path: String,
    mime_type: String,
    kind: &'static str,
    size_bytes: u64,
    extraction_mode: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    extracted_text: Option<String>,
    truncated: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    total_chars: Option<usize>,
    preview_included: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    note: Option<String>,
}

struct ResolvedTarget {
    source: &'static str,
    relative_path: String,
    asset_id: Option<String>,
    title: Option<String>,
    subfolder: Option<String>,
    filename: String,
    canonical_path: PathBuf,
    mime_type: String,
    kind: AssetKind,
    size_bytes: u64,
}

pub fn inspect_item_tool_definition() -> ToolDefinition {
    ToolDefinition {
        name: "inspect_item".to_string(),
        description: "Inspect the contents of an Inbox item (by relative_path) or a file-backed Asset (by asset_id) on demand. Returns structured metadata, canonical absolute disk path, extracted UTF-8 text (for plain text, Markdown, CSV, JSON, HTML, SVG, OOXML Office docs, and PDFs), and/or a native MCP image content block (for images, scanned PDFs, legacy Office docs, or when include_preview is true)."
            .to_string(),
        input_schema: json!({
            "type": "object",
            "properties": {
                "relative_path": {
                    "type": "string",
                    "description": "Relative path of an item inside vault/inbox/ (e.g. 'scan003.pdf' or 'Weather/handout.docx'). Provide either relative_path or asset_id, not both."
                },
                "asset_id": {
                    "type": "string",
                    "description": "ID of a file-backed Asset in the Vault. Provide either asset_id or relative_path, not both."
                },
                "include_preview": {
                    "type": "boolean",
                    "description": "When true, also attach a Quick Look rendered preview image if available (useful for visual slide decks, PDFs, or handouts)."
                },
                "max_chars": {
                    "type": "integer",
                    "minimum": 1,
                    "description": "Maximum number of extracted text characters to return (defaults to 16000)."
                }
            },
            "additionalProperties": false
        }),
        annotations: ToolAnnotations::read_only(),
    }
}

pub fn handle_inspect_item(
    vault: &Vault,
    thumbnailer: &dyn QuickLookThumbnailer,
    arguments: Value,
) -> ToolCallResult {
    let args: InspectItemArgs = match serde_json::from_value(arguments) {
        Ok(args) => args,
        Err(err) => return ToolCallResult::error(format!("Invalid inspect_item arguments: {err}")),
    };

    let rel_arg = args
        .relative_path
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let asset_arg = args
        .asset_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());

    if rel_arg.is_some() == asset_arg.is_some() {
        return ToolCallResult::error(
            "Provide exactly one of 'relative_path' (for an Inbox item) or 'asset_id' (for a file-backed Asset).",
        );
    }

    let max_chars = match args.max_chars {
        Some(0) => {
            return ToolCallResult::error("Invalid 'max_chars': must be at least 1.");
        }
        Some(n) => n.min(MAX_ALLOWED_CHARS),
        None => DEFAULT_MAX_CHARS,
    };

    let target = match (rel_arg, asset_arg) {
        (Some(rel), None) => resolve_inbox_target(vault, rel),
        (None, Some(asset_id)) => resolve_asset_target(vault, asset_id),
        _ => unreachable!(),
    };

    let target = match target {
        Ok(t) => t,
        Err(err) => return ToolCallResult::error(err.to_string()),
    };

    let ext = extension_lower(&target.filename);
    if is_text_extension(ext.as_deref(), &target.mime_type) {
        return inspect_text_file(&target, max_chars);
    }

    if is_raster_image(&target) {
        return inspect_image_file(&target, thumbnailer);
    }

    if matches!(ext.as_deref(), Some("docx" | "pptx" | "xlsx")) {
        return inspect_ooxml_file(
            &target,
            ext.as_deref().unwrap_or(""),
            thumbnailer,
            args.include_preview,
            max_chars,
        );
    }

    if target.kind == AssetKind::Pdf || ext.as_deref() == Some("pdf") {
        return inspect_pdf_file(&target, thumbnailer, args.include_preview, max_chars);
    }

    if is_visual_preview_fallback(ext.as_deref(), target.kind) {
        return inspect_visual_quicklook_file(&target, thumbnailer);
    }

    inspect_metadata_only_file(&target)
}

fn resolve_inbox_target(vault: &Vault, relative_path: &str) -> Result<ResolvedTarget, VaultError> {
    let canonical_path = vault.resolve_inbox_file_path(relative_path)?;
    let meta = fs::metadata(&canonical_path)?;
    let filename = canonical_path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or(relative_path)
        .to_string();

    let normalized_rel = relative_path.trim().to_string();
    let subfolder = normalized_rel
        .rsplit_once('/')
        .map(|(dir, _)| dir.to_string())
        .filter(|dir| !dir.is_empty());

    let (mime_type, kind) = detect_mime_and_kind(&filename);
    let title = suggest_title(&filename);

    Ok(ResolvedTarget {
        source: "inbox",
        relative_path: normalized_rel,
        asset_id: None,
        title: Some(title),
        subfolder,
        filename,
        canonical_path,
        mime_type: mime_type.to_string(),
        kind,
        size_bytes: meta.len(),
    })
}

fn resolve_asset_target(vault: &Vault, asset_id: &str) -> Result<ResolvedTarget, VaultError> {
    let asset = vault.get_asset(asset_id)?;
    let Some(ref relative_path) = asset.relative_path else {
        return Err(VaultError::Validation(format!(
            "Asset '{}' is a text-only Asset with no backing file; use get_asset to read its notes.",
            asset.id
        )));
    };

    let canonical_path = validate_contained_asset_path(vault, relative_path)?;
    let meta = fs::metadata(&canonical_path)?;
    let filename = asset
        .filename
        .clone()
        .or_else(|| {
            canonical_path
                .file_name()
                .and_then(|n| n.to_str())
                .map(ToOwned::to_owned)
        })
        .unwrap_or_else(|| asset.title.clone());

    let (detected_mime, _) = detect_mime_and_kind(&filename);
    let mime_type = if asset.mime_type == "application/octet-stream"
        && detected_mime != "application/octet-stream"
    {
        detected_mime.to_string()
    } else {
        asset.mime_type.clone()
    };

    Ok(ResolvedTarget {
        source: "asset",
        relative_path: relative_path.clone(),
        asset_id: Some(asset.id),
        title: Some(asset.title),
        subfolder: None,
        filename,
        canonical_path,
        mime_type,
        kind: asset.kind,
        size_bytes: meta.len(),
    })
}

fn validate_contained_asset_path(vault: &Vault, relative_path: &str) -> Result<PathBuf, VaultError> {
    if relative_path.is_empty()
        || relative_path.starts_with('/')
        || relative_path.contains('\\')
        || relative_path.contains('\0')
    {
        return Err(VaultError::Validation(format!(
            "Invalid Asset relative path: {relative_path}"
        )));
    }

    let mut clean = PathBuf::new();
    for comp in Path::new(relative_path).components() {
        match comp {
            Component::Normal(part) => clean.push(part),
            _ => {
                return Err(VaultError::Validation(format!(
                    "Asset file path must stay inside vault/assets/: {relative_path}"
                )));
            }
        }
    }

    let assets_dir = vault.root().join(VAULT_ASSETS_DIRNAME);
    if !assets_dir.is_dir() {
        return Err(VaultError::AssetFileMissing(vault.root().join(&clean)));
    }

    let candidate = vault.root().join(&clean);
    let symlink_meta = match fs::symlink_metadata(&candidate) {
        Ok(meta) => meta,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            return Err(VaultError::AssetFileMissing(candidate));
        }
        Err(err) => return Err(VaultError::Io(err)),
    };

    if symlink_meta.file_type().is_symlink() || !symlink_meta.is_file() {
        return Err(VaultError::Validation(format!(
            "Asset path must point to a regular file inside vault/assets/: {relative_path}"
        )));
    }

    let canonical_assets = fs::canonicalize(&assets_dir)?;
    let canonical_candidate = fs::canonicalize(&candidate)?;
    if !canonical_candidate.starts_with(&canonical_assets) || canonical_candidate == canonical_assets
    {
        return Err(VaultError::Validation(format!(
            "Asset path escapes vault/assets/: {relative_path}"
        )));
    }

    Ok(canonical_candidate)
}

fn generate_bounded_quicklook_png(
    thumbnailer: &dyn QuickLookThumbnailer,
    path: &Path,
    initial_pixel_size: u32,
) -> Option<Vec<u8>> {
    if let Ok(bytes) = thumbnailer.generate_png(path, initial_pixel_size) {
        if !bytes.is_empty() && (bytes.len() as u64) <= IMAGE_MAX_RAW_BYTES {
            return Some(bytes);
        }
    }
    for &smaller in PREVIEW_FALLBACK_PIXEL_SIZES {
        if smaller >= initial_pixel_size {
            continue;
        }
        if let Ok(bytes) = thumbnailer.generate_png(path, smaller) {
            if !bytes.is_empty() && (bytes.len() as u64) <= IMAGE_MAX_RAW_BYTES {
                return Some(bytes);
            }
        }
    }
    None
}

fn try_quicklook_preview(
    thumbnailer: &dyn QuickLookThumbnailer,
    path: &Path,
) -> Option<(String, &'static str)> {
    generate_bounded_quicklook_png(thumbnailer, path, PREVIEW_MAX_PIXEL_SIZE)
        .map(|bytes| (base64::encode(&bytes), "image/png"))
}

fn is_visual_preview_fallback(ext: Option<&str>, kind: AssetKind) -> bool {
    kind == AssetKind::Office
        || matches!(
            ext,
            Some("doc" | "ppt" | "xls" | "key" | "pages" | "numbers" | "rtf" | "psd" | "ai" | "eps" | "odt" | "odp" | "ods")
        )
}

fn inspect_visual_quicklook_file(
    target: &ResolvedTarget,
    thumbnailer: &dyn QuickLookThumbnailer,
) -> ToolCallResult {
    match try_quicklook_preview(thumbnailer, &target.canonical_path) {
        Some(preview) => build_result(
            target,
            "quicklook_preview",
            None,
            false,
            None,
            Some(
                "Inline text extraction is unavailable for this format; attached a macOS Quick Look preview image."
                    .to_string(),
            ),
            Some(preview),
        ),
        None => build_result(
            target,
            "metadata_only",
            None,
            false,
            None,
            Some(
                "Inline text extraction and Quick Look preview are unavailable for this file; classify from metadata or inspect via absolutePath."
                    .to_string(),
            ),
            None,
        ),
    }
}

fn inspect_metadata_only_file(target: &ResolvedTarget) -> ToolCallResult {
    let reason = if target.kind == AssetKind::Audio {
        "Inline content extraction is unavailable for audio files; classify from metadata/filename or open via absolutePath."
    } else {
        "Inline content extraction is unavailable for this binary or opaque file type; classify from metadata/filename or inspect via absolutePath."
    };

    build_result(
        target,
        "metadata_only",
        None,
        false,
        None,
        Some(reason.to_string()),
        None,
    )
}

fn inspect_pdf_file(
    target: &ResolvedTarget,
    thumbnailer: &dyn QuickLookThumbnailer,
    include_preview: bool,
    max_chars: usize,
) -> ToolCallResult {
    // Keep PDFKit's authoritative `Some("")` for scanned/image-only PDFs; only fall back to
    // pure-Rust stream scanning when native PDFKit is unavailable or failed to open the file (`None`).
    let extracted_raw = extract_pdf_text_native(&target.canonical_path, max_chars.saturating_add(1))
        .or_else(|| extract_pdf_text_fallback(&target.canonical_path))
        .unwrap_or_default();
    let trimmed = extracted_raw.trim();
    let is_sparse = trimmed.chars().count() < SPARSE_TEXT_THRESHOLD;

    let preview = if include_preview || is_sparse {
        try_quicklook_preview(thumbnailer, &target.canonical_path)
    } else {
        None
    };

    if trimmed.is_empty() {
        let note = if preview.is_some() {
            "No embedded text was found in this PDF (likely a scanned worksheet or image-only PDF); attached a Quick Look preview image."
                .to_string()
        } else {
            "No embedded text was found in this PDF and Quick Look preview was unavailable."
                .to_string()
        };
        let mode = if preview.is_some() {
            "quicklook_preview"
        } else {
            "metadata_only"
        };
        return build_result(target, mode, None, false, Some(0), Some(note), preview);
    }

    let (text, truncated, total_chars) = truncate_chars(trimmed, max_chars);
    let mut notes = Vec::new();
    if truncated {
        notes.push(format!(
            "Text truncated to {max_chars} characters (original length: {total_chars} characters)."
        ));
    }
    if is_sparse && preview.is_some() {
        notes.push(
            "Extracted PDF text was sparse; attached a Quick Look preview image for visual context."
                .to_string(),
        );
    } else if (is_sparse || include_preview) && preview.is_none() {
        notes.push("Quick Look preview image was unavailable for this PDF.".to_string());
    }
    let note = if notes.is_empty() {
        None
    } else {
        Some(notes.join(" "))
    };

    build_result(
        target,
        "pdf_text",
        Some(text),
        truncated,
        Some(total_chars),
        note,
        preview,
    )
}

fn is_pdf_delimiter_or_ws(byte: u8) -> bool {
    byte.is_ascii_whitespace()
        || matches!(
            byte,
            b'(' | b')' | b'<' | b'>' | b'[' | b']' | b'{' | b'}' | b'/' | b'%'
        )
}

fn find_pdf_keyword(bytes: &[u8], start: usize, kw: &[u8]) -> Option<usize> {
    if kw.is_empty() || start >= bytes.len() || kw.len() > bytes.len() - start {
        return None;
    }
    let mut i = start;
    while i + kw.len() <= bytes.len() {
        if &bytes[i..i + kw.len()] == kw {
            let left_ok = i == 0 || is_pdf_delimiter_or_ws(bytes[i - 1]);
            let right_ok =
                i + kw.len() == bytes.len() || is_pdf_delimiter_or_ws(bytes[i + kw.len()]);
            if left_ok && right_ok {
                return Some(i);
            }
        }
        i += 1;
    }
    None
}

fn has_pdf_text_operator(block: &[u8]) -> bool {
    find_pdf_keyword(block, 0, b"Tj").is_some() || find_pdf_keyword(block, 0, b"TJ").is_some()
}

fn is_printable_pdf_text(text: &str) -> bool {
    let mut total = 0usize;
    let mut bad = 0usize;
    for ch in text.chars() {
        total += 1;
        if ch == '\u{FFFD}' || (ch.is_control() && !matches!(ch, '\n' | '\r' | '\t')) {
            bad += 1;
        }
    }
    total > 0 && bad.saturating_mul(5) <= total
}

/// Minimal pure-Rust fallback for uncompressed PDF text streams (`BT ... ET` with `Tj`/`TJ`),
/// used on non-macOS targets or if native PDFKit cannot open the PDF.
fn extract_pdf_text_fallback(path: &Path) -> Option<String> {
    let file = fs::File::open(path).ok()?;
    let mut raw = Vec::new();
    file.take(MAX_XML_ENTRY_BYTES).read_to_end(&mut raw).ok()?;

    let mut chunks = Vec::new();
    let mut pos = 0;
    while let Some(bt_idx) = find_pdf_keyword(&raw, pos, b"BT") {
        let bt_end = bt_idx + 2;
        let Some(et_idx) = find_pdf_keyword(&raw, bt_end, b"ET") else {
            break;
        };
        let block = &raw[bt_end..et_idx];
        pos = et_idx + 2;

        if !has_pdf_text_operator(block) {
            continue;
        }

        let mut block_bytes = Vec::new();
        let mut i = 0;
        while i < block.len() {
            if block[i] == b'(' {
                i += 1;
                let mut depth = 1usize;
                let mut current = Vec::new();
                while i < block.len() && depth > 0 {
                    match block[i] {
                        b'\\' if i + 1 < block.len() => {
                            i += 1;
                            match block[i] {
                                b'n' => current.push(b'\n'),
                                b'r' => current.push(b'\r'),
                                b't' => current.push(b'\t'),
                                other => current.push(other),
                            }
                        }
                        b'(' => {
                            depth += 1;
                            current.push(b'(');
                        }
                        b')' => {
                            depth -= 1;
                            if depth > 0 {
                                current.push(b')');
                            }
                        }
                        other => current.push(other),
                    }
                    i += 1;
                }
                if !current.is_empty() {
                    block_bytes.extend_from_slice(&current);
                }
            } else {
                i += 1;
            }
        }

        let decoded = String::from_utf8_lossy(&block_bytes);
        let trimmed = decoded.trim();
        if !trimmed.is_empty() && is_printable_pdf_text(trimmed) {
            chunks.push(trimmed.to_string());
        }
    }

    if chunks.is_empty() {
        None
    } else {
        Some(chunks.join("\n\n"))
    }
}

fn inspect_ooxml_file(
    target: &ResolvedTarget,
    ext: &str,
    thumbnailer: &dyn QuickLookThumbnailer,
    include_preview: bool,
    max_chars: usize,
) -> ToolCallResult {
    let extracted_raw =
        extract_ooxml_text(&target.canonical_path, ext, max_chars).unwrap_or_default();
    let trimmed = extracted_raw.trim();
    let is_sparse = trimmed.chars().count() < SPARSE_TEXT_THRESHOLD;

    let preview = if include_preview || is_sparse {
        try_quicklook_preview(thumbnailer, &target.canonical_path)
    } else {
        None
    };

    if trimmed.is_empty() {
        let note = if preview.is_some() {
            "No readable text was extracted from this Office document; attached a Quick Look preview image."
                .to_string()
        } else {
            "No readable text could be extracted from this Office document and Quick Look preview was unavailable."
                .to_string()
        };
        let mode = if preview.is_some() {
            "quicklook_preview"
        } else {
            "metadata_only"
        };
        return build_result(target, mode, None, false, Some(0), Some(note), preview);
    }

    let (text, truncated, total_chars) = truncate_chars(trimmed, max_chars);
    let mut notes = Vec::new();
    if truncated {
        notes.push(format!(
            "Text truncated to {max_chars} characters (original length: {total_chars} characters)."
        ));
    }
    if is_sparse && preview.is_some() {
        notes.push(
            "Extracted text was sparse; attached a Quick Look preview image for visual context."
                .to_string(),
        );
    } else if (is_sparse || include_preview) && preview.is_none() {
        notes.push("Quick Look preview image was unavailable for this document.".to_string());
    }
    let note = if notes.is_empty() {
        None
    } else {
        Some(notes.join(" "))
    };

    build_result(
        target,
        "ooxml_text",
        Some(text),
        truncated,
        Some(total_chars),
        note,
        preview,
    )
}

fn read_zip_entry_string(
    archive: &mut zip::ZipArchive<fs::File>,
    name: &str,
    remaining_budget: &mut u64,
) -> Option<String> {
    if *remaining_budget == 0 {
        return None;
    }
    let entry = archive.by_name(name).ok()?;
    let cap = MAX_XML_ENTRY_BYTES.min(*remaining_budget);
    let mut buf = Vec::new();
    entry.take(cap).read_to_end(&mut buf).ok()?;
    *remaining_budget = remaining_budget.saturating_sub(buf.len() as u64);
    Some(String::from_utf8_lossy(&buf).into_owned())
}

fn extract_ooxml_text(path: &Path, ext: &str, max_chars: usize) -> Result<String, String> {
    extract_ooxml_text_with_budget(path, ext, max_chars, MAX_TOTAL_XML_BYTES)
}

fn extract_ooxml_text_with_budget(
    path: &Path,
    ext: &str,
    max_chars: usize,
    total_byte_budget: u64,
) -> Result<String, String> {
    let file = fs::File::open(path).map_err(|e| e.to_string())?;
    let mut archive = zip::ZipArchive::new(file).map_err(|e| e.to_string())?;
    let mut remaining_budget = total_byte_budget;
    let char_budget = max_chars.saturating_add(1);

    match ext {
        "docx" => {
            let xml = read_zip_entry_string(&mut archive, "word/document.xml", &mut remaining_budget)
                .ok_or_else(|| "Missing word/document.xml".to_string())?;
            Ok(extract_xml_text_runs(&xml, "w:t", "w:p", Some("w:tab"), Some("w:br")))
        }
        "pptx" => {
            let mut slides: Vec<(usize, String)> = Vec::new();
            for i in 0..archive.len() {
                let Ok(entry) = archive.by_index(i) else {
                    continue;
                };
                let name = entry.name().to_string();
                if let Some(num) = parse_numbered_xml_entry(&name, "ppt/slides/slide", ".xml") {
                    slides.push((num, name));
                }
            }
            slides.sort_by_key(|(num, _)| *num);

            let mut out = Vec::new();
            let mut total_chars = 0usize;
            for (num, name) in slides.into_iter().take(MAX_OOXML_PARTS) {
                if remaining_budget == 0 || total_chars >= char_budget {
                    break;
                }
                if let Some(xml) = read_zip_entry_string(&mut archive, &name, &mut remaining_budget)
                {
                    let slide_text =
                        extract_xml_text_runs(&xml, "a:t", "a:p", None, Some("a:br"));
                    let trimmed = slide_text.trim();
                    if !trimmed.is_empty() {
                        let section = format!("--- Slide {num} ---\n{trimmed}");
                        total_chars = total_chars.saturating_add(section.chars().count() + 2);
                        out.push(section);
                    }
                }
            }
            Ok(out.join("\n\n"))
        }
        "xlsx" => {
            let shared_strings =
                read_zip_entry_string(&mut archive, "xl/sharedStrings.xml", &mut remaining_budget)
                    .map(|xml| parse_xlsx_shared_strings(&xml))
                    .unwrap_or_default();

            let mut sheets: Vec<(usize, String)> = Vec::new();
            for i in 0..archive.len() {
                let Ok(entry) = archive.by_index(i) else {
                    continue;
                };
                let name = entry.name().to_string();
                if let Some(num) = parse_numbered_xml_entry(&name, "xl/worksheets/sheet", ".xml") {
                    sheets.push((num, name));
                }
            }
            sheets.sort_by_key(|(num, _)| *num);

            let mut out = Vec::new();
            let mut total_chars = 0usize;
            for (num, name) in sheets.into_iter().take(MAX_OOXML_PARTS) {
                if remaining_budget == 0 || total_chars >= char_budget {
                    break;
                }
                if let Some(xml) = read_zip_entry_string(&mut archive, &name, &mut remaining_budget)
                {
                    let sheet_text = extract_xlsx_sheet(&xml, &shared_strings);
                    let trimmed = sheet_text.trim();
                    if !trimmed.is_empty() {
                        let section = format!("--- Sheet {num} ---\n{trimmed}");
                        total_chars = total_chars.saturating_add(section.chars().count() + 2);
                        out.push(section);
                    }
                }
            }
            Ok(out.join("\n\n"))
        }
        _ => Ok(String::new()),
    }
}

fn parse_numbered_xml_entry(name: &str, prefix: &str, suffix: &str) -> Option<usize> {
    let rest = name.strip_prefix(prefix)?.strip_suffix(suffix)?;
    if rest.is_empty() || !rest.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    rest.parse::<usize>().ok()
}

fn extract_xml_text_runs(
    xml: &str,
    text_tag: &str,
    para_tag: &str,
    tab_tag: Option<&str>,
    br_tag: Option<&str>,
) -> String {
    let mut out = String::new();
    let mut in_text = false;
    let bytes = xml.as_bytes();
    let mut i = 0;

    while i < bytes.len() {
        if bytes[i] == b'<' {
            let Some(rel_end) = xml[i..].find('>') else {
                break;
            };
            let tag_raw = &xml[i + 1..i + rel_end];
            let is_closing = tag_raw.starts_with('/');
            let is_self_closing = tag_raw.ends_with('/');
            let tag_name = tag_raw
                .trim_start_matches('/')
                .trim_end_matches('/')
                .split(|c: char| c.is_ascii_whitespace())
                .next()
                .unwrap_or("");

            if tag_name == text_tag {
                if is_closing {
                    in_text = false;
                } else if !is_self_closing {
                    in_text = true;
                }
            } else if tag_name == para_tag && is_closing {
                if !out.ends_with('\n') && !out.is_empty() {
                    out.push('\n');
                }
            } else if tab_tag == Some(tag_name) && !is_closing {
                out.push('\t');
            } else if br_tag == Some(tag_name) && !is_closing {
                out.push('\n');
            }

            i += rel_end + 1;
        } else {
            let next_lt = xml[i..].find('<').map(|rel| i + rel).unwrap_or(bytes.len());
            if in_text {
                out.push_str(&unescape_xml(&xml[i..next_lt]));
            }
            i = next_lt;
        }
    }

    out
}

/// Finds the next XML open tag `<{tag}` followed by a valid tag-name delimiter (`>`, `/`, or ASCII whitespace).
/// Returns `(tag_start, tag_end_exclusive, is_self_closing)`.
fn find_xml_open_tag(haystack: &str, tag: &str) -> Option<(usize, usize, bool)> {
    let needle = format!("<{tag}");
    let bytes = haystack.as_bytes();
    let mut search_from = 0;

    while let Some(rel) = haystack[search_from..].find(&needle) {
        let start = search_from + rel;
        let after_name = start + needle.len();
        let valid_delim = bytes
            .get(after_name)
            .is_some_and(|b| matches!(b, b'>' | b'/' | b' ' | b'\t' | b'\r' | b'\n'));
        if !valid_delim {
            search_from = after_name;
            continue;
        }
        let gt_rel = haystack[after_name..].find('>')?;
        let end_exclusive = after_name + gt_rel + 1;
        let is_self_closing = haystack[start..end_exclusive].ends_with("/>");
        return Some((start, end_exclusive, is_self_closing));
    }

    None
}

fn parse_xlsx_shared_strings(xml: &str) -> Vec<String> {
    let mut strings = Vec::new();
    let mut pos = 0;
    while let Some((rel_start, rel_end, is_self_closing)) = find_xml_open_tag(&xml[pos..], "si") {
        let si_start = pos + rel_start;
        let open_end = pos + rel_end;
        if is_self_closing {
            strings.push(String::new());
            pos = open_end;
            continue;
        }
        let Some(si_end_rel) = xml[open_end..].find("</si>") else {
            break;
        };
        let si_block = &xml[si_start..open_end + si_end_rel];
        let text = extract_xml_text_runs(si_block, "t", "si", None, None);
        strings.push(text);
        pos = open_end + si_end_rel + 5;
    }
    strings
}

fn extract_xlsx_sheet(xml: &str, shared_strings: &[String]) -> String {
    let mut rows = Vec::new();
    let mut pos = 0;

    while let Some((rel_start, rel_end, is_self_closing)) = find_xml_open_tag(&xml[pos..], "row") {
        let open_end = pos + rel_end;
        if is_self_closing {
            pos = open_end;
            continue;
        }
        let Some(row_end_rel) = xml[open_end..].find("</row>") else {
            break;
        };
        let row_block = &xml[pos + rel_start..open_end + row_end_rel];

        let mut cells = Vec::new();
        let mut cpos = 0;
        while let Some((c_rel_start, c_rel_end, c_self_closing)) =
            find_xml_open_tag(&row_block[cpos..], "c")
        {
            let c_start = cpos + c_rel_start;
            let c_open_end = cpos + c_rel_end;
            if c_self_closing {
                cpos = c_open_end;
                continue;
            }
            let open_tag = &row_block[c_start..c_open_end];
            let Some(c_end_rel) = row_block[c_open_end..].find("</c>") else {
                break;
            };
            let cell_block = &row_block[c_start..c_open_end + c_end_rel];
            let cell_type = extract_xml_attr(open_tag, "t");

            let value = match cell_type.as_deref() {
                Some("s") => extract_first_tag_text(cell_block, "v")
                    .and_then(|raw| raw.trim().parse::<usize>().ok())
                    .and_then(|idx| shared_strings.get(idx))
                    .cloned(),
                Some("inlineStr") => {
                    let t = extract_xml_text_runs(cell_block, "t", "is", None, None);
                    if t.is_empty() {
                        None
                    } else {
                        Some(t)
                    }
                }
                _ => extract_first_tag_text(cell_block, "v"),
            };

            if let Some(val) = value {
                let trimmed = val.trim();
                if !trimmed.is_empty() {
                    cells.push(trimmed.to_string());
                }
            }
            cpos = c_open_end + c_end_rel + 4;
        }

        if !cells.is_empty() {
            rows.push(cells.join("\t"));
        }
        pos = open_end + row_end_rel + 6;
    }

    rows.join("\n")
}

fn extract_xml_attr(tag: &str, attr_name: &str) -> Option<String> {
    let bytes = tag.as_bytes();
    let pat = format!("{attr_name}=");
    let mut search_from = 0;

    while let Some(rel) = tag[search_from..].find(&pat) {
        let start = search_from + rel;
        let preceded_by_ws = start > 0 && bytes[start - 1].is_ascii_whitespace();
        let val_start = start + pat.len();
        if preceded_by_ws {
            if let Some(&quote) = bytes.get(val_start) {
                if quote == b'"' || quote == b'\'' {
                    let rest = &tag[val_start + 1..];
                    if let Some(end) = rest.find(quote as char) {
                        return Some(rest[..end].to_string());
                    }
                }
            }
        }
        search_from = val_start;
    }

    None
}

fn extract_first_tag_text(block: &str, tag: &str) -> Option<String> {
    let close = format!("</{tag}>");
    let mut pos = 0;
    while let Some((_, rel_end, is_self_closing)) = find_xml_open_tag(&block[pos..], tag) {
        let content_start = pos + rel_end;
        if is_self_closing {
            pos = content_start;
            continue;
        }
        let end = block[content_start..].find(&close)?;
        return Some(unescape_xml(&block[content_start..content_start + end]));
    }
    None
}

fn unescape_xml(input: &str) -> String {
    if !input.contains('&') {
        return input.to_string();
    }
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        let after_amp = &rest[amp + 1..];
        if let Some(semi) = after_amp.find(';') {
            let entity = &after_amp[..semi];
            match entity {
                "amp" => out.push('&'),
                "lt" => out.push('<'),
                "gt" => out.push('>'),
                "quot" => out.push('"'),
                "apos" => out.push('\''),
                _ if entity.starts_with("#x") || entity.starts_with("#X") => {
                    if let Some(ch) = u32::from_str_radix(&entity[2..], 16)
                        .ok()
                        .and_then(char::from_u32)
                    {
                        out.push(ch);
                    }
                }
                _ if entity.starts_with('#') => {
                    if let Some(ch) = entity[1..].parse::<u32>().ok().and_then(char::from_u32) {
                        out.push(ch);
                    }
                }
                _ => {
                    out.push('&');
                    out.push_str(entity);
                    out.push(';');
                }
            }
            rest = &after_amp[semi + 1..];
        } else {
            out.push('&');
            rest = after_amp;
        }
    }
    out.push_str(rest);
    out
}

fn inspect_image_file(
    target: &ResolvedTarget,
    thumbnailer: &dyn QuickLookThumbnailer,
) -> ToolCallResult {
    let direct_mime = direct_mcp_image_mime(&target.mime_type);
    let within_byte_budget = target.size_bytes <= IMAGE_MAX_RAW_BYTES;

    if let (Some(mime), true) = (direct_mime, within_byte_budget) {
        if let Ok(file) = fs::File::open(&target.canonical_path) {
            let mut bytes = Vec::new();
            if file
                .take(IMAGE_MAX_RAW_BYTES.saturating_add(1))
                .read_to_end(&mut bytes)
                .is_ok()
                && (bytes.len() as u64) <= IMAGE_MAX_RAW_BYTES
            {
                let needs_downscale = image_dimensions(&bytes)
                    .map(|(w, h)| w > IMAGE_MAX_PIXEL_SIZE || h > IMAGE_MAX_PIXEL_SIZE)
                    .unwrap_or(false);
                if !needs_downscale {
                    return build_result(
                        target,
                        "image",
                        None,
                        false,
                        None,
                        None,
                        Some((base64::encode(&bytes), mime)),
                    );
                }
            }
        }
    }

    // Oversized or non-standard image: downscale via native ImageIO, then bounded Quick Look fallback.
    if let Some(jpeg_bytes) =
        downscale_image_jpeg_native(&target.canonical_path, IMAGE_MAX_PIXEL_SIZE)
    {
        if (jpeg_bytes.len() as u64) <= IMAGE_MAX_RAW_BYTES {
            return build_result(
                target,
                "image",
                None,
                false,
                None,
                Some(format!(
                    "Image downscaled to fit within {IMAGE_MAX_PIXEL_SIZE}px and MCP size budget."
                )),
                Some((base64::encode(&jpeg_bytes), "image/jpeg")),
            );
        }
    }

    match generate_bounded_quicklook_png(thumbnailer, &target.canonical_path, IMAGE_MAX_PIXEL_SIZE)
    {
        Some(png_bytes) => build_result(
            target,
            "image",
            None,
            false,
            None,
            Some(format!(
                "Image rendered via Quick Look preview to fit within {IMAGE_MAX_PIXEL_SIZE}px and MCP size budget."
            )),
            Some((base64::encode(&png_bytes), "image/png")),
        ),
        None => build_result(
            target,
            "metadata_only",
            None,
            false,
            None,
            Some(
                "Image exceeds inline size budget and could not be downscaled within the MCP byte limit; inspect via absolutePath."
                    .to_string(),
            ),
            None,
        ),
    }
}

fn is_raster_image(target: &ResolvedTarget) -> bool {
    target.kind == AssetKind::Image && target.mime_type != "image/svg+xml"
}

fn direct_mcp_image_mime(mime_type: &str) -> Option<&'static str> {
    match mime_type {
        "image/png" => Some("image/png"),
        "image/jpeg" => Some("image/jpeg"),
        "image/gif" => Some("image/gif"),
        "image/webp" => Some("image/webp"),
        _ => None,
    }
}

fn image_dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    // PNG: 8-byte signature + IHDR chunk (width at 16..20, height at 20..24)
    if bytes.len() >= 24 && &bytes[0..8] == b"\x89PNG\r\n\x1a\n" && &bytes[12..16] == b"IHDR" {
        let w = u32::from_be_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]);
        let h = u32::from_be_bytes([bytes[20], bytes[21], bytes[22], bytes[23]]);
        return Some((w, h));
    }
    // GIF: GIF87a / GIF89a (little-endian u16 width at 6..8, height at 8..10)
    if bytes.len() >= 10 && (&bytes[0..6] == b"GIF87a" || &bytes[0..6] == b"GIF89a") {
        let w = u16::from_le_bytes([bytes[6], bytes[7]]) as u32;
        let h = u16::from_le_bytes([bytes[8], bytes[9]]) as u32;
        return Some((w, h));
    }
    // JPEG: scan markers for SOF0 (0xC0) / SOF2 (0xC2)
    if bytes.len() >= 4 && bytes[0] == 0xFF && bytes[1] == 0xD8 {
        let mut i = 2;
        while i + 9 < bytes.len() {
            if bytes[i] != 0xFF {
                i += 1;
                continue;
            }
            let marker = bytes[i + 1];
            if marker == 0xD8 || marker == 0xD9 || marker == 0x01 || (0xD0..=0xD7).contains(&marker)
            {
                i += 2;
                continue;
            }
            if i + 4 > bytes.len() {
                break;
            }
            let seg_len = u16::from_be_bytes([bytes[i + 2], bytes[i + 3]]) as usize;
            if matches!(marker, 0xC0 | 0xC1 | 0xC2 | 0xC3) && i + 9 <= bytes.len() {
                let h = u16::from_be_bytes([bytes[i + 5], bytes[i + 6]]) as u32;
                let w = u16::from_be_bytes([bytes[i + 7], bytes[i + 8]]) as u32;
                return Some((w, h));
            }
            if seg_len < 2 {
                break;
            }
            i += 2 + seg_len;
        }
    }
    // WebP: RIFF....WEBP followed by VP8X, VP8 , or VP8L chunk
    if bytes.len() >= 20 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        match &bytes[12..16] {
            b"VP8X" if bytes.len() >= 30 => {
                let w = 1 + u32::from_le_bytes([bytes[24], bytes[25], bytes[26], 0]);
                let h = 1 + u32::from_le_bytes([bytes[27], bytes[28], bytes[29], 0]);
                return Some((w, h));
            }
            b"VP8 " if bytes.len() >= 30 && &bytes[23..26] == b"\x9d\x01\x2a" => {
                let w = (u16::from_le_bytes([bytes[26], bytes[27]]) & 0x3FFF) as u32;
                let h = (u16::from_le_bytes([bytes[28], bytes[29]]) & 0x3FFF) as u32;
                return Some((w, h));
            }
            b"VP8L" if bytes.len() >= 25 && bytes[20] == 0x2F => {
                let bits = u32::from_le_bytes([bytes[21], bytes[22], bytes[23], bytes[24]]);
                let w = (bits & 0x3FFF) + 1;
                let h = ((bits >> 14) & 0x3FFF) + 1;
                return Some((w, h));
            }
            _ => {}
        }
    }
    None
}

fn trim_incomplete_utf8_tail(raw: &mut Vec<u8>) {
    // Drop trailing bytes of an incomplete multi-byte UTF-8 sequence split by a byte cap.
    let len = raw.len();
    for back in 1..=3.min(len) {
        let byte = raw[len - back];
        if byte < 0x80 {
            return;
        }
        if (byte & 0xC0) == 0xC0 {
            let expected_len = if byte >= 0xF0 {
                4
            } else if byte >= 0xE0 {
                3
            } else {
                2
            };
            if back < expected_len {
                raw.truncate(len - back);
            }
            return;
        }
    }
}

fn inspect_text_file(target: &ResolvedTarget, max_chars: usize) -> ToolCallResult {
    let file = match fs::File::open(&target.canonical_path) {
        Ok(f) => f,
        Err(err) => return ToolCallResult::error(format!("Failed to open file: {err}")),
    };

    let read_limit = MAX_TEXT_READ_BYTES.min((max_chars as u64).saturating_mul(4).saturating_add(4096));
    let mut raw = Vec::new();
    if let Err(err) = file.take(read_limit.saturating_add(1)).read_to_end(&mut raw) {
        return ToolCallResult::error(format!("Failed to read text file: {err}"));
    }

    let hit_byte_cap = raw.len() as u64 > read_limit;
    if hit_byte_cap {
        raw.truncate(read_limit as usize);
        trim_incomplete_utf8_tail(&mut raw);
    }

    let decoded = String::from_utf8_lossy(&raw);
    let (text, mut truncated, decoded_chars) = truncate_chars(&decoded, max_chars);
    if hit_byte_cap {
        truncated = true;
    }

    let total_chars = if hit_byte_cap {
        None
    } else {
        Some(decoded_chars)
    };

    let note = if truncated {
        Some(match total_chars {
            Some(total) => format!(
                "Text truncated to {max_chars} characters (original length: {total} characters)."
            ),
            None => format!(
                "Text truncated to {max_chars} characters (file exceeded inline read cap)."
            ),
        })
    } else {
        None
    };

    build_result(
        target,
        "text",
        Some(text),
        truncated,
        total_chars,
        note,
        None,
    )
}

fn truncate_chars(text: &str, max_chars: usize) -> (String, bool, usize) {
    let total_chars = text.chars().count();
    if total_chars <= max_chars {
        return (text.to_string(), false, total_chars);
    }
    let truncated: String = text.chars().take(max_chars).collect();
    (truncated, true, total_chars)
}

fn build_result(
    target: &ResolvedTarget,
    extraction_mode: &'static str,
    extracted_text: Option<String>,
    truncated: bool,
    total_chars: Option<usize>,
    note: Option<String>,
    image: Option<(String, &'static str)>,
) -> ToolCallResult {
    let payload = InspectItemPayload {
        source: target.source,
        relative_path: target.relative_path.clone(),
        asset_id: target.asset_id.clone(),
        title: target.title.clone(),
        subfolder: target.subfolder.clone(),
        filename: target.filename.clone(),
        absolute_path: target.canonical_path.to_string_lossy().into_owned(),
        mime_type: target.mime_type.clone(),
        kind: target.kind.as_str(),
        size_bytes: target.size_bytes,
        extraction_mode,
        extracted_text,
        truncated,
        total_chars,
        preview_included: image.is_some(),
        note,
    };

    let text = match serde_json::to_string_pretty(&payload) {
        Ok(json) => json,
        Err(err) => {
            return ToolCallResult::error(format!(
                "Failed to serialize inspect_item response: {err}"
            ))
        }
    };

    let mut content = vec![ToolContent::Text { text }];
    if let Some((data, mime_type)) = image {
        content.push(ToolContent::Image {
            data,
            mime_type: mime_type.to_string(),
        });
    }

    ToolCallResult {
        content,
        is_error: false,
    }
}

fn extension_lower(filename: &str) -> Option<String> {
    Path::new(filename)
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase())
}

fn is_text_extension(ext: Option<&str>, mime_type: &str) -> bool {
    matches!(
        ext,
        Some(
            "txt"
                | "md"
                | "markdown"
                | "csv"
                | "tsv"
                | "json"
                | "html"
                | "htm"
                | "svg"
                | "xml"
                | "yaml"
                | "yml"
                | "toml"
        )
    ) || mime_type.starts_with("text/")
        || mime_type == "application/json"
        || mime_type == "image/svg+xml"
}

fn suggest_title(filename: &str) -> String {
    let stem = Path::new(filename)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or(filename);
    let cleaned = stem.replace(['_', '-'], " ");
    let collapsed: String = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
    if collapsed.is_empty() {
        filename.to_string()
    } else {
        collapsed
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::sync::{Arc, Mutex};

    use serde_json::{json, Value};
    use tempfile::TempDir;

    use crate::mcp::McpServer;
    use crate::quicklook::{QuickLookThumbnailer, ThumbnailError};
    use crate::vault::{CreateTextAssetInput, ImportFileAssetsInput, Vault};

    const FAKE_PREVIEW_PNG: &[u8] = b"\x89PNG\r\n\x1a\nfake-quicklook-preview";

    struct FakeThumbnailer {
        calls: Mutex<Vec<(PathBuf, u32)>>,
        result: Mutex<Result<Vec<u8>, String>>,
    }

    impl FakeThumbnailer {
        fn returning_png() -> Self {
            Self {
                calls: Mutex::new(Vec::new()),
                result: Mutex::new(Ok(FAKE_PREVIEW_PNG.to_vec())),
            }
        }

        fn unavailable() -> Self {
            Self {
                calls: Mutex::new(Vec::new()),
                result: Mutex::new(Err("unavailable".to_string())),
            }
        }

        fn calls(&self) -> Vec<(PathBuf, u32)> {
            self.calls.lock().expect("calls lock").clone()
        }
    }

    impl QuickLookThumbnailer for FakeThumbnailer {
        fn generate_png(&self, path: &Path, max_pixel_size: u32) -> Result<Vec<u8>, ThumbnailError> {
            self.calls
                .lock()
                .expect("calls lock")
                .push((path.to_path_buf(), max_pixel_size));
            match &*self.result.lock().expect("result lock") {
                Ok(bytes) => Ok(bytes.clone()),
                Err(msg) => Err(ThumbnailError::Unavailable(msg.clone())),
            }
        }
    }

    #[test]
    fn inspect_item_rejects_invalid_args_path_traversal_symlinks_and_missing_or_text_only_assets() {
        #[cfg(unix)]
        use std::os::unix::fs::symlink;

        let temp = TempDir::new().expect("tempdir");
        let mut vault = Vault::create(&temp.path().join("Vault")).expect("create vault");
        let outside = temp.path().join("secret.txt");
        fs::write(&outside, "top secret outside vault").expect("write outside");

        #[cfg(unix)]
        symlink(&outside, vault.inbox_dir().join("escape.txt")).expect("symlink inbox escape");

        let text_asset = vault
            .create_text_asset(CreateTextAssetInput {
                title: "Circle Time Chant".to_string(),
                notes_markdown: "Clap along".to_string(),
                ..Default::default()
            })
            .expect("create text asset");

        let source_file = temp.path().join("handout.txt");
        fs::write(&source_file, "hello").expect("write source");
        let imported = vault
            .import_file_assets(ImportFileAssetsInput {
                source_paths: vec![source_file.to_string_lossy().into_owned()],
                ..Default::default()
            })
            .expect("import asset");
        let missing_asset_id = imported.assets[0].id.clone();
        let asset_disk_path = vault
            .resolve_asset_path(&missing_asset_id)
            .expect("asset path");
        fs::remove_file(&asset_disk_path).expect("delete asset file on disk");

        // Also test an asset whose on-disk file was replaced by a symlink escaping vault/assets/
        let escape_source = temp.path().join("ok.txt");
        fs::write(&escape_source, "ok").expect("write ok");
        let escape_imported = vault
            .import_file_assets(ImportFileAssetsInput {
                source_paths: vec![escape_source.to_string_lossy().into_owned()],
                ..Default::default()
            })
            .expect("import escape asset");
        let escape_asset_id = escape_imported.assets[0].id.clone();
        let escape_disk_path = vault
            .resolve_asset_path(&escape_asset_id)
            .expect("escape path");
        #[cfg(unix)]
        {
            fs::remove_file(&escape_disk_path).expect("remove original");
            symlink(&outside, &escape_disk_path).expect("symlink asset escape");
        }

        let thumb = Arc::new(FakeThumbnailer::unavailable());
        let mut server = McpServer::new(vault).with_thumbnailer(thumb);

        // Verify tools/list advertises inspect_item with readOnlyHint: true
        let list_resp = server
            .handle_line(&json!({ "jsonrpc": "2.0", "id": 0, "method": "tools/list" }).to_string())
            .expect("tools/list response");
        let tools = list_resp.result.expect("result")["tools"]
            .as_array()
            .expect("tools array")
            .clone();
        let inspect_def = tools
            .iter()
            .find(|t| t["name"] == "inspect_item")
            .expect("inspect_item listed");
        assert_eq!(inspect_def["annotations"]["readOnlyHint"], true);
        assert_eq!(inspect_def["annotations"]["destructiveHint"], false);

        let mut check_error = |args: Value, expected_substr: &str, label: &str| {
            let req = json!({
                "jsonrpc": "2.0",
                "id": 1,
                "method": "tools/call",
                "params": { "name": "inspect_item", "arguments": args }
            });
            let resp = server
                .handle_line(&req.to_string())
                .expect("tool response");
            let result = resp.result.expect("tool result");
            assert_eq!(
                result["isError"], true,
                "expected isError=true for {label}, got: {result}"
            );
            let msg = result["content"][0]["text"]
                .as_str()
                .unwrap_or("")
                .to_lowercase();
            assert!(
                msg.contains(expected_substr),
                "expected error for {label} to contain '{expected_substr}', got: {msg}"
            );
        };

        check_error(json!({}), "exactly one", "neither relative_path nor asset_id");
        check_error(
            json!({ "relative_path": "a.txt", "asset_id": "123" }),
            "exactly one",
            "both relative_path and asset_id",
        );
        check_error(
            json!({ "relative_path": "../vault.db" }),
            "vault/inbox",
            "inbox parent traversal",
        );
        check_error(
            json!({ "relative_path": outside.to_string_lossy() }),
            "invalid inbox",
            "inbox absolute path",
        );
        #[cfg(unix)]
        check_error(
            json!({ "relative_path": "escape.txt" }),
            "regular file",
            "inbox symlink escape",
        );
        check_error(
            json!({ "relative_path": "does-not-exist.txt" }),
            "not found",
            "missing inbox file",
        );
        check_error(
            json!({ "asset_id": "nonexistent-id" }),
            "not found",
            "missing asset id",
        );
        check_error(
            json!({ "asset_id": text_asset.id }),
            "text-only",
            "text-only asset",
        );
        check_error(
            json!({ "asset_id": missing_asset_id }),
            "missing",
            "missing asset file on disk",
        );
        #[cfg(unix)]
        check_error(
            json!({ "asset_id": escape_asset_id }),
            "regular file",
            "asset symlink escape",
        );
    }

    #[test]
    fn inspect_item_reads_text_formats_and_truncates_cleanly_to_max_chars() {
        let temp = TempDir::new().expect("tempdir");
        let mut vault = Vault::create(&temp.path().join("Vault")).expect("create vault");

        // Inbox Markdown in subfolder
        let weather_dir = vault.inbox_dir().join("Weather");
        fs::create_dir_all(&weather_dir).expect("create subfolder");
        let md_path = weather_dir.join("raindrop-notes.md");
        fs::write(&md_path, "# Raindrop Song\nTap fingers softly on the floor.").expect("write md");

        // Inbox SVG & JSON & CSV & HTML
        fs::write(
            vault.inbox_dir().join("cloud.svg"),
            "<svg xmlns=\"http://www.w3.org/2000/svg\"><text>Fluffy Cloud</text></svg>",
        )
        .expect("write svg");
        fs::write(vault.inbox_dir().join("data.json"), "{\"theme\":\"Spring\"}")
            .expect("write json");
        fs::write(vault.inbox_dir().join("roster.csv"), "name,group\nMaya,Sun\n")
            .expect("write csv");
        fs::write(
            vault.inbox_dir().join("sheet.html"),
            "<html><body><h1>Seasons</h1></body></html>",
        )
        .expect("write html");

        // File-backed Asset with long text for truncation test
        let long_text_file = temp.path().join("long-lyrics.txt");
        let repeated = "Raindrop ".repeat(50); // 450 chars
        fs::write(&long_text_file, &repeated).expect("write long text");
        let imported = vault
            .import_file_assets(ImportFileAssetsInput {
                source_paths: vec![long_text_file.to_string_lossy().into_owned()],
                ..Default::default()
            })
            .expect("import long text");
        let asset_id = imported.assets[0].id.clone();
        let canonical_asset_path = fs::canonicalize(vault.resolve_asset_path(&asset_id).unwrap())
            .expect("canonical asset path");
        let canonical_md_path = fs::canonicalize(&md_path).expect("canonical md path");

        let thumb = Arc::new(FakeThumbnailer::returning_png());
        let mut server = McpServer::new(vault).with_thumbnailer(thumb.clone());

        let mut invoke = |args: Value| -> Value {
            let req = json!({
                "jsonrpc": "2.0",
                "id": 1,
                "method": "tools/call",
                "params": { "name": "inspect_item", "arguments": args }
            });
            server
                .handle_line(&req.to_string())
                .expect("resp")
                .result
                .expect("result")
        };

        // 1. Inbox Markdown
        let md_res = invoke(json!({ "relative_path": "Weather/raindrop-notes.md" }));
        assert_eq!(md_res["isError"], false);
        let md_payload: Value =
            serde_json::from_str(md_res["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(md_payload["source"], "inbox");
        assert_eq!(md_payload["relativePath"], "Weather/raindrop-notes.md");
        assert_eq!(md_payload["subfolder"], "Weather");
        assert_eq!(md_payload["filename"], "raindrop-notes.md");
        assert_eq!(
            md_payload["absolutePath"],
            canonical_md_path.to_string_lossy().as_ref()
        );
        assert_eq!(md_payload["truncated"], false);
        assert!(md_payload["extractedText"]
            .as_str()
            .unwrap()
            .contains("Raindrop Song"));
        assert_eq!(md_payload["previewIncluded"], false);

        // 2. SVG, JSON, CSV, HTML all return UTF-8 text
        for (rel, needle) in [
            ("cloud.svg", "Fluffy Cloud"),
            ("data.json", "Spring"),
            ("roster.csv", "Maya,Sun"),
            ("sheet.html", "Seasons"),
        ] {
            let res = invoke(json!({ "relative_path": rel }));
            assert_eq!(res["isError"], false, "expected ok for {rel}");
            let payload: Value =
                serde_json::from_str(res["content"][0]["text"].as_str().unwrap()).unwrap();
            assert!(
                payload["extractedText"]
                    .as_str()
                    .unwrap_or("")
                    .contains(needle),
                "expected {rel} text to contain {needle}, got: {payload}"
            );
        }

        // 3. File-backed Asset with max_chars truncation
        let trunc_res = invoke(json!({ "asset_id": asset_id, "max_chars": 40 }));
        assert_eq!(trunc_res["isError"], false);
        let trunc_payload: Value =
            serde_json::from_str(trunc_res["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(trunc_payload["source"], "asset");
        assert_eq!(trunc_payload["assetId"], asset_id);
        assert_eq!(
            trunc_payload["absolutePath"],
            canonical_asset_path.to_string_lossy().as_ref()
        );
        assert_eq!(trunc_payload["truncated"], true);
        assert_eq!(
            trunc_payload["extractedText"].as_str().unwrap().chars().count(),
            40
        );
        assert_eq!(trunc_payload["totalChars"], 450);
        assert!(trunc_payload["note"]
            .as_str()
            .unwrap_or("")
            .to_lowercase()
            .contains("truncat"));
        assert!(
            thumb.calls().is_empty(),
            "text files should not call Quick Look by default"
        );
    }

    #[test]
    fn inspect_item_returns_bounded_mcp_image_blocks_for_images() {
        use crate::mcp::base64;

        // Valid 1x1 red PNG (68 bytes)
        const TINY_PNG: &[u8] = &[
            0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48,
            0x44, 0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x02, 0x00, 0x00,
            0x00, 0x90, 0x77, 0x53, 0xDE, 0x00, 0x00, 0x00, 0x0C, 0x49, 0x44, 0x41, 0x54, 0x08,
            0xD7, 0x63, 0xF8, 0xCF, 0xC0, 0x00, 0x00, 0x03, 0x01, 0x01, 0x00, 0x18, 0xDD, 0x8D,
            0xB0, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
        ];
        // Minimal valid JPEG SOI..EOI bytes for small JPEG test
        const TINY_JPEG: &[u8] = &[
            0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x10, 0x4A, 0x46, 0x49, 0x46, 0x00, 0x01, 0x01, 0x00,
            0x00, 0x01, 0x00, 0x01, 0x00, 0x00, 0xFF, 0xC0, 0x00, 0x0B, 0x08, 0x00, 0x01, 0x00,
            0x01, 0x01, 0x01, 0x11, 0x00, 0xFF, 0xD9,
        ];

        let temp = TempDir::new().expect("tempdir");
        let mut vault = Vault::create(&temp.path().join("Vault")).expect("create vault");

        // Small PNG in Inbox
        fs::write(vault.inbox_dir().join("IMG_4821.png"), TINY_PNG).expect("write png");

        // Oversized PNG (> 1 MiB) in Inbox to exercise byte-budget bounding -> falls back to thumbnailer
        let mut huge_png = TINY_PNG.to_vec();
        huge_png.resize(1_200_000, 0u8);
        fs::write(vault.inbox_dir().join("huge.png"), &huge_png).expect("write huge png");

        // Small JPEG as file-backed Asset
        let jpg_src = temp.path().join("rainbow.jpg");
        fs::write(&jpg_src, TINY_JPEG).expect("write jpg");
        let imported = vault
            .import_file_assets(ImportFileAssetsInput {
                source_paths: vec![jpg_src.to_string_lossy().into_owned()],
                ..Default::default()
            })
            .expect("import jpg");
        let jpg_asset_id = imported.assets[0].id.clone();

        let thumb = Arc::new(FakeThumbnailer::returning_png());
        let mut server = McpServer::new(vault).with_thumbnailer(thumb.clone());

        let mut invoke = |args: Value| -> Value {
            let req = json!({
                "jsonrpc": "2.0",
                "id": 1,
                "method": "tools/call",
                "params": { "name": "inspect_item", "arguments": args }
            });
            server
                .handle_line(&req.to_string())
                .expect("resp")
                .result
                .expect("result")
        };

        // 1. Small PNG returns original PNG bytes directly in MCP image content block
        let png_res = invoke(json!({ "relative_path": "IMG_4821.png" }));
        assert_eq!(png_res["isError"], false);
        let content = png_res["content"].as_array().expect("content array");
        assert_eq!(content.len(), 2, "expected metadata text + image block");
        let meta: Value = serde_json::from_str(content[0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(meta["extractionMode"], "image");
        assert_eq!(meta["previewIncluded"], true);
        assert_eq!(content[1]["type"], "image");
        assert_eq!(content[1]["mimeType"], "image/png");
        let decoded_png = base64::decode(content[1]["data"].as_str().unwrap()).unwrap();
        assert_eq!(decoded_png, TINY_PNG);

        // 2. Small JPEG Asset returns JPEG MCP image block
        let jpg_res = invoke(json!({ "asset_id": jpg_asset_id }));
        assert_eq!(jpg_res["isError"], false);
        let jpg_content = jpg_res["content"].as_array().expect("jpg content");
        assert_eq!(jpg_content.len(), 2);
        assert_eq!(jpg_content[1]["type"], "image");
        assert_eq!(jpg_content[1]["mimeType"], "image/jpeg");
        assert_eq!(
            base64::decode(jpg_content[1]["data"].as_str().unwrap()).unwrap(),
            TINY_JPEG
        );

        // 3. Oversized image is bounded within byte budget (downscaled via ImageIO or thumbnailer)
        let huge_res = invoke(json!({ "relative_path": "huge.png" }));
        assert_eq!(huge_res["isError"], false);
        let huge_content = huge_res["content"].as_array().expect("huge content");
        assert_eq!(huge_content.len(), 2);
        assert_eq!(huge_content[1]["type"], "image");
        let bounded_bytes = base64::decode(huge_content[1]["data"].as_str().unwrap()).unwrap();
        assert!(
            bounded_bytes.len() < huge_png.len(),
            "expected oversized image to be bounded below original {} bytes, got {}",
            huge_png.len(),
            bounded_bytes.len()
        );
    }

    fn write_zip_entries(path: &Path, entries: &[(&str, &str)]) {
        use std::io::Write;
        use zip::write::SimpleFileOptions;

        let file = fs::File::create(path).expect("create zip");
        let mut writer = zip::ZipWriter::new(file);
        for (name, body) in entries {
            writer
                .start_file(*name, SimpleFileOptions::default())
                .expect("start zip entry");
            writer.write_all(body.as_bytes()).expect("write zip entry");
        }
        writer.finish().expect("finish zip");
    }

    #[test]
    fn inspect_item_extracts_ooxml_text_and_attaches_quicklook_preview_when_sparse_or_requested() {
        use crate::mcp::base64;

        let temp = TempDir::new().expect("tempdir");
        let vault = Vault::create(&temp.path().join("Vault")).expect("create vault");

        // 1. Rich .docx
        write_zip_entries(
            &vault.inbox_dir().join("handout.docx"),
            &[(
                "word/document.xml",
                r#"<?xml version="1.0" encoding="UTF-8"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:body>
    <w:p><w:r><w:t>Weather &amp; Seasons Circle Time</w:t></w:r></w:p>
    <w:p><w:r><w:t>Sing the raindrop rhythm song and pass the shaker around the mat.</w:t></w:r></w:p>
  </w:body>
</w:document>"#,
            )],
        );

        // 2. Multi-slide .pptx
        write_zip_entries(
            &vault.inbox_dir().join("slides.pptx"),
            &[
                (
                    "ppt/slides/slide2.xml",
                    r#"<p:sld xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"><a:p><a:r><a:t>Slide Two: Autumn Leaves and Wind Sounds</a:t></a:r></a:p></p:sld>"#,
                ),
                (
                    "ppt/slides/slide1.xml",
                    r#"<p:sld xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"><a:p><a:r><a:t>Slide One: Welcome to Weather Week</a:t></a:r></a:p></p:sld>"#,
                ),
            ],
        );

        // 3. Sparse .pptx (mostly visual -> should auto-attach Quick Look preview)
        write_zip_entries(
            &vault.inbox_dir().join("sparse.pptx"),
            &[(
                "ppt/slides/slide1.xml",
                r#"<p:sld xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"><a:p><a:r><a:t>Sun</a:t></a:r></a:p></p:sld>"#,
            )],
        );

        // 4. .xlsx with shared strings and numbers
        write_zip_entries(
            &vault.inbox_dir().join("tracker.xlsx"),
            &[
                (
                    "xl/sharedStrings.xml",
                    r#"<sst><si><t>Station</t></si><si><t>Props Needed</t></si><si><t>Rainstick</t></si></sst>"#,
                ),
                (
                    "xl/worksheets/sheet1.xml",
                    r#"<worksheet><sheetData>
  <row r="1"><c r="A1" t="s"><v>0</v></c><c r="B1" t="s"><v>1</v></c></row>
  <row r="2"><c r="A2" t="s"><v>2</v></c><c r="B2"><v>12</v></c></row>
</sheetData></worksheet>"#,
                ),
            ],
        );

        let thumb = Arc::new(FakeThumbnailer::returning_png());
        let mut server = McpServer::new(vault).with_thumbnailer(thumb.clone());

        let mut invoke = |args: Value| -> Value {
            let req = json!({
                "jsonrpc": "2.0",
                "id": 1,
                "method": "tools/call",
                "params": { "name": "inspect_item", "arguments": args }
            });
            server
                .handle_line(&req.to_string())
                .expect("resp")
                .result
                .expect("result")
        };

        // Rich .docx: text extracted, no preview by default
        let docx_res = invoke(json!({ "relative_path": "handout.docx" }));
        assert_eq!(docx_res["isError"], false);
        assert_eq!(docx_res["content"].as_array().unwrap().len(), 1);
        let docx_meta: Value =
            serde_json::from_str(docx_res["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(docx_meta["extractionMode"], "ooxml_text");
        assert_eq!(docx_meta["previewIncluded"], false);
        let docx_text = docx_meta["extractedText"].as_str().unwrap();
        assert!(docx_text.contains("Weather & Seasons Circle Time"));
        assert!(docx_text.contains("raindrop rhythm song"));

        // Rich .docx with include_preview=true and max_chars=25
        let docx_prev =
            invoke(json!({ "relative_path": "handout.docx", "include_preview": true, "max_chars": 25 }));
        assert_eq!(docx_prev["isError"], false);
        let docx_prev_content = docx_prev["content"].as_array().unwrap();
        assert_eq!(docx_prev_content.len(), 2);
        let docx_prev_meta: Value =
            serde_json::from_str(docx_prev_content[0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(docx_prev_meta["truncated"], true);
        assert_eq!(
            docx_prev_meta["extractedText"].as_str().unwrap().chars().count(),
            25
        );
        assert_eq!(docx_prev_meta["previewIncluded"], true);
        assert_eq!(docx_prev_content[1]["type"], "image");
        assert_eq!(docx_prev_content[1]["mimeType"], "image/png");
        assert_eq!(
            base64::decode(docx_prev_content[1]["data"].as_str().unwrap()).unwrap(),
            FAKE_PREVIEW_PNG
        );

        // Multi-slide .pptx sorted by slide number
        let pptx_res = invoke(json!({ "relative_path": "slides.pptx" }));
        assert_eq!(pptx_res["isError"], false);
        let pptx_meta: Value =
            serde_json::from_str(pptx_res["content"][0]["text"].as_str().unwrap()).unwrap();
        let pptx_text = pptx_meta["extractedText"].as_str().unwrap();
        let idx1 = pptx_text.find("Slide One").expect("slide 1");
        let idx2 = pptx_text.find("Slide Two").expect("slide 2");
        assert!(idx1 < idx2, "slide 1 must appear before slide 2");

        // Sparse .pptx auto-attaches Quick Look preview
        let sparse_res = invoke(json!({ "relative_path": "sparse.pptx" }));
        assert_eq!(sparse_res["isError"], false);
        let sparse_content = sparse_res["content"].as_array().unwrap();
        assert_eq!(sparse_content.len(), 2, "sparse pptx should attach Quick Look preview");
        let sparse_meta: Value =
            serde_json::from_str(sparse_content[0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(sparse_meta["previewIncluded"], true);
        assert_eq!(sparse_content[1]["type"], "image");

        // .xlsx extracts shared strings and cell values
        let xlsx_res = invoke(json!({ "relative_path": "tracker.xlsx" }));
        assert_eq!(xlsx_res["isError"], false);
        let xlsx_meta: Value =
            serde_json::from_str(xlsx_res["content"][0]["text"].as_str().unwrap()).unwrap();
        let xlsx_text = xlsx_meta["extractedText"].as_str().unwrap();
        assert!(xlsx_text.contains("Station"));
        assert!(xlsx_text.contains("Props Needed"));
        assert!(xlsx_text.contains("Rainstick"));
        assert!(xlsx_text.contains("12"));
    }

    fn build_minimal_pdf(pages: &[&str]) -> Vec<u8> {
        // Builds a standards-compliant PDF 1.4 with valid xref offsets so macOS PDFKit
        // (and pure-Rust fallback) can open it reliably.
        let mut out = Vec::new();
        out.extend_from_slice(b"%PDF-1.4\n");

        // Object layout:
        // 1: Catalog
        // 2: Pages
        // 3: Helvetica Font
        // For each page i (0..N):
        //   4 + 2*i: Page object
        //   5 + 2*i: Content stream object
        let mut objects: Vec<(usize, Vec<u8>)> = Vec::new();
        let page_refs: String = (0..pages.len())
            .map(|i| format!("{} 0 R", 4 + 2 * i))
            .collect::<Vec<_>>()
            .join(" ");

        objects.push((1, b"<< /Type /Catalog /Pages 2 0 R >>".to_vec()));
        objects.push((
            2,
            format!("<< /Type /Pages /Kids [{page_refs}] /Count {} >>", pages.len()).into_bytes(),
        ));
        objects.push((
            3,
            b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_vec(),
        ));

        for (i, text) in pages.iter().enumerate() {
            let page_id = 4 + 2 * i;
            let content_id = 5 + 2 * i;
            objects.push((
                page_id,
                format!(
                    "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << /Font << /F1 3 0 R >> >> /Contents {content_id} 0 R >>"
                )
                .into_bytes(),
            ));

            let stream_body = if text.is_empty() {
                String::new()
            } else {
                let escaped = text
                    .replace('\\', "\\\\")
                    .replace('(', "\\(")
                    .replace(')', "\\)");
                format!("BT /F1 12 Tf 72 720 Td ({escaped}) Tj ET\n")
            };
            let stream_obj = format!(
                "<< /Length {} >>\nstream\n{stream_body}endstream",
                stream_body.len()
            );
            objects.push((content_id, stream_obj.into_bytes()));
        }

        let mut offsets = vec![0usize; objects.len() + 1];
        for (id, body) in &objects {
            offsets[*id] = out.len();
            out.extend_from_slice(format!("{id} 0 obj\n").as_bytes());
            out.extend_from_slice(body);
            out.extend_from_slice(b"\nendobj\n");
        }

        let xref_offset = out.len();
        out.extend_from_slice(format!("xref\n0 {}\n", objects.len() + 1).as_bytes());
        out.extend_from_slice(b"0000000000 65535 f \n");
        for offset in offsets.iter().skip(1) {
            out.extend_from_slice(format!("{offset:010} 00000 n \n").as_bytes());
        }
        out.extend_from_slice(
            format!(
                "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref_offset}\n%%EOF\n",
                objects.len() + 1
            )
            .as_bytes(),
        );
        out
    }

    #[test]
    fn inspect_item_extracts_pdf_text_and_attaches_preview_for_scanned_or_requested_pdfs() {
        use crate::mcp::base64;

        let temp = TempDir::new().expect("tempdir");
        let vault = Vault::create(&temp.path().join("Vault")).expect("create vault");

        // 1. Multi-page text PDF
        let text_pdf = build_minimal_pdf(&[
            "Page 1: Weather Craft Instructions for Preschoolers",
            "Page 2: Cut along the dotted cloud lines and glue cotton balls.",
        ]);
        fs::write(vault.inbox_dir().join("worksheet.pdf"), &text_pdf).expect("write text pdf");

        // 2. Empty / scanned PDF (no embedded text)
        let scanned_pdf = build_minimal_pdf(&[""]);
        fs::write(vault.inbox_dir().join("scan003.pdf"), &scanned_pdf).expect("write scanned pdf");

        let thumb = Arc::new(FakeThumbnailer::returning_png());
        let mut server = McpServer::new(vault).with_thumbnailer(thumb.clone());

        let mut invoke = |args: Value| -> Value {
            let req = json!({
                "jsonrpc": "2.0",
                "id": 1,
                "method": "tools/call",
                "params": { "name": "inspect_item", "arguments": args }
            });
            server
                .handle_line(&req.to_string())
                .expect("resp")
                .result
                .expect("result")
        };

        // Text PDF: extracts both pages, no preview by default
        let pdf_res = invoke(json!({ "relative_path": "worksheet.pdf" }));
        assert_eq!(pdf_res["isError"], false);
        assert_eq!(pdf_res["content"].as_array().unwrap().len(), 1);
        let pdf_meta: Value =
            serde_json::from_str(pdf_res["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(pdf_meta["extractionMode"], "pdf_text");
        assert_eq!(pdf_meta["previewIncluded"], false);
        let pdf_text = pdf_meta["extractedText"].as_str().unwrap();
        assert!(pdf_text.contains("Weather Craft Instructions"));
        assert!(pdf_text.contains("glue cotton balls"));

        // Text PDF with include_preview=true and truncation
        let pdf_prev = invoke(
            json!({ "relative_path": "worksheet.pdf", "include_preview": true, "max_chars": 30 }),
        );
        assert_eq!(pdf_prev["isError"], false);
        let prev_content = pdf_prev["content"].as_array().unwrap();
        assert_eq!(prev_content.len(), 2);
        let prev_meta: Value =
            serde_json::from_str(prev_content[0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(prev_meta["truncated"], true);
        assert_eq!(prev_meta["extractedText"].as_str().unwrap().chars().count(), 30);
        assert_eq!(prev_meta["previewIncluded"], true);
        assert_eq!(prev_content[1]["type"], "image");
        assert_eq!(prev_content[1]["mimeType"], "image/png");

        // Scanned / empty PDF automatically attaches Quick Look preview image
        let scan_res = invoke(json!({ "relative_path": "scan003.pdf" }));
        assert_eq!(scan_res["isError"], false);
        let scan_content = scan_res["content"].as_array().unwrap();
        assert_eq!(scan_content.len(), 2, "scanned pdf must attach preview image");
        let scan_meta: Value =
            serde_json::from_str(scan_content[0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(scan_meta["extractionMode"], "quicklook_preview");
        assert_eq!(scan_meta["previewIncluded"], true);
        assert_eq!(scan_content[1]["type"], "image");
        assert_eq!(
            base64::decode(scan_content[1]["data"].as_str().unwrap()).unwrap(),
            FAKE_PREVIEW_PNG
        );
    }

    #[test]
    fn inspect_item_handles_legacy_office_quicklook_preview_and_audio_or_binary_fallback() {
        use crate::mcp::base64;

        let temp = TempDir::new().expect("tempdir");
        let vault = Vault::create(&temp.path().join("Vault")).expect("create vault");

        fs::write(vault.inbox_dir().join("old-plan.doc"), b"\xD0\xCF\x11\xE0legacy-doc")
            .expect("write doc");
        fs::write(vault.inbox_dir().join("deck.ppt"), b"\xD0\xCF\x11\xE0legacy-ppt")
            .expect("write ppt");
        fs::write(vault.inbox_dir().join("sheet.xls"), b"\xD0\xCF\x11\xE0legacy-xls")
            .expect("write xls");
        fs::write(vault.inbox_dir().join("raindrop-song.mp3"), b"ID3fake-mp3-data")
            .expect("write mp3");
        fs::write(vault.inbox_dir().join("archive.bin"), b"\x00\x01\x02\x03opaque-bytes")
            .expect("write bin");

        // 1. With available Quick Look thumbnailer
        let thumb = Arc::new(FakeThumbnailer::returning_png());
        let mut server = McpServer::new(vault).with_thumbnailer(thumb.clone());

        let mut invoke = |args: Value| -> Value {
            let req = json!({
                "jsonrpc": "2.0",
                "id": 1,
                "method": "tools/call",
                "params": { "name": "inspect_item", "arguments": args }
            });
            server
                .handle_line(&req.to_string())
                .expect("resp")
                .result
                .expect("result")
        };

        for rel in ["old-plan.doc", "deck.ppt", "sheet.xls"] {
            let res = invoke(json!({ "relative_path": rel }));
            assert_eq!(res["isError"], false, "expected ok for {rel}");
            let content = res["content"].as_array().unwrap();
            assert_eq!(content.len(), 2, "expected Quick Look preview for {rel}");
            let meta: Value = serde_json::from_str(content[0]["text"].as_str().unwrap()).unwrap();
            assert_eq!(meta["extractionMode"], "quicklook_preview");
            assert_eq!(meta["previewIncluded"], true);
            assert!(meta["absolutePath"].as_str().unwrap().ends_with(rel));
            assert_eq!(content[1]["type"], "image");
            assert_eq!(content[1]["mimeType"], "image/png");
            assert_eq!(
                base64::decode(content[1]["data"].as_str().unwrap()).unwrap(),
                FAKE_PREVIEW_PNG
            );
        }

        let ql_calls_after_legacy = thumb.calls().len();
        assert_eq!(ql_calls_after_legacy, 3);

        // Audio and opaque binary return metadata + absolutePath + clear unavailable note, without Quick Look
        for rel in ["raindrop-song.mp3", "archive.bin"] {
            let res = invoke(json!({ "relative_path": rel }));
            assert_eq!(res["isError"], false, "expected ok for {rel}");
            let content = res["content"].as_array().unwrap();
            assert_eq!(content.len(), 1, "audio/binary must not attach image block");
            let meta: Value = serde_json::from_str(content[0]["text"].as_str().unwrap()).unwrap();
            assert_eq!(meta["extractionMode"], "metadata_only");
            assert_eq!(meta["previewIncluded"], false);
            assert!(meta["absolutePath"].as_str().unwrap().ends_with(rel));
            let note = meta["note"].as_str().unwrap_or("").to_lowercase();
            assert!(
                note.contains("unavailable"),
                "expected clear unavailable note for {rel}, got: {note}"
            );
        }
        assert_eq!(
            thumb.calls().len(),
            ql_calls_after_legacy,
            "audio/binary must not invoke Quick Look"
        );

        // 2. When Quick Look is unavailable for legacy Office, degrades cleanly to metadata_only
        let temp2 = TempDir::new().expect("tempdir2");
        let vault2 = Vault::create(&temp2.path().join("Vault2")).expect("create vault2");
        fs::write(vault2.inbox_dir().join("old.doc"), b"legacy").expect("write old.doc");
        let mut server2 =
            McpServer::new(vault2).with_thumbnailer(Arc::new(FakeThumbnailer::unavailable()));
        let res = server2
            .handle_line(
                &json!({
                    "jsonrpc": "2.0",
                    "id": 1,
                    "method": "tools/call",
                    "params": { "name": "inspect_item", "arguments": { "relative_path": "old.doc" } }
                })
                .to_string(),
            )
            .expect("resp")
            .result
            .expect("result");
        assert_eq!(res["isError"], false);
        assert_eq!(res["content"].as_array().unwrap().len(), 1);
        let meta: Value =
            serde_json::from_str(res["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(meta["extractionMode"], "metadata_only");
        assert_eq!(meta["previewIncluded"], false);
        assert!(meta["note"]
            .as_str()
            .unwrap_or("")
            .to_lowercase()
            .contains("unavailable"));
    }

    #[test]
    fn pdf_fallback_ignores_binary_bt_et_garbage_and_preserves_utf8_and_scanned_preview() {
        let temp = TempDir::new().expect("tempdir");
        let vault = Vault::create(&temp.path().join("ScannedPdfVault")).expect("create vault");

        // 1. Binary stream with incidental BT/(...)/ET and no Tj/TJ operator must NOT extract garbage
        let garbage_pdf = vault.inbox_dir().join("scanned_garbage.pdf");
        let mut fake_scanned = build_minimal_pdf(&[]);
        // Append binary-like bytes with incidental BT (long garbage string...) ET
        fake_scanned.extend_from_slice(
            b"\n% binary stream noise: XBT(this is 60+ chars of incidental binary garbage without Tj operator!!!)ET\n",
        );
        fake_scanned.extend_from_slice(
            b"\nBT (\x01\x02\x03\x04\x05\x06\x07\x08\x01\x02\x03\x04\x05\x06\x07\x08) Tj ET\n",
        );
        fs::write(&garbage_pdf, &fake_scanned).expect("write scanned pdf");

        assert!(
            extract_pdf_text_fallback(&garbage_pdf).is_none(),
            "fallback must ignore non-Tj and control-dominated BT..ET sequences"
        );

        let thumb = Arc::new(FakeThumbnailer::returning_png());
        let mut server = McpServer::new(vault).with_thumbnailer(thumb);
        let res = server
            .handle_line(
                &json!({
                    "jsonrpc": "2.0",
                    "id": 1,
                    "method": "tools/call",
                    "params": {
                        "name": "inspect_item",
                        "arguments": { "relative_path": "scanned_garbage.pdf" }
                    }
                })
                .to_string(),
            )
            .expect("resp")
            .result
            .expect("result");
        assert_eq!(res["isError"], false);
        let content = res["content"].as_array().unwrap();
        assert_eq!(content.len(), 2, "scanned PDF must still attach Quick Look preview");
        let meta: Value = serde_json::from_str(content[0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(meta["extractionMode"], "quicklook_preview");
        assert_eq!(meta["previewIncluded"], true);

        // 2. Valid UTF-8 text inside BT ... (...) Tj ... ET decodes without Latin-1 mojibake
        let utf8_pdf = temp.path().join("utf8_fallback.pdf");
        fs::write(
            &utf8_pdf,
            "BT /F1 12 Tf (Café — Rainy Day ☀️) Tj ET".as_bytes(),
        )
        .expect("write utf8 pdf");
        let extracted = extract_pdf_text_fallback(&utf8_pdf).expect("extract utf8");
        assert_eq!(extracted, "Café — Rainy Day ☀️");
    }

    #[test]
    fn ooxml_extraction_enforces_cumulative_byte_budget_and_early_char_exit() {
        let temp = TempDir::new().expect("tempdir");
        let pptx_path = temp.path().join("many_slides.pptx");
        let slide_body = "A".repeat(400);
        let mut entries: Vec<(String, String)> = Vec::new();
        for i in 1..=20 {
            entries.push((
                format!("ppt/slides/slide{i}.xml"),
                format!("<p:sld><a:p><a:t>Slide{i}:{slide_body}</a:t></a:p></p:sld>"),
            ));
        }
        let refs: Vec<(&str, &str)> = entries
            .iter()
            .map(|(k, v)| (k.as_str(), v.as_str()))
            .collect();
        write_zip_entries(&pptx_path, &refs);

        // Cumulative byte budget stops reading once budget is exhausted
        let limited_bytes = extract_ooxml_text_with_budget(&pptx_path, "pptx", 100_000, 1200)
            .expect("extract with byte budget");
        assert!(limited_bytes.contains("--- Slide 1 ---"));
        assert!(
            !limited_bytes.contains("--- Slide 10 ---"),
            "cumulative byte budget must stop reading later slides"
        );

        // Early exit at max_chars stops reading once enough chars are accumulated
        let limited_chars = extract_ooxml_text_with_budget(&pptx_path, "pptx", 600, 1024 * 1024)
            .expect("extract with char budget");
        assert!(limited_chars.contains("--- Slide 1 ---"));
        assert!(
            !limited_chars.contains("--- Slide 10 ---"),
            "char budget must stop iterating slides early"
        );
    }

    #[test]
    fn xlsx_parser_respects_attr_whitespace_tag_delimiters_and_self_closing_tags() {
        let shared = parse_xlsx_shared_strings(
            r#"<sst><si><t>Raindrop</t></si><si/><si><t>Sunshine</t></si></sst>"#,
        );
        assert_eq!(shared, vec!["Raindrop", "", "Sunshine"]);

        let sheet_xml = r#"
            <worksheet>
                <cols><col min="1" max="1" width="12"/></cols>
                <sheetData>
                    <row r="1"/>
                    <row r="2">
                        <c format="1" t="s"><v/><v>0</v></c>
                        <c ext="x" t="s"><v>2</v></c>
                        <c r="C2"><v>42</v></c>
                    </row>
                </sheetData>
            </worksheet>
        "#;
        let extracted = extract_xlsx_sheet(sheet_xml, &shared);
        assert_eq!(extracted, "Raindrop\tSunshine\t42");
    }

    #[test]
    fn webp_dimensions_and_quicklook_png_byte_budget_are_enforced() {
        // VP8X: 2000 x 1500
        let mut vp8x = vec![0u8; 30];
        vp8x[0..4].copy_from_slice(b"RIFF");
        vp8x[8..12].copy_from_slice(b"WEBP");
        vp8x[12..16].copy_from_slice(b"VP8X");
        let w_m1 = (2000u32 - 1).to_le_bytes();
        let h_m1 = (1500u32 - 1).to_le_bytes();
        vp8x[24..27].copy_from_slice(&w_m1[0..3]);
        vp8x[27..30].copy_from_slice(&h_m1[0..3]);
        assert_eq!(image_dimensions(&vp8x), Some((2000, 1500)));

        // VP8L: 1600 x 900
        let mut vp8l = vec![0u8; 25];
        vp8l[0..4].copy_from_slice(b"RIFF");
        vp8l[8..12].copy_from_slice(b"WEBP");
        vp8l[12..16].copy_from_slice(b"VP8L");
        vp8l[20] = 0x2F;
        let packed: u32 = (1600 - 1) | ((900 - 1) << 14);
        vp8l[21..25].copy_from_slice(&packed.to_le_bytes());
        assert_eq!(image_dimensions(&vp8l), Some((1600, 900)));

        // VP8 lossy: 1400 x 800
        let mut vp8 = vec![0u8; 30];
        vp8[0..4].copy_from_slice(b"RIFF");
        vp8[8..12].copy_from_slice(b"WEBP");
        vp8[12..16].copy_from_slice(b"VP8 ");
        vp8[23..26].copy_from_slice(b"\x9d\x01\x2a");
        vp8[26..28].copy_from_slice(&1400u16.to_le_bytes());
        vp8[28..30].copy_from_slice(&800u16.to_le_bytes());
        assert_eq!(image_dimensions(&vp8), Some((1400, 800)));

        // Quick Look PNG exceeding IMAGE_MAX_RAW_BYTES at 1280px must retry smaller size or degrade to metadata_only
        struct SizeAwareThumbnailer {
            calls: Mutex<Vec<u32>>,
            always_huge: bool,
        }
        impl QuickLookThumbnailer for SizeAwareThumbnailer {
            fn generate_png(
                &self,
                _path: &Path,
                max_pixel_size: u32,
            ) -> Result<Vec<u8>, ThumbnailError> {
                self.calls.lock().unwrap().push(max_pixel_size);
                if self.always_huge || max_pixel_size > 800 {
                    Ok(vec![0u8; (IMAGE_MAX_RAW_BYTES as usize) + 1024])
                } else {
                    Ok(FAKE_PREVIEW_PNG.to_vec())
                }
            }
        }

        let temp = TempDir::new().expect("tempdir");
        let dummy = temp.path().join("x.doc");
        fs::write(&dummy, b"doc").expect("write");

        let retry_thumb = SizeAwareThumbnailer {
            calls: Mutex::new(Vec::new()),
            always_huge: false,
        };
        let bounded = generate_bounded_quicklook_png(&retry_thumb, &dummy, 1280);
        assert_eq!(bounded.as_deref(), Some(FAKE_PREVIEW_PNG));
        assert_eq!(*retry_thumb.calls.lock().unwrap(), vec![1280, 800]);

        let huge_thumb = SizeAwareThumbnailer {
            calls: Mutex::new(Vec::new()),
            always_huge: true,
        };
        assert!(generate_bounded_quicklook_png(&huge_thumb, &dummy, 1280).is_none());
        assert_eq!(*huge_thumb.calls.lock().unwrap(), vec![1280, 800, 512]);

        // UTF-8 tail trimming drops incomplete multi-byte character
        let mut raw = "hello 🌍".as_bytes().to_vec();
        raw.truncate(raw.len() - 2); // split 4-byte emoji
        trim_incomplete_utf8_tail(&mut raw);
        assert_eq!(std::str::from_utf8(&raw).unwrap(), "hello ");
    }
}
