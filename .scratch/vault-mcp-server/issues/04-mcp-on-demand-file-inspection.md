# 04: On-demand file content inspection (`inspect_item`) over MCP

**What to build:** Give AI assistants eyes into untriaged **Inbox** items and file-backed **Assets** on demand via `inspect_item` — extracting readable text from plain-text, Markdown, OOXML Office documents, and PDFs, returning size-bounded native MCP image blocks for images, and falling back to macOS Quick Look rendered previews (`ADR-0007`) for scanned PDFs, legacy Office documents, and visual files so vaguely named classroom files can be classified accurately.

**Blocked by:** 02 (`lesson-vault-mcp` headless binary, Vault discovery & overview)

**Status:** ready-for-agent

- [ ] The `QuickLookThumbnailer` trait and its macOS `QLThumbnailGenerator` FFI implementation are accessible as a shared, Tauri-independent seam reused by both **Cubby**'s `ThumbnailCache` and `lesson-vault-mcp` (with zero regression in existing thumbnail cache tests).
- [ ] `inspect_item` (`readOnlyHint: true`) accepts either an **Inbox** `relative_path` or a file-backed `asset_id` (plus optional `include_preview` and `max_chars` parameters) and always returns structured file metadata alongside the canonical absolute disk path.
- [ ] Path-containment validation strictly rejects path traversal (`..`), absolute paths, or symlinks escaping `vault/inbox/` for **Inbox** items and validates **Asset** files resolve inside `vault/assets/`, returning structured `isError: true` errors on violation or missing files.
- [ ] **Images** (PNG, JPEG, GIF, WebP, etc.) return a native MCP `image` content block bounded to a sensible dimension/byte budget alongside metadata.
- [ ] **Plain text / Markdown / CSV / JSON / HTML / SVG** files return UTF-8 text truncated cleanly to `max_chars` (default ~16,000 chars) with an explicit truncation indicator when shortened.
- [ ] **OOXML Office documents** (`.docx`, `.pptx`, `.xlsx`) extract readable text from their XML parts (capped to `max_chars`) and attach a Quick Look preview MCP `image` block when extracted text is sparse or `include_preview` is true.
- [ ] **PDF files** extract embedded text across pages (capped to `max_chars`) and automatically attach a rendered preview MCP `image` block when extracted text is empty or sparse (scanned worksheets) or when `include_preview` is true.
- [ ] **Legacy Office documents** (`.doc`, `.ppt`, `.xls`) and other visual files attach a Quick Look preview MCP `image` block when available; **audio** and opaque binaries return metadata, absolute path, and a clear note explaining inline extraction is unavailable.
- [ ] End-to-end MCP JSON-RPC tests verify every file type (real temp fixtures for text, PNG/JPEG, `.docx`/`.pptx`/`.xlsx`, text PDF, empty/scanned PDF, legacy Office via fake `QuickLookThumbnailer`, and audio/binary), truncation behavior, and path-traversal rejection.
