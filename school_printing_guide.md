# School Copier Printing Guide (Desktop & Mobile)

A language-, library-, and OS-agnostic guide to building desktop and mobile apps that interface directly with an authenticated school multifunction copier (such as a Konica Minolta bizhub), including wire-level protocol details and real-world pitfalls to avoid.

Use `<PRINTER_IP>` anywhere an IP address appears—every school's subnet and IP will differ.

---

## 1. High-Level Architecture: Two Submission Paths, One Shared Pipeline

Both the desktop app and the mobile app share the same core workflow—**Resolve → Prepare → Preflight → Submit**—and query live copier status the same way. They differ mainly in **how bytes reach the printer** and **how Office files and credentials are prepared**:

| Layer | Desktop App | Mobile App |
|---|---|---|
| **Job submission** | Submits through the local OS print spooler using the installed vendor driver *(or can also use raw TCP `9100`)* | Connects **directly** to `<PRINTER_IP>:9100` over school Wi-Fi (raw TCP socket streaming PJL + PDF)—no AirPrint, no desktop relay |
| **Authentication** | Reads opaque encrypted auth keys from a saved OS/driver preset (never plaintext) and passes them before per-job layout options | Receives pre-extracted, already-encrypted `@PJL SET` auth lines from the desktop app during local sync and stores them in the device's secure credential store |
| **Live copier status** | Unauthenticated IPP `Get-Printer-Attributes` (`HTTP POST` to `http://<PRINTER_IP>:631/ipp`) + local OS queue health check | Unauthenticated IPP `Get-Printer-Attributes` (`HTTP POST` to `http://<PRINTER_IP>:631/ipp`) |
| **PDFs & Images** | Passed to the OS spooler with layout/range/fit flags | Pre-processed on-device before sending: images wrapped into exact A4/A3 PDFs; PDFs page-sliced, rotation-normalized, and rescaled to target paper size |
| **Office files** (`.docx`, `.pptx`, `.xlsx`) | Converted to PDF locally via a headless Office converter and cached outside the user's synced workspace | Never converted on mobile; desktop pre-converts only upcoming scheduled documents (e.g., current + next week) and syncs those cached PDFs to a bounded mobile cache |

---

## 2. How Desktop Printing Works

1. **Zero-plaintext driver auth extraction:**
   - The user configures their school copier credentials (User Authentication, Account Track, ID&Print, or Secure Print) **once** in the official vendor driver dialog and saves a preset/profile.
   - At submission time, the app reads **only an allowlist of auth and output-method keys** from that saved preset—ignoring any layout keys saved in it—and passes them *first*, followed by explicit per-job layout flags (copies, paper size, color, duplex, tray, collate, page range, fit-to-page).
   - All encrypted credential values are treated as secrets and redacted from logs, debug output, and command stderr.
2. **Office-to-PDF conversion with out-of-workspace caching:**
   - Before spooling, Office files are converted to PDF via a headless converter (e.g., LibreOffice headless, with OS-native Office/iWork export as an optional fallback).
   - Converted PDFs are cached outside the user's document/sync folder, keyed by `(canonical_path, modified_time, byte_size)`, written atomically (temp file + rename), and pruned by oldest-modified under byte and file-count caps.
3. **Two-phase batching (`Prepare` → `Submit`):**
   - **Prepare (no side effects):** verifies files exist and are supported (cleanly putting missing/unsupported/unconvertible files in a "Skipped" list instead of aborting), converts Office docs, counts pages, calculates physical sheet estimates (`ceil(selected_pages / (duplex ? 2 : 1)) × copies`), validates copy and batch sheet safety caps, inspects the auth preset, checks whether the local OS queue is paused/offline, and queries live IPP printer telemetry.
   - **Submit (sequential, halt-on-error):** submits files one by one, recording each item as `submitted` (with job ID), `failed`, or `unsent`. On the first error, it halts immediately so a subsequent **Retry Remaining** only sends `failed`/`unsent` items and never double-prints completed ones.

> **Cross-platform note (Windows/Linux):** On Windows, vendor auth settings live in the driver's opaque private `DEVMODE` blob rather than standard XML print tickets. You can either submit raw PJL + PDF directly over TCP `9100` (identical to the mobile path below) or use a dedicated pre-authenticated OS queue / raw spool write.

---

## 3. How Mobile (iPhone) Printing Works

Generic mobile print dialogs (such as AirPrint) only send the local OS username, cannot carry proprietary copier auth PJL headers, and force one system dialog per file with no batching. Relaying print jobs through a desktop computer also breaks whenever the laptop is closed or off-network.

