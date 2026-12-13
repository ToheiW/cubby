# Direct iPhone School-Copier Printing (PJL + PDF over TCP 9100, MacBook-Provisioned Auth, Scheduled-Week Office PDF Cache & Embedded Gemini Printing) — Specification

Status: ready-for-agent

## Problem Statement

Teachers usually find out what still needs printing while standing in the classroom or the staff room with only their iPhone: reviewing tomorrow's **Timetable Week**, ticking through the **Prep Checklist**, or receiving a fresh A4 worksheet that **Gemini** just generated. **Cubby** iOS (`ADR-0016`) already holds the full local **Vault**, every **Print Profile**, and each **Asset**'s print defaults, but it can't print. The only path today is to walk back to the MacBook, open **Cubby**, and run **Print Day** through macOS CUPS (`ADR-0011`). iOS AirPrint is no substitute. The school **KONICA MINOLTA bizhub C458** needs proprietary Konica Minolta ID & Password / Account Track PJL headers, so AirPrint jobs are rejected or held. AirPrint also opens one system dialog per document, ignores **Print Profiles**, can't batch a day of materials, and has no way to authenticate without typing the school password into the phone. Office **Assets** (`.docx`, `.pptx`, `.xlsx`, …) are worse: iOS has no reliable way to lay them out as print-ready pages. Teachers need to print a day, a week's remaining materials, a **Lesson**, an **Asset Group**, or a single **Asset** from their iPhone in one tap, with the same safety rails, live copier telemetry, and **Prep Step** tracking they rely on at their desk, without ever storing a plaintext password on the phone.

## Solution

Deliver direct, zero-cloud iPhone → copier printing over school Wi-Fi, built on the shared Rust core and the existing paired-MacBook sync channel:

- **Direct PJL + PDF transport:** **Cubby** iOS connects straight to each provisioned printer over a raw TCP socket on port `9100`. It streams a Konica Minolta–compatible PJL envelope (opaque auth/output-method lines, explicit layout directives, `@PJL ENTER LANGUAGE = PDF`) around PDF bytes prepared on-device, and reads live copier readiness, trays, toner, and alerts through unauthenticated IPP `Get-Printer-Attributes` on port `631`. Each batch submission runs inside `UIApplication.beginBackgroundTask` so a quick app switch doesn't cut a job off midway.
- **MacBook-provisioned printers and opaque auth:** On initial pairing and on every subsequent successful sync with the paired MacBook (`ADR-0015`), the MacBook sends every networked printer from its out-of-Vault local printer configuration (`printers.json`): name, host, raw port, IPP URI, driver dialect, default flag, per-item copy cap, and per-batch sheet cap. For each authenticated Konica Minolta printer it also sends the already-encrypted `@PJL SET` auth lines, which the MacBook extracts offline by running the installed `psToKMC759PS` filter against a dummy header using the saved macOS Print Preset. The iPhone (**Paired Device**) stores all of this in Keychain. No plaintext password ever exists anywhere, and no printer config enters the **Vault**.
- **Scheduled-week Office PDF cache:** The MacBook pre-converts (with `cubby-print`) only the Office **Assets** scheduled on the current and next **Timetable Week**, plus any Office **Assets** already in its conversion cache, and syncs those PDFs into a small, bounded, out-of-Vault print cache on the iPhone. PDF and image **Assets** are page-sliced and scaled locally with `PDFKit`. Office **Assets** without a cached PDF show up under **Skipped** with a Quick Look preview and a clear "schedule & sync with Mac" reason.
- **One shared Print Batch sheet:** **Print Day** (Timetable), **Print Remaining** (Prep Checklist), **Print** (Lesson Detail, Asset Detail, Asset Group headers), and **Print** on **Gemini**-generated A4 PDF cards all open the same native `PrintBatchSheetView`. It has a Copier Telemetry Strip, per-**Asset** recipe rows with inline settings and **Save as Default**, collapsed **Already Ready** and **Skipped** sections, a sticky Emerald Print button with a ≥ 50-sheet second-tap guard, in-place progress, halt-on-first-error with **Retry Remaining**, and automatic completion of the weekly `print` **Prep Step**.
- **Settings → Printers:** A read-only section listing provisioned printers, the default printer, auth status, safety caps, and a live IPP **Test Connection** button. **Print Profile** and printer editing stay on the MacBook.
- **Embedded Gemini printing:** `McpMode::EmbeddedMobile` gains **Vault**-**Asset**-only printing tools (status, profiles, day/week/**Asset** planning, saving **Asset** print defaults). It also gains a `submit_print_batch` that always pauses on an Emerald **Print Confirmation Card** before any paper is used.

## User Stories

### Printer Provisioning & Auth (MacBook → iPhone)

1. As a teacher who already set up the school C458 in MacBook **Cubby**'s Printers settings, I want my iPhone to receive every networked printer from my MacBook automatically on the next sync, so that I never configure a printer twice.
2. As a teacher whose copier needs ID & Password authentication, I want my iPhone to print with the exact encrypted auth lines my Mac's Konica Minolta driver produces from my saved macOS Print Preset, so that I never type, store, or expose my plaintext school password on my phone.
3. As a teacher, I want provisioning to ride the existing pinned-TLS, paired-device-token sync channel, so that no other device on the school Wi-Fi can read or inject my printer credentials.
4. As a teacher, I want my provisioned printers and auth lines kept only in my iPhone's Keychain (this device only, after first unlock, never shared with the Share Extension), so that a phone backup or another app can't lift them.
5. As a teacher who changes my school password or macOS Print Preset on my Mac, I want the next sync to refresh my iPhone's provisioned auth automatically, so that iPhone printing keeps working without extra steps.
6. As a teacher who removes a printer on my Mac, I want it to disappear from my iPhone on the next sync, so that I never print to a stale or decommissioned copier.
7. As a teacher with a home printer and a second school copier, I want all my networked printers provisioned with my Mac's default printer marked as default, so that the iPhone preselects the right copier and I can still switch per batch.
8. As a teacher, I want my Mac's per-item max-copy and per-batch max-sheet safety caps provisioned with each printer, so that the iPhone protects my print quota exactly like the desktop does.
9. As a teacher whose Mac can't extract auth for a Konica Minolta printer (missing preset, missing driver, incomplete credentials), I want that printer to still arrive on the iPhone clearly marked "Auth Missing — Re-sync with Mac" with a redacted reason, so that I know exactly what to fix on the Mac.
10. As a teacher using a printer that needs no Konica Minolta auth, I want it provisioned as "Auth not required", so that ordinary networked printers work alongside the C458.
11. As a teacher, I want my **Vault** to stay free of hosts, ports, presets, credentials, and caps, so that my **Vault** remains portable and machine-independent (`ADR-0011`).

### Copier Telemetry & Strict Preflight

12. As a teacher opening any print flow, I want a Copier Telemetry Strip showing the selected printer, a semantic status dot, and a plain-language state (Ready, Printing, Stopped, Unreachable), so that I know at a glance whether printing will work.
13. As a teacher, I want to tap the telemetry strip to expand live paper-tray levels (Tray 1–4, Bypass Tray) and C/M/Y/K toner bars, so that I can see whether to load paper before sending a large batch.
14. As a teacher with two or more provisioned printers, I want a printer switcher inside the telemetry strip, so that I can redirect a batch without leaving the sheet.
15. As a teacher, I want a refresh button that re-queries IPP telemetry on demand, so that I can confirm the copier recovered after I loaded paper or cleared a jam.
16. As a teacher whose selected Konica Minolta printer has missing or invalid auth, I want printing hard-blocked with a loud red callout and the exact recovery step ("Re-sync with your Mac"), with no override, so that jobs never silently land unauthenticated or get rejected at the copier.
17. As a teacher who enters an invalid page range (`0`, `5-2`, `3,,4`, beyond the last page), I want that row flagged inline and printing hard-blocked with no override, so that I never waste paper on a mistyped range.
18. As a teacher whose batch exceeds a provisioned per-item copy cap or per-batch sheet cap, I want printing hard-blocked with no override and the offending row and cap named, so that runaway prints are impossible from the phone.
19. As a teacher off school Wi-Fi, or whose copier is stopped or not accepting jobs, I want printing blocked by default, with an explicit "Send anyway" override for just these transient IPP conditions, so that I'm protected from surprises but can still send when I know the copier is about to come back.
20. As a teacher seeing low paper, low toner, Toner Filter Full, or similar non-fatal alerts, I want them shown as an amber non-blocking warning while Print stays enabled, so that I'm informed without being stopped.
21. As a teacher, I want IPP checks to time out quickly (a few seconds), so that the sheet never hangs when I'm at home.
22. As a teacher who has no provisioned printers yet, I want a clear hard-block explaining how to provision from my Mac, so that I'm never left with a dead Print button and no explanation.

### Office, PDF & Image Preparation

23. As a teacher printing PDF **Assets**, I want page ranges sliced and pages scaled on my iPhone, so that what prints matches my settings without the copier guessing.
24. As a teacher printing image **Assets** (PNG, JPEG, HEIC), I want them placed on A4 or A3 pages with Fit to page or Actual size, so that photos and flashcards print cleanly.
25. As a teacher printing an A4 PDF onto A3 (or the reverse), I want Fit to page to rescale it, so that posters fill the sheet without cropping.
26. As a teacher whose week includes Word, PowerPoint, and Excel **Assets**, I want my Mac to convert those scheduled on the current and next **Timetable Week** and sync the PDFs to my iPhone, so that Office **Assets** print with their real layouts.
27. As a teacher, I want Office PDFs my Mac already converted earlier (for example, from a desktop print run) synced to my iPhone too, so that recently printed Office **Assets** stay printable from the phone.
28. As a teacher with limited iPhone storage, I want the Office print cache kept small and pruned to what's relevant, kept outside my **Vault**, so that it never bloats my phone or my sync.
29. As a teacher who edits an Office **Asset** after it was converted, I want the stale PDF ignored until the Mac re-converts it on a later sync, so that I never print an outdated version.
30. As a teacher printing an Office **Asset** that has no cached PDF, I want it listed under **Skipped** with a reason ("Office file — schedule & sync with Mac to cache PDF") and a one-tap Quick Look preview, so that nothing is silently dropped and I can still check its contents.
31. As a teacher whose batch includes Audio, text-only, or missing **Assets**, I want them listed under **Skipped** with a reason, so that I know what to handle by hand.
32. As a teacher, I want a sheet estimate (pages after range, duplex halving, copies) on every row and as a batch total, so that I know how much paper I'm about to use.

### Print Entry Points

33. As a teacher viewing a day on the **Timetable** tab, I want a **Print [Weekday]** button beside the **Prep Checklist** pill, so that I can print that whole day's materials in one flow.
34. As a teacher using **Print Day**, I want every printable **Asset** across that day's active **Slots** collected (expanding scheduled **Lessons**, their **Asset Groups**, directly scheduled **Asset Groups**, and **Assets**), deduplicated with **Slot** context pills, and excluding Days Off, hidden rows, and the **Unscheduled Tray**, so that the iPhone batch matches desktop **Print Day** exactly.
35. As a teacher reviewing the **Prep Checklist**, I want a **Print Remaining** button in its summary card whenever printable **Assets** still have their `print` **Prep Step** open, so that I can finish the week's printing in one go.
36. As a teacher using **Print Remaining**, I want every scheduled printable **Asset** in the **Timetable Week** whose `print` **Prep Step** isn't done (across **Slots**, **Lessons**, **Asset Groups**, and the **Unscheduled Tray**) gathered into one batch, so that nothing on the week's checklist is missed.
37. As a teacher on Lesson Detail, I want a toolbar **Print** button that batches the **Lesson**'s **Assets** and **Asset Groups**, so that I can print one **Lesson**'s materials quickly.
38. As a teacher browsing an **Asset Group** in Lesson Detail or the **Library**, I want a **Print** icon on its header, so that I can print the whole group as one unit.
39. As a teacher on Asset Detail, I want a **Print** button below Quick Look, so that I can print a single **Asset** with its saved defaults.
40. As a teacher who just had **Gemini** generate an A4 PDF worksheet, I want a **Print** button on its result card, so that the new **Asset** goes straight to the copier.

### Print Batch Sheet

41. As a teacher, I want every entry point to open the same Print Batch sheet with a contextual title ("Print Tuesday", "Print Remaining", "Print Lesson", "Print Asset"), so that printing feels identical everywhere.
42. As a teacher, I want each **Asset** row pre-filled from its effective print settings (linked **Print Profile** plus per-**Asset** overrides), so that recurring materials print correctly with no edits.
43. As a teacher, I want each row to show a one-line recipe ("Class Worksheet · 20× · A4 · Gray · 2-sided"), so that I can review the batch without expanding anything.
44. As a teacher, I want a checkmark on each row to include or exclude it, so that I can skip an **Asset** today without changing its defaults.
45. As a teacher, I want to expand a row and adjust Print Profile, Copies, Paper (A4/A3), Tray (Auto/Bypass), Color (Gray/Color), Sides (1-sided/Long edge/Short edge), Scaling (Actual/Fit), and Page Range inline, so that one-off tweaks take seconds.
46. As a teacher who changed a row's settings, I want a calm **Save as Default** action that writes the **Print Profile** link and overrides back to the **Asset** in my **Vault**, so that next week it prints right the first time, and the change syncs to my Mac.
47. As a teacher, I want **Assets** whose weekly `print` **Prep Step** is already done, or that are flagged **Already Made**, collected in a collapsed **Already Ready** section left unchecked by default, so that I don't reprint by accident but can opt back in.
48. As a teacher, I want a Quick Look button on each row and each **Skipped** item (when the **Asset**'s file exists), so that I can check the content before printing.
49. As a teacher, I want a sticky bottom bar with a live tally and an Emerald **Print N Assets · M sheets** button, so that the primary action is always reachable with one thumb.
50. As a teacher sending 50 or more sheets, I want the Print button to ask for a second tap with an amber confirmation, so that big batches are never sent by a stray tap.
51. As a teacher watching a batch send, I want in-place progress ("Sending 2 of 5 — Weather Flashcards"), so that I know what's happening without leaving the sheet.
52. As a teacher whose batch fails midway (Wi-Fi drop, connection refused), I want sending to halt immediately with sent, failed, and unsent clearly marked per row, so that I know exactly what came out of the copier.
53. As a teacher recovering from a halted batch, I want **Retry Remaining** to re-run preflight and resend only the failed and unsent **Assets**, so that nothing already printed gets duplicated.
54. As a teacher who switches apps or locks my phone while a batch is sending, I want sending to continue in the background for as long as iOS allows and to stop cleanly between jobs if time runs out, with unfinished items marked for **Retry Remaining**, so that a quick app switch never corrupts a print run.
55. As a teacher whose batch finishes, I want each successfully sent **Asset**'s weekly `print` **Prep Step** marked done automatically for that **Timetable Week**, with other **Prep Steps** such as Laminate or Cut left open, so that my **Prep Checklist** stays accurate without extra taps.
56. As a teacher printing from Library or Asset Detail with no **Timetable Week** context, I want no **Prep Step** marked, so that ad-hoc prints don't falsely complete a week's checklist.
57. As a teacher, I want **Prep Step** completions made from the iPhone to sync to my Mac and merge cleanly with Mac completions (`ADR-0015`), so that both devices agree on what's ready.

### Settings → Printers

58. As a teacher, I want a read-only Printers section in Settings listing every provisioned printer with a Default pill, so that I can see what my iPhone will print to.
59. As a teacher, I want each printer to show an auth status badge ("Auth Provisioned", "Auth Missing — Re-sync with Mac", "Auth not required"), so that I can tell whether it's ready before I need it.
60. As a teacher, I want each printer's safety caps shown read-only, so that I understand why a large batch may be blocked.
61. As a teacher, I want a live **Test Connection** button that runs an IPP query and shows state, trays, toner, and alerts, so that I can verify the copier is reachable from where I'm standing.
62. As a teacher who wants to change printers, presets, caps, or **Print Profiles**, I want the iPhone to point me to MacBook **Cubby**, so that there is one place to edit printer setup and **Print Profiles** and nothing conflicts.

### Embedded Gemini Printing

63. As a teacher asking **Gemini** "Is the copier ready?", I want it to call `printer_status` and summarize state, trays, toner, and alerts, so that I can check without opening a print screen.
64. As a teacher asking **Gemini** "Print tomorrow's worksheets", I want it to call `plan_timetable_day_print` and show me a resolved plan with recipes, sheet total, warnings, and **Skipped** items, so that I can review what it intends to send.
65. As a teacher asking **Gemini** "Print everything left for this week", I want it to call `plan_timetable_week_print` (remaining `print` **Prep Steps**), so that week-level printing works conversationally.
66. As a teacher asking **Gemini** "Print 22 copies of the weather worksheet double-sided", I want it to call `plan_asset_print_batch` with **Vault** **Asset** IDs and per-item overrides, so that ad-hoc requests are precise.
67. As a teacher, I want **Gemini** limited to **Vault** **Assets** (never arbitrary disk paths) on the iPhone, so that it can't print or read anything outside my **Vault**.
68. As a teacher, I want every `submit_print_batch` to pause on an Emerald **Print Confirmation Card** listing each **Asset**'s recipe, the total sheets, and any non-blocking warnings, with Cancel and **Print N Sheets** buttons, so that **Gemini** never uses paper without my explicit tap.
69. As a teacher, I want the confirmation card to show an amber warning icon when non-blocking alerts exist, and **Gemini**'s plan to explain any hard blocks instead of offering to submit, so that the AI path follows the same preflight rules as the sheet.
70. As a teacher, I want plan tokens to be short-lived and single-use, with a fresh retry token returned for failed or unsent **Assets** after a halt, so that **Gemini** can retry safely without duplicate prints.
71. As a teacher telling **Gemini** "Always print this one on A3 from the Bypass Tray", I want it to save the **Asset**'s default **Print Profile** link and overrides (or clear them) in my **Vault**, so that conversational tweaks persist.
72. As a teacher, I want successful **Gemini** submissions to mark weekly `print` **Prep Steps** done just like the sheet, so that both paths keep the **Prep Checklist** consistent.
73. As a teacher, I want Mac-only CUPS tools and file-path printing tools to stay hidden from the iPhone **Gemini**, so that it never offers actions the phone can't safely perform.

### Platform, Privacy & Reliability

74. As a teacher, I want iOS to ask for Local Network access with a clear explanation the first time I print or test a printer, so that I understand why **Cubby** talks to devices on school Wi-Fi.
75. As a teacher, I want auth values redacted from every log, error message, and diagnostic, so that credentials never leak through crash reports or support screenshots.
76. As a teacher, I want the Print Batch sheet to feel native, with semantic colors, Dark Mode, Dynamic Type, 44 pt targets, haptics, and Reduce Motion support, so that it's comfortable to use one-handed in a busy classroom.
77. As a teacher, I want the app to stay responsive while PDFs are prepared and jobs are sent, so that I can scroll and review the sheet while it works.

## Implementation Decisions

### Ownership boundaries

- **Rust print engine (`cubby-print`, cross-platform):** A pure-Rust direct-printing capability that compiles for macOS and `aarch64-apple-ios` with no macOS-only dependencies. It owns PJL + PDF job framing, provisioned printer types, opaque auth block validation and redaction, raw TCP `9100` submission, IPP `631` `Get-Printer-Attributes` encode/decode over plain sockets, and preflight classification. macOS-only auth extraction sits behind a macOS target gate and the existing `PrintRuntime` OS seam.
- **Rust core (`cubby-core`):** Extends embedded MCP printing and the **Vault** domain (batch resolution, **Print Profile** inheritance, **Asset** print defaults, weekly `print` **Prep Step** completion) behind a new `MobilePrintBackend` seam. It stays free of CUPS.
- **MacBook sync server:** Adds authenticated provisioning and Office PDF endpoints behind a `SyncPrintProvider` seam, wired to the real `cubby-print` configuration, auth extraction, and Office conversion cache.
- **iOS (`CubbyClient`, `CubbyAppCore`, `CubbyGemini`, `CubbySync`):** Owns Keychain storage of provisioned printers, the out-of-Vault Office print cache, `PDFKit` preparation, the background-task wrapper, `PrintBatchStore`, all SwiftUI views, and the **Gemini** confirmation card, all talking to Rust through a thin `Sendable` `MobilePrintPort`.

### Direct PJL + PDF job framing

- Each job is one byte stream: UEL (`<ESC>%-12345X`) + `@PJL JOB NAME="<asset title>"`, then the provisioned opaque Konica Minolta auth/output-method lines verbatim, then explicit layout directives (copies, paper A4/A3, media source Auto/manual-feed Bypass, color vs grayscale rendering, duplex on/off with long/short-edge binding, job offset when copies > 1 and collated), then `@PJL ENTER LANGUAGE = PDF`, the PDF bytes, and `@PJL EOJ` + UEL.
- Explicit layout directives always override anything layout-related implied by the macOS Print Preset. Only auth and output-method lines come from provisioning, matching `ADR-0011`'s precedence rule.
- Page range and scaling are applied to the PDF bytes on the iPhone (via `PDFKit`) before framing, so the copier receives exactly the pages to print and PJL never encodes page ranges.
- Driver dialects (`KonicaMinoltaC458`, `GenericCups`) select which auth and layout directives are emitted. Generic printers get a minimal PJL envelope with no Konica Minolta lines.
- The auth block is an opaque, validated list of whitelisted `@PJL SET` lines (`KMDRIVER`, `STRINGCODESET`, `KMCOETYPE`, `USERNAME`, `BOXHOLDTYPE`, `KMUSERNAME`, `KMUSERKEY2`, `KMSECTIONNAME`, `KMSECTIONKEY2`, `KMCERTSERVTYPE`, related cert-server keys, and `HOLD`/output-method lines). Validation fails loudly when a printer that requires Konica Minolta auth has missing, empty, malformed, or non-whitelisted lines. `Debug`, `Display`, logs, and error messages render key and password values as `[REDACTED]`.

### Transport, telemetry & background execution

- TCP `9100` submission sits behind a `DirectPrintTransport` trait with bounded connect and write timeouts. An item counts as sent only when the full stream is flushed and the socket closes cleanly. Raw `9100` returns no job ID, so outcomes are `sent`, `failed(reason)`, or `unsent`.
- IPP telemetry requests `printer-state`, `printer-state-reasons`, `printer-alert-description`, `printer-is-accepting-jobs`, `queued-job-count`, `printer-input-tray`, and `marker-*`, with a short (≈ 2–3 s) timeout, reusing the existing desktop IPP decoder and classification.
- Swift dispatches blocking Rust network calls off `MainActor` and off the cooperative pool (UniFFI `async` or a dedicated GCD queue via continuation, per `AGENTS.md`), batched per job.
- The whole submit phase runs inside `UIApplication.beginBackgroundTask`. The expiration handler cancels cooperatively between jobs. The job in flight either finishes or is marked failed, the rest stay unsent, and the background task always ends.
- The first TCP printing or IPP query triggers the iOS Local Network permission. The existing local-network usage description is broadened to mention school printers.

### Strict preflight contract (shared by sheet and MCP)

- **Hard blocks, never overridable:** no provisioned printer, missing or invalid Konica Minolta auth on a printer that requires it, zero checked items, invalid page-range syntax or out-of-bounds pages, copies < 1 or > the printer's per-item cap, total sheets > the printer's per-batch cap.
- **Transient IPP blocks, overridable only by an explicit per-batch "Send anyway" (or `force: true` in MCP):** unreachable or timeout, `stopped`, `printer-is-accepting-jobs == false`.
- **Non-blocking warnings:** low paper, media empty on an unused tray, low toner, Toner Filter Full, and other non-fatal `printer-state-reasons` / alerts.
- **Large-batch guard:** ≥ 50 total sheets needs a second tap on the Print button (or confirmation-card approval in MCP). It's a confirmation step, not a block.
- Preflight re-runs at submit time and before **Retry Remaining**.

### MacBook provisioning & Office PDF sync endpoints

- All new endpoints sit behind the existing paired-device bearer-token middleware over pinned TLS (`ADR-0015`):
  - `GET /v1/sync/print-provisioning` → `MobilePrintProvisioningResponse` (`schemaVersion`, `provisionedAt`, `printers`): each printer carries `id`, `name`, `host`, `rawPort` (default `9100`, derived from the IPP URI or CUPS device URI), `ippUri`, `driverDialect` (`konicaMinoltaC458` | `genericCups`), `isDefault`, `maxCopiesPerItem`, `maxTotalSheetsPerBatch`, `authStatus` (`ready` | `missingPreset` | `incompleteCredentials` | `notRequired`), a redacted `authSummary`, and opaque `pjlAuthLines`.
  - `GET /v1/sync/office-print-pdfs?today=YYYY-MM-DD` (optional `today`, defaulting to the Mac's local date) → `OfficePrintPdfManifest` (`schemaVersion`, `today`, `currentWeekStart`, `nextWeekStart`, `entries`): each entry carries `{ assetId, sourceSha256, pdfSha256, pdfSizeBytes, convertedAt }`.
  - `GET /v1/sync/office-print-pdfs/{asset_id}` → the PDF bytes (`application/pdf`, `Content-Length`) with an `X-Cubby-Pdf-Sha256` header. Returns `404` for unknown, non-Office, or uncached **Assets**, and `400` on invalid or path-traversal `asset_id` values.
- Auth extraction on the MacBook reads the saved macOS Print Preset options (`ADR-0011`), runs the installed Konica Minolta CUPS filter (`psToKMC759PS`) offline on a minimal dummy PostScript document with the queue's PPD, and parses only the whitelisted `@PJL SET` header lines from its output. It never submits a job, never decrypts, and never logs `pjlAuthLines`.
- Manifest scope covers Office **Assets** scheduled on the current and next **Timetable Week** relative to `today` (active **Slots**, scheduled **Lessons** and their **Asset Groups**, directly scheduled **Asset Groups** and **Assets**, and the **Unscheduled Tray**), plus any Office **Asset** already present in the MacBook's `cubby-print` out-of-Vault conversion cache. Missing in-scope conversions are produced through the existing `cubby-print` Office conversion cache.
- PDF streaming validates that the requested ID is a real Office **Asset** and confines resolved paths strictly to the conversion cache directory (no traversal).

### iPhone sync, Keychain & print cache

- After every successful sync with the MacBook, the iPhone fetches provisioning and **replaces** its provisioned printer set wholesale in Keychain (`kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly`, not shared with `CubbyShareExtension`). The MacBook is authoritative, so removed printers and revoked auth vanish. A printer that arrives with a non-`ready` auth status keeps its record so the UI can explain the problem. The last-selected printer per batch is a non-secret preference.
- After provisioning, the iPhone fetches the Office manifest and downloads only new or changed PDFs, verifying `X-Cubby-Pdf-Sha256` against the manifest. Files are written atomically into a bounded cache under the main app's private Caches directory (never the **Vault**, never the App Group). Entries not in the latest manifest are pruned.
- A cached Office PDF counts as valid for an **Asset** only when its `sourceSha256` matches the **Asset**'s current content hash in the local **Vault**. Otherwise the **Asset** is treated as uncached and goes to **Skipped**.
- Provisioning and cache refresh failures never fail the **Vault** sync itself. They surface as Printers-section status.

### On-device document preparation (`PDFKit`)

- `MobilePdfPrintPreparer` (pure Swift + `PDFKit`/`UIKit`, platform-guarded so macOS `swift test` runs it) parses and validates page ranges against the real page count, slices PDFs, rescales for Fit to page and A4↔A3, renders images onto exact A4 (`595.28 × 841.89` pt) or A3 (`841.89 × 1190.55` pt) pages, and computes sheet estimates as `ceil(pages / (duplex ? 2 : 1)) × copies`.
- Preparation streams from the **Asset**'s file on disk and runs off the main actor. The copier's 64 MB PDF limit is checked during preflight.

### Batch resolution, Print Profiles & Prep Steps

- Batch targets: `timetableDay(week, weekday)`, `timetableWeekRemaining(week)`, `lesson`, `assetGroup`, `asset` (optionally carrying a **Timetable Week** context). Resolution comes from the shared Rust core and reuses the desktop **Print Day** rules (`ADR-0009`): deduplication by **Asset** with **Slot** context, exclusion of Days Off, hidden rows, and the **Unscheduled Tray** for a day, and printable vs skipped classification. **Print Remaining** resolves from the **Prep Checklist** projection (includes the **Unscheduled Tray**, excludes items whose `print` **Prep Step** is complete).
- Effective settings are the linked **Print Profile** plus per-**Asset** overrides, falling back to global defaults. **Save as Default** writes the **Print Profile** link and override patch through the existing **Vault** mutation path, so it syncs via the HLC op-log.
- **Already Ready** holds items in a week context whose `print` **Prep Step** is complete, or whose **Asset** is flagged **Already Made**. They're collapsed and unchecked by default.
- On each item sent within a **Timetable Week** context, the core marks that **Asset**'s `print` **Prep Step** complete for that week (set-union merge on sync). Other **Prep Steps** are untouched. No week context means no marking.
- **Print Profile** CRUD and printer editing are not exposed on the iPhone.

### `PrintBatchStore` & SwiftUI

- `PrintBatchStore` is an `@Observable`, `@MainActor` store. Its execution state is an `enum` state machine: `idle`, `loading`, `preparing(current:total:label:)`, `submitting(current:total:label:)`, `completed(sentCount:prepMarkedCount:)`, `halted(sentCount:failedItemId:remainingCount:error:)`. Invalid transitions are unrepresentable. It uses `os.Logger` with privacy annotations.
- `PrintBatchSheetView` contains:
  - an inline nav bar (Cancel, contextual title, 44 × 44 pt refresh)
  - the Copier Telemetry Strip (printer `Menu` switcher when there are 2+ printers, status dot and label, expandable trays and C/M/Y/K bars with monospaced digits, red hard-block callout with the recovery action, amber warnings, and a "Send anyway" toggle shown only for transient IPP blocks)
  - a **To Print** section with checkable recipe rows, **Slot** pills, a Quick Look `eye` button, and inline controls with an inline page-range error
  - **Save as Default**, shown only when a row is modified
  - collapsed **Already Ready** and **Skipped** sections
  - a sticky `.regularMaterial` bottom bar with the tally, the ≥ 50-sheet amber second tap, a 50 pt Cubby Emerald primary button, and in-place progress, completion, and **Retry Remaining**
- Entry points route through one presented-print-target value on the app environment: Timetable day header, **Prep Checklist** summary card, Lesson Detail toolbar, **Asset Group** headers (Lesson Detail and Library), Asset Detail, and **Gemini** PDF result cards.
- `PrintersSettingsSection` sits in the existing Sync settings sheet. It's read-only, with a Default pill, auth badge, caps, and **Test Connection**.

### Embedded MCP printing (`McpMode::EmbeddedMobile`)

- When the host attaches a `MobilePrintBackend` (supplying provisioned printers and auth from Keychain, `PDFKit` preparation, and transport), the embedded server lists:
  - `printer_status` (`readOnlyHint: true`)
  - `list_print_profiles` (`readOnlyHint: true`)
  - `plan_timetable_day_print` (`readOnlyHint: true`)
  - `plan_timetable_week_print` (`readOnlyHint: true`, remaining `print` **Prep Steps**)
  - `plan_asset_print_batch` (`readOnlyHint: true`, **Vault** `asset_id`s only, with per-item `print_profile`, `paper_size`, `paper_source`, `copies`, `color_mode`, `duplex_mode`, `page_range`, `scaling_mode`, `collate`, and optional `week_date`)
  - `submit_print_batch` (`openWorldHint: true`, flagged confirmation-required so the mobile host always shows the **Print Confirmation Card** regardless of `destructive_hint`, requires a valid unexpired single-use `plan_token`, enforces the preflight contract with `force` honored only for transient IPP blocks, marks weekly `print` **Prep Steps**, and returns per-item outcomes plus a `retry_plan_token` on halt)
- **Asset** print defaults are settable and clearable through MCP (`print_profile_id`, `print_overrides`) as a normal non-destructive **Vault** mutation.
- Without a backend, only `list_print_profiles` is listed. Mac-only CUPS tools and every disk-path tool stay excluded on mobile. Embedded server instructions tell **Gemini** to check status, plan, summarize, and submit only through the confirmation card.

## Testing Decisions

### What makes a good test here

Tests assert observable behavior at the highest available boundary: the bytes a copier would receive, the JSON an MCP client or the iPhone sees, the state the teacher sees in the sheet. They never assert private helpers or SQL. Every layer runs real domain logic (real Rust **Vault**, real batch resolution, real preflight classification, real PJL framing). Only physical sockets, the Konica Minolta filter process, Keychain, and iOS system services are substituted. Per `AGENTS.md`, no test double may re-implement **Vault** or batch-resolution logic in Swift.

### Seams & coverage

1. **`DirectPrintTransport` + existing `PrintRuntime` (Rust `cubby-print`):** A fake transport captures streamed bytes and scripts connect/write failures and IPP responses. A fake `PrintRuntime` supplies preset plists and canned `psToKMC759PS` output. Tests cover golden byte-exact PJL + PDF framing per dialect and setting, the auth-line whitelist with loud failures and `[REDACTED]` in `Debug`/errors, IPP decoding and blocking-vs-warning classification, never-overridable hard blocks vs `force`-overridable transient blocks, halt-on-first-error with retry plans, and a guarded real-filter extraction test that runs only when the driver is installed and never prints.
2. **Embedded MCP in-process (`McpServer` in `McpMode::EmbeddedMobile` against a real temp-dir **Vault** with a fake `MobilePrintBackend`):** Tests cover tool listing with and without a backend, Mac-only and disk-path tool exclusion, day, week-remaining, and **Asset** planning parity with desktop resolution, plan-token TTL and single-use, confirmation-required flagging, cap and auth hard blocks vs `force`, `print` **Prep Step** marking only in a week context, `retry_plan_token`, and saving or clearing **Asset** print defaults.
3. **MacBook sync server routes (existing `sync_server` test harness with a fake `SyncPrintProvider`):** Tests cover 401 without a paired bearer token, the multi-printer provisioning payload (ready vs missing-preset vs not-required) with no secrets in logs, current + next **Timetable Week** manifest scoping plus already-cached inclusion, PDF streaming with the SHA header, 404 for unknown or non-Office **Assets**, and path-traversal rejection.
4. **Swift Testing (`@Test`, parallel `struct` suites, per-test temp dirs) for `PrintBatchStore` and `MobilePdfPrintPreparer`:** Following `AGENTS.md`, `MobilePrintPort` joins the existing thin `Sendable` OS/external seams (`KeychainStore`, `PeerDiscoveryPort`, `GeminiTransport`, `PdfRendererPort`, `AudioPlaybackPort`), and its test doubles script only printer and network outcomes (telemetry payloads, send success or failure, provisioned printers). Batch resolution, **Print Profile** inheritance, **Save as Default**, and **Prep Step** marking run through the real `CubbyCore.xcframework` via `CubbyClient`. Tests cover hard blocks that can't be overridden, transient IPP override, non-blocking warnings, the 50-sheet second tap, halt and **Retry Remaining** without duplicates, background-expiration cancellation between jobs, uncached-Office **Skipped** classification, page-range parsing and slicing, image-to-A4/A3 rendering, and sheet estimates. `KeychainStore` is substituted with an in-memory double for the provisioning replace-wholesale rules.
5. **Integration:** Rust `cargo test` for `cubby-print`, `cubby-core`, and the sync server. `swift test` for the iOS packages. A Simulator visual pass of the sheet in Light/Dark mode and at large Dynamic Type sizes.
6. **Prior art:** existing `cubby-print` fake-`PrintRuntime` batch and IPP tests (`ADR-0011`), `mcp_*` / embedded-mode MCP tests in `cubby-core` (`ADR-0010`, `ADR-0016`), `sync_server` route tests (`ADR-0015`), and `CubbyClientVaultTests` Swift Testing suites backed by the real XCFramework (`ADR-0004`, `ADR-0016`).

## Out of Scope

- Editing printers, macOS Print Presets, safety caps, or **Print Profiles** on the iPhone (MacBook **Cubby** remains the single editor).
- iOS AirPrint, the system print dialog, and Mac-relayed printing.
- Converting Office **Assets** on the iPhone, or pre-converting Office **Assets** outside the current + next **Timetable Week** (beyond those already cached on the Mac).
- Entering, storing, or decrypting plaintext copier passwords, and reverse-engineering Konica Minolta AES encryption.
- Printing arbitrary files outside the **Vault** (Files app, Share Sheet payloads) without first ingesting them as **Assets** via the **Inbox**.
- LPD `515`, IPP job submission, PostScript/PCL generation, and printer discovery from the iPhone (printers come only from MacBook provisioning).
- Finishing options (N-up, booklet, staple, punch), Secure Print / ID & Print release workflows beyond replaying the provisioned output method, and job-status tracking after a raw `9100` send.
- Cloud print relays or printing over Tailscale from off-site.

## Further Notes

- **Live hardware verification first:** Before UI rollout, send a 1-page job from an iPhone build to the C458 at its school IP over `9100` to confirm that (a) the driver-encrypted `KMUSERKEY2`/`KMSECTIONKEY2` lines replay correctly outside CUPS/LPD and aren't bound to a job or timestamp, (b) the exact PJL layout directive names and values (paper, manual feed, color, duplex/binding, offset) match `FilterCustomize.plist` and take effect with `ENTER LANGUAGE = PDF`, and (c) IPP telemetry parses against the live printer.
- **Wire contracts:** The `rust-print-engine` and `mac-sync-provision` workers post their exact public Rust types and JSON schemas on the board. The iOS `MobilePrintPort` adapter must match them exactly.
- **Related ADRs:** `ADR-0017` records this decision. It builds on `ADR-0011` (CUPS + preset auth + IPP preflight, unchanged on desktop), `ADR-0015` (pinned-TLS LAN sync carrying provisioning and the Office PDF cache), and `ADR-0016` (native SwiftUI + embedded MCP, whose `EmbeddedMobile` tool set this extends).
- If the school administrator enables Enhanced Security mode in a way that rejects replayed encrypted auth over `9100`, the fallback is to keep the iPhone hard-blocked for that printer with a clear message. Plaintext keys are never a fallback.
