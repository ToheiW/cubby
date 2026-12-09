# 02: Office-to-PDF conversion pipeline with out-of-Vault caching

**What to build:** Extend `cubby-print`'s batch preparation phase so Microsoft Office documents (`.docx`, `.doc`, `.pptx`, `.ppt`, `.xlsx`, `.xls`) convert automatically to printable PDFs using headless LibreOffice when installed or Apple Pages, Keynote, and Numbers as a fallback, caching converted PDFs safely outside the **Vault** and classifying unconvertible files cleanly for manual printing before any CUPS job is sent.

**Blocked by:** 01: Cargo workspace prefactor & core CUPS print crate (preset auth, IPP preflight, local printer config)

**Status:** resolved

- [x] Office files (`.docx`, `.doc`, `.pptx`, `.ppt`, `.xlsx`, `.xls`, case-insensitive) are recognized as convertible printable inputs during batch preparation alongside PDFs and images, while unsupported formats (such as audio or unknown binaries) and missing files are classified as skipped with clear reasons.
- [x] Conversion tries silent headless LibreOffice (`soffice --headless --convert-to pdf`, checking both `PATH` and the standard macOS application bundle location) first, and automatically falls back to AppleScript (`osascript`) PDF export via Pages (`.docx`/`.doc`), Keynote (`.pptx`/`.ppt`), or Numbers (`.xlsx`/`.xls`) when LibreOffice is unavailable or fails.
- [x] Converted PDFs are stored strictly in macOS's out-of-Vault OS app cache directory (never inside a **Vault** folder), keyed deterministically by canonical file path, modification timestamp, and byte size, written atomically via temp file + rename, and pruned cleanly under a bounded cache limit.
- [x] Re-printing an unchanged Office document reuses the cached PDF without re-running conversion, while modifying the source Office file invalidates the cache entry and triggers a fresh conversion.
- [x] When neither converter is available or conversion fails (for example, a corrupted or password-protected document), preparation marks the item cleanly as skipped/failed with a helpful reason before any CUPS `lp` job in the batch is submitted.
- [x] Prepared PDF page counts (for both native PDFs and converted Office PDFs) feed into batch sheet estimates (accounting for page ranges, duplex, and copies) and safety cap checks.
- [x] Integration tests against a fake `PrintRuntime` verify the LibreOffice-first → iWork fallback chain, cache hit and mtime/size invalidation, atomic cache writes and bounded pruning, sheet count calculation on converted PDFs, and clean upfront failure/skip behavior without submitting partial CUPS jobs.