Instead, mobile prints **directly to the copier over LAN**:

1. **Provisioning from Desktop → Mobile (during local peer sync):**
   - On the desktop, the app runs the vendor print filter **offline** against a 2-line dummy document using the user's saved auth preset—printing nothing—and captures only the allowlisted, already-encrypted `@PJL SET` auth directives (e.g., `KMUSERNAME`, `KMUSERKEY2`, `KMSECTIONKEY2`, `HOLD = KMCERTSTORE`).
   - Over an encrypted, authenticated local sync channel, desktop sends each networked printer's metadata (`host`, `rawPort` default `9100`, `ippUri`, `driverDialect`, safety caps, auth status) and opaque PJL auth lines.
   - Mobile replaces its provisioned printer records wholesale on every sync (so revoked or changed passwords never linger) and stores the PJL auth lines strictly in the OS secure credential store (never in plain JSON or synced data).
2. **On-device document preparation:**
   - Because raw TCP `9100` streams a PDF straight into the copier's PDF interpreter, the mobile app handles everything a desktop print driver normally would before opening the socket:
     - **Page ranges:** parses and validates `1-3, 5` against the actual page count, then writes a new sliced PDF containing only those pages (and clears the page range afterward so nothing applies it twice).
     - **Rotation & scaling:** normalizes page rotation and rescales pages onto exact target media boxes (`A4` or `A3`) when "Fit to page" is set or when the source page dimensions don't match the selected paper size. (If it's the full document at actual size and already matches the target paper size, it takes a fast path and sends the original bytes untouched.)
     - **Images:** reads image DPI/dimensions, picks portrait vs. landscape A4/A3, adds a safety margin for "Fit to page," and renders the image into a single-page PDF.
     - **Office files:** looks up the pre-converted PDF from the mobile cache (verifying it against the source file's SHA-256 hash so stale PDFs are ignored). Uncached Office files are listed under **Skipped** with a clear message rather than poorly rendered on-device.
3. **Direct Raw TCP `9100` PJL + PDF streaming:**
   - Opens a raw TCP connection to `<PRINTER_IP>:9100` with a timeout (~15 s), writes the PJL envelope + raw PDF bytes + EOJ trailer, flushes, and half-closes the write side cleanly.
   - Wraps the sequential batch inside a mobile OS background-execution task with cooperative cancellation checked **between** jobs so locking the phone or switching apps mid-batch doesn't corrupt a transfer or cause duplicates.

---

## 4. Wire Protocol Essentials

### A. Direct PJL + PDF Envelope (TCP Port `9100`)

Many enterprise copiers natively interpret **direct PDF** (`@PJL ENTER LANGUAGE = PDF`, e.g., PDF 1.7 up to 64 MB on Konica Minolta bizhub C458). Below is the wire framing (`<ESC>` = byte `0x1B`, lines terminated with `\r\n`):

```text
<ESC>%-12345X@PJL JOB NAME="<sanitized_job_name>"
@PJL SET KMDRIVER = ON
@PJL SET STRINGCODESET = UTF8
@PJL SET KMCOETYPE = 2
<...opaque allowlisted auth/output-method lines from vendor driver...>
@PJL SET JOBNAME = "<sanitized_job_name>"
@PJL SET QTY = <N>                  <-- ONLY if collated (NEVER emit COPIES too!)
  OR
@PJL SET COPIES = <N>               <-- ONLY if uncollated (NEVER emit QTY too!)
@PJL SET PAPER = A4                 <-- or A3
@PJL SET MEDIASOURCE = AUTO         <-- or MANUALFEED
@PJL SET MANUALFEED = OFF           <-- or ON (for bypass tray)
@PJL SET PLANESINUSE = 1            <-- 1 for grayscale, 3 for color
@PJL SET RENDERMODE = GRAYSCALE     <-- or COLOR
@PJL SET DUPLEX = OFF               <-- or ON (+ @PJL SET BINDING = LONGEDGE | SHORTEDGE)
@PJL SET JOBOFFSET = OFF            <-- ON only when copies > 1 AND collated
@PJL ENTER LANGUAGE = PDF
<raw PDF bytes starting with %PDF->
<ESC>%-12345X@PJL EOJ
<ESC>%-12345X
```

### B. Live Printer Telemetry via Unauthenticated IPP (TCP Port `631`)

You don't need vendor SDKs or SNMP to check copier readiness, trays, or toner. Send a ~100-byte binary RFC 8010 **IPP 2.0 `Get-Printer-Attributes`** request via `HTTP/1.1 POST` to `http://<PRINTER_IP>:631/ipp` (`Content-Type: application/ipp`) requesting:

- `printer-state` (`3` = idle, `4` = processing, `5` = stopped)
- `printer-is-accepting-jobs` (boolean) and `queued-job-count`
- `printer-state-reasons` (e.g., `media-jam-error`, `media-low-warning`, `toner-low-report`)
- `printer-alert-description` (human-readable alerts like `"Low Paper Tray1"`, `"Sleep"`)
- `printer-input-tray` (semicolon-delimited tray name, level, max capacity, status)
- `marker-names`, `marker-types`, `marker-colors`, `marker-levels`, `marker-low-levels`, `marker-high-levels`

Keep connect/read timeouts short (**2–4 seconds**) so the UI stays snappy off-campus, and handle both `Content-Length` and `Transfer-Encoding: chunked` HTTP responses (with a response size cap such as 1 MiB).

---

## 5. Pitfalls & Hard-Won Lessons to Avoid

### 1. The Wrong Quantities Bug (`QTY` vs. `COPIES` in PJL)
- **What went wrong:** In PJL, `@PJL SET QTY = N` specifies collated sets and `@PJL SET COPIES = N` specifies uncollated copies. We initially emitted `@PJL SET QTY = N` **followed by** `@PJL SET COPIES = 1` for collated direct jobs.
- **Why it broke:** PJL controllers treat the **last-seen copy directive** as authoritative, so `COPIES = 1` silently clobbered `QTY = N` and printed only **1 copy** instead of `N`.
- **Fix:** Emit **either** `@PJL SET QTY = N` (when `collate == true`) **or** `@PJL SET COPIES = N` (when `collate == false`)—**never both**.

### 2. Silent Job Drops on Authentication & ID&Print
- **The trap:** Both LPD (`515`) and Raw TCP (`9100`) are one-way byte streams. As soon as the bytes finish writing, the OS and app report "Printed / Sent." If the copier rejects the job because auth or ID&Print headers were missing or malformed, **it deletes the job silently with zero error returned**.
- **Fix:** Validate auth presence and completeness *before* sending, and **hard-block** with clear recovery instructions whenever auth is missing, disabled, header-only, or contradictory (e.g., ID&Print enabled while User Auth is off). Never allow an override to send an unauthenticated job to a copier that requires auth.

### 3. The "Partial Preset" Trap
- **The trap:** If a user creates a quick OS print preset just to change one layout option (e.g., 2-sided → 1-sided), the OS often saves *only that diff* and omits all auth keys. Picking that preset silently disables auth—and can even overwrite "Last Used Settings" system-wide.
- **Fix:** Never assume a preset contains auth just because it exists. Parse and inspect its keys, extract **only** allowlisted auth/output-method keys, and always emit explicit per-job layout options afterward.

### 4. Missing Vendor Header Lines & Unsanitized Metadata
- **The trap:** Sending only credential lines without the vendor header lines (`KMDRIVER = ON`, `STRINGCODESET = UTF8`, `KMCOETYPE = 2`, `JOBNAME`, `USERNAME`) can cause the copier to misparse vendor directives or display blank/untitled jobs at the badge-release screen. Also, quotes, newlines, or `ESC` (`0x1B`) bytes inside a filename/job title can break or inject PJL commands.
- **Fix:** Always include the vendor header block and strictly sanitize job titles/usernames (strip control chars, quotes, backslashes; cap length).

### 5. Treating Non-Fatal Copier Alerts as Hard Errors
- **The trap:** School copiers *constantly* report warnings while printing normally (`toner-low-report`, `media-low-warning`, `opc-life-over-warning`, `cleaner-life-over-warning`, `"Toner Filter Full"`, `"Sleep"`, `other-report`). Blocking on any alert makes the app unusable.
- **Fix:** Split preflight into three distinct tiers:
  1. **Hard blocks (never overrideable):** missing/incomplete auth, invalid or out-of-bounds page ranges, copy count `<= 0` or over per-item cap, total sheets over batch cap.
  2. **Transient blocks (explicit user "Print anyway" override allowed):** unreachable printer, `stopped`, `not accepting jobs`, paper jam, door open, or paused local OS queue. Also prevent a fast tap from submitting before the initial IPP check finishes.
  3. **Non-blocking warnings (amber notice):** low paper/toner, drum/filter life warnings, sleep mode.

### 6. Paper Size, Color Billing, Duplex, Tray & Finishing Quirks
- **A3 shrinking onto A4:** Some drivers use JIS paper names (`A4JIS`, `A3JIS`) while generic spoolers default to ISO names (`iso_a4_210x297mm`). Setting only `PageSize` without also overriding `media` can leave the queue's A4 default active and shrink A3 jobs. Set both consistently on desktop, and set both the PDF MediaBox and `@PJL SET PAPER` on direct TCP `9100`.
- **Grayscale still billed as color:** Setting only one color flag on PostScript/PJL jobs can still print composite CMYK black and bill as a color click. Emit **both** color-model and render/plane directives (`PLANESINUSE = 1` + `RENDERMODE = GRAYSCALE`, or driver equivalents `SelectColor=Grayscale` + `ColorModel=Gray`).
- **Duplex ignored:** Generic `sides=` options are often ignored by vendor filters when vendor duplex keys exist; emit the vendor duplex + binding-edge pair explicitly.
- **Bypass tray stall:** Targeting the bypass tray makes the copier wait at the physical panel for paper—show a clear reminder in the UI.
- **Job offset (stack jogging):** Only turn on `JOBOFFSET = ON` when `copies > 1` **and** `collate == true`; enabling it on single-copy or uncollated jobs is pointless or rejected by some finishers.
- **Hardware limits:** Account for ~5 mm unprintable margins on all four sides (default images to "Fit to page") and check direct PDF size limits (e.g., 64 MB).

### 7. Safety Caps & Large-Batch Guardrails
- **The trap:** A single typo (`100` copies instead of `10`, or accidentally printing a whole week of 15 files at 25 copies each) burns through reams of paper immediately because raw `9100`/LPD jobs start printing fast and can't be recalled cleanly.
- **Fix:** Display per-item and total physical sheet counts (accounting for page range, duplex halving, and copies), enforce configurable per-item copy caps and per-batch sheet caps, and require a second confirmation step for large batches (e.g., ≥ 50 sheets).

### 8. Headless Office Converter Concurrency Crashes
- **The trap:** Running LibreOffice headless (`soffice --headless --convert-to pdf`) concurrently—or while the user has LibreOffice open—fails silently or crashes if two instances share the same user profile directory.
- **Fix:** Always pass a unique temporary user profile directory (`-env:UserInstallation=file:///<unique_temp_dir>`) and stage output into a unique temp directory per invocation, then rename atomically into your cache and clean up.

### 9. Direct TCP `9100` Has No Job IDs or Post-Send Tracking
- **The trap:** Once the socket write finishes and closes cleanly, TCP `9100` returns no job ID and no completion confirmation.
- **Fix:** Be honest in the UI ("Sent" = bytes delivered to copier, not "physically exited output tray"), and rely on preflight + halt-on-error + Retry Remaining.

### 10. School Network Quirks
- **Don't reject `.255` host IPs:** Schools frequently use `/20`, `/22`, or `/23` subnets (for example, `192.168.48.0/20` has valid hosts `.48.1`–`.63.254`, making `.48.255` a completely normal printer IP, not a broadcast address).
- **Don't rely on mDNS / Bonjour / WSD discovery:** School Wi-Fi commonly drops multicast across VLANs. Always allow configuring `<PRINTER_IP>` directly.
- **VPNs and TUN proxies:** Full-tunnel VPNs and TUN-mode proxies frequently hijack private LAN ranges (`10.x`, `192.168.x`), causing silent timeouts while normal internet browsing works. Surface a clear hint ("Check school Wi-Fi and disable VPN/proxy for local network") when IPP times out.
- **Check both local queue and remote copier on desktop:** A paused local OS print queue will silently trap jobs on the computer even when the network copier's IPP status is completely green.

---

## 6. Debugging Without Wasting Paper

The fastest way to avoid trial-and-error at a new school (especially with a different copier brand or firmware):

1. **Capture a known-good job's exact wire headers:**
   - **Windows:** Install the vendor driver on a duplicate printer set to port `FILE:` (Print to File), print 1 page with working school auth, and open the `.prn` file in a text/hex viewer.
   - **macOS/Linux:** Run the vendor's CUPS filter binary offline against a tiny 1-page dummy PostScript file and inspect stdout.
2. **Diff the first ~30 lines** (from `<ESC>%-12345X@PJL JOB` through `@PJL ENTER LANGUAGE = ...`) against what your app generates. Missing or conflicting directives jump out immediately.
3. **Verify one live 1-page grayscale test print** over TCP `9100` to confirm that:
   - The copier accepts direct `@PJL ENTER LANGUAGE = PDF`,
   - Replayed encrypted auth lines aren't timestamp- or session-bound (and optionally whether the school allows legacy plaintext keys or enforces encrypted-only mode),
   - Copies (`QTY` vs `COPIES`), duplex, color/grayscale, and A4/A3 directives all take effect as expected.
