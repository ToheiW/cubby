# Batch Printing (Core Print Crate, Standalone GPUI App, Cubby Integration & MCP Wrapper) — Specification

Status: resolved

## Problem Statement

Preparing classroom materials for a single school day means printing 3–4 or more separate **Assets**—often a mix of PDFs, images, and Microsoft Office documents—each needing different settings on the school's networked **KONICA MINOLTA bizhub C458** (for example, an A3 full-color single copy for a poster, 20 double-sided grayscale A4 copies for a worksheet, or a cardstock cutout fed through the Bypass Tray). Today, printing a day of materials forces the teacher to open each file individually in Preview or an Office app, wait through macOS's Print dialog, re-select paper size, copies, color, duplex, tray, and the printer's ID/password authentication preset one file at a time, and remember what settings each recurring **Asset** normally takes. There is no way to drop a handful of ad-hoc files into a fast batch printer, no way to click "Print Day" on a **Timetable** day in **Cubby** with pre-filled settings, and no safe way for an AI assistant connected to `lesson-vault-mcp` to check printer health and print materials on the teacher's behalf.

## Solution

Deliver a unified Rust batch-printing system built around one **Vault**-independent core printing crate and three cohesive frontends, tailored to macOS with the installed Konica Minolta CUPS driver and designed for multi-printer extensibility:

- **Shared Rust core printing crate**: Submits jobs via macOS CUPS (`lp`) behind a single `PrintRuntime` OS seam (leaving room for a direct TCP `9100` PJL backend later), extracts the Konica Minolta driver's already-encrypted authentication options from a named saved **macOS Print Preset** so plaintext school passwords are never stored or handled, queries live unauthenticated IPP `Get-Printer-Attributes` telemetry for preflight health/paper/toner/alerts, converts Office documents to PDF via LibreOffice (`soffice --headless`) with fallback to Apple Pages/Keynote/Numbers (`osascript`) cached in macOS's out-of-Vault OS cache, and executes batches in two phases (prepare & preflight everything first, then submit sequentially and halt on the first CUPS error with per-item status and retry-remaining support).
- **Shared out-of-Vault local printer configuration**: Stores machine-specific named printers (CUPS queue, optional IPP URI, optional saved **macOS Print Preset** name, and safety caps—defaulting to `KONICA_MINOLTA_bizhub_C458`) outside the **Vault** so the standalone app, **Cubby**, and `lesson-vault-mcp` all share one setup without leaking machine-specific hardware config into an iCloud-synced **Vault**.
- **Vault Print Profiles & Cubby integration**: Adds named **Print Profiles** inside the **Vault** (such as *"Class Worksheet"* or *"A3 Poster"*) that **Assets** can link to live—with optional per-**Asset** field overrides or standalone custom settings—so updating a class-size copy count once updates every linked **Asset** automatically. Adds a shared **Print Batch** review modal in **Cubby** reachable from **"Print Day"** on each **Timetable** day header as well as **"Print"** on individual **Lessons**, **Asset Groups**, and **Assets**, collecting deduplicated scheduled **Assets** with **Slot** context badges, showing live printer status, surfacing non-printable/failed items in a **"Skipped / Print manually"** section with one-click Open, and letting the teacher tweak settings per run or save changes back to the **Asset**.
- **Standalone Rust `gpui` + `gpui-kit` desktop app**: Ships a fast, **Vault**-independent drag-and-drop batch-printing desktop utility in its own workspace crate (zero GPUI compile overhead for **Cubby** or MCP) for printing arbitrary PDFs, images, and Office files with live printer status, per-file print settings, quick local preset chips, and retry-remaining recovery.
- **Safe MCP printing wrapper in `lesson-vault-mcp`**: Extends the existing standalone Rust `stdio` MCP server (`ADR-0010`) with live `printer_status`, `list_print_profiles`, and a two-step **plan-then-submit** workflow (`plan_timetable_day_print`, `plan_file_print_batch`, and `submit_print_batch`) covering both **Timetable** days/**Assets** and arbitrary local files, protected by short-lived plan tokens, configurable copy/sheet safety caps, and IPP preflight gating.

## User Stories

### Printer Configuration, Authentication & Preflight Telemetry

1. As a teacher setting up batch printing on my Mac, I want to configure my school **KONICA MINOLTA bizhub C458** once by choosing its CUPS queue name, IPP status URI, and the name of my existing saved **macOS Print Preset**, so that all three tools (the standalone app, **Cubby**, and `lesson-vault-mcp`) immediately share the same printer setup.
2. As a teacher whose school printer requires ID and password authentication, I want the printing engine to read Konica Minolta's driver-encrypted authentication options directly from my chosen saved **macOS Print Preset**, so that I never have to type, store, or expose my plaintext school password in any app config or **Vault**.
3. As a teacher who also prints at home or occasionally uses a second school copier, I want the shared out-of-Vault local printer config to support multiple named printers with one marked as default, so that I can switch target printers on any batch without modifying my synced **Vault**.
4. As a teacher configuring a secondary printer (such as a home printer without Konica Minolta auth or IPP status URI), I want IPP preflight and **macOS Print Preset** auth extraction to be optional per printer, so that standard CUPS printers work cleanly alongside the school bizhub.
5. As a teacher syncing my **Vault** across Macs or backing it up via iCloud Drive (`ADR-0002`), I want all printer queue names, IPP URIs, **macOS Print Preset** references, and cached converted PDFs to live strictly outside the **Vault**, so that my **Vault** remains portable and free of machine-specific or throwaway files.
6. As a teacher opening any print screen or checking printer readiness, I want to see live unauthenticated IPP telemetry from the C458—including printer state (`idle`, `processing`, `stopped`), active alerts (such as `Low Paper Tray1`, `Toner Filter Full`, or `Toner Empty Yellow`), input tray levels (A4/A3 trays and Bypass Tray), toner levels, and queued job count—so that I know before hitting Print whether the copier needs paper or toner.
7. As a teacher accidentally clicking Print while at home off school Wi-Fi (or while the school copier is stopped or not accepting jobs), I want IPP preflight to block batch submission by default rather than letting macOS CUPS silently spool jobs that would unexpectedly print the next morning—while still offering an explicit override when I intentionally want to spool anyway.
8. As a teacher seeing non-fatal IPP alerts (such as `Low Paper Tray1` or `Toner Filter Full`), I want those alerts displayed clearly as non-blocking warnings so I am informed without being prevented from printing.

### Print Settings & Konica Minolta C458 Mapping

9. As a teacher configuring how a file prints, I want to control Paper Size (`A4`, `A3`), Paper Source / Tray (`Auto`, `Bypass Tray`), Copies (`1`–`999`), Color Mode (`Grayscale`, `Color`), Duplex (`One-sided`, `Two-sided long edge`, `Two-sided short edge`), optional Page Range (e.g. `1-3,5`), Scaling (`Fit to page`, `Actual size`), and automatic Collate + C458 job jog-offset when printing more than 1 copy, so that every classroom material comes out ready to hand out.
10. As a teacher printing thick cardstock or craft templates on the Bypass Tray, I want selecting `Bypass Tray` to emit the exact Konica Minolta C458 PPD tray option alongside my paper size and color settings, so that the copier pulls from the manual feed tray instead of the A4/A3 cassettes.
11. As a teacher printing multiple copies of a multi-page packet, I want Collate and Konica Minolta's physical job offset (`Offset=True`) enabled automatically whenever copies exceed 1, so that individual student packets separate cleanly in the output bin.
12. As a teacher printing an image file or enlarging an A4 PDF onto A3 poster paper, I want `Fit to page` scaling available (and defaulted appropriately for images and cross-size printing) alongside `Actual size`, so that printouts fill the chosen sheet cleanly without unintended cropping.
13. As a teacher printing only a few pages from a large workbook PDF, I want to enter a page range (such as `2-4,7`) and have invalid page-range syntax caught immediately during preparation before any job is sent to CUPS.
14. As a teacher combining per-file overrides with my saved **macOS Print Preset**, I want my explicit per-file settings (paper size, tray, copies, color, duplex, page range, scaling, collate/offset) to always take precedence over the **macOS Print Preset**'s layout defaults while preserving the preset's Konica Minolta authentication and output-method directives intact.

### Office Document Conversion & Batch Reliability

15. As a teacher whose daily materials include `.docx`, `.doc`, `.pptx`, `.ppt`, `.xlsx`, and `.xls` files alongside PDFs and images, I want Office files to be converted to PDF automatically during batch preparation so that I can batch-print mixed formats in one click.
16. As a teacher who does not have LibreOffice installed today (but does have Apple Pages, Keynote, and Numbers), I want Office-to-PDF conversion to prefer silent headless LibreOffice (`soffice --headless`) when installed and automatically fall back to Pages, Keynote, or Numbers via AppleScript (`osascript`), so that Office printing works on my Mac out of the box and transparently upgrades to headless conversion if I install LibreOffice later.
17. As a teacher re-printing the same unchanged Office document across days or retries, I want converted PDFs to be cached in macOS's out-of-Vault OS app cache directory keyed by canonical file path, modification timestamp, and byte size (matching `ADR-0007`), with atomic writes and bounded cache pruning, so that repeat prints are instant and externally edited files automatically reconvert.
18. As a teacher submitting a multi-file batch containing one broken, missing, password-protected, or unconvertible Office file, I want all files in the batch to be validated and converted upfront before the first CUPS job is submitted, so that a bad file is caught cleanly before any paper is used.
19. As a teacher whose batch encounters a CUPS `lp` submission error midway (for example, on file 2 of 4 because of dropped Wi-Fi or a renamed **macOS Print Preset**), I want the engine to halt immediately without submitting files 3 and 4, display each item's outcome (submitted with CUPS job ID, failed with error message, or unsent), and provide a one-click **"Retry remaining"** action that resubmits only the failed and unsent items.

### Vault Print Profiles & Per-Asset Print Defaults

20. As a teacher who reuses the same worksheets and posters year after year, I want to create, edit, and delete named **Print Profiles** stored inside my **Vault** (such as *"Class Worksheet"*: A4, Auto tray, 20 copies, Grayscale, Two-sided long edge; or *"A3 Poster"*: A3, Auto tray, 1 copy, Color, One-sided), so that my standard classroom print recipes stay organized alongside my curriculum.
21. As a teacher organizing my **Assets**, I want to link an **Asset** to a **Print Profile** from the **Asset** Inspector (and optionally override specific fields like Bypass Tray or copy count, or set standalone custom print settings with no profile), so that each **Asset** remembers how it should print whenever it is scheduled.
22. As a teacher starting a new school year with 22 students instead of 18, I want editing the copy count on my *"Class Worksheet"* **Print Profile** to automatically update the effective print settings of all 30 linked worksheet **Assets**, so that I never have to edit dozens of **Assets** one by one.
23. As a teacher overriding a single field on a profile-linked **Asset** (for example, linking to *"Class Worksheet"* but overriding tray to `Bypass Tray`), I want that override to take precedence while the remaining fields continue inheriting live from the **Print Profile**, and I want to be able to clear individual overrides or unlink the profile at any time.
24. As a teacher deleting a **Print Profile** that is currently linked to **Assets**, I want affected **Assets** to detach cleanly from the deleted profile without losing any explicit per-**Asset** overrides (falling back to global defaults for non-overridden fields), so that deleting a profile never leaves dangling references or broken **Assets**.
25. As a teacher inspecting or editing an **Asset** that has no **Print Profile** or custom settings configured yet, I want it to fall back cleanly to sensible global defaults (A4, Auto tray, 1 copy, Grayscale, One-sided, Fit to page for images) when queued for printing.

### Cubby Timetable & Workspace Batch Printing

26. As a teacher prepping tomorrow's classes in **Cubby**, I want a **"Print Day"** button directly on each day header in the **Timetable** view, so that I can print an entire day of classroom materials in one flow without clicking through individual **Lessons** and PDFs.
27. As a teacher clicking **"Print Day"** on a **Timetable** day, I want **Cubby** to automatically collect every scheduled **Asset** across that day's active **Slots**—expanding scheduled **Lessons** (including their linked **Assets** and **Asset Groups**), directly scheduled **Asset Groups**, and directly scheduled **Assets**—while excluding the week's **Unscheduled Tray** and excluding hidden rows or Days Off.
28. As a teacher who scheduled the same **Asset** in two different **Slots** (or linked it to two **Lessons**) on the same day, I want the **Print Batch** modal to deduplicate that **Asset** into a single print row showing badges for all **Slots** that use it, so that I don't accidentally print it twice while still seeing every context where it is needed.
29. As a teacher printing a single **Lesson**, an **Asset Group**, or an individual **Asset** outside the **Timetable**, I want a **"Print"** button in the **Lesson** detail view, **Asset Group** Inspector, and **Asset** Inspector that opens the exact same **Print Batch** review modal pre-loaded with those **Assets**, so that every printing entry point in **Cubby** feels identical.
30. As a teacher reviewing the **Print Batch** modal in **Cubby**, I want each printable **Asset** row to come pre-filled with its resolved **Print Profile** and per-**Asset** overrides, with checkboxes to include/exclude individual rows, inline controls for Paper Size, Tray, Copies, Color, Duplex, Page Range, Scaling, and a quick-apply **Print Profile** dropdown, so that I can make one-off tweaks for today in seconds.
31. As a teacher tweaking an **Asset**'s settings inside the **Print Batch** modal (for instance, realizing a craft template should always use A3 and Bypass Tray), I want a quick per-row **"Save as default"** action so I can persist that change back to the **Asset** in the **Vault** without leaving the print dialog.
32. As a teacher whose **Timetable** day also contains non-printable items (Audio, Text-only, Other, or missing **Assets**) or an Office **Asset** whose conversion fails, I want those items clearly listed in a dedicated **"Skipped / Print manually"** section inside the **Print Batch** modal with a reason and a one-click **"Open in Default App"** button (when the file exists on disk), so that nothing is silently omitted.
33. As a teacher watching a batch submit in **Cubby**, I want to see live IPP preflight status, total estimated sheet count across checked items, preparation/conversion progress, per-row submission results (CUPS job ID or error), and a **"Retry remaining"** button if submission halts mid-batch.
34. As a teacher managing **Cubby** settings, I want dedicated settings panels for (a) **Vault** **Print Profiles** (create, edit, delete, inspect usage count) and (b) machine-local **Printers** (add/edit/delete printers, set default, pick CUPS queue from discovered queues, pick a saved **macOS Print Preset**, configure IPP URI and copy/sheet safety caps, and test live IPP connection).

### Standalone `gpui` + `gpui-kit` Batch Printer App

35. As a teacher who just downloaded 3–4 PDFs, images, or Office files outside **Cubby**, I want to open a fast standalone native desktop app built with Rust `gpui` and `gpui-kit` and drag-and-drop those files into the window (or pick them via a file picker, or pass file paths on launch), so that I can batch-print ad-hoc files without importing them into my **Vault** or clicking through macOS Print dialogs.
36. As a teacher using the standalone `gpui-kit` app, I want to see live IPP printer status (state, toner/paper bars, active warnings/errors) and a printer switcher at the top of the window, backed by the same shared out-of-Vault local printer config as **Cubby** and `lesson-vault-mcp`.
37. As a teacher configuring ad-hoc files in the standalone `gpui-kit` app, I want an interactive table where I can toggle each file's Paper Size (`A4`/`A3`), Tray (`Auto`/`Bypass`), Copies, Color (`Grayscale`/`Color`), Duplex, Page Range, and Scaling, apply quick local preset chips (e.g. *"A4 Worksheet"*, *"A3 Poster"*, *"Cardstock Bypass"*), reorder or remove rows, and see total copy/sheet counts update live.
38. As a teacher submitting a batch in the standalone `gpui-kit` app, I want the exact same two-phase preparation (Office conversion + IPP preflight gating with explicit override option when needed), non-printable/failed item surfacing, sequential submission with halt-on-first-error, per-row CUPS job IDs, and **"Retry remaining"** recovery as **Cubby**.
39. As a teacher launching the standalone `gpui-kit` app for the first time, I want a built-in Printer Setup panel to select my CUPS queue, pick my saved **macOS Print Preset**, set the IPP URI, and verify live printer status without editing config files by hand.

### MCP Printing Wrapper (`lesson-vault-mcp`)

40. As a teacher asking my AI assistant *"Is the school printer ready and does Tray 1 have paper?"*, I want `lesson-vault-mcp` to expose a read-only `printer_status` tool returning live IPP printer state, alerts, tray levels, toner levels, and queued job count (for the default or a named configured printer).
41. As a teacher asking my AI assistant *"What Print Profiles do I have?"*, I want `lesson-vault-mcp` to expose a read-only `list_print_profiles` tool returning all **Vault** **Print Profiles** and their settings.
42. As a teacher asking my AI assistant *"Prepare Tuesday's print batch"* or *"Print tomorrow's worksheets"*, I want `lesson-vault-mcp` to expose a read-only `plan_timetable_day_print` tool (accepting a date or weekday/week, optional per-**Asset** setting overrides or exclusions, and optional printer name) that resolves that day's scheduled **Assets** using the exact same **Timetable** deduplication and **Print Profile** rules as **Cubby**, validates/converts Office files, checks live IPP preflight, estimates total sheets, lists any skipped items, and returns a human-readable plan with a short-lived `plan_token`.
43. As a teacher asking my AI assistant *"Print these two PDFs from my Downloads folder—one A3 color and one A4 20 copies double-sided"*, I want `lesson-vault-mcp` to expose a read-only `plan_file_print_batch` tool accepting arbitrary local file paths (or **Vault** **Asset** IDs) with per-item print settings (or a **Print Profile** name/ID), returning the same resolved summary, live preflight status, sheet estimate, skipped items, and short-lived `plan_token`.
44. As a teacher protecting myself from runaway AI print jobs, I want `submit_print_batch` (annotated `destructiveHint: false`, `openWorldHint: true`, and clearly documented as physically printing) to require a valid, unexpired `plan_token` produced by a planning tool—rejecting unknown, expired, or already-consumed tokens—so the assistant must always plan and review the resolved batch before sending anything to the copier.
45. As a teacher protecting my school print quota and paper supply, I want `submit_print_batch` to enforce configurable per-item max-copy and per-batch max-sheet safety caps (returning a clear error unless explicitly raised or overridden) and to refuse submission when IPP preflight reports the printer is unreachable, stopped, or not accepting jobs unless `force: true` is explicitly passed.
46. As a teacher whose AI assistant runs `submit_print_batch` and encounters a mid-batch CUPS error, I want the MCP response to report each item's exact outcome (submitted with CUPS job ID, failed with error, or unsent) and include a fresh retry token for the remaining unsent items so the assistant can safely retry without duplicating already-printed jobs.

## Implementation Decisions

### Cargo Workspace & Crate Boundaries

- **Cargo workspace restructuring**: Convert the Rust project into a Cargo workspace containing three cohesive crates:
  - A **Vault**-independent core printing library crate (`cubby-print`) with zero dependency on SQLite, Tauri, or GPUI.
  - A standalone desktop GUI crate (`cubby-print-app`) depending on `gpui-kit` and `cubby-print`, keeping GPUI/Metal compilation completely isolated from **Cubby** and `lesson-vault-mcp`.
  - The existing **Cubby** Tauri & MCP crate (`lesson-vault`), depending on `cubby-print` for both Tauri commands and `lesson-vault-mcp`.
- **Single-source-of-truth print types**: Define canonical serializable print domain types (`PaperSize`, `PaperSource`, `ColorMode`, `DuplexMode`, `ScalingMode`, `PrintSettings`, `PrintSettingsPatch`, `PrinterConfig`, `PrinterStatus`, `BatchPlan`, `BatchSubmitReport`, etc.) in `cubby-print` using `#[serde(rename_all = "camelCase")]` with optional `specta::Type` feature gating so **Cubby**'s `tauri-specta` TypeScript bindings (`ADR-0004`) reuse the exact same wire types with zero duplicate DTOs.

### Core Printing Engine (`cubby-print`)

- **Single OS/hardware seam (`PrintRuntime`)**: Isolate all non-deterministic OS/network side effects behind one cohesive trait in `cubby-print`:
  - Executing CUPS `lp` job submission (and discovering installed CUPS queues via `lpstat`).
  - Executing HTTP POST IPP `Get-Printer-Attributes` queries against a printer's IPP endpoint.
  - Reading macOS custom print preset plists for a given CUPS queue.
  - Running external Office-to-PDF conversion tools (probing/invoking `soffice --headless` and AppleScript `osascript` for Pages/Keynote/Numbers).
- **macOS Print Preset authentication extraction**:
  - Parse the macOS XML/binary plist for the configured CUPS queue's custom print presets (`com.apple.print.custompresets.forprinter.<queue>.plist`) using a standard Rust plist parser.
  - Extract the Konica Minolta authentication and output-method option pairs (`KMAuthentication`, `UserType`, `UserName`, `UserKey`, `KMSection`, `SectionName`, `SectionKey`, `OutputMethod`, `CertServerType`, etc.) opaquely as CUPS `-o Key=Value` arguments—never decrypting, logging, or storing plaintext passwords.
  - Apply explicit per-job settings on top so layout options (`PageSize`, Bypass Tray option, `SelectColor`, `KMDuplex`, `Binding`, `KMCollate`, `Offset`, `page-ranges`, `fit-to-page`, `-n <copies>`) deterministically override any preset layout values.
  - Note: First live verification step against `KONICA_MINOLTA_bizhub_C458` confirms the exact plist key paths and the exact C458 PPD option name for Bypass Tray (`InputSlot` / `KMPaperSource`) before finalizing option serialization.
- **Live IPP preflight & telemetry**:
  - Implement a lightweight binary IPP `Get-Printer-Attributes` encoder/decoder (requesting `printer-state`, `printer-state-reasons`, `printer-alert-description`, `printer-is-accepting-jobs`, `queued-job-count`, `printer-input-tray`, and `marker-*` attributes) with a short connect/read timeout (e.g., 2–3 seconds) so off-network checks fail fast rather than hanging the UI.
  - Classify preflight findings into **blocking errors** (unreachable/timeout, `stopped`, `printer-is-accepting-jobs == false`) and **non-blocking warnings** (`media-low-warning`, `marker-supply-empty-error`, `Toner Filter Full`, etc.).
- **Office-to-PDF conversion & out-of-Vault caching**:
  - Support `.docx`, `.doc`, `.pptx`, `.ppt`, `.xlsx`, and `.xls` (case-insensitively).
  - Conversion order: (1) headless LibreOffice (`soffice --headless --convert-to pdf`, probing both `PATH` and standard macOS app bundle location) → (2) AppleScript `osascript` export to PDF via `Pages` (Word), `Keynote` (PowerPoint), or `Numbers` (Excel) → (3) clean failure classifying the item as skipped/manual.
  - Cache converted PDFs in macOS's out-of-Vault OS cache directory keyed deterministically by `(canonical_file_path, modified_timestamp_nanos, size_bytes)` with atomic temp-file + rename writes and bounded LRU/age pruning (matching `ADR-0007`).
- **Two-phase batch executor**:
  - **Phase 1 (Prepare & Preflight)**: Validate file existence, validate page-range syntax, resolve/convert Office documents, compute PDF page counts (where readable) and total sheet estimates (accounting for duplex & copies), enforce safety caps, and run IPP preflight. If any blocking condition or un-skipped preparation failure occurs, abort before invoking `lp`.
  - **Phase 2 (Sequential Submit)**: Submit prepared items sequentially via `lp`, capturing each CUPS job ID from stdout. On the first `lp` error, halt immediately and mark remaining items `unsent` so callers can present a clear summary and trigger a clean **"Retry remaining"** pass without re-printing succeeded jobs.
- **Shared out-of-Vault local printer config**:
  - Persist named `PrinterConfig` entries (ID, display name, CUPS queue, optional IPP URI, optional **macOS Print Preset** name, `isDefault`, `maxCopiesPerItem`, `maxTotalSheetsPerBatch`, optional driver dialect like `konicaMinoltaC458` vs `genericCups`) in a shared macOS Application Support JSON/TOML config file read by `cubby-print-app`, **Cubby**, and `lesson-vault-mcp`.

### Vault Schema, Domain Engine & Cubby Integration

- **SQLite migration for Print Profiles & Asset print defaults**:
  - Add a `print_profiles` table in `vault.db` storing `id`, `name` (unique case-insensitively), paper size, paper source/tray, copies, color mode, duplex mode, scaling mode, `created_at`, and `updated_at`.
  - Extend the `assets` table with nullable `print_profile_id` (`ON DELETE SET NULL` foreign key to `print_profiles`) and a nullable JSON `print_overrides_json` column storing only explicitly overridden fields (or standalone custom settings when `print_profile_id` is `NULL`).
  - Include `printProfiles` in `VaultSnapshot` and include `printProfileId` + `printOverrides` + resolved `effectivePrintSettings` on `Asset` payloads via `tauri-specta`.
- **Modular Rust organization**:
  - Add dedicated domain submodules in the **Vault** (`print_profiles` and print-batch resolution alongside `timetable`), dedicated Tauri command handlers (`printing` submodule), and dedicated MCP tool handlers (`printing` submodule) rather than expanding top-level `mod.rs` files.
- **Timetable day & entity print resolution**:
  - Resolve a **Timetable** day (`week_start_date` + `weekday` or ISO `date`) by reusing the existing **Timetable** week projection and day-activity rules (`ADR-0009` — respecting Days Off and hidden rows, excluding **Unscheduled Tray**): walk active **Slots** chronologically, expand scheduled **Lessons** (direct **Assets** + linked **Asset Groups**' members), direct **Asset Groups**, and direct **Assets**, deduplicate by **Asset** ID preserving first-appearance order while aggregating **Slot** context labels/times, classify each item as printable (`pdf`, `image`, `office`) or skipped (`audio`, `text`, `other`, `missing`), and attach each **Asset**'s resolved effective print settings.
  - Expose matching resolution helpers for a single **Lesson**, **Asset Group**, or **Asset** so all four **Cubby** entry points drive the exact same **Print Batch** modal.
- **Frontend adapter & UI**:
  - Extend `VaultClient` (via `tauri-specta` `VaultQuery` / `VaultMutation`) for **Print Profile** CRUD, updating **Asset** print settings, and resolving print batches from the **Vault**.
  - Extend the existing `DesktopShellAdapter` seam for OS-level printer actions (`listPrinters`, `savePrinters`, `listCupsQueues`, `listMacOsPrintPresets`, `getPrinterStatus`, `preparePrintBatch`, `submitPrintBatch`).
  - Add **"Print Day"** buttons to **Timetable** day headers, **"Print"** buttons to **Lesson**, **Asset Group**, and **Asset** views, a **Print Settings** section in the **Asset** Inspector, a **Print Profiles** + **Printers** settings view, and the shared **Print Batch** modal.

### Standalone `gpui-kit` App (`cubby-print-app`)

- Built with `gpui` + `gpui-kit` components in its own workspace crate, linked directly to `cubby-print`.
- Supports OS Finder drag-and-drop onto the window, native file picker, and CLI path arguments on launch.
- Displays a live IPP telemetry header (printer switcher, state badge, toner/tray levels, warning/blocking banners, refresh button, Printer Setup toggle), an interactive batch table with per-row settings controls and quick local preset chips (stored in the app's local config alongside printers, independent of any **Vault**), a skipped/failed section with open-in-default-app, and two-phase print execution with progress and **"Retry remaining"**.

### MCP Printing Surface (`lesson-vault-mcp`)

- Add five focused MCP tools with strict JSON Schemas (`additionalProperties: false`) and explicit MCP annotations:
  - `printer_status` (`readOnlyHint: true`): Live IPP telemetry for the default or named configured printer.
  - `list_print_profiles` (`readOnlyHint: true`): Lists all **Vault** **Print Profiles**.
  - `plan_timetable_day_print` (`readOnlyHint: true`): Resolves a **Timetable** day (date or week+weekday, optional per-**Asset** overrides/exclusions, optional printer), prepares/estimates sheets, checks IPP preflight, lists skipped items, and returns an in-memory short-lived `plan_token` (e.g., 10-minute TTL, bound to the exact resolved batch + target printer).
  - `plan_file_print_batch` (`readOnlyHint: true`): Same planning output and `plan_token` for arbitrary local file paths and/or explicit **Vault** **Asset** IDs with per-item settings or **Print Profile** references.
  - `submit_print_batch` (`readOnlyHint: false`, `destructiveHint: false`, `openWorldHint: true`): Requires a valid, unexpired, unconsumed `plan_token` (consuming it on attempt to prevent accidental duplicate submission), enforces safety caps and IPP preflight blocking (unless `force: true` is passed for preflight override), returns per-item CUPS job IDs / errors / unsent status, and issues a fresh `retry_plan_token` covering only failed/unsent items when halting mid-batch.
- Update `lesson-vault-mcp` server instructions so AI clients know to check `printer_status`, plan via `plan_*`, show the resolved summary to the user, and only call `submit_print_batch` once confirmed.

## Testing Decisions

### What Makes a Good Test Here

Tests should verify observable external behavior across the highest realistic boundaries—never asserting private helper calls, internal SQL queries, or hardcoded mock domain logic. Every test layer exercises real domain, resolution, caching, PPD option translation, preflight gating, safety cap, and plan-token logic, stubbing only physical hardware/OS boundaries.

### Testing Seams & Module Coverage

1. **`PrintRuntime` trait (single new OS/hardware seam in `cubby-print`)**:
   - A lightweight in-memory fake `PrintRuntime` simulates CUPS `lp` responses (success with job IDs, mid-batch failure, queue discovery), IPP attribute payloads (idle, low paper warning, stopped/offline error), sample XML/binary **macOS Print Preset** plists (including Konica Minolta auth keys), and Office conversion outcomes (`soffice` success, `soffice` unavailable → `osascript` fallback, both failing).
   - Core print crate integration tests verify: preset auth extraction & per-job override precedence, C458 PPD flag mapping (A4/A3, Bypass Tray, copies, color, duplex, page range, fit-to-page, collate + `Offset=True`), IPP binary attribute decoding and warning-vs-blocking classification, out-of-Vault Office PDF cache hit/invalidation on mtime/size change and atomic writes, two-phase prepare preventing partial prints when Office conversion or page-range validation fails, sequential halt-on-first-`lp`-error + retry remaining, safety cap enforcement, and multi-printer local config persistence.
2. **`VaultClient` via real Rust `vault_test_bridge` (existing seam, `ADR-0004`)**:
   - Rust **Vault** integration tests and Vitest **Cubby** UI tests run against the real SQLite **Vault** and `VaultSession`—covering migration upgrades, **Print Profile** CRUD, live inheritance when a **Print Profile** changes, per-**Asset** override precedence, clean detachment on profile deletion, and **Timetable** day / **Lesson** / **Asset Group** / **Asset** batch resolution (deduplication, **Slot** badges, Days Off / hidden rows / **Unscheduled Tray** exclusion, missing/non-printable classification).
3. **`DesktopShellAdapter` (existing frontend OS seam, `ADR-0004`)**:
   - Vitest component/app tests mock only the OS printing methods on `DesktopShellAdapter` while driving the real **Cubby** Svelte UI and real Rust **Vault** bridge—verifying **"Print Day"** from the **Timetable**, **"Print"** from **Lessons**/**Asset Groups**/**Assets**, live warning/blocking banners, per-row edits + **"Save as default"**, skipped-item **"Open in Default App"**, and **"Retry remaining"** UX.
4. **MCP JSON-RPC `stdio` protocol (existing seam, matching existing `mcp_*` E2E tests)**:
   - End-to-end Rust tests drive the real `lesson-vault-mcp` dispatcher over JSON-RPC against a real `TempDir` **Vault** and fake `PrintRuntime`—verifying `printer_status`, `list_print_profiles`, `plan_timetable_day_print`, `plan_file_print_batch`, plan-token expiry/single-use enforcement, safety cap rejection, IPP preflight blocking vs `force: true`, and mid-batch `retry_plan_token` recovery.
5. **`gpui` headless UI tests (`#[gpui::test]`) for `cubby-print-app`**:
   - Exercise the real `gpui-kit` batch-printer UI backed by the real `cubby-print` engine + fake `PrintRuntime`—verifying adding files, toggling A4/A3/Bypass/copies/color/duplex/page range, preset chips, live IPP warning/blocking states, and submit + retry-remaining flows.
6. **Prior art in this codebase**:
   - Follows the exact patterns established by `QuickLookThumbnailer` (`ADR-0007`) for OS-only Rust FFI/process traits and out-of-Vault caching, `vault_test_bridge` + `DesktopShellAdapter` (`ADR-0004`) for real-Rust-backed Svelte tests, and `mcp_e2e` / `mcp_timetable_*` (`ADR-0010`) for stdio MCP integration tests.

## Out of Scope

- Direct driverless raw TCP `9100` / LPD `515` PJL streaming (kept cleanly extensible behind `PrintRuntime` / `PrintBackend` for future work if non-macOS or driverless printing is needed).
- Reverse-engineering Konica Minolta's AES password encryption or storing plaintext school printer passwords in app config or macOS Keychain.
- Generating a printable **Day Prep Sheet** (daily schedule overview, **Lesson** notes, or **Prop** checklist PDF) inside the Print Day batch—weekly **Bundle** export already covers full prep packets.
- Including **Unscheduled Tray** items in a single-day **Timetable** print batch.
- Rarely used copier finishing options not needed in v1 (N-up, Booklet, Staple, Hole Punch—the C458 has no staple or punch hardware installed).
- Making the standalone `gpui-kit` app **Vault**-aware or reading Cubby's **Timetable** directly from `cubby-print-app`.
- Windows or Linux printing backends (v1 targets macOS CUPS + saved **macOS Print Presets**).

## Further Notes

- **Live hardware verification first**: Before wiring all three UIs, run a quick live verification against `KONICA_MINOLTA_bizhub_C458` on school Wi-Fi to inspect the exact plist keys produced by the saved **macOS Print Preset**, confirm the exact C458 PPD option name/value for the Bypass Tray, validate IPP telemetry parsing against the live printer response, and confirm a physical 1-page test print succeeds with school auth.
- **ADR candidate**: Once implementation begins, record an ADR (e.g., `ADR-0011`) capturing the Cargo workspace split (`cubby-print` + `cubby-print-app` + `lesson-vault`) and the decision to submit via CUPS (`lp`) with **macOS Print Preset** auth extraction + IPP preflight rather than raw TCP `9100` or pure IPP.
